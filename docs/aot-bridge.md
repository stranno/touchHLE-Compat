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
