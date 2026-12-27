/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! ABI v2 boundary validation and scoped RAM transactions. No live guest dispatch or tick conversion yet.
use std::ffi::{c_char, c_int, c_void, CStr};
use std::ops::Range;

#[path = "aot_memory.rs"]
mod aot_memory;
#[path = "aot_mem_fixture_data.rs"]
mod fixture_data;
pub(crate) use fixture_data::{FIXTURE_CODE, FIXTURE_PC, BENCH_PC, BENCH_INSTRUCTIONS};
use aot_memory::Transaction;

const T: u32 = 0x20;
const NZCV: u32 = 0xf000_0000;
const UNSUPPORTED_CPSR: u32 = 0x0700_fe00; // J, E and IT state

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct State {
    pub(crate) r: [u32; 16],
    pub(crate) cpsr: u32,
}

#[repr(C)]
struct Memory {
    context: *mut c_void,
    read32: extern "C" fn(*mut c_void, u32, *mut u32) -> c_int,
    write32: extern "C" fn(*mut c_void, u32, u32) -> c_int,
    write_words: extern "C" fn(*mut c_void, u32, *const u32, u32) -> c_int,
}

type Block = unsafe extern "C" fn(*mut State, *const Memory, *mut u32) -> c_int;

extern "C" {
    fn touchhle_aot_fixture_abi_version() -> u32;
    fn touchhle_aot_fixture_sha256() -> *const c_char;
    fn touchhle_aot_fixture_text_base() -> u32;
    fn touchhle_aot_fixture(s: *mut State, m: *const Memory, remaining: *mut u32) -> c_int;
    fn touchhle_aot_mem_fixture_abi_version() -> u32;
    fn touchhle_aot_mem_fixture_sha256() -> *const c_char;
    fn touchhle_aot_mem_fixture_text_base() -> u32;
    fn touchhle_aot_mem_fixture(s: *mut State, m: *const Memory, remaining: *mut u32) -> c_int;
}

extern "C" fn deny_read(_: *mut c_void, _: u32, _: *mut u32) -> c_int { 0 }
extern "C" fn deny_write(_: *mut c_void, _: u32, _: u32) -> c_int { 0 }
extern "C" fn deny_words(_: *mut c_void, _: u32, _: *const u32, _: u32) -> c_int { 0 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Exit { Continue, Fallback, Budget }

fn valid_state(s: &State) -> bool {
    s.cpsr & UNSUPPORTED_CPSR == 0
        && s.cpsr & 0x1f == 0x10 // user mode
        && s.r[15] & (if s.cpsr & T != 0 { 1 } else { 3 }) == 0
}

/// Call only trusted, verified native code. Run against scratch registers
/// and commit only a valid completed prefix. A memory-aware caller must
/// stage writes and validate the native result before committing them.
/// The returned quota counts guest instructions, NEVER Dynarmic ticks.
/// No image identity/immutable-code proof exists yet, so the sole caller uses
/// the built-in synthetic fixture, not the live guest.
unsafe fn attempt_with_memory(
    state: &mut State, quota: u32, block: Block, mem: &Memory,
) -> Result<(Exit, u32), &'static str> {
    if quota == 0 { return Ok((Exit::Budget, 0)); }
    if !valid_state(state) { return Ok((Exit::Fallback, 0)); }
    let before = *state;
    let mut scratch = before;
    let mut remaining = quota;
    let code = unsafe { block(&mut scratch, mem, &mut remaining) };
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

unsafe fn attempt(state: &mut State, quota: u32, block: Block) -> Result<(Exit, u32), &'static str> {
    let mem = Memory { context: std::ptr::null_mut(), read32: deny_read, write32: deny_write, write_words: deny_words };
    unsafe { attempt_with_memory(state, quota, block, &mem) }
}

