/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Offline Bonjour browsing. Discovery produces no remote services.
use crate::objc::{id, objc_classes, ClassExports, HostObject, NSZonePtr};

#[derive(Default)]
struct Browser {
    delegate: id, // weak
    searching: bool,
}
impl HostObject for Browser {}

pub const CLASSES: ClassExports = objc_classes! {
(env,this,_cmd);
@implementation NSNetServiceBrowser: NSObject
+ (id)allocWithZone:(NSZonePtr)_zone {
    env.objc
        .alloc_object(this, Box::<Browser>::default(), &mut env.mem)
}
- (id)delegate {
    env.objc.borrow::<Browser>(this).delegate
}
- (())setDelegate:(id)value {
    env.objc.borrow_mut::<Browser>(this).delegate = value;
}
- (())searchForServicesOfType:(id)_kind inDomain:(id)_domain {
    env.objc.borrow_mut::<Browser>(this).searching = true;
    log!("Bonjour discovery is offline. No network services will be reported.");
}
- (())stop {
    env.objc.borrow_mut::<Browser>(this).searching = false;
}
@end
};
