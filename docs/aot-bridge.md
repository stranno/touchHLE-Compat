# AOT entry-profiling phase

No translated application code is linked or run. The ordinary Dynarmic path
is unchanged; the optional diagnostic samples normal Run entries (not single
steps). An entry is an address at the host/Dynarmic boundary, not a histogram
of instructions or of all internal Dynarmic basic blocks. Samples can miss hot
loops inside a Run.

Enable with `--aot-profile` in the same options file/command line as other
compatibility flags. Disable explicitly with `--no-aot-profile`. The output
contains:
- `AOT_BRIDGE synthetic ABI v1 self-test PASS` (or FAIL);
- `AOT_PROFILE_BEGIN` marking a session;
- cumulative `AOT_PROFILE v=1` snapshots approximately every 3 s while executing.

Counts are for an approximately 1-in-16 pseudorandom sample, separated by the
actual CPSR.T flag. The histogram tracks at most 4096 unique entries; up to
96 of the most frequently observed entries are printed. Omitted samples
include all unlisted/overflow entries. Use the last complete snapshot, not
the sum of the snapshots. Run at least 30–60 seconds. Profiling is off by
default. No per-app options are changed.

The small original C fixture, generated with `python -m tests.bridge_fixture --output fixture.c`
in the companion AOT repository, exercises the same register/memory/exit/budget
layout as touchHLE-AOT ABI v1. The bridge validates a scratch CPU state,
rejects all memory accesses, tests a completed prefix followed by fallback,
and verifies budget exit. This is a self-test, not a live hybrid dispatcher.
It is intentionally not possible to load external AOT modules in this build.

Before any actual native dispatch: establish exact slice identity and guest
load address; verify immutable executable mappings/invalidate changed blocks;
check CPSR and code state; handle instruction-vs-Dynarmic tick accounting,
interrupts, debugger and thread boundaries; differential-test against Dynarmic;
then implement a safe RAM bridge. The current diagnostic does not establish
these properties.

## Scoped memory bridge and isolated differential test

Enable `--aot-memory-test` (or disable with `--no-aot-memory-test`). Before the
actual application's environment is created, a fresh synthetic Mem and Cpu
are created, exercised, and dropped. The test runs twice: once with Dynarmic
memory callbacks and once with direct memory access. No external AOT module
is loaded, and the actual program still uses Dynarmic exclusively.

The generated original Thumb fixture uses literal loads, read-after-write,
arithmetic, single-word PUSH, POP and a branch. It also reads an address
intentionally excluded from the AOT window. Reference snapshots are taken
using individual Dynarmic steps. The test then compares registers, CPSR and
all 12 KiB of the isolated window after an AOT budget exit, a completed
native block, a prefix fallback, one actual Dynarmic step, and resumption
of AOT. The log shows `AOT_MEMORY differential PASS direct_memory_access=...`
for each mode and a final `AOT_MEMORY self-test PASS` on success.

The ABI remains v1. The memory transaction uses an exclusively borrowed
slice of Mem and explicit, non-overlapping read-only/code and writable
data ranges. Unaligned and out-of-range words and writes to the code window
are rejected. Reads observe staged writes. All writes remain in a bounded
overlay until the native exit, instruction quota and CPU state are checked;
invalid results discard both scratch registers and writes. The bridge
validates the fixture identity and actual code bytes. Multiple-register
stores are still excluded; a future batch-store ABI must preserve precise
instruction boundaries.

This is not authorization for live application execution: the current Mem
implementation does not supply a complete page permission/mapping model.
A general live adapter must establish safe RAM/code provenance, invalidate
modified code, synchronize remaining CPU state and establish correct tick
accounting. The fixture has no dependency on a commercial executable.

Regenerate the original C source and Rust reference code only if needed:
`python dev-scripts/generate-aot-memory-fixture.py ../touchHLE-AOT`
using AOT v0.1.2.
