/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `UIButton`.

use super::{UIControlState, UIControlStateHighlighted, UIControlStateNormal};
use crate::frameworks::core_graphics::{CGFloat, CGPoint, CGRect, CGSize};
use crate::frameworks::core_graphics::cg_geometry::CGSizeZero;
use crate::frameworks::foundation::ns_string::{from_rust_string, get_static_str, to_rust_string};
use crate::frameworks::foundation::NSInteger;
use crate::frameworks::uikit::ui_font::UITextAlignmentCenter;
use crate::objc::{
    autorelease, id, impl_HostObject_with_superclass, msg, msg_class, msg_super, nil, objc_classes,
    release, retain, todo_objc_setter, ClassExports, HostObject, NSZonePtr,
};
use crate::Environment;
use std::collections::HashMap;

type UIButtonType = NSInteger;
pub const UIButtonTypeCustom: UIButtonType = 0;
pub const UIButtonTypeRoundedRect: UIButtonType = 1;
#[allow(dead_code)]
const UIButtonTypeDetailDisclosure: UIButtonType = 2;
#[allow(dead_code)]
const UIButtonTypeInfoLight: UIButtonType = 3;
#[allow(dead_code)]
const UIButtonTypeInfoDark: UIButtonType = 4;
#[allow(dead_code)]
const UIButtonTypeContactAdd: UIButtonType = 5;

// Host object for an intermediate object
// used for decoding of UIButton from a NIB
#[derive(Default)]
struct UIButtonContentHostObject {
    /// `NSString*`
    title: id,
    /// `UIColor*`
    title_color: id,
}
impl HostObject for UIButtonContentHostObject {}

pub struct UIButtonHostObject {
    superclass: super::UIControlHostObject,
    type_: UIButtonType,
    /// `UILabel*`
    title_label: id,
    /// `UIImageView*`
    reverse_shadow: bool,
    image_view: id,
    /// `UIImageView*`
    background_image_view: id,
    /// Values are `UIString*`
    titles_for_states: HashMap<UIControlState, id>,
    /// Values are `UIColor*`
    title_colors_for_states: HashMap<UIControlState, id>,
    /// Values are `UIColor*`
    title_shadow_colors_for_states: HashMap<UIControlState, id>,
    /// Values are `UIImage*`
    images_for_states: HashMap<UIControlState, id>,
    /// Values are `UIImage*`
    background_images_for_states: HashMap<UIControlState, id>,
}
impl_HostObject_with_superclass!(UIButtonHostObject);
impl Default for UIButtonHostObject {
    fn default() -> Self {
        UIButtonHostObject {
            superclass: Default::default(),
            type_: UIButtonTypeCustom,
            title_label: nil,
            reverse_shadow: false,
            image_view: nil,
            background_image_view: nil,
            titles_for_states: HashMap::new(),
            title_colors_for_states: HashMap::new(),
            title_shadow_colors_for_states: HashMap::new(),
            images_for_states: HashMap::new(),
            background_images_for_states: HashMap::new(),
        }
    }
}

// UIKit's current global layout pass only runs at application startup.
// Keep button-owned subviews in sync even for controls created or resized
// afterwards. Do not invoke guest layoutSubviews overrides during init.
fn set_content_frame(env: &mut Environment, view: id, frame: CGRect) {
    let current: CGRect = msg![env; view frame];
    if current != frame {
        () = msg![env; view setFrame:frame];
    }
}

fn layout_button_content(env: &mut Environment, button: id) {
    let host = env.objc.borrow::<UIButtonHostObject>(button);
    let (label, image_view, background) =
        (host.title_label, host.image_view, host.background_image_view);
    // UIView's designated initializer calls setFrame before init_common.
    if label == nil || image_view == nil || background == nil {
        return;
    }
    let bounds: CGRect = msg![env; button bounds];
    set_content_frame(env, background, bounds);

    let image: id = msg![env; button currentImage];
    let align: i32 = msg![env; button contentHorizontalAlignment];
    let text_align = match align { 1 => 0i32, 2 => 2, _ => 1 };
    () = msg![env; label setTextAlignment:text_align];
    if image == nil {
        set_content_frame(env, image_view, CGRect::default());
        set_content_frame(env, label, bounds);
        return;
    }
    let size: CGSize = msg![env; image size];
    let available_width = bounds.size.width.max(0.0);
    let available_height = bounds.size.height.max(0.0);
    if size.width <= 0.0 || size.height <= 0.0 {
        set_content_frame(env, image_view, CGRect::default());
        set_content_frame(env, label, bounds);
        return;
    }
    // Standard foreground images use their intrinsic size, reduced to fit
    // smaller buttons. Align the combined image and title as a centered row.
    let scale = (available_width / size.width)
        .min(available_height / size.height)
        .min(1.0);
    let image_size = CGSize {
        width: size.width * scale,
        height: size.height * scale,
    };
    let title: id = msg![env; button currentTitle];
    let title_width = if title == nil {
        0.0
    } else {
        let font: id = msg![env; label font];
        let text_size: CGSize = msg![env; title sizeWithFont:font];
        text_size.width.max(0.0).min((available_width - image_size.width).max(0.0))
    };
    let gap = available_width - image_size.width - title_width;
    let left = bounds.origin.x + match align { 1 => 0., 2 => gap, _ => gap / 2. };
    set_content_frame(env, image_view, CGRect {
        origin: CGPoint {
            x: left,
            y: bounds.origin.y + (available_height - image_size.height) / 2.0,
        },
        size: image_size,
    });
    set_content_frame(env, label, CGRect {
        origin: CGPoint { x: left + image_size.width, y: bounds.origin.y },
        size: CGSize { width: title_width, height: available_height },
    });
}

