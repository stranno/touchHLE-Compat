/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `UIImageView`.

use crate::frameworks::core_graphics::cg_image::CGImageRef;
use crate::frameworks::core_graphics::{CGPoint, CGRect, CGSize};
use crate::frameworks::foundation::ns_string::get_static_str;
use crate::frameworks::foundation::NSTimeInterval;
use crate::objc::{
    id, impl_HostObject_with_superclass, msg, msg_super, nil, objc_classes, release, retain,
    ClassExports, NSZonePtr,
};

use std::time::{Duration, Instant};

#[derive(Default)]
struct UIImageViewHostObject {
    superclass: super::UIViewHostObject,
    /// `UIImage*`
    image: id,
    frames: id,
    duration: NSTimeInterval,
    repeats: u32,
    start: Option<Instant>,
    last_frame: Option<u32>,
}
impl_HostObject_with_superclass!(UIImageViewHostObject);

// Advance from elapsed time so a delayed run loop skips missed frames.
pub(crate) fn tick(env: &mut crate::Environment) -> Option<Instant> {
    let now = Instant::now();
    let mut next = None;
    for view in env.framework_state.uikit.ui_view.animated_images.clone() {
        if !env
            .framework_state
            .uikit
            .ui_view
            .animated_images
            .contains(&view)
        {
            continue;
        }
        let frames = env.objc.borrow::<UIImageViewHostObject>(view).frames;
        let count: u32 = msg![env; frames count];
        let obj = env.objc.borrow_mut::<UIImageViewHostObject>(view);
        let Some(start) = obj.start else { continue };
        if count == 0 {
            () = msg![env; view stopAnimating];
            continue;
        }
        let duration = if obj.duration.is_finite() && obj.duration > 0.0 {
            obj.duration
        } else {
            count as f64 / 30.0
        };
        let cycles = now.duration_since(start).as_secs_f64() / duration;
        if obj.repeats != 0 && cycles >= obj.repeats as f64 {
            () = msg![env; view stopAnimating];
            continue;
        }
        let position = cycles * count as f64;
        let remaining = (1.0 - position.fract()) * duration / count as f64;
        let due = now + Duration::from_secs_f64(remaining.clamp(0.001, 60.0));
        next = Some(next.map_or(due, |old: Instant| old.min(due)));
        let index = position as u64 % count as u64;
        if obj.last_frame.replace(index as u32) != Some(index as u32) {
            let frame: id = msg![env; frames objectAtIndex:(index as u32)];
            let contents: CGImageRef = msg![env; frame CGImage];
            let layer: id = msg![env; view layer];
            () = msg![env; layer setContents:contents];
        }
    }
    next
}

pub const CLASSES: ClassExports = objc_classes! {

(env, this, _cmd);

@implementation UIImageView: UIView

+ (id)allocWithZone:(NSZonePtr)_zone {
    let host_object = Box::<UIImageViewHostObject>::default();
    env.objc.alloc_object(this, host_object, &mut env.mem)
}

- (id)initWithFrame:(CGRect)frame {
    let this: id = msg_super![env; this initWithFrame:frame];
    // Not sure if UIImageView does this unconditionally, or only for images
    // with alpha channels.
    () = msg![env; this setOpaque:false];
    this
}

- (())dealloc {
    let &UIImageViewHostObject {
        image, frames, ..
    } = env.objc.borrow(this);
    env.framework_state.uikit.ui_view.animated_images.retain(|&v| v != this);
    release(env, frames);
    release(env, image);
    msg_super![env; this dealloc]
}

// NSCoding implementation
- (id)initWithCoder:(id)coder {
    let this: id = msg_super![env; this initWithCoder:coder];

    let key_ns_string = get_static_str(env, "UIImage");
    let image: id = msg![env; coder decodeObjectForKey:key_ns_string];

    () = msg![env; this setImage:image];

    this
}

- (id)initWithImage:(id)image { // UIImage*
    let size: CGSize = msg![env; image size];
    let frame = CGRect {
        origin: CGPoint { x: 0.0, y: 0.0 },
        size
    };
    let this = msg_super![env; this initWithFrame:frame];
    () = msg![env; this setImage:image];
    // Not sure if UIImageView does this unconditionally, or only for images
    // with alpha channels.
    () = msg![env; this setOpaque:false];
    this
}

- (id)image {
    env.objc.borrow::<UIImageViewHostObject>(this).image
}

- (())setImage:(id)new_image { // UIImage*
    let host_obj = env.objc.borrow_mut::<UIImageViewHostObject>(this);
    let old_image = std::mem::replace(&mut host_obj.image, new_image);
    retain(env, new_image);
    release(env, old_image);

    let layer: id = msg![env; this layer];
    let cg_image: CGImageRef = msg![env; new_image CGImage];
    () = msg![env; layer setContents:cg_image];
}

- (id)animationImages {
    env.objc.borrow::<UIImageViewHostObject>(this).frames
}
- (())setAnimationImages:(id)images {
    // iGotchi 1.0 explicitly releases [view animationImages] just before
    // replacing it. Check the old array before copying the new one because
    // the guest allocator may reuse the same address during that copy.
    let old = env.objc.borrow::<UIImageViewHostObject>(this).frames;
    let release_old = env.objc.get_host_object(old).is_some();
    let frames: id = msg![env; images copy];
    let obj = env.objc.borrow_mut::<UIImageViewHostObject>(this);
    obj.frames = frames;
    obj.last_frame = None;
    if release_old { release(env, old); }
}
- (NSTimeInterval)animationDuration {
    env.objc.borrow::<UIImageViewHostObject>(this).duration
}
- (())setAnimationDuration:(NSTimeInterval)duration {
    env.objc.borrow_mut::<UIImageViewHostObject>(this).duration = duration;
}
- (u32)animationRepeatCount {
    env.objc.borrow::<UIImageViewHostObject>(this).repeats
}
- (())setAnimationRepeatCount:(u32)count {
    env.objc.borrow_mut::<UIImageViewHostObject>(this).repeats = count;
}
- (bool)isAnimating {
    env.objc.borrow::<UIImageViewHostObject>(this).start.is_some()
}
- (())startAnimating {
    let obj = env.objc.borrow_mut::<UIImageViewHostObject>(this);
    if obj.frames != nil && obj.start.is_none() {
        obj.start = Some(Instant::now());
        obj.last_frame = None;
        env.framework_state.uikit.ui_view.animated_images.push(this);
    }
}
- (())stopAnimating {
    let obj = env.objc.borrow_mut::<UIImageViewHostObject>(this);
    if obj.start.take().is_some() {
        let image = obj.image;
        env.framework_state.uikit.ui_view.animated_images.retain(|&v| v != this);
        let contents: CGImageRef = msg![env; image CGImage];
        let layer: id = msg![env; this layer];
        () = msg![env; layer setContents:contents];
    }
}
@end

};
