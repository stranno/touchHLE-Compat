/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `sched.h`.

use crate::dyld::{export_c_func, FunctionExports};
use crate::Environment;

fn sched_yield(env: &mut Environment) -> i32 {
    log_dbg!(
        "TODO: thread {} requested processor yield, ignoring",
        env.current_thread
    );
    0 // success
}

// Darwin's legacy pthread priority queries report a range centered on the
// default user thread priority (31), regardless of the policy argument.
// This is the guest ABI; never query or change the host thread priority.
const DEFAULT_THREAD_PRIORITY: i32 = 31;
const PRIORITY_RANGE: i32 = 16;

fn sched_get_priority_min(_env: &mut Environment, _policy: i32) -> i32 {
    DEFAULT_THREAD_PRIORITY - PRIORITY_RANGE
}

fn sched_get_priority_max(_env: &mut Environment, _policy: i32) -> i32 {
    DEFAULT_THREAD_PRIORITY + PRIORITY_RANGE
}

pub const FUNCTIONS: FunctionExports = &[
    export_c_func!(sched_yield()),
    export_c_func!(sched_get_priority_min(_)),
    export_c_func!(sched_get_priority_max(_)),
];
