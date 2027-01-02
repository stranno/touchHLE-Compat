/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `UIPickerView`.

use crate::frameworks::core_graphics::{CGPoint, CGRect, CGSize};
use crate::frameworks::foundation::{ns_string::get_static_str, NSInteger};
use crate::frameworks::uikit::ui_font::UITextAlignmentCenter;
use crate::objc::{
    id, impl_HostObject_with_superclass, msg, msg_class, msg_super, nil, objc_classes, release,
    ClassExports, NSZonePtr,
};
use crate::Environment;

#[derive(Default)]
struct Picker {
    superclass: super::UIViewHostObject,
    // UIKit does not retain either callback object.
    source: id,
    delegate: id,
    indicator: bool,
    rows: Vec<NSInteger>,
    selected: Vec<NSInteger>,
    labels: Vec<id>, // owned by the view hierarchy
    press: Option<CGPoint>,
}
impl_HostObject_with_superclass!(Picker);

fn responds(env: &Environment, target: id, name: &str) -> bool {
    target != nil && env.objc.object_has_method_named(&env.mem, target, name)
}

fn reload(env: &mut Environment, view: id) {
    let source = env.objc.borrow::<Picker>(view).source;
    let count: NSInteger = msg![env; source numberOfComponentsInPickerView:view];
    let rows: Vec<NSInteger> = (0..count)
        .map(|component| {
            let n: NSInteger = msg![env; source pickerView:view numberOfRowsInComponent:component];
            n.max(0)
        })
        .collect();
    let picker = env.objc.borrow_mut::<Picker>(view);
    picker.selected.resize(rows.len(), 0);
    for (selected, &n) in picker.selected.iter_mut().zip(&rows) {
        *selected = (*selected).clamp(0, (n - 1).max(0));
    }
    picker.rows = rows;
    () = msg![env; view setNeedsLayout];
}

const ROW: f32 = 44.0;

// Render only the visible text rows. Keep the selected row in the center.
fn layout(env: &mut Environment, view: id) {
    let bounds: CGRect = msg![env; view bounds];
    let picker = env.objc.borrow_mut::<Picker>(view);
    let delegate = picker.delegate;
    let indicator = picker.indicator;
    let rows = picker.rows.clone();
    let selected = picker.selected.clone();
    for label in std::mem::take(&mut picker.labels) {
        () = msg![env; label removeFromSuperview];
    }
    if rows.is_empty() || !responds(env, delegate, "pickerView:titleForRow:forComponent:") {
        return;
    }
    let width = bounds.size.width / rows.len() as f32;
    let half = (bounds.size.height / (2. * ROW)).round() as NSInteger;
    let font: id = msg_class![env; UIFont boldSystemFontOfSize:18.0f32];
    let white: id = msg_class![env; UIColor whiteColor];
    let dark: id = msg_class![env; UIColor darkGrayColor];
    let highlight: id = msg_class![env; UIColor colorWithRed:0.22f32 green:0.37f32 blue:0.58f32 alpha:1.0f32];
    () = msg![env; view setBackgroundColor:dark];
    () = msg![env; view setClipsToBounds:true];
    for (i, &n) in rows.iter().enumerate() {
        let center = selected[i];
        for row in (center - half).max(0)..=(center + half).min(n - 1) {
            let text: id =
                msg![env; delegate pickerView:view titleForRow:row forComponent:(i as NSInteger)];
            let frame = CGRect {
                origin: CGPoint {
                    x: bounds.origin.x + i as f32 * width,
                    y: bounds.origin.y
                        + (bounds.size.height - ROW) * 0.5
                        + (row - center) as f32 * ROW,
                },
                size: CGSize { width, height: ROW },
            };
            let label: id = msg_class![env; UILabel alloc];
            let label: id = msg![env; label initWithFrame:frame];
            let bg = if indicator && row == center {
                highlight
            } else {
                dark
            };
            () = msg![env; label setBackgroundColor:bg];
            () = msg![env; label setUserInteractionEnabled:false];
            () = msg![env; label setTextAlignment:UITextAlignmentCenter];
            () = msg![env; label setTextColor:white];
            () = msg![env; label setFont:font];
            () = msg![env; label setText:text];
            () = msg![env; view addSubview:label];
            env.objc.borrow_mut::<Picker>(view).labels.push(label);
            release(env, label);
        }
    }
}

fn choose(env: &mut Environment, view: id, row: NSInteger, component: NSInteger, notify: bool) {
    let picker = env.objc.borrow_mut::<Picker>(view);
    let i = component as usize;
    let Some(&n) = picker.rows.get(i) else { return };
    if row < 0 || row >= n || row == picker.selected[i] {
        return;
    }
    picker.selected[i] = row;
    let delegate = picker.delegate;
    () = msg![env; view setNeedsLayout];
    if notify && responds(env, delegate, "pickerView:didSelectRow:inComponent:") {
        () = msg![env; delegate pickerView:view didSelectRow:row inComponent:component];
    }
}

