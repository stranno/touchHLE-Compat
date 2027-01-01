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
- (NSInteger)row {
    env.objc.borrow::<Position>(this).row
}
- (NSInteger)section {
    env.objc.borrow::<Position>(this).section
}
@end

};
