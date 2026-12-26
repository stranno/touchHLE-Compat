/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Differential test in a fresh, isolated Mem/Cpu before app initialization.
//! No application instruction is executed or translated.
use super::{aot_bridge as bridge, Cpu, CpuState};
use crate::mem::{ConstVoidPtr, Mem};

const BASE: u32 = 0x1000;
const SIZE: u32 = 0x3000;
const GAP: u32 = 0x2000;
const DATA: u32 = 0x3000;

#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    state: bridge::State,
    bytes: Vec<u8>,
}

fn state(cpu: &Cpu) -> bridge::State {
    bridge::State { r: *cpu.regs(), cpsr: cpu.cpsr() }
}

fn set_state(cpu: &mut Cpu, state: &bridge::State) {
    cpu.set_cpsr(state.cpsr);
    *cpu.regs_mut() = state.r;
}

fn snapshot(cpu: &Cpu, mem: &Mem) -> Result<Snapshot, String> {
    let bytes = mem.get_bytes_fallible(ConstVoidPtr::from_bits(BASE), SIZE)
        .ok_or("cannot read isolated RAM")?.to_vec();
    Ok(Snapshot { state: state(cpu), bytes })
}

fn reset(cpu: &mut Cpu, mem: &mut Mem, initial: &Snapshot) -> Result<(), String> {
    mem.get_bytes_fallible_mut(ConstVoidPtr::from_bits(BASE), SIZE)
        .ok_or("cannot reset isolated RAM")?.copy_from_slice(&initial.bytes);
    set_state(cpu, &initial.state);
    // Code contents are byte-identical across reset; no self-modifying code.
    Ok(())
}

fn step_dynarmic(cpu: &mut Cpu, mem: &mut Mem, count: u32) -> Result<(), String> {
    for _ in 0..count {
        let result = cpu.run_or_step(mem, None);
        if !matches!(result, CpuState::Normal) {
            return Err(format!("Dynarmic step at {:#x} returned {result:?}", cpu.regs()[Cpu::PC]));
        }
    }
    Ok(())
}

fn step_aot(cpu: &mut Cpu, mem: &mut Mem, quota: u32) -> Result<(bridge::Exit, u32), String> {
    let mut current = state(cpu);
    // No Dynarmic execution or other memory accessor while this slice exists.
    // The bridge sees only the declared read-only code page and writable data
    // page. The middle page is deliberately inaccessible to AOT.
    let bytes = mem.get_bytes_fallible_mut(ConstVoidPtr::from_bits(BASE), SIZE)
        .ok_or("cannot borrow isolated RAM")?;
    let result = bridge::memory_fixture_step(
        &mut current, quota, bytes, BASE, BASE..GAP, DATA..BASE+SIZE,
    )?;
    set_state(cpu, &current);
    Ok(result)
}

fn compare(cpu: &Cpu, mem: &Mem, expected: &Snapshot, label: &str) -> Result<(), String> {
    let actual = snapshot(cpu, mem)?;
    if actual.state != expected.state {
        return Err(format!("{label}: register/CPSR mismatch expected={:?} actual={:?}",
                           expected.state, actual.state));
    }
    if actual.bytes != expected.bytes {
        let offset = actual.bytes.iter().zip(&expected.bytes)
            .position(|(a,b)| a != b).unwrap_or(0);
        return Err(format!("{label}: RAM mismatch at {:#x}", BASE + offset as u32));
    }
    Ok(())
}

fn run_mode(direct: bool) -> Result<(), String> {
    bridge::verify_memory_fixture()?;
    // Separate virtual address space; all pages used here are explicitly
    // reserved. No simultaneous access to the actual application's Mem.
    let mut mem = Mem::new();
    mem.set_null_segment_size(BASE);
    mem.reserve(BASE, SIZE);
    {
        let bytes = mem.get_bytes_fallible_mut(ConstVoidPtr::from_bits(BASE), SIZE)
            .ok_or("cannot initialize isolated RAM")?;
        bytes.fill(0);
        let at = (bridge::FIXTURE_PC - BASE) as usize;
        bytes[at..at + bridge::FIXTURE_CODE.len()].copy_from_slice(bridge::FIXTURE_CODE);
        let gap = (GAP - BASE) as usize;
        bytes[gap..gap+4].copy_from_slice(&0x7654_3210u32.to_le_bytes());
    }
    let mut cpu = Cpu::new(if direct { Some(&mut mem) } else { None });
    let mut registers = bridge::State { r: [0; 16], cpsr: 0x10 | 0x20 | 0x3000_0000 };
    registers.r[Cpu::PC] = bridge::FIXTURE_PC;
    registers.r[Cpu::SP] = DATA + 0x100;
    registers.r[Cpu::LR] = 0x1229;
    registers.r[1] = DATA;
    registers.r[5] = GAP;
    set_state(&mut cpu, &registers);
    let initial = snapshot(&cpu, &mem)?;

    // Produce a reference from real single-step Dynarmic execution, without
    // equating its scheduler ticks to the AOT instruction quota.
    step_dynarmic(&mut cpu, &mut mem, 3)?;
    let after_three = snapshot(&cpu, &mem)?;
    step_dynarmic(&mut cpu, &mut mem, 5)?;
    let after_block = snapshot(&cpu, &mem)?;
    step_dynarmic(&mut cpu, &mut mem, 1)?;
    let after_prefix = snapshot(&cpu, &mem)?;
    step_dynarmic(&mut cpu, &mut mem, 1)?;
    let after_fallback = snapshot(&cpu, &mem)?;
    step_dynarmic(&mut cpu, &mut mem, 2)?;
    let after_return = snapshot(&cpu, &mem)?;

    // First check budget exit and write-through of a completed prefix.
    reset(&mut cpu, &mut mem, &initial)?;
    if step_aot(&mut cpu, &mut mem, 3)? != (bridge::Exit::Budget, 3) {
        return Err("unexpected budget exit".into());
    }
    compare(&cpu, &mem, &after_three, "budget")?;

    // Then exercise actual handoff to Dynarmic at the denied gap access.
    reset(&mut cpu, &mut mem, &initial)?;
    if step_aot(&mut cpu, &mut mem, 32)? != (bridge::Exit::Continue, 8) {
        return Err("unexpected first native block exit".into());
    }
    compare(&cpu, &mem, &after_block, "native memory block")?;
    if step_aot(&mut cpu, &mut mem, 32)? != (bridge::Exit::Fallback, 1) {
        return Err("expected denied access after completed prefix".into());
    }
    compare(&cpu, &mem, &after_prefix, "partial fallback")?;
    step_dynarmic(&mut cpu, &mut mem, 1)?;
    compare(&cpu, &mem, &after_fallback, "handoff to Dynarmic")?;
    if step_aot(&mut cpu, &mut mem, 32)? != (bridge::Exit::Continue, 2) {
        return Err("unexpected native resume exit".into());
    }
    compare(&cpu, &mem, &after_return, "resume AOT and return")?;
    Ok(())
}

pub(super) fn run() -> Result<(), String> {
    // Drop the isolated CPU and Mem between modes to avoid simultaneous
    // 4GiB virtual address reservations. This is strictly opt-in.
    for direct in [false, true] {
        run_mode(direct).map_err(|e| format!("direct_memory_access={direct}: {e}"))?;
        log!("AOT_MEMORY differential PASS direct_memory_access={direct} (budget, memory, fallback, resume)");
    }
    Ok(())
}
