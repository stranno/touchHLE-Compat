/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `NSIndexPath`.

use super::NSInteger;
use crate::objc::{autorelease, id, objc_classes, ClassExports, HostObject};

struct Position {
    row: NSInteger,
    section: NSInteger,
}
impl HostObject for Position {}

pub const CLASSES: ClassExports = objc_classes! {

(env, this, _cmd);

@implementation NSIndexPath: NSObject
+ (id)indexPathForRow:(NSInteger)row inSection:(NSInteger)section {
    let path = env
        .objc
        .alloc_object(this, Box::new(Position { row, section }), &mut env.mem);
    autorelease(env, path)
}
- (u32)length { 2 }
- (u32)indexAtPosition:(u32)position {
    let path = env.objc.borrow::<Position>(this);
    match position {
        0 => path.section as u32,
        1 => path.row as u32,
        _ => i32::MAX as u32, // NSNotFound
    }
}
- (NSInteger)row {
    env.objc.borrow::<Position>(this).row
}
- (NSInteger)section {
    env.objc.borrow::<Position>(this).section
}
@end

};
