/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Basic interactive UISlider, including early NIB archives.

use crate::frameworks::core_graphics::{CGFloat, CGPoint, CGRect, CGSize};
use crate::frameworks::foundation::ns_string::get_static_str;
use crate::objc::{
    id, impl_HostObject_with_superclass, msg, msg_class, msg_super, nil, objc_classes,
    release, todo_objc_setter, ClassExports, NSZonePtr,
};
use crate::Environment;
use super::{send_actions, UIControlEventValueChanged};

struct UISliderHostObject {
    superclass: super::UIControlHostObject,
    minimum: f32,
    maximum: f32,
    value: f32,
    continuous: bool,
    initial_value: f32,
    // These are retained by the view hierarchy.
    track: id,
    fill: id,
    thumb: id,
}
impl_HostObject_with_superclass!(UISliderHostObject);
impl Default for UISliderHostObject {
    fn default() -> Self {
        Self {
            superclass: Default::default(),
            minimum: 0.0,
            maximum: 1.0,
            value: 0.0,
            continuous: true,
            initial_value: 0.0,
            track: nil,
            fill: nil,
            thumb: nil,
        }
    }
}

fn rect(x: CGFloat, y: CGFloat, width: CGFloat, height: CGFloat) -> CGRect {
    CGRect { origin: CGPoint { x, y }, size: CGSize { width, height } }
}

fn layout(env: &mut Environment, slider: id) {
    let &UISliderHostObject { minimum, maximum, value, track, fill, thumb, .. } =
        env.objc.borrow(slider);
    if track == nil { return; }
    let b: CGRect = msg![env; slider bounds];
    let w = b.size.width.max(0.0);
    let h = b.size.height.max(0.0);
    let diameter = w.min(h).min(20.0);
    let run = (w - diameter).max(0.0);
    let fraction = if maximum > minimum {
        ((value - minimum) / (maximum - minimum)).clamp(0.0, 1.0)
    } else { 0.0 };
    let mid_y = b.origin.y + h * 0.5;
    let left = b.origin.x + diameter * 0.5;
    let bar_height = h.min(6.0);
    () = msg![env; track setFrame:(rect(left, mid_y - bar_height * 0.5, run, bar_height))];
    () = msg![env; fill setFrame:(rect(left, mid_y - bar_height * 0.5, run * fraction, bar_height))];
    () = msg![env; thumb setFrame:(rect(b.origin.x + run * fraction, mid_y - diameter * 0.5, diameter, diameter))];
    let layer: id = msg![env; thumb layer];
    () = msg![env; layer setCornerRadius:(diameter * 0.5)];
}

fn init_visuals(env: &mut Environment, slider: id) {
    let track: id = msg_class![env; UIView new];
    let fill: id = msg_class![env; UIView new];
    let thumb: id = msg_class![env; UIView new];
    let track_color: id = msg_class![env; UIColor colorWithWhite:0.36f32 alpha:1.0f32];
    let fill_color: id = msg_class![env; UIColor colorWithRed:0.25f32 green:0.53f32 blue:0.83f32 alpha:1.0f32];
    let thumb_color: id = msg_class![env; UIColor colorWithWhite:0.92f32 alpha:1.0f32];
    () = msg![env; track setBackgroundColor:track_color];
    () = msg![env; fill setBackgroundColor:fill_color];
    () = msg![env; thumb setBackgroundColor:thumb_color];

    let obj = env.objc.borrow_mut::<UISliderHostObject>(slider);
    obj.track = track;
    obj.fill = fill;
    obj.thumb = thumb;
    let clear: id = msg_class![env; UIColor clearColor];
    () = msg![env; slider setOpaque:false];
    () = msg![env; slider setBackgroundColor:clear];
    for view in [track, fill, thumb] {
        () = msg![env; view setUserInteractionEnabled:false];
        () = msg![env; slider addSubview:view];
        release(env, view);
    }
    layout(env, slider);
}

fn set_value(env: &mut Environment, slider: id, value: f32) -> bool {
    if !value.is_finite() { return false; }
    let obj = env.objc.borrow_mut::<UISliderHostObject>(slider);
    let value = value.clamp(obj.minimum, obj.maximum);
    if obj.value == value { return false; }
    obj.value = value;
    layout(env, slider);
    true
}

