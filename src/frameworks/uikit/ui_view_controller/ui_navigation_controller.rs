/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `UINavigationController`.

use crate::frameworks::foundation::{ns_array, NSUInteger};
use crate::objc::{
    autorelease, id, impl_HostObject_with_superclass, msg, msg_super, nil, objc_classes, release,
    retain, ClassExports, NSZonePtr, SEL,
};

// TODO: navigation bar and toolbar
// TODO: animations

#[derive(Default)]
struct UINavigationControllerHostObject {
    superclass: super::UIViewControllerHostObject,
    /// something implementing UINavigationControllerDelegate
    delegate: id,
    bar: id,
    /// Navigation stack of view controllers, non-retaining
    /// (we explicitly retain/release on push/pop messages)
    navigation_stack: Vec<id>,
}
impl_HostObject_with_superclass!(UINavigationControllerHostObject);

pub const CLASSES: ClassExports = objc_classes! {

(env, this, _cmd);

@implementation UINavigationController: UIViewController

+ (id)allocWithZone:(NSZonePtr)_zone {
    let host_object = Box::<UINavigationControllerHostObject>::default();
    env.objc.alloc_object(this, host_object, &mut env.mem)
}

- (())dealloc {
    let stack = std::mem::take(
        &mut env
            .objc
            .borrow_mut::<UINavigationControllerHostObject>(this)
            .navigation_stack,
    );
    for controller in stack {
        env.objc
            .borrow_mut::<super::UIViewControllerHostObject>(controller)
            .navigation = nil;
        release(env, controller);
    }
    msg_super![env; this dealloc]
}
- (id)initWithRootViewController:(id)root_vc { // UIViewController *
    () = msg![env; this pushViewController:root_vc animated:false];
    this
}

// weak/non-retaining
- (())setDelegate:(id)delegate { // something implementing UINavigationControllerDelegate
    log_dbg!("[(UINavigationController*){:?} setDelegate:{:?}]", this, delegate);
    let host_object = env.objc.borrow_mut::<UINavigationControllerHostObject>(this);
    host_object.delegate = delegate;
}
- (id)delegate {
    env.objc.borrow::<UINavigationControllerHostObject>(this).delegate
}

- (())pushViewController:(id)view_controller // UIViewController *
                animated:(bool)_animated {
    let stack = &mut env.objc.borrow_mut::<UINavigationControllerHostObject>(this).navigation_stack;
    assert!(!stack.contains(&view_controller));
    stack.push(view_controller);
    env.objc.borrow_mut::<super::UIViewControllerHostObject>(view_controller).navigation=this;
    retain(env, view_controller);

    let delegate = env.objc.borrow::<UINavigationControllerHostObject>(this).delegate;
    let sel: SEL = env
        .objc
        .register_host_selector(
            "navigationController:willShowViewController:animated:".to_string(),
            &mut env.mem
        );
    let responds: bool = msg![env; delegate respondsToSelector:sel];
    if responds {
        () = msg![env; delegate navigationController:this willShowViewController:view_controller animated:false];
    }
    let self_view: id = msg![env; this view];
    let vc_view: id = msg![env; view_controller view];
    // TODO: animations
    () = msg![env; view_controller viewWillAppear:false];
    () = msg![env; self_view addSubview:vc_view];
    update_bar(env,this,view_controller,self_view,vc_view);
    () = msg![env; view_controller viewDidAppear:false];
    let sel: SEL = env
        .objc
        .register_host_selector(
            "navigationController:didShowViewController:animated:".to_string(),
            &mut env.mem
        );
    let responds: bool  = msg![env; delegate respondsToSelector:sel];
    if responds {
        () = msg![env; delegate navigationController:this didShowViewController:view_controller animated:false];
    }
}

- (id)topViewController {
    if let Some(top_vc) = env.objc.borrow::<UINavigationControllerHostObject>(this).navigation_stack.last() {
        *top_vc
    } else {
        nil
    }
}

- (id)viewControllers {
    let vcs = env.objc.borrow::<UINavigationControllerHostObject>(this).navigation_stack.to_vec();
    for vc in &vcs {
        retain(env, *vc);
    }
    let res = ns_array::from_vec(env, vcs);
    autorelease(env, res)
}
- (())setViewControllers:(id)controllers { // NSArray *
    msg![env; this setViewControllers:controllers animated:false]
}

- (())setViewControllers:(id)controllers // NSArray *
                animated:(bool)animated {
    assert!(!animated);

    // Clean existing view controllers
    let self_view = env.objc.borrow::<UINavigationControllerHostObject>(this).superclass.view;
    let mut stack = std::mem::take(&mut env.objc.borrow_mut::<UINavigationControllerHostObject>(this).navigation_stack);
    // TODO: shall we drain in reverse order? does it matter?
    for controller in stack.drain(..) {
        let vc_view = env.objc.borrow::<super::UIViewControllerHostObject>(controller).view;
        let vc_view_superview = msg![env; vc_view superview];
        assert_eq!(self_view, vc_view_superview);
        // TODO: view{Will,Did}Disappear: messages for vc?
        () = msg![env; vc_view removeFromSuperview];

        release(env, controller);
    }

    let mut tmp_stack: Vec<id> = Vec::new();
    let count: NSUInteger = msg![env; controllers count];
    // TODO: zero count
    assert!(count > 0);
    for i in 0..(count - 1) {
        let next: id = msg![env; controllers objectAtIndex:i];
        tmp_stack.push(next);
        retain(env, next);
    }
    env.objc.borrow_mut::<UINavigationControllerHostObject>(this).navigation_stack = tmp_stack;

    // The n-1 element in the controllers array is special and need to be pushed
    // TODO: double check this behavior
    let last_vc: id = msg![env; controllers objectAtIndex:(count - 1)];
    () = msg![env; this pushViewController:last_vc animated:animated];
}

- (())_touchHLE_back:(id)_sender {
    let _: id = msg![env; this popViewControllerAnimated:true];
}
- (id)popViewControllerAnimated:(bool)animated {
    let stack = &mut env
        .objc
        .borrow_mut::<UINavigationControllerHostObject>(this)
        .navigation_stack;
    if stack.len() < 2 {
        return nil;
    }
    let old = stack.pop().unwrap();
    let top = *stack.last().unwrap();
    let view: id = msg![env; old view];
    () = msg![env; old viewWillDisappear:animated];
    () = msg![env; view removeFromSuperview];
    () = msg![env; old viewDidDisappear:animated];
    env.objc
        .borrow_mut::<super::UIViewControllerHostObject>(old)
        .navigation = nil;
    let parent: id = msg![env; this view];
    let view: id = msg![env; top view];
    () = msg![env; top viewWillAppear:animated];
    update_bar(env, this, top, parent, view);
    () = msg![env; top viewDidAppear:animated];
    autorelease(env, old)
}
- (id)navigationBar {
    env.objc
        .borrow::<UINavigationControllerHostObject>(this)
        .bar
}
- (())setNavigationBarHidden:(bool)_hidden {
    // TODO
}

@end

};

fn update_bar(env: &mut crate::Environment, nav: id, owner: id, parent: id, view: id) {
    let host = env.objc.borrow_mut::<UINavigationControllerHostObject>(nav);
    let old = std::mem::replace(&mut host.bar, nil);
    let back = host.navigation_stack.len() > 1;
    if old != nil {
        () = msg![env; old removeFromSuperview];
    }

    if !(back && old != nil) && !env
        .objc
        .object_has_method_named(&env.mem, view, "cellForRowAtIndexPath:")
    {
        return;
    }
    let bar = super::table::show_bar(env, nav, owner, parent, view, back);
    env.objc
        .borrow_mut::<UINavigationControllerHostObject>(nav)
        .bar = bar;
}
