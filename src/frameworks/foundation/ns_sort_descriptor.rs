/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Selector-based NSSortDescriptor and stable array sorting.
//! Adapted from HyperHLE-Reborn, retaining the temporary ownership fix.
//! General scalar KVC and comparator blocks remain unsupported.

use super::{ns_string, NSComparisonResult, NSUInteger};
use crate::objc::{
    autorelease, id, msg, msg_send, nil, objc_classes, release, retain,
    ClassExports, HostObject, NSZonePtr, SEL,
};
use crate::Environment;

struct NSSortDescriptorHostObject {
    key: id,
    ascending: bool,
    selector: SEL,
}
impl HostObject for NSSortDescriptorHostObject {}

pub const CLASSES: ClassExports = objc_classes! {

(env, this, _cmd);

@implementation NSSortDescriptor: NSObject

+ (id)allocWithZone:(NSZonePtr)_zone {
    let selector = env.objc.register_host_selector("compare:".to_owned(), &mut env.mem);
    env.objc.alloc_object(this, Box::new(NSSortDescriptorHostObject {
        key: nil, ascending: true, selector,
    }), &mut env.mem)
}

+ (id)sortDescriptorWithKey:(id)key ascending:(bool)ascending {
    let object: id = msg![env; this alloc];
    let object: id = msg![env; object initWithKey:key ascending:ascending];
    autorelease(env, object)
}

- (id)initWithKey:(id)key ascending:(bool)ascending {
    let selector = env.objc.register_host_selector("compare:".to_owned(), &mut env.mem);
    msg![env; this initWithKey:key ascending:ascending selector:selector]
}

- (id)initWithKey:(id)key ascending:(bool)ascending selector:(SEL)selector {
    let copy: id = if key == nil { nil } else { msg![env; key copy] };
    let previous = {
        let host = env.objc.borrow_mut::<NSSortDescriptorHostObject>(this);
        host.ascending = ascending;
        host.selector = selector;
        std::mem::replace(&mut host.key, copy)
    };
    release(env, previous);
    this
}

- (id)key { env.objc.borrow::<NSSortDescriptorHostObject>(this).key }
- (bool)ascending { env.objc.borrow::<NSSortDescriptorHostObject>(this).ascending }
- (SEL)selector { env.objc.borrow::<NSSortDescriptorHostObject>(this).selector }

- (())dealloc {
    let key = env.objc.borrow::<NSSortDescriptorHostObject>(this).key;
    release(env, key);
    env.objc.dealloc_object(this, &mut env.mem)
}

- (id)copyWithZone:(NSZonePtr)_zone {
    retain(env, this)
}

- (NSComparisonResult)compareObject:(id)left toObject:(id)right {
    let (key, ascending, selector) = {
        let host = env.objc.borrow::<NSSortDescriptorHostObject>(this);
        (host.key, host.ascending, host.selector)
    };
    let a = value_for_key_path(env, left, key);
    let b = value_for_key_path(env, right, key);
    let raw: NSComparisonResult = if a == b {
        0
    } else if a == nil {
        1
    } else if b == nil {
        -1
    } else if !selector.is_null() && env.objc.object_has_method(&env.mem, a, selector) {
        msg_send(env, (a, selector, b))
    } else {
        log_once!("NSSortDescriptor: unsupported comparison selector");
        0
    };
    if ascending { raw.signum() } else { -raw.signum() }
}

@end

};

fn value_for_key_path(env: &mut Environment, object: id, key: id) -> id {
    if object == nil || key == nil { return object; }
    // Some guest objects provide their own full KVC support.
    if env.objc.object_has_method_named(&env.mem, object, "valueForKeyPath:") {
        return msg![env; object valueForKeyPath:key];
    }
    // The existing NSDictionary class implements valueForKey:. Walk dotted
    // object-valued paths without trying to box arbitrary scalar ivars.
    let path = ns_string::to_rust_string(env, key).into_owned();
    let mut value = object;
    for part in path.split('.') {
        if value == nil { break; }
        if part == "self" { continue; }
        if part.starts_with('@') || !env.objc.object_has_method_named(&env.mem, value, "valueForKey:") {
            log_once!("NSSortDescriptor: unsupported key-value coding path");
            return nil;
        }
        let part_key = ns_string::from_rust_string(env, part.to_owned());
        value = msg![env; value valueForKey:part_key];
        release(env, part_key);
    }
    value
}

/// Retain every item until the full permutation has been written back.
/// This prevents replacements from freeing an object that will be used
/// at a later index, including arrays with duplicate entries.
pub(super) fn sort_with_descriptors(env: &mut Environment, array: id, descriptors: id) {
    let count: NSUInteger = msg![env; array count];
    let desc_count: NSUInteger = msg![env; descriptors count];
    if crate::diagnostics::enabled() {
        crate::diagnostics::note("sort-descriptors", format_args!("count={count} descriptors={desc_count}"));
    }
    if count < 2 || desc_count == 0 { return; }
    let mut items: Vec<id> = (0..count).map(|i| {
        let item: id = msg![env; array objectAtIndex:i];
        retain(env, item);
        item
    }).collect();
    // Stable insertion sort allows guest message sends without exclusive
    // borrows of array storage and preserves ordering on equal keys.
    for i in 1..items.len() {
        let mut j = i;
        while j > 0 {
            let a = items[j - 1];
            let b = items[j];
            let mut result: NSComparisonResult = 0;
            for k in 0..desc_count {
                let desc: id = msg![env; descriptors objectAtIndex:k];
                result = msg![env; desc compareObject:a toObject:b];
                if result != 0 { break; }
            }
            if result <= 0 { break; }
            items.swap(j - 1, j);
            j -= 1;
        }
    }
    for (i, item) in items.iter().copied().enumerate() {
        () = msg![env; array replaceObjectAtIndex:(i as NSUInteger) withObject:item];
    }
    for item in items { release(env, item); }
}
