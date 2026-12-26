/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `CFRunLoop`.
//!
//! This is not even toll-free bridged to `NSRunLoop` in Apple's implementation,
//! but here it is the same type.

use crate::dyld::{export_c_func, ConstantExports, FunctionExports, HostConstant};
use crate::frameworks::core_foundation::time::CFTimeInterval;
use crate::frameworks::foundation::ns_run_loop::{run_cf_run_loop, run_run_loop_single_iteration};
use std::time::{Duration, Instant};
use crate::frameworks::foundation::ns_string;
use crate::objc::{id, msg, msg_class};
use crate::Environment;

pub type CFRunLoopRef = super::CFTypeRef;
pub type CFRunLoopMode = super::cf_string::CFStringRef;

fn CFRunLoopGetCurrent(env: &mut Environment) -> CFRunLoopRef {
    msg_class![env; NSRunLoop currentRunLoop]
}

pub fn CFRunLoopGetMain(env: &mut Environment) -> CFRunLoopRef {
    msg_class![env; NSRunLoop mainRunLoop]
}

fn CFRunLoopRunInMode(
    env: &mut Environment,
    mode: CFRunLoopMode,
    seconds: CFTimeInterval,
    _return_something: bool,
) -> i32 {
    let diag_start = crate::diagnostics::time_start();
    if crate::diagnostics::enabled() {
        crate::diagnostics::note("cf-runloop", format_args!("requested_seconds={seconds} return_after_source={_return_something}"));
        crate::diagnostics::count("cf_runloop_calls");
        crate::diagnostics::cf_request(seconds);
    }
    let default_mode = ns_string::get_static_str(env, kCFRunLoopDefaultMode);
    let common_modes = ns_string::get_static_str(env, kCFRunLoopCommonModes);
    // TODO: handle other modes
    assert!(
        msg![env; mode isEqualToString:default_mode]
            || msg![env; mode isEqualToString:common_modes]
    );
    let current_run_loop = CFRunLoopGetCurrent(env);
    let cf_deadline = if env.options.legacy_frame_pacing && seconds.is_finite() {
        Duration::try_from_secs_f64(seconds.max(0.0)).ok()
            .and_then(|duration| Instant::now().checked_add(duration))
    } else {
        None
    };
    if let Some(deadline) = cf_deadline {
        run_cf_run_loop(env, current_run_loop, deadline);
    } else if seconds == 0.0 {
        run_run_loop_single_iteration(env, current_run_loop);
    } else {
        let limit_date: id = msg_class![env; NSDate dateWithTimeIntervalSinceNow:seconds];
        () = msg![env; current_run_loop runUntilDate:limit_date];
    }
    if let Some(start) = diag_start {
        let elapsed = start.elapsed().as_secs_f64();
        if elapsed > seconds.max(0.0) + 0.002 {
            crate::diagnostics::count("cf_runloop_over_2ms");
        }
    }
    crate::diagnostics::time_end("cf_runloop_elapsed", diag_start);
    1 // kCFRunLoopRunFinished
}

pub const kCFRunLoopCommonModes: &str = "kCFRunLoopCommonModes";
pub const kCFRunLoopDefaultMode: &str = "kCFRunLoopDefaultMode";

pub const CONSTANTS: ConstantExports = &[
    (
        "_kCFRunLoopCommonModes",
        HostConstant::NSString(kCFRunLoopCommonModes),
    ),
    (
        "_kCFRunLoopDefaultMode",
        HostConstant::NSString(kCFRunLoopDefaultMode),
    ),
];

pub const FUNCTIONS: FunctionExports = &[
    export_c_func!(CFRunLoopGetCurrent()),
    export_c_func!(CFRunLoopGetMain()),
    export_c_func!(CFRunLoopRunInMode(_, _, _)),
];
