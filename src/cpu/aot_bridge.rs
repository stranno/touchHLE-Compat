/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! ABI v1 boundary validation. No live guest dispatch or tick conversion yet.
use std::ffi::{c_char, c_int, c_void, CStr};

const T: u32 = 0x20;
const NZCV: u32 = 0xf000_0000;
const UNSUPPORTED_CPSR: u32 = 0x0700_fe00; // J, E and IT state

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct State {
    r: [u32; 16],
    cpsr: u32,
}

#[repr(C)]
struct Memory {
    context: *mut c_void,
    read32: extern "C" fn(*mut c_void, u32, *mut u32) -> c_int,
    write32: extern "C" fn(*mut c_void, u32, u32) -> c_int,
}

type Block = unsafe extern "C" fn(*mut State, *const Memory, *mut u32) -> c_int;

extern "C" {
    fn touchhle_aot_fixture_abi_version() -> u32;
    fn touchhle_aot_fixture_sha256() -> *const c_char;
    fn touchhle_aot_fixture_text_base() -> u32;
    fn touchhle_aot_fixture(s: *mut State, m: *const Memory, remaining: *mut u32) -> c_int;
}

extern "C" fn deny_read(_: *mut c_void, _: u32, _: *mut u32) -> c_int { 0 }
extern "C" fn deny_write(_: *mut c_void, _: u32, _: u32) -> c_int { 0 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Exit { Continue, Fallback, Budget }

fn valid_state(s: &State) -> bool {
    s.cpsr & UNSUPPORTED_CPSR == 0
        && s.cpsr & 0x1f == 0x10 // user mode
        && s.r[15] & (if s.cpsr & T != 0 { 1 } else { 3 }) == 0
}

/// Call only trusted, verified native code. Run against scratch registers,
/// prohibit memory effects, and commit only a valid completed prefix.
/// The returned quota counts guest instructions, NEVER Dynarmic ticks.
/// No image identity/immutable-code proof exists yet, so the sole caller uses
/// the built-in synthetic fixture, not the live guest.
unsafe fn attempt(state: &mut State, quota: u32, block: Block) -> Result<(Exit, u32), &'static str> {
    if quota == 0 { return Ok((Exit::Budget, 0)); }
    if !valid_state(state) { return Ok((Exit::Fallback, 0)); }
    let before = *state;
    let mut scratch = before;
    let mut remaining = quota;
    let mem = Memory { context: std::ptr::null_mut(), read32: deny_read, write32: deny_write };
    let code = unsafe { block(&mut scratch, &mem, &mut remaining) };
    let exit = match code {
        0 => Exit::Continue,
        1 => Exit::Fallback,
        2 => Exit::Budget,
        _ => return Err("invalid exit code"),
    };
    let consumed = quota.checked_sub(remaining).ok_or("quota increased")?;
    if !valid_state(&scratch) || (scratch.cpsr ^ before.cpsr) & !(NZCV | T) != 0 {
        return Err("invalid output CPU state");
    }
    if exit == Exit::Budget && remaining != 0 { return Err("premature budget exit"); }
    if consumed == 0 && (scratch != before || exit != Exit::Fallback) {
        return Err("state change or success without progress");
    }
    *state = scratch;
    Ok((exit, consumed))
}

/// Safe to run independently of the guest CPU. On failure profiling can still
/// proceed, but there must be no attempt to use this bridge for guest execution.
pub(crate) fn self_test() -> Result<(), &'static str> {
    // These are compile-time-known fixture functions, not a loaded module.
    let identity = unsafe { CStr::from_ptr(touchhle_aot_fixture_sha256()) };
    if unsafe { touchhle_aot_fixture_abi_version() } != 1
        || unsafe { touchhle_aot_fixture_text_base() } != 0x1000
        || identity.to_bytes() != b"60fff4423b7e5e623799faebade19b757dfb57dfaf86c6506fc086fd73c0d223" {
        return Err("synthetic image identity or ABI mismatch");
    }
    let mut s = State { r: [0; 16], cpsr: 0x10 };
    s.r[15] = 0x1200;
    let block = touchhle_aot_fixture;
    if unsafe { attempt(&mut s, 8, block) }? != (Exit::Continue, 2)
        || s.r[0] != 42 || s.r[15] != 0x1208 {
        return Err("continue mismatch");
    }
    if unsafe { attempt(&mut s, 8, block) }? != (Exit::Fallback, 1)
        || s.r[1] != 43 || s.r[15] != 0x120c {
        return Err("prefix fallback mismatch");
    }
    let before = s;
    if unsafe { attempt(&mut s, 8, block) }? != (Exit::Fallback, 0) || s != before {
        return Err("empty fallback mismatch");
    }
    if unsafe { attempt(&mut s, 0, block) }? != (Exit::Budget, 0) || s != before {
        return Err("zero budget mismatch");
    }
    s.r[15] = 0x1208;
    if unsafe { attempt(&mut s, 1, block) }? != (Exit::Budget, 1)
        || s.r[15] != 0x120c {
        return Err("prefix budget mismatch");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_fixture() { self_test().unwrap(); }

    unsafe extern "C" fn invalid(s: *mut State, _: *const Memory, remaining: *mut u32) -> c_int {
        unsafe { (*s).r[0] = 99; *remaining += 1; }
        0
    }

    #[test]
    fn invalid_native_result_leaves_registers_unchanged() {
        let mut s = State { r: [0; 16], cpsr: 0x10 };
        let before = s;
        assert!(unsafe { attempt(&mut s, 1, invalid) }.is_err());
        assert_eq!(s, before);
    }
}