fn update(env: &mut Environment, this: id) {
    let background_image: id = msg![env; this currentBackgroundImage];
    let state: UIControlState = msg![env; this state];
    let host = env.objc.borrow::<UIButtonHostObject>(this);
    let rounded = host.type_ == UIButtonTypeRoundedRect;
    let default_press =
        rounded && state & UIControlStateHighlighted != 0 && background_image == nil;
    let default_press_title = default_press
        && !host.title_colors_for_states.contains_key(&state)
        && !host.title_colors_for_states.contains_key(&UIControlStateHighlighted);

    let title_label: id = msg![env; this titleLabel];
    let title: id = msg![env; this currentTitle];
    () = msg![env; title_label setText:title];
    let title_color: id = if default_press_title {
        msg_class![env; UIColor whiteColor]
    } else {
        msg![env; this currentTitleColor]
    };
    () = msg![env; title_label setTextColor:title_color];
    let shadow_color: id = msg![env; this currentTitleShadowColor];
    () = msg![env; title_label setShadowColor:shadow_color];

    let image_view: id = msg![env; this imageView];
    let image: id = msg![env; this currentImage];
    () = msg![env; image_view setImage:image];

    let background_image_view: id = msg![env; this backgroundImageView];
    () = msg![env; background_image_view setImage:background_image];
    // Rounded system buttons have a default pressed appearance when the
    // application has not supplied a background image for this state.
    // Tint the button-owned background view, not the application's own
    // backgroundColor; it may have been set explicitly.
    if rounded {
        let pressed_color: id = if default_press {
            msg_class![env; UIColor colorWithRed:(0.28 as CGFloat)
                                              green:(0.43 as CGFloat)
                                               blue:(0.70 as CGFloat)
                                              alpha:(1.0 as CGFloat)]
        } else {
            nil
        };
        () = msg![env; background_image_view setBackgroundColor:pressed_color];
    }
    layout_button_content(env, this);
}

fn init_common(env: &mut Environment, this: id) -> id {
    () = msg![env; this setOpaque:false];
    let bg_color: id = msg_class![env; UIColor clearColor];

    let title_label: id = msg_class![env; UILabel new];
    () = msg![env; title_label setBackgroundColor:bg_color];
    () = msg![env; title_label setTextAlignment:UITextAlignmentCenter];
    () = msg![env; title_label setShadowOffset:CGSizeZero];

    let text_color: id = msg_class![env; UIColor whiteColor];

    let image_view: id = msg_class![env; UIImageView new];
    let background_image_view: id = msg_class![env; UIImageView new];

    for decoration in [title_label, image_view, background_image_view] {
        () = msg![env; decoration setUserInteractionEnabled:false];
    }

    let host_obj = env.objc.borrow_mut::<UIButtonHostObject>(this);
    host_obj.title_label = title_label;
    host_obj.image_view = image_view;
    host_obj.background_image_view = background_image_view;
    host_obj.titles_for_states.insert(UIControlStateNormal, nil);
    host_obj
        .title_colors_for_states
        .insert(UIControlStateNormal, text_color);
    host_obj.images_for_states.insert(UIControlStateNormal, nil);
    host_obj
        .background_images_for_states
        .insert(UIControlStateNormal, nil);

    () = msg![env; this addSubview:background_image_view];
    () = msg![env; this addSubview:title_label];
    () = msg![env; this addSubview:image_view];
    update(env, this);

    this
}
// TODO: refactor this to be a part of common init
fn set_type(env: &mut Environment, button: id, type_: UIButtonType) {
    env.objc.borrow_mut::<UIButtonHostObject>(button).type_ = type_;
    match type_ {
        UIButtonTypeCustom => (),
        UIButtonTypeRoundedRect => {
            let bg_color: id = msg_class![env; UIColor whiteColor];
            // TODO: image highlighting?
            () = msg![env; button setBackgroundColor:bg_color];
            // On the real iPhone OS, this is a semi-dark, desaturated blue.
            // Should we match it?
            let text_color: id = msg_class![env; UIColor blackColor];
            () = msg![env; button setTitleColor:text_color
                                       forState:UIControlStateNormal];
            let layer: id = msg![env; button layer];
            () = msg![env; layer setCornerRadius:(10.0 as CGFloat)];
            let background: id = msg![env; button backgroundImageView];
            let background_layer: id = msg![env; background layer];
            () = msg![env; background_layer setCornerRadius:(10.0 as CGFloat)];
            // TODO: set border, once supported
        }
        _ => {
            log!("TODO: UIButtonType {}", type_);
        }
    }
}

