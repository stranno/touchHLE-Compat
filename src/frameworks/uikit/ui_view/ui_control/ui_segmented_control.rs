/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Basic text-based UISegmentedControl and early archived UISegment views.

use crate::frameworks::core_graphics::{CGPoint, CGRect, CGSize};
use crate::frameworks::foundation::{ns_string::get_static_str, NSInteger, NSUInteger};
use crate::frameworks::uikit::ui_font::UITextAlignmentCenter;
use crate::objc::{
    id, impl_HostObject_with_superclass, msg, msg_class, msg_super, nil, objc_classes,
    release, retain, ClassExports, NSZonePtr,
};
use crate::Environment;
use super::{send_actions, UIControlEventValueChanged};

struct UISegmentedControlHostObject {
    superclass: super::UIControlHostObject,
    segments: Vec<id>,
    selected: NSInteger,
    style: NSInteger,
    tint: id,
}
impl_HostObject_with_superclass!(UISegmentedControlHostObject);
impl Default for UISegmentedControlHostObject {
    fn default() -> Self {
        Self { superclass: Default::default(), segments: Vec::new(), selected: -1, style: 0, tint: nil }
    }
}

struct UISegmentHostObject {
    superclass: super::UIControlHostObject,
    title: id, // label is retained by the view hierarchy
}
impl_HostObject_with_superclass!(UISegmentHostObject);
impl Default for UISegmentHostObject {
    fn default() -> Self { Self { superclass: Default::default(), title: nil } }
}

fn refresh_segment(env: &mut Environment, segment: id) {
    let label = env.objc.borrow::<UISegmentHostObject>(segment).title;
    if label == nil { return; }
    let selected: bool = msg![env; segment isSelected];
    let parent: id = msg![env; segment superview];
    let tint = if parent != nil && env.objc.get_host_object(parent).unwrap().as_any().is::<UISegmentedControlHostObject>() {
        env.objc.borrow::<UISegmentedControlHostObject>(parent).tint
    } else { nil };
    let background: id = if selected && tint != nil { tint } else if selected {
        msg_class![env; UIColor colorWithRed:0.19f32 green:0.40f32 blue:0.67f32 alpha:1.0f32]
    } else {
        msg_class![env; UIColor colorWithWhite:0.36f32 alpha:1.0f32]
    };
    let foreground: id = msg_class![env; UIColor whiteColor];
    () = msg![env; segment setBackgroundColor:background];
    () = msg![env; label setTextColor:foreground];
    let b: CGRect = msg![env; segment bounds];
    () = msg![env; label setFrame:b];
}

fn init_segment(env: &mut Environment, segment: id, info: id) {
    let label: id = msg_class![env; UILabel new];
    let clear: id = msg_class![env; UIColor clearColor];
    let font: id = msg_class![env; UIFont boldSystemFontOfSize:15.0f32];
    () = msg![env; label setBackgroundColor:clear];
    () = msg![env; label setTextAlignment:UITextAlignmentCenter];
    () = msg![env; label setFont:font];
    let string_class = env.objc.get_known_class("NSString", &mut env.mem);
    if info != nil && msg![env; info isKindOfClass:string_class] {
        () = msg![env; label setText:info];
    }
    () = msg![env; label setUserInteractionEnabled:false];
    // The parent receives the touch and dispatches ValueChanged on itself,
    // not on the private UISegment view.
    () = msg![env; segment setUserInteractionEnabled:false];
    env.objc.borrow_mut::<UISegmentHostObject>(segment).title = label;
    () = msg![env; segment addSubview:label];
    release(env, label);
    refresh_segment(env, segment);
}

fn update_selection(env: &mut Environment, control: id, index: NSInteger) -> bool {
    let obj = env.objc.borrow_mut::<UISegmentedControlHostObject>(control);
    if index < -1 || index >= obj.segments.len() as NSInteger || obj.selected == index {
        return false;
    }
    obj.selected = index;
    let segments = obj.segments.clone();
    for (i, segment) in segments.into_iter().enumerate() {
        () = msg![env; segment setSelected:(i as NSInteger == index)];
    }
    true
}

fn layout(env: &mut Environment, control: id) {
    let segments = env.objc.borrow::<UISegmentedControlHostObject>(control).segments.clone();
    if segments.is_empty() { return; }
    let b: CGRect = msg![env; control bounds];
    let width = b.size.width.max(0.0) / segments.len() as f32;
    for (i, segment) in segments.into_iter().enumerate() {
        let frame = CGRect {
            origin: CGPoint { x: b.origin.x + i as f32 * width, y: b.origin.y },
            size: CGSize { width: (width - 1.0).max(0.0), height: b.size.height.max(0.0) },
        };
        () = msg![env; segment setFrame:frame];
    }
}

pub const CLASSES: ClassExports = objc_classes! {
(env, this, _cmd);

@implementation UISegmentedControl: UIControl

+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc.alloc_object(this, Box::<UISegmentedControlHostObject>::default(), &mut env.mem)
}

- (id)initWithFrame:(CGRect)frame { msg_super![env; this initWithFrame:frame] }