pub const CLASSES: ClassExports = objc_classes! {
(env, this, _cmd);

@implementation UIPickerView: UIView
+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc.alloc_object(this, Box::<Picker>::default(), &mut env.mem)
}
- (id)initWithCoder:(id)coder {
    let this: id = msg_super![env; this initWithCoder:coder];
    let key = get_static_str(env, "UIShowsSelectionBar");
    let show: bool = msg![env; coder decodeBoolForKey:key];
    env.objc.borrow_mut::<Picker>(this).indicator = show;
    this
}
- (())setShowsSelectionIndicator:(bool)shows {
    env.objc.borrow_mut::<Picker>(this).indicator = shows;
    () = msg![env; this setNeedsLayout];
}
- (bool)showsSelectionIndicator { env.objc.borrow::<Picker>(this).indicator }
- (())setDelegate:(id)delegate {
    env.objc.borrow_mut::<Picker>(this).delegate = delegate;
    () = msg![env; this setNeedsLayout];
}
- (id)delegate { env.objc.borrow::<Picker>(this).delegate }
- (())setDataSource:(id)source {
    env.objc.borrow_mut::<Picker>(this).source = source;
    reload(env, this);
    // UIKit normally lays out after viewDidLoad. Our layout is synchronous,
    // so the guest may still be preparing the rows when it connects outlets.
    if source != nil && env.objc.borrow::<Picker>(this).rows.contains(&0) {
        let sel = env.objc.lookup_selector("_touchHLE_reloadEmptyPicker").unwrap();
        () = msg![env; this performSelector:sel withObject:nil afterDelay:0.0f64];
    }
}
- (())_touchHLE_reloadEmptyPicker {
    let p = env.objc.borrow::<Picker>(this);
    if p.rows.contains(&0) && env.objc.get_host_object(p.source).is_some()
        && (p.delegate == nil || env.objc.get_host_object(p.delegate).is_some()) {
        reload(env, this);
    }
}
- (id)dataSource { env.objc.borrow::<Picker>(this).source }
- (())reloadAllComponents { reload(env, this); }
- (())reloadComponent:(NSInteger)_component { reload(env, this); }
- (NSInteger)numberOfComponents { env.objc.borrow::<Picker>(this).rows.len() as NSInteger }
- (NSInteger)numberOfRowsInComponent:(NSInteger)component {
    env.objc.borrow::<Picker>(this).rows.get(component as usize).copied().unwrap_or(0)
}
- (NSInteger)selectedRowInComponent:(NSInteger)component {
    let p = env.objc.borrow::<Picker>(this);
    let i = component as usize;
    if p.rows.get(i).copied().unwrap_or(0) == 0 { -1 } else { p.selected[i] }
}
- (())selectRow:(NSInteger)row inComponent:(NSInteger)component animated:(bool)_animated {
    if env.objc.borrow::<Picker>(this).rows.get(component as usize).copied() == Some(0) { reload(env, this); }
    choose(env, this, row, component, false);
}
- (())layoutSubviews { layout(env, this); }
- (())touchesBegan:(id)touches withEvent:(id)_event {
    let touch: id = msg![env; touches anyObject];
    let start: CGPoint = msg![env; touch locationInView:this];
    env.objc.borrow_mut::<Picker>(this).press = Some(start);
}
- (())touchesMoved:(id)_touches withEvent:(id)_event {}
- (())touchesCancelled:(id)_touches withEvent:(id)_event {
    env.objc.borrow_mut::<Picker>(this).press = None;
}
- (())touchesEnded:(id)touches withEvent:(id)_event {
    let touch: id = msg![env; touches anyObject];
    let end: CGPoint = msg![env; touch locationInView:this];
    let bounds: CGRect = msg![env; this bounds];
    let picker = env.objc.borrow_mut::<Picker>(this);
    let Some(start) = picker.press.take() else { return };
    let i = ((start.x - bounds.origin.x) * picker.rows.len() as f32 / bounds.size.width) as usize;
    let Some(&n) = picker.rows.get(i) else { return };
    if n == 0 { return; }
    let dy = start.y - end.y;
    let delta = if dy.abs() >= ROW / 2. { dy } else {
        end.y - bounds.origin.y - bounds.size.height / 2.
    };
    let row = (picker.selected[i] + (delta / ROW).round() as NSInteger).clamp(0, n-1);
    choose(env, this, row, i as NSInteger, true);
}
@end
};