fn update_from_touch(env: &mut Environment, slider: id, touch: id, event: id) {
    if touch == nil { return; }
    let p: CGPoint = msg![env; touch locationInView:slider];
    let b: CGRect = msg![env; slider bounds];
    let diameter = b.size.width.min(b.size.height).clamp(0.0, 20.0);
    let run = b.size.width - diameter;
    if run <= 0.0 { return; }
    let fraction = ((p.x - b.origin.x - diameter * 0.5) / run).clamp(0.0, 1.0);
    let &UISliderHostObject { minimum, maximum, continuous, .. } = env.objc.borrow(slider);
    if set_value(env, slider, minimum + fraction * (maximum - minimum)) && continuous {
        send_actions(env, slider, event, UIControlEventValueChanged);
    }
}

fn decode_float(env: &mut Environment, coder: id, key: &'static str, default: f32) -> f32 {
    let key = get_static_str(env, key);
    if msg![env; coder containsValueForKey:key] {
        let value: f32 = msg![env; coder decodeFloatForKey:key];
        if value.is_finite() { return value; }
    }
    default
}

pub const CLASSES: ClassExports = objc_classes! {
(env, this, _cmd);

@implementation UISlider: UIControl

+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc.alloc_object(this, Box::<UISliderHostObject>::default(), &mut env.mem)
}

- (id)initWithFrame:(CGRect)frame {
    let this: id = msg_super![env; this initWithFrame:frame];
    init_visuals(env, this);
    this
}

- (id)initWithCoder:(id)coder {
    let this: id = msg_super![env; this initWithCoder:coder];
    let min = decode_float(env, coder, "UIMinimumValue", 0.0);
    let max = decode_float(env, coder, "UIMaximumValue", 1.0).max(min);
    let value = decode_float(env, coder, "UIValue", min).clamp(min, max);
    let key = get_static_str(env, "UIContinuous");
    let continuous: bool = if msg![env; coder containsValueForKey:key] {
        msg![env; coder decodeBoolForKey:key]
    } else { true };
    let obj = env.objc.borrow_mut::<UISliderHostObject>(this);
    obj.minimum = min;
    obj.maximum = max;
    obj.value = value;
    obj.continuous = continuous;
    init_visuals(env, this);
    this
}

- (())layoutSubviews { layout(env, this); }
- (())setFrame:(CGRect)frame {
    () = msg_super![env; this setFrame:frame];
    layout(env, this);
}
- (())setBounds:(CGRect)bounds {
    () = msg_super![env; this setBounds:bounds];
    layout(env, this);
}

- (f32)value { env.objc.borrow::<UISliderHostObject>(this).value }
- (())setValue:(f32)value { set_value(env, this, value); }
- (())setValue:(f32)value animated:(bool)_animated { set_value(env, this, value); }

- (f32)minimumValue { env.objc.borrow::<UISliderHostObject>(this).minimum }
- (())setMinimumValue:(f32)value {
    if !value.is_finite() { return; }
    let obj = env.objc.borrow_mut::<UISliderHostObject>(this);
    obj.minimum = value;
    obj.maximum = obj.maximum.max(value);
    obj.value = obj.value.clamp(obj.minimum, obj.maximum);
    layout(env, this);
}
- (f32)maximumValue { env.objc.borrow::<UISliderHostObject>(this).maximum }
- (())setMaximumValue:(f32)value {
    if !value.is_finite() { return; }
    let obj = env.objc.borrow_mut::<UISliderHostObject>(this);
    obj.maximum = value;
    obj.minimum = obj.minimum.min(value);
    obj.value = obj.value.clamp(obj.minimum, obj.maximum);
    layout(env, this);
}
- (bool)isContinuous { env.objc.borrow::<UISliderHostObject>(this).continuous }
- (())setContinuous:(bool)value { env.objc.borrow_mut::<UISliderHostObject>(this).continuous = value; }

- (bool)beginTrackingWithTouch:(id)touch withEvent:(id)event {
    let obj = env.objc.borrow_mut::<UISliderHostObject>(this);
    obj.initial_value = obj.value;
    update_from_touch(env, this, touch, event);
    true
}
- (bool)continueTrackingWithTouch:(id)touch withEvent:(id)event {
    update_from_touch(env, this, touch, event);
    true
}
- (())endTrackingWithTouch:(id)touch withEvent:(id)event {
    () = msg_super![env; this endTrackingWithTouch:touch withEvent:event];
    update_from_touch(env, this, touch, event);
    let obj = env.objc.borrow::<UISliderHostObject>(this);
    if !obj.continuous && obj.initial_value != obj.value {
        send_actions(env, this, event, UIControlEventValueChanged);
    }
}

- (())setMinimumValueImage:(id)img { todo_objc_setter!(this, img); }
- (())setMaximumValueImage:(id)img { todo_objc_setter!(this, img); }

@end
};