// These pointers refer only to a stack-local transaction held for a
// synchronous call to the built-in generated fixture. Never to guest memory.
extern "C" fn ram_read(context: *mut c_void, address: u32, out: *mut u32) -> c_int {
    if context.is_null() || out.is_null() { return 0; }
    let txn = unsafe { &*context.cast::<Transaction<'_>>() };
    let Some(value) = txn.read32(address) else { return 0; };
    unsafe { out.write(value); }
    1
}

extern "C" fn ram_write(context: *mut c_void, address: u32, value: u32) -> c_int {
    if context.is_null() { return 0; }
    let txn = unsafe { &mut *context.cast::<Transaction<'_>>() };
    txn.write32(address, value) as c_int
}

// Only the trusted generated C fixture supplies this temporary values array.
extern "C" fn ram_write_words(context: *mut c_void, address: u32, values: *const u32, count: u32) -> c_int {
    if context.is_null() || values.is_null() || !(1..=9).contains(&count) { return 0; }
    let txn = unsafe { &mut *context.cast::<Transaction<'_>>() };
    let values = unsafe { std::slice::from_raw_parts(values, count as usize) };
    txn.write_words(address, values) as c_int
}

unsafe fn attempt_ram(
    state: &mut State, quota: u32, block: Block, bytes: &mut [u8],
    base: u32, read_only: Range<u32>, writable: Range<u32>,
) -> Result<(Exit, u32), &'static str> {
    let mut txn = Transaction::new(bytes, base, read_only, writable)?;
    let memory = Memory {
        context: (&mut txn as *mut Transaction<'_>).cast::<c_void>(),
        read32: ram_read, write32: ram_write, write_words: ram_write_words,
    };
    let mut candidate = *state;
    let (exit, consumed) = unsafe { attempt_with_memory(&mut candidate, quota, block, &memory) }?;
    if consumed == 0 && txn.has_writes() {
        return Err("native store without a completed instruction");
    }
    // Each successful word or batch belongs to a completed instruction.
    // Failed batches leave the previous instruction's overlay intact.
    txn.commit();
    *state = candidate;
    Ok((exit, consumed))
}

pub(crate) fn verify_memory_fixture() -> Result<(), &'static str> {
    let ptr = unsafe { touchhle_aot_mem_fixture_sha256() };
    if ptr.is_null() { return Err("missing synthetic fixture identity"); }
    let digest = unsafe { CStr::from_ptr(ptr) };
    if unsafe { touchhle_aot_mem_fixture_abi_version() } != 2
        || unsafe { touchhle_aot_mem_fixture_text_base() } != 0x1000
        || digest.to_bytes() != fixture_data::FIXTURE_SHA256 {
        return Err("memory fixture identity or ABI mismatch");
    }
    Ok(())
}

/// Only the built-in original test fixture can be dispatched. There is no
/// external module loader or live guest activation path.
pub(crate) fn memory_fixture_step(
    state: &mut State, quota: u32, bytes: &mut [u8],
    base: u32, read_only: Range<u32>, writable: Range<u32>,
) -> Result<(Exit, u32), &'static str> {
    // Check actual fixture bytes in the scoped window before every dispatch.
    // Code writes are rejected by the transaction's non-overlapping ranges.
    let offset = FIXTURE_PC.checked_sub(base).ok_or("fixture outside RAM window")? as usize;
    let end = offset.checked_add(FIXTURE_CODE.len()).ok_or("fixture extent overflow")?;
    let code_end = FIXTURE_PC.checked_add(FIXTURE_CODE.len() as u32).ok_or("fixture extent overflow")?;
    if FIXTURE_PC < read_only.start || code_end > read_only.end
        || bytes.get(offset..end) != Some(FIXTURE_CODE) {
        return Err("synthetic executable bytes changed or not read-only");
    }
    unsafe { attempt_ram(state, quota, touchhle_aot_mem_fixture, bytes, base, read_only, writable) }
}

/// Safe to run independently of the guest CPU. On failure profiling can still
/// proceed, but there must be no attempt to use this bridge for guest execution.
pub(crate) fn self_test() -> Result<(), &'static str> {
    // These are compile-time-known fixture functions, not a loaded module.
    let identity = unsafe { CStr::from_ptr(touchhle_aot_fixture_sha256()) };
    if unsafe { touchhle_aot_fixture_abi_version() } != 2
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

    unsafe extern "C" fn invalid_store(s: *mut State, m: *const Memory, remaining: *mut u32) -> c_int {
        unsafe {
            let memory = &*m;
            (memory.write32)(memory.context, 0x3000, 0xdeadbeef);
            (*s).r[0] = 99;
            *remaining += 1;
        }
        0
    }

    unsafe extern "C" fn store_without_progress(_: *mut State, m: *const Memory, _: *mut u32) -> c_int {
        unsafe {
            let memory = &*m;
            (memory.write32)(memory.context, 0x3000, 0xdeadbeef);
        }
        1
    }

    #[test]
    fn invalid_native_store_is_rolled_back() {
        for block in [invalid_store as Block, store_without_progress as Block] {
            let mut s = State { r: [0; 16], cpsr: 0x10 };
            let before = s;
            let mut bytes = vec![0u8; 0x3000];
            assert!(unsafe { attempt_ram(&mut s, 8, block, &mut bytes,
                0x1000, 0x1000..0x2000, 0x3000..0x4000) }.is_err());
            assert_eq!(s, before);
            assert!(bytes.iter().all(|&b| b == 0));
        }
    }

    #[test]
    fn generated_memory_fixture_and_prefix() {
        verify_memory_fixture().unwrap();
        let mut bytes = vec![0u8; 0x3000];
        let offset = (FIXTURE_PC - 0x1000) as usize;
        bytes[offset..offset+FIXTURE_CODE.len()].copy_from_slice(FIXTURE_CODE);
        let mut s = State { r: [0; 16], cpsr: 0x10 | T };
        s.r[15] = FIXTURE_PC; s.r[1] = 0x3000; s.r[13] = 0x3100;
        s.r[5] = 0x2000; s.r[14] = 0x1229;
        let step = |s: &mut State, bytes: &mut [u8]| {
            memory_fixture_step(s, 32, bytes, 0x1000, 0x1000..0x2000, 0x3000..0x4000)
        };
        assert_eq!(step(&mut s, &mut bytes).unwrap(), (Exit::Continue, 8));
        assert_eq!(s.r[3], 0x11223345);
        assert_eq!((s.r[7], s.r[13]), (0x1229, 0x3100));
        assert_eq!(s.r[15], 0x1214);
        assert_eq!(u32::from_le_bytes(bytes[0x2000..0x2004].try_into().unwrap()), 0x11223344);
        assert_eq!(step(&mut s, &mut bytes).unwrap(), (Exit::Fallback, 1));
        assert_eq!((s.r[6], s.r[15]), (1, 0x1216));
        let before = s;
        bytes[offset] ^= 1;
        assert!(step(&mut s, &mut bytes).is_err());
        assert_eq!(s, before);
    }

    #[test]
    fn denied_multi_push_and_register_chain() {
        let mut bytes = vec![0u8; 0x3000];
        let offset = (FIXTURE_PC - 0x1000) as usize;
        bytes[offset..offset+FIXTURE_CODE.len()].copy_from_slice(FIXTURE_CODE);
        let mut s = State { r: [0; 16], cpsr: 0x10 | T };
        s.r[15] = FIXTURE_PC; s.r[1] = 0x3000; s.r[13] = 0x3008;
        s.r[5] = 0x2000; s.r[14] = 0x1229;
        let step = |s: &mut State, bytes: &mut [u8], quota| {
            memory_fixture_step(s, quota, bytes, 0x1000, 0x1000..0x2000, 0x3000..0x4000)
        };
        assert_eq!(step(&mut s, &mut bytes, 32).unwrap(), (Exit::Fallback, 5));
        assert_eq!((s.r[13], s.r[15]), (0x3008, 0x120a));
        assert_eq!(u32::from_le_bytes(bytes[0x2000..0x2004].try_into().unwrap()), 0x11223344);
        assert_eq!(u32::from_le_bytes(bytes[0x2004..0x2008].try_into().unwrap()), 0x11223345);
        assert!(bytes[0x1000..0x2000].iter().all(|&b| b == 0));
        s.r[15] = BENCH_PC;
        let before = bytes.clone();
        assert_eq!(step(&mut s, &mut bytes, 64).unwrap(), (Exit::Fallback, BENCH_INSTRUCTIONS));
        assert_eq!(s.r[15], BENCH_PC + BENCH_INSTRUCTIONS * 2);
        assert_eq!(bytes, before);
    }

    #[test]
    fn invalid_native_result_leaves_registers_unchanged() {
        let mut s = State { r: [0; 16], cpsr: 0x10 };
        let before = s;
        assert!(unsafe { attempt(&mut s, 1, invalid) }.is_err());
        assert_eq!(s, before);
    }
}
