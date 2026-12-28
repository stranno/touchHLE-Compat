/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! MPVolumeView placeholder for the host device's system volume.
//! App-level sliders work normally; do not modify the host's global volume.

use crate::frameworks::core_graphics::CGRect;
use crate::frameworks::foundation::ns_string::get_static_str;
use crate::frameworks::uikit::ui_font::UITextAlignmentCenter;
use crate::objc::{id, msg, msg_class, msg_super, objc_classes, release, ClassExports};

pub const CLASSES: ClassExports = objc_classes! {
(env, this, _cmd);

@implementation MPVolumeView: UIView

- (id)initWithFrame:(CGRect)frame {
    let this: id = msg_super![env; this initWithFrame:frame];
    let label: id = msg_class![env; UILabel new];
    let clear: id = msg_class![env; UIColor clearColor];
    let white: id = msg_class![env; UIColor whiteColor];
    let font: id = msg_class![env; UIFont systemFontOfSize:12.0f32];
    let text = get_static_str(env, "Use device volume controls");
    let bounds: CGRect = msg![env; this bounds];
    () = msg![env; label setFrame:bounds];
    () = msg![env; label setTextAlignment:UITextAlignmentCenter];
    () = msg![env; label setFont:font];
    () = msg![env; label setTextColor:white];
    () = msg![env; label setBackgroundColor:clear];
    () = msg![env; label setText:text];
    () = msg![env; this setUserInteractionEnabled:false];
    () = msg![env; this setBackgroundColor:clear];
    () = msg![env; this addSubview:label];
    release(env, label);
    this
}

@end
};
