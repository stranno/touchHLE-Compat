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

const TICK_BUDGET: u64 = 10_000;
const BENCH_ITERATIONS: u32 = 1_000;
const BENCH_TRIALS: usize = 3;

/// Run with a generous scheduler budget to a known synthetic SVC.
/// Unlike Step, Run returns the actual remaining Dynarmic tick budget.
/// Reject exhausted budgets, unexpected traps, or lack of progress.
fn run_until_svc(cpu: &mut Cpu, mem: &mut Mem, remaining: &mut u64) -> Result<(), String> {
    for _ in 0..8 {
        if *remaining == 0 { return Err("synthetic run exhausted tick budget".into()); }
        let before = *remaining;
        let result = cpu.run_or_step(mem, Some(remaining));
        if *remaining > before { return Err("Dynarmic increased tick budget".into()); }
        match result {
            CpuState::Svc(0) if *remaining > 0 => return Ok(()),
            CpuState::Normal if *remaining < before => {},
            other => return Err(format!("unexpected synthetic run result {other:?}")),
        }
    }
    Err("synthetic run did not reach SVC".into())
}

fn suffix_ticks(cpu: &mut Cpu, mem: &mut Mem, start: &Snapshot, end: &Snapshot) -> Result<u64, String> {
    reset(cpu, mem, start)?;
    let mut remaining = TICK_BUDGET;
    run_until_svc(cpu, mem, &mut remaining)?;
    compare(cpu, mem, end, "Dynarmic suffix")?;
    Ok(TICK_BUDGET - remaining)
}

fn charge(remaining: &mut u64, ticks: u64) -> Result<(), String> {
    *remaining = remaining.checked_sub(ticks).ok_or("synthetic tick budget underflow")?;
    Ok(())
}

fn memory_hybrid(cpu: &mut Cpu, mem: &mut Mem) -> Result<(), String> {
    if step_aot(cpu, mem, 32)? != (bridge::Exit::Continue, 8)
        || step_aot(cpu, mem, 32)? != (bridge::Exit::Fallback, 1) {
        return Err("unexpected synthetic hybrid prefix".into());
    }
    step_dynarmic(cpu, mem, 1)?;
    if step_aot(cpu, mem, 32)? != (bridge::Exit::Continue, 2) {
        return Err("unexpected synthetic hybrid resume".into());
    }
    Ok(())
}

fn register_hybrid(cpu: &mut Cpu, mem: &mut Mem) -> Result<(), String> {
    if step_aot(cpu, mem, 64)? != (bridge::Exit::Fallback, bridge::BENCH_INSTRUCTIONS) {
        return Err("unexpected synthetic register chain".into());
    }
    Ok(())
}

type Hybrid = fn(&mut Cpu, &mut Mem) -> Result<(), String>;

/// Same initial registers for both paths, one SVC on each invocation.
/// The memory fixture overwrites every mutable word it reads, so no whole
/// window copy is included in timed loops; compare the final state/RAM.
fn timed_trial(cpu: &mut Cpu, mem: &mut Mem, initial: &Snapshot, expected: &Snapshot,
               hybrid: Option<Hybrid>) -> Result<f64, String> {
    reset(cpu, mem, initial)?;
    let start = std::time::Instant::now();
    for _ in 0..BENCH_ITERATIONS {
        set_state(cpu, &initial.state);
        if let Some(run) = hybrid { run(cpu, mem)?; }
        let mut ticks = TICK_BUDGET;
        run_until_svc(cpu, mem, &mut ticks)?;
    }
    let elapsed = start.elapsed().as_secs_f64() * 1e9 / f64::from(BENCH_ITERATIONS);
    compare(cpu, mem, expected, "benchmark final state")?;
    Ok(elapsed)
}