pub const CLASSES: ClassExports = objc_classes! {

(env, this, _cmd);

@implementation UIButton: UIControl

+ (id)allocWithZone:(NSZonePtr)_zone {
    let host_object = Box::<UIButtonHostObject>::default();
    env.objc.alloc_object(this, host_object, &mut env.mem)
}

+ (id)buttonWithType:(UIButtonType)type_ {
    let button: id = msg![env; this new];
    set_type(env, button, type_);
    autorelease(env, button)
}

- (id)initWithFrame:(CGRect)frame {
    let this: id = msg_super![env; this initWithFrame:frame];

    let bg_color: id = msg_class![env; UIColor clearColor];
    () = msg![env; this setBackgroundColor:bg_color];

    let this: id = init_common(env, this);
    // TODO: check which type is a default one
    set_type(env, this, UIButtonTypeCustom);
    this
}

- (id)initWithCoder:(id)coder {
    let this: id = msg_super![env; this initWithCoder:coder];

    let this = init_common(env, this);

    let key_ns_string = get_static_str(env, "UIButtonType");
    let type_: i32 = msg![env; coder decodeIntForKey:key_ns_string];
    set_type(env, this, type_);

    let key_ns_string = get_static_str(env, "UIButtonStatefulContent");
    let dict: id = msg![env; coder decodeObjectForKey:key_ns_string];
    assert!(dict != nil);
    log_dbg!("UIButtonStatefulContent dict: {}", {
        let desc: id = msg![env; dict description];
        to_rust_string(env, desc)
    });

    // It's not entirely clear how the state information is encoded
    // in this dict.
    // TODO: support decoding properties of other states
    let key_idx: id = msg_class![env; NSNumber numberWithLongLong:0i64];
    let button_content: id = msg![env; dict objectForKey:key_idx];

    let title: id = msg![env; button_content title];
    if title != nil {
        log_dbg!("UIButton initWithCoder: title {}", to_rust_string(env, title));
        () = msg![env; this setTitle:title forState:UIControlStateNormal];
    }

    let title_color: id = msg![env; button_content titleColor];
    if title_color != nil {
        log_dbg!("UIButton initWithCoder: title_color {}", to_rust_string(env, title_color));
        () = msg![env; this setTitleColor:title_color forState:UIControlStateNormal];
    }

    // TODO: decode other properties
    update(env, this);

    this
}

- (())dealloc {
    // Preserve UIControl/UIView ownership so their dealloc methods can
    // detach and release the layer and subviews after the button is removed.
    let host = env.objc.borrow_mut::<UIButtonHostObject>(this);
    let superclass = std::mem::take(&mut host.superclass);
    let fields = std::mem::take(host);
    host.superclass = superclass;
    let UIButtonHostObject {
        superclass: _,
        type_: _,
        reverse_shadow: _,
        title_label,
        image_view,
        background_image_view,
        titles_for_states,
        title_colors_for_states,
        title_shadow_colors_for_states,
        images_for_states,
        background_images_for_states
    } = fields;

    release(env, title_label);
    release(env, image_view);
    release(env, background_image_view);
    for (_state, title) in titles_for_states {
        release(env, title);
    }
    for (_state, color) in title_colors_for_states {
        release(env, color);
    }
    for (_state, color) in title_shadow_colors_for_states {
        release(env, color);
    }
    for (_state, image) in images_for_states {
        release(env, image);
    }
    for (_state, background_image) in background_images_for_states {
        release(env, background_image);
    }
    msg_super![env; this dealloc]
}

- (())layoutSubviews {
    layout_button_content(env, this);
}

- (())setFrame:(CGRect)frame {
    () = msg_super![env; this setFrame:frame];
    layout_button_content(env, this);
}

- (())setBounds:(CGRect)bounds {
    () = msg_super![env; this setBounds:bounds];
    layout_button_content(env, this);
}

- (UIButtonType)buttonType {
    env.objc.borrow_mut::<UIButtonHostObject>(this).type_
}

- (id)titleLabel {
    env.objc.borrow_mut::<UIButtonHostObject>(this).title_label
}

- (id)imageView {
    env.objc.borrow_mut::<UIButtonHostObject>(this).image_view
}

- (id)backgroundImageView {
    env.objc.borrow_mut::<UIButtonHostObject>(this).background_image_view
}
- (())setEnabled:(bool)enabled {
    () = msg_super![env; this setEnabled:enabled];
    update(env, this);
}
- (())setSelected:(bool)selected {
    () = msg_super![env; this setSelected:selected];
    update(env, this);
}
- (())setHighlighted:(bool)highlighted {
    () = msg_super![env; this setHighlighted:highlighted];
    update(env, this);
}
// A button keeps tracking the original finger. Moving outside removes its
// pressed appearance; moving back inside restores it before release.
- (bool)continueTrackingWithTouch:(id)touch withEvent:(id)event {
    let tracking: bool = msg_super![env; this continueTrackingWithTouch:touch withEvent:event];
    if tracking {
        let point: CGPoint = msg![env; touch locationInView:this];
        let inside: bool = msg![env; this pointInside:point withEvent:event];
        let highlighted: bool = msg![env; this isHighlighted];
        if inside != highlighted {
            () = msg![env; this setHighlighted:inside];
        }
    }
    tracking
}
- (())setAdjustsImageWhenHighlighted:(bool)adjusts {
    todo_objc_setter!(this, adjusts);
}
- (())setAdjustsImageWhenDisabled:(bool)adjusts {
    todo_objc_setter!(this, adjusts);
}
- (())setShowsTouchWhenHighlighted:(bool)shows {
    todo_objc_setter!(this, shows);
}
- (())setFont:(id)font { // UIFont*
    let label = env.objc.borrow_mut::<UIButtonHostObject>(this).title_label;
    () = msg![env; label setFont:font];
    update(env, this);
}
// TODO: observe focussing somehow

- (id)currentTitle {
    let state: UIControlState = msg![env; this state];
    msg![env; this titleForState:state]
}
- (id)titleForState:(UIControlState)state {
    let host_obj = env.objc.borrow::<UIButtonHostObject>(this);
    host_obj.titles_for_states.get(&state).or_else(|| {
        host_obj.titles_for_states.get(&UIControlStateNormal)
    }).copied().unwrap()
}
- (())setTitle:(id)title // NSString*
      forState:(UIControlState)state {
    retain(env, title);
    let host_obj = env.objc.borrow_mut::<UIButtonHostObject>(this);
    if let Some(old) = host_obj.titles_for_states.insert(state, title) {
        release(env, old);
    }
    update(env, this);
}

- (id)currentBackgroundImage {
    let state: UIControlState = msg![env; this state];
    msg![env; this backgroundImageForState:state]
}
- (id)backgroundImageForState:(UIControlState)state {
    let host_obj = env.objc.borrow::<UIButtonHostObject>(this);
    host_obj.background_images_for_states.get(&state).or_else(|| {
        host_obj.background_images_for_states.get(&UIControlStateNormal)
    }).copied().unwrap()
}
- (())setBackgroundImage:(id)image forState:(UIControlState)state {
    retain(env,image);
    let host_obj = env.objc.borrow_mut::<UIButtonHostObject>(this);
    if let Some(old) = host_obj.background_images_for_states.insert(state, image) {
        release(env, old);
    }
    update(env, this);
}

- (id)currentTitleColor {
    let state: UIControlState = msg![env; this state];
    msg![env; this titleColorForState:state]
}
- (id)titleColorForState:(UIControlState)state {
    let host_obj = env.objc.borrow::<UIButtonHostObject>(this);
    host_obj.title_colors_for_states.get(&state).or_else(|| {
        host_obj.title_colors_for_states.get(&UIControlStateNormal)
    }).copied().unwrap()
}
- (())setTitleColor:(id)color // UIColor*
      forState:(UIControlState)state {
    retain(env, color);
    let host_obj = env.objc.borrow_mut::<UIButtonHostObject>(this);
    if let Some(old) = host_obj.title_colors_for_states.insert(state, color) {
        release(env, old);
    }
    update(env, this);
}

// Early versions of UIKit expose these directly on UIButton.
- (id)currentTitleShadowColor {
    let state: UIControlState = msg![env; this state];
    msg![env; this titleShadowColorForState:state]
}
- (id)titleShadowColorForState:(UIControlState)state {
    let host_obj = env.objc.borrow::<UIButtonHostObject>(this);
    host_obj.title_shadow_colors_for_states.get(&state).or_else(|| {
        host_obj.title_shadow_colors_for_states.get(&UIControlStateNormal)
    }).copied().unwrap_or(nil)
}
- (())setTitleShadowColor:(id)color
                  forState:(UIControlState)state {
    retain(env, color);
    let old = env.objc.borrow_mut::<UIButtonHostObject>(this)
        .title_shadow_colors_for_states.insert(state, color);
    if let Some(old) = old {
        release(env, old);
    }
    update(env, this);
}
- (())setReversesTitleShadowWhenHighlighted:(bool)value {
    env.objc.borrow_mut::<UIButtonHostObject>(this).reverse_shadow = value;
}
- (bool)reversesTitleShadowWhenHighlighted {
    env.objc.borrow::<UIButtonHostObject>(this).reverse_shadow
}
- (CGSize)titleShadowOffset {
    let label: id = msg![env; this titleLabel];
    let offset: CGSize = msg![env; label shadowOffset];
    // UIButton's deprecated accessor uses positive-up coordinates.
    CGSize { width: offset.width, height: -offset.height }
}
- (())setTitleShadowOffset:(CGSize)offset {
    let label: id = msg![env; this titleLabel];
    let label_offset = CGSize { width: offset.width, height: -offset.height };
    () = msg![env; label setShadowOffset:label_offset];
}

- (id)currentImage {
    let state: UIControlState = msg![env; this state];
    msg![env; this imageForState:state]
}
- (id)imageForState:(UIControlState)state {
    let host_obj = env.objc.borrow::<UIButtonHostObject>(this);
    host_obj.images_for_states.get(&state).or_else(|| {
        host_obj.images_for_states.get(&UIControlStateNormal)
    }).copied().unwrap()
}
- (())setImage:(id)image // UIImage*
      forState:(UIControlState)state {
    retain(env, image);
    let host_obj = env.objc.borrow_mut::<UIButtonHostObject>(this);
    if let Some(old) = host_obj.images_for_states.insert(state, image) {
        release(env, old);
    }
    update(env, this);
}

// TODO: actions, etc

- (id)hitTest:(CGPoint)point
    withEvent:(id)event { // UIEvent* (possibly nil)
    // Hide subviews from hit testing so event goes straight to this control
    if msg![env; this pointInside:point withEvent:event] {
        this
    } else {
        nil
    }
}

@end

// Undocumented classes used by NIBs

@implementation UIRoundedRectButton: UIButton
// TODO: rendering of round corners
@end

@implementation UIButtonContent: NSObject

+ (id)alloc {
    let host_object = Box::<UIButtonContentHostObject>::default();
    env.objc.alloc_object(this, host_object, &mut env.mem)
}

// NSCoding implementation
- (id)initWithCoder:(id)coder {
    let title_key = get_static_str(env, "UITitle");
    let title: id = msg![env; coder decodeObjectForKey:title_key];
    log_dbg!("UIButtonContent: UITitle -> {}", to_rust_string(env, title));

    let title_color_key = get_static_str(env, "UITitleColor");
    let title_color: id = msg![env; coder decodeObjectForKey:title_color_key];
    log_dbg!("UIButtonContent: UITitleColor -> {:?}", title_color);

    // TODO: decode other properties

    retain(env, title);
    retain(env, title_color);
    let host_obj = env.objc.borrow_mut::<UIButtonContentHostObject>(this);
    host_obj.title = title;
    host_obj.title_color = title_color;

    this
}

- (id)title {
    env.objc.borrow::<UIButtonContentHostObject>(this).title
}
- (id)titleColor {
    env.objc.borrow::<UIButtonContentHostObject>(this).title_color
}

- (id)description {
    let title = env.objc.borrow::<UIButtonContentHostObject>(this).title;
    let title_color = env.objc.borrow::<UIButtonContentHostObject>(this).title_color;
    let desc_str = format!(
        "UIButtonContent({this:?}, title {title:?}, title_color {title_color:?})"
    );
    let desc = from_rust_string(env, desc_str);
    autorelease(env, desc)
}

- (())dealloc {
    let &UIButtonContentHostObject {
        title,
        title_color
    } = env.objc.borrow(this);
    release(env, title);
    release(env, title_color);

    env.objc.dealloc_object(this, &mut env.mem)
}

@end

};
