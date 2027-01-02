/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Basic interactive UIAlertView backed by a host modal dialog.
//! The guest keeps its button indices and delegate callbacks.

use crate::frameworks::foundation::{ns_string, NSInteger};
use crate::objc::{
    autorelease, id, impl_HostObject_with_superclass, msg, msg_send,
    msg_super, nil, objc_classes, release, retain, ClassExports, NSZonePtr,
};
use crate::Environment;

struct UIAlertViewHostObject {
    superclass: super::UIViewHostObject,
    title: Option<String>,
    message: Option<String>,
    delegate: id, // Weak, like UIKit's delegate property.
    buttons: Vec<String>,
    cancel_index: NSInteger,
    sheet_style: Option<NSInteger>,
    destructive_index: NSInteger,
    visible: bool,
}
impl_HostObject_with_superclass!(UIAlertViewHostObject);

impl Default for UIAlertViewHostObject {
    fn default() -> Self {
        Self {
            superclass: Default::default(),
            title: None,
            message: None,
            delegate: nil,
            buttons: Vec::new(),
            cancel_index: -1,
            sheet_style: None,
            destructive_index: -1,
            visible: false,
        }
    }
}

fn string(env: &mut Environment, obj: id) -> Option<String> {
    (obj != nil).then(|| ns_string::to_rust_string(env, obj).into_owned())
}

fn guest_string(env: &mut Environment, value: Option<String>) -> id {
    match value {
        Some(value) => {
            let obj = ns_string::from_rust_string(env, value);
            autorelease(env, obj)
        }
        None => nil,
    }
}

// Hold the delegate during a single callback, but do not retain it in the alert.
fn notify(env: &mut Environment, alert: id, selector: &str, index: Option<NSInteger>) {
    let delegate = env.objc.borrow::<UIAlertViewHostObject>(alert).delegate;
    if delegate == nil || env.objc.get_host_object(delegate).is_none() {
        return;
    }
    let sheet_selector;
    let selector = if env.objc.borrow::<UIAlertViewHostObject>(alert).sheet_style.is_some() {
        sheet_selector = selector.replace("alertView", "actionSheet").replace("AlertView", "ActionSheet");
        &sheet_selector
    } else {
        selector
    };
    let Some(sel) = env.objc.lookup_selector(selector) else { return };
    if !env.objc.object_has_method(&env.mem, delegate, sel) {
        return;
    }
    retain(env, delegate);
    match index {
        Some(index) => { let (): () = msg_send(env, (delegate, sel, alert, index)); }
        None => { let (): () = msg_send(env, (delegate, sel, alert)); }
    }
    release(env, delegate);
}

fn dismiss(env: &mut Environment, alert: id, index: NSInteger, clicked: bool) {
    if !env.objc.borrow::<UIAlertViewHostObject>(alert).visible {
        return;
    }
    // Protect the alert from delegate code which releases its own reference.
    retain(env, alert);
    env.objc.borrow_mut::<UIAlertViewHostObject>(alert).visible = false;
    if clicked && index >= 0 {
        notify(env, alert, "alertView:clickedButtonAtIndex:", Some(index));
    } else if clicked {
        notify(env, alert, "alertViewCancel:", None);
    }
    notify(env, alert, "alertView:willDismissWithButtonIndex:", Some(index));
    notify(env, alert, "alertView:didDismissWithButtonIndex:", Some(index));
    release(env, alert);
}

pub const CLASSES: ClassExports = objc_classes! {

(env, this, _cmd);

@implementation UIAlertView: UIView

+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc.alloc_object(this, Box::<UIAlertViewHostObject>::default(), &mut env.mem)
}

- (id)initWithTitle:(id)title
                      message:(id)message
                     delegate:(id)delegate
            cancelButtonTitle:(id)cancelButtonTitle
            otherButtonTitles:(id)first_other, ...more {
    // Consume all guest varargs before dispatching any more Objective-C calls.
    let mut other_titles = Vec::new();
    if first_other != nil {
        other_titles.push(first_other);
        let mut args = more.start();
        while other_titles.len() < 64 {
            let next: id = args.next(env);
            if next == nil { break; }
            other_titles.push(next);
        }
    }

    let title = string(env, title);
    let message = string(env, message);
    let cancel_title = string(env, cancelButtonTitle);
    let mut buttons = Vec::new();
    let cancel_index = if let Some(cancel_title) = cancel_title {
        buttons.push(cancel_title);
        0
    } else {
        -1
    };
    for other in other_titles {
        if let Some(title) = string(env, other) {
            buttons.push(title);
        }
    }

    let this: id = msg_super![env; this init];
    let obj = env.objc.borrow_mut::<UIAlertViewHostObject>(this);
    obj.title = title;
    obj.message = message;
    obj.delegate = delegate;
    obj.buttons = buttons;
    obj.cancel_index = cancel_index;
    this
}

- (id)title {
    let title = env.objc.borrow::<UIAlertViewHostObject>(this).title.clone();
    guest_string(env, title)
}
- (())setTitle:(id)title {
    let value = string(env, title);
    env.objc.borrow_mut::<UIAlertViewHostObject>(this).title = value;
}
- (id)message {
    let message = env.objc.borrow::<UIAlertViewHostObject>(this).message.clone();
    guest_string(env, message)
}
- (())setMessage:(id)message {
    let value = string(env, message);
    env.objc.borrow_mut::<UIAlertViewHostObject>(this).message = value;
}
- (id)delegate {
    env.objc.borrow::<UIAlertViewHostObject>(this).delegate
}
- (())setDelegate:(id)delegate {
    env.objc.borrow_mut::<UIAlertViewHostObject>(this).delegate = delegate;
}