fn benchmark(cpu: &mut Cpu, mem: &mut Mem, direct: bool, label: &str,
             initial: &Snapshot, end: &Snapshot, hybrid: Hybrid) -> Result<(), String> {
    // Warm both translation caches/dispatch paths outside timing.
    for path in [None, Some(hybrid)] {
        reset(cpu, mem, initial)?;
        for _ in 0..100 {
            set_state(cpu, &initial.state);
            if let Some(run) = path { run(cpu, mem)?; }
            let mut ticks = TICK_BUDGET;
            run_until_svc(cpu, mem, &mut ticks)?;
        }
        compare(cpu, mem, end, "benchmark warmup")?;
    }
    let mut jit = [0.0; BENCH_TRIALS];
    let mut native = [0.0; BENCH_TRIALS];
    for i in 0..BENCH_TRIALS {
        // Alternate ordering to reduce systematic warmup/thermal bias.
        if i % 2 == 0 {
            jit[i] = timed_trial(cpu, mem, initial, end, None)?;
            native[i] = timed_trial(cpu, mem, initial, end, Some(hybrid))?;
        } else {
            native[i] = timed_trial(cpu, mem, initial, end, Some(hybrid))?;
            jit[i] = timed_trial(cpu, mem, initial, end, None)?;
        }
    }
    jit.sort_by(|a, b| a.total_cmp(b));
    native.sort_by(|a, b| a.total_cmp(b));
    let j = jit[BENCH_TRIALS / 2];
    let n = native[BENCH_TRIALS / 2];
    log!("AOT_BENCH direct_memory_access={direct} case={label} iterations={} trials={} jit_ns={j:.1} hybrid_ns={n:.1} speedup={:.3} jit_range_ns={:.1}..{:.1} hybrid_range_ns={:.1}..{:.1}",
         BENCH_ITERATIONS, BENCH_TRIALS, j / n, jit[0], jit[BENCH_TRIALS-1], native[0], native[BENCH_TRIALS-1]);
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

    // Deny the PUSH after five valid instructions, preserving their writes
    // and leaving SP/PC exactly at the unexecuted multi-word instruction.
    reset(&mut cpu, &mut mem, &initial)?;
    cpu.regs_mut()[Cpu::SP] = DATA + 8;
    let denied_initial = snapshot(&cpu, &mem)?;
    step_dynarmic(&mut cpu, &mut mem, 5)?;
    let denied_prefix = snapshot(&cpu, &mem)?;
    reset(&mut cpu, &mut mem, &denied_initial)?;
    if step_aot(&mut cpu, &mut mem, 32)? != (bridge::Exit::Fallback, 5) {
        return Err("expected denied atomic PUSH".into());
    }
    compare(&cpu, &mem, &denied_prefix, "denied multi-word PUSH")?;
    log!("AOT_MEMORY atomic PUSH PASS direct_memory_access={direct}");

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
    // Measure real Run tick deltas from each verified step boundary to the
    // same SVC. Differences are a fixture-specific accounting experiment,
    // not proof of per-instruction tick costs for arbitrary guest code.
    reset(&mut cpu, &mut mem, &after_return)?;
    let mut ticks = TICK_BUDGET;
    run_until_svc(&mut cpu, &mut mem, &mut ticks)?;
    let end = snapshot(&cpu, &mem)?;
    let boundaries = [&initial, &after_three, &after_block, &after_prefix, &after_fallback, &after_return];
    let mut suffix = [0u64; 6];
    for (i, start) in boundaries.iter().enumerate() {
        suffix[i] = suffix_ticks(&mut cpu, &mut mem, start, &end)?;
    }
    let measured = [suffix[0].checked_sub(suffix[1]), suffix[1].checked_sub(suffix[2]),
                    suffix[2].checked_sub(suffix[3]), suffix[3].checked_sub(suffix[4]),
                    suffix[4].checked_sub(suffix[5])];
    let unit_model = measured == [Some(3), Some(5), Some(1), Some(1), Some(2)];
    log!("AOT_TICKS direct_memory_access={direct} case=memory_handoff suffix_ticks={suffix:?} segment_ticks={measured:?} segment_instructions=[3,5,1,1,2] svc_ticks={} unit_model={unit_model}", suffix[5]);

    // Re-run the hybrid with a separate instruction quota and measured tick
    // charges, only if suffix costs are monotonic. The fallback Step does
    // not expose a counter; its charge is inferred from the suffix runs.
    if let [Some(a), Some(b), Some(c), Some(d), Some(e)] = measured {
        reset(&mut cpu, &mut mem, &initial)?;
        let mut remaining = TICK_BUDGET;
        if step_aot(&mut cpu, &mut mem, 32)? != (bridge::Exit::Continue, 8) {
            return Err("tick calibration first block mismatch".into());
        }
        charge(&mut remaining, a + b)?;
        if step_aot(&mut cpu, &mut mem, 32)? != (bridge::Exit::Fallback, 1) {
            return Err("tick calibration prefix mismatch".into());
        }
        charge(&mut remaining, c)?;
        step_dynarmic(&mut cpu, &mut mem, 1)?;
        charge(&mut remaining, d)?;
        if step_aot(&mut cpu, &mut mem, 32)? != (bridge::Exit::Continue, 2) {
            return Err("tick calibration resume mismatch".into());
        }
        charge(&mut remaining, e)?;
        run_until_svc(&mut cpu, &mut mem, &mut remaining)?;
        compare(&cpu, &mem, &end, "tick-accounted hybrid")?;
        let hybrid_ticks = TICK_BUDGET - remaining;
        let matched = hybrid_ticks == suffix[0];
        log!("AOT_TICKS direct_memory_access={direct} case=memory_handoff accounting_match={matched} jit_ticks={} hybrid_ticks={hybrid_ticks} fallback_step_inferred=true", suffix[0]);
        if !matched { return Err("synthetic measured tick accounting mismatch".into()); }
    } else {
        log!("AOT_TICKS direct_memory_access={direct} case=memory_handoff accounting_skipped=nonmonotonic_suffix");
    }
    benchmark(&mut cpu, &mut mem, direct, "memory_handoff", &initial, &end, memory_hybrid)?;

    // Second original program has a long straight register-only prefix.
    reset(&mut cpu, &mut mem, &initial)?;
    let mut reg_initial = snapshot(&cpu, &mem)?;
    reg_initial.state.r[Cpu::PC] = bridge::BENCH_PC;
    reset(&mut cpu, &mut mem, &reg_initial)?;
    step_dynarmic(&mut cpu, &mut mem, bridge::BENCH_INSTRUCTIONS)?;
    let reg_before_svc = snapshot(&cpu, &mem)?;
    let mut ticks = TICK_BUDGET;
    run_until_svc(&mut cpu, &mut mem, &mut ticks)?;
    let reg_end = snapshot(&cpu, &mem)?;
    let reg_total = suffix_ticks(&mut cpu, &mut mem, &reg_initial, &reg_end)?;
    let svc = suffix_ticks(&mut cpu, &mut mem, &reg_before_svc, &reg_end)?;
    let prefix = reg_total.checked_sub(svc);
    let unit_model = prefix == Some(u64::from(bridge::BENCH_INSTRUCTIONS));
    log!("AOT_TICKS direct_memory_access={direct} case=register_chain prefix_ticks={prefix:?} prefix_instructions={} svc_ticks={svc} unit_model={unit_model}", bridge::BENCH_INSTRUCTIONS);
    reset(&mut cpu, &mut mem, &reg_initial)?;
    register_hybrid(&mut cpu, &mut mem)?;
    compare(&cpu, &mem, &reg_before_svc, "long native prefix")?;
    let mut ticks = TICK_BUDGET;
    if let Some(prefix) = prefix { charge(&mut ticks, prefix)?; }
    run_until_svc(&mut cpu, &mut mem, &mut ticks)?;
    compare(&cpu, &mem, &reg_end, "long native prefix SVC")?;
    if prefix.is_some() && TICK_BUDGET - ticks != reg_total {
        return Err("synthetic register tick accounting mismatch".into());
    }
    benchmark(&mut cpu, &mut mem, direct, "register_chain", &reg_initial, &reg_end, register_hybrid)?;
    Ok(())
}

pub(super) fn run() -> Result<(), String> {
    // Drop the isolated CPU and Mem between modes to avoid simultaneous
    // 4GiB virtual address reservations. This is strictly opt-in.
    for direct in [false, true] {
        run_mode(direct).map_err(|e| format!("direct_memory_access={direct}: {e}"))?;
        log!("AOT_MEMORY differential PASS direct_memory_access={direct} (budget, atomic PUSH, memory, fallback, resume, tick calibration, benchmark)");
    }
    Ok(())
}