- (id)initWithItems:(id)items {
    let count: NSUInteger = msg![env; items count];
    let frame = CGRect { origin: CGPoint::default(), size: CGSize { width: 60. * count as f32, height: 44. } };
    let this: id = msg![env; this initWithFrame:frame];
    for i in 0..count {
        let item: id = msg![env; items objectAtIndex:i];
        let segment: id = msg_class![env; UISegment alloc];
        let segment: id = msg![env; segment initWithFrame:frame];
        let label = env.objc.borrow::<UISegmentHostObject>(segment).title;
        let string = env.objc.get_known_class("NSString", &mut env.mem);
        if msg![env; item isKindOfClass:string] {
            () = msg![env; label setText:item];
        }
        () = msg![env; this addSubview:segment];
        env.objc.borrow_mut::<UISegmentedControlHostObject>(this).segments.push(segment);
    }
    layout(env, this);
    this
}
- (())setTitle:(id)title forSegmentAtIndex:(NSUInteger)index {
    let segment = env.objc.borrow::<UISegmentedControlHostObject>(this).segments[index as usize];
    let label = env.objc.borrow::<UISegmentHostObject>(segment).title;
    () = msg![env; label setText:title];
}
- (())setSegmentedControlStyle:(NSInteger)style {
    env.objc.borrow_mut::<UISegmentedControlHostObject>(this).style = style;
}
- (NSInteger)segmentedControlStyle {
    env.objc.borrow::<UISegmentedControlHostObject>(this).style
}
- (())setTintColor:(id)tint {
    retain(env, tint);
    let old = std::mem::replace(&mut env.objc.borrow_mut::<UISegmentedControlHostObject>(this).tint, tint);
    release(env, old);
    layout(env, this);
}
- (id)tintColor {
    env.objc.borrow::<UISegmentedControlHostObject>(this).tint
}
- (id)initWithCoder:(id)coder {
    let this: id = msg_super![env; this initWithCoder:coder];
    // UISubviews is in paint order, which can be reversed. UISegments is
    // the logical order of segment indices used by early UIKit archives.
    let key = get_static_str(env, "UISegments");
    let array: id = msg![env; coder decodeObjectForKey:key];
    let n: NSUInteger = msg![env; array count];
    let mut segments = Vec::new();
    let segment_class = env.objc.get_known_class("UISegment", &mut env.mem);
    for i in 0..n {
        let segment: id = msg![env; array objectAtIndex:i];
        if segment != nil && msg![env; segment isKindOfClass:segment_class] {
            retain(env, segment);
            () = msg![env; this addSubview:segment];
            segments.push(segment);
        }
    }
    env.objc.borrow_mut::<UISegmentedControlHostObject>(this).segments = segments;
    let key = get_static_str(env, "UISelectedSegmentIndex");
    let selected: NSInteger = if msg![env; coder containsValueForKey:key] {
        msg![env; coder decodeIntegerForKey:key]
    } else { -1 };
    update_selection(env, this, selected);
    layout(env, this);
    this
}

- (())dealloc {
    let segments = std::mem::take(&mut env.objc.borrow_mut::<UISegmentedControlHostObject>(this).segments);
    for segment in segments { release(env, segment); }
    let tint = env.objc.borrow::<UISegmentedControlHostObject>(this).tint;
    release(env, tint);
    () = msg_super![env; this dealloc];
}

- (())setFrame:(CGRect)frame {
    () = msg_super![env; this setFrame:frame];
    layout(env, this);
}
- (())setBounds:(CGRect)bounds {
    () = msg_super![env; this setBounds:bounds];
    layout(env, this);
}
- (())layoutSubviews { layout(env, this); }
- (NSUInteger)numberOfSegments { env.objc.borrow::<UISegmentedControlHostObject>(this).segments.len() as NSUInteger }
- (NSInteger)selectedSegmentIndex { env.objc.borrow::<UISegmentedControlHostObject>(this).selected }
- (())setSelectedSegmentIndex:(NSInteger)index { update_selection(env, this, index); }

- (())endTrackingWithTouch:(id)touch withEvent:(id)event {
    () = msg_super![env; this endTrackingWithTouch:touch withEvent:event];
    if touch == nil { return; }
    let p: CGPoint = msg![env; touch locationInView:this];
    let b: CGRect = msg![env; this bounds];
    let count = env.objc.borrow::<UISegmentedControlHostObject>(this).segments.len();
    if count == 0 || b.size.width <= 0.0 || b.size.height <= 0.0
        || p.x < b.origin.x || p.x >= b.origin.x + b.size.width
        || p.y < b.origin.y || p.y >= b.origin.y + b.size.height {
        return;
    }
    let index = (((p.x - b.origin.x) / b.size.width) * count as f32) as NSInteger;
    if update_selection(env, this, index) {
        send_actions(env, this, event, UIControlEventValueChanged);
    }
}

@end

@implementation UISegment: UIControl

+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc.alloc_object(this, Box::<UISegmentHostObject>::default(), &mut env.mem)
}

- (id)initWithFrame:(CGRect)frame {
    let this: id = msg_super![env; this initWithFrame:frame];
    init_segment(env, this, nil);
    this
}
- (id)initWithCoder:(id)coder {
    let this: id = msg_super![env; this initWithCoder:coder];
    let key = get_static_str(env, "UISegmentInfo");
    let info: id = msg![env; coder decodeObjectForKey:key];
    init_segment(env, this, info);
    this
}
- (())setFrame:(CGRect)frame {
    () = msg_super![env; this setFrame:frame];
    refresh_segment(env, this);
}
- (())setBounds:(CGRect)bounds {
    () = msg_super![env; this setBounds:bounds];
    refresh_segment(env, this);
}
- (())layoutSubviews { refresh_segment(env, this); }
- (())setSelected:(bool)selected {
    () = msg_super![env; this setSelected:selected];
    refresh_segment(env, this);
}

@end
};
