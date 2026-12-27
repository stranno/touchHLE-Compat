/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Basic Objective-C ARC runtime entry points.
//!
//! Use the ordinary message-based reference counting and per-thread
//! autorelease pools. In particular, do not implement the optional
//! caller/callee return-value optimization: always take its documented
//! unoptimized ownership path. Weak reference tracking and copying blocks
//! require separate implementations and must not be silently stubbed.

use super::{autorelease, id, msg_class, release, retain};
use crate::mem::{MutPtr, MutVoidPtr};
use crate::Environment;

pub(super) fn objc_retain(env: &mut Environment, value: id) -> id {
    retain(env, value);
    value
}

pub(super) fn objc_release(env: &mut Environment, value: id) {
    release(env, value);
}

pub(super) fn objc_autorelease(env: &mut Environment, value: id) -> id {
    autorelease(env, value);
    value
}

pub(super) fn objc_autoreleaseReturnValue(env: &mut Environment, value: id) -> id {
    // No return-value ownership handoff is attempted.
    objc_autorelease(env, value)
}

pub(super) fn objc_retainAutoreleasedReturnValue(env: &mut Environment, value: id) -> id {
    // Without a handoff, the caller acquires its own reference. The
    // earlier autorelease remains queued in the current thread's pool.
    objc_retain(env, value)
}

pub(super) fn objc_retainAutorelease(env: &mut Environment, value: id) -> id {
    objc_retain(env, value);
    objc_autorelease(env, value)
}

pub(super) fn objc_retainAutoreleaseReturnValue(env: &mut Environment, value: id) -> id {
    objc_retainAutorelease(env, value)
}

pub(super) fn objc_unsafeClaimAutoreleasedReturnValue(_env: &mut Environment, value: id) -> id {
    // The failed-handoff path acquires no ownership and leaves the
    // autorelease queued. Do not release a reference we never acquired.
    value
}

pub(super) fn objc_storeStrong(env: &mut Environment, slot: MutPtr<id>, value: id) {
    // Read the previous reference, acquire the new one before writing,
    // and only then release the old one (including self-assignment).
    let old = env.mem.read(slot);
    let value = retain(env, value);
    env.mem.write(slot, value);
    release(env, old);
}

pub(super) fn objc_autoreleasePoolPush(env: &mut Environment) -> MutVoidPtr {
    // Foundation uses its existing per-guest-thread pool stack, which
    // NSObject's autorelease already targets.
    let pool: id = msg_class![env; NSAutoreleasePool new];
    assert!(!pool.is_null(), "Could not create an ARC autorelease pool");
    pool.cast_void()
}

pub(super) fn objc_autoreleasePoolPop(env: &mut Environment, token: MutVoidPtr) {
    assert!(!token.is_null(), "Null ARC autorelease pool token");
    // The opaque token is the pool object from Push. Its implementation
    // already checks the originating thread and handles nested pools.
    release(env, token.cast());
}
