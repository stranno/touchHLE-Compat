#ifndef TOUCHHLE_AOT_ABI_H
#define TOUCHHLE_AOT_ABI_H
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define AOT_ABI_VERSION 2u
#define AOT_CPSR_T UINT32_C(0x20)
#define AOT_CPSR_IT_MASK UINT32_C(0x0600fc00)

#ifndef AOT_EXPORT
#if defined(_WIN32)
#define AOT_EXPORT __declspec(dllexport)
#elif defined(__GNUC__) || defined(__clang__)
#define AOT_EXPORT __attribute__((visibility("default")))
#else
#define AOT_EXPORT
#endif
#endif /* AOT_EXPORT */

/* Architectural ARM32 registers. r[15] is the current instruction address
 * (not the pipelined PC operand). It has no Thumb tag; CPSR.T selects mode.
 * Flags are the actual guest NZCV bits. All other CPU/FPU state stays with
 * the runtime, which must synchronize it when dispatching between engines.
 */
typedef struct AotState {
    uint32_t r[16];
    uint32_t cpsr;
} AotState;

/* All addresses are guest virtual addresses. Return 1 on success, 0 on
 * failure; failure must not change memory or produce guest-visible effects.
 * Normal aligned RAM accesses only; return 0 for MMIO/traps/watchpoints or
 * anything requiring the original engine. Successful reads must be side-
 * effect-free (multiple reads may be staged before a POP commits registers;
 * a narrow load may read its enclosing word only if the entire word is safe).
 * No native guest pointer casts. write_words is optional, and must commit
 * all contiguous words or none; values are in increasing address order.
 */
typedef struct AotMemory {
    void *context;
    int (*read32)(void *context, uint32_t address, uint32_t *value);
    int (*write32)(void *context, uint32_t address, uint32_t value);
    int (*write_words)(void *context, uint32_t address, const uint32_t *values, uint32_t count);
} AotMemory;

enum AotExit {
    AOT_CONTINUE = 0, /* completed a block, r[15]/T identify the next block */
    AOT_FALLBACK = 1, /* before unsupported/unmapped instruction, no guessing */
    AOT_BUDGET = 2    /* before next instruction; preserve state */
};

/* One translated block. Each completed guest instruction consumes one unit.
 * This is an instruction quota, not Dynarmic cycle/tick accounting.
 * No generated code may run without checking the image identity, preferred
 * address mapping, code immutability and ABI version in the future adapter.
 */
AOT_EXPORT uint32_t aot_abi_version(void);
AOT_EXPORT const char *aot_image_sha256(void);
AOT_EXPORT uint32_t aot_image_text_base(void);
AOT_EXPORT int aot_execute_block(AotState *s, const AotMemory *m, uint32_t *remaining);

#ifdef __cplusplus
}
#endif
#endif