- (NSInteger)addButtonWithTitle:(id)title {
    let title = string(env, title).unwrap_or_default();
    let buttons = &mut env.objc.borrow_mut::<UIAlertViewHostObject>(this).buttons;
    let index = buttons.len() as NSInteger;
    buttons.push(title);
    index
}
- (NSInteger)numberOfButtons {
    env.objc.borrow::<UIAlertViewHostObject>(this).buttons.len() as NSInteger
}
- (NSInteger)cancelButtonIndex {
    env.objc.borrow::<UIAlertViewHostObject>(this).cancel_index
}
- (())setCancelButtonIndex:(NSInteger)index {
    env.objc.borrow_mut::<UIAlertViewHostObject>(this).cancel_index = index;
}
- (NSInteger)firstOtherButtonIndex {
    let obj = env.objc.borrow::<UIAlertViewHostObject>(this);
    (0..obj.buttons.len() as NSInteger).find(|&index| index != obj.cancel_index && index != obj.destructive_index).unwrap_or(-1)
}
- (id)buttonTitleAtIndex:(NSInteger)index {
    let title = env.objc.borrow::<UIAlertViewHostObject>(this).buttons.get(index as usize).cloned();
    guest_string(env, title)
}
- (bool)isVisible {
    env.objc.borrow::<UIAlertViewHostObject>(this).visible
}

- (())show {
    let obj = env.objc.borrow_mut::<UIAlertViewHostObject>(this);
    if obj.visible { return; }
    obj.visible = true;
    // UIKit's show is asynchronous. Let the caller finish its current work
    // (including setting state and releasing its alert reference) first.
    // The run-loop request retains the alert until presentation completes.
    let sel = env.objc.lookup_selector("_touchHLE_presentAlert").unwrap();
    () = msg![env; this performSelector:sel withObject:nil afterDelay:0.0f64];
}

- (())_touchHLE_presentAlert {
    let obj = env.objc.borrow::<UIAlertViewHostObject>(this);
    if !obj.visible { return; }
    notify(env, this, "willPresentAlertView:", None);
    if !env.objc.borrow::<UIAlertViewHostObject>(this).visible { return; }
    notify(env, this, "didPresentAlertView:", None);
    let obj = env.objc.borrow::<UIAlertViewHostObject>(this);
    if !obj.visible { return; }
    let mut title = obj.title.clone().unwrap_or_default();
    let mut message = obj.message.clone().unwrap_or_default();
    // Mobile hosts may truncate long titles. Keep the question in the body.
    if obj.sheet_style.is_some() {
        message = std::mem::take(&mut title);
    }
    let buttons = obj.buttons.clone();
    let cancel = if (0..buttons.len() as NSInteger).contains(&obj.cancel_index) {
        obj.cancel_index
    } else {
        -1
    };
    log!("UIAlertView: title: {:?}, message: {:?}", title, message);

    let selected = if env.window.is_some() {
        env.on_parent_stack_in_coroutine(move |window, _| {
            crate::window::show_alert_messagebox(window, &title, &message, &buttons, cancel)
        })
    } else {
        None
    };
    // Closing a host dialog maps to the explicit cancel button when present.
    // Never choose an arbitrary (possibly destructive) guest action.
    let index = selected.unwrap_or(cancel);
    log!("UIAlertView: dismissed with button index {}", index);
    dismiss(env, this, index, true);
}

- (())dismissWithClickedButtonIndex:(NSInteger)index animated:(bool)_animated {
    dismiss(env, this, index, false);
}

@end

// Share host dialog presentation and dismissal with alerts. Action sheets
// number destructive first, then other actions, and finally cancel.
@implementation UIActionSheet: UIAlertView
- (id)initWithTitle:(id)title delegate:(id)delegate cancelButtonTitle:(id)cancel
    destructiveButtonTitle:(id)destructive otherButtonTitles:(id)first, ...more {
    let mut titles = Vec::new();
    if destructive != nil { titles.push(destructive); }
    if first != nil {
        titles.push(first);
        let mut args = more.start();
        while titles.len() < 64 {
            let next: id = args.next(env);
            if next == nil { break; }
            titles.push(next);
        }
    }
    let cancel_index = if cancel != nil {
        titles.push(cancel);
        titles.len() as NSInteger - 1
    } else { -1 };
    let this: id = msg_super![env; this init];
    let title = string(env, title);
    let buttons = titles.into_iter().map(|t| string(env, t).unwrap()).collect();
    let obj = env.objc.borrow_mut::<UIAlertViewHostObject>(this);
    obj.title = title;
    obj.delegate = delegate;
    obj.buttons = buttons;
    obj.cancel_index = cancel_index;
    obj.destructive_index = if destructive == nil { -1 } else { 0 };
    obj.sheet_style = Some(0);
    this
}
- (NSInteger)destructiveButtonIndex {
    env.objc.borrow::<UIAlertViewHostObject>(this).destructive_index
}
- (())setDestructiveButtonIndex:(NSInteger)index {
    env.objc.borrow_mut::<UIAlertViewHostObject>(this).destructive_index = index;
}
- (NSInteger)actionSheetStyle {
    env.objc.borrow::<UIAlertViewHostObject>(this).sheet_style.unwrap_or_default()
}
- (())setActionSheetStyle:(NSInteger)style {
    env.objc.borrow_mut::<UIAlertViewHostObject>(this).sheet_style = Some(style);
}
- (())showInView:(id)_view {
    let () = msg![env; this show];
}
@end

};
