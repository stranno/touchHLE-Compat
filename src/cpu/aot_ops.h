#ifndef TOUCHHLE_AOT_OPS_H
#define TOUCHHLE_AOT_OPS_H
#include "aot_abi.h"

#define AOT_N UINT32_C(0x80000000)
#define AOT_Z UINT32_C(0x40000000)
#define AOT_C UINT32_C(0x20000000)
#define AOT_V UINT32_C(0x10000000)

enum AotAlu {
    AOT_AND, AOT_EOR, AOT_SUB, AOT_RSB, AOT_ADD, AOT_ORR,
    AOT_MOV, AOT_BIC, AOT_MVN
};

static inline int aot_condition(uint32_t cpsr, unsigned cond) {
    const int n = (cpsr & AOT_N) != 0, z = (cpsr & AOT_Z) != 0;
    const int c = (cpsr & AOT_C) != 0, v = (cpsr & AOT_V) != 0;
    switch (cond) {
        case 0: return z;
        case 1: return !z;
        case 2: return c;
        case 3: return !c;
        case 4: return n;
        case 5: return !n;
        case 6: return v;
        case 7: return !v;
        case 8: return c && !z;
        case 9: return !c || z;
        case 10: return n == v;
        case 11: return n != v;
        case 12: return !z && n == v;
        case 13: return z || n != v;
        case 14: return 1;
        default: return 0;
    }
}

/* All arithmetic wraps at 32 bits. No signed overflow or implementation-
 * defined shifts. For unshifted logical operands carry_in=-1 preserves C.
 * Rotated immediate operands provide their architectural shifter carry-out.
 */
static inline uint32_t aot_alu(AotState *s, enum AotAlu op, uint32_t a,
                               uint32_t b, int flags, int carry_in) {
    uint32_t r = 0;
    int arithmetic = 0, carry = 0, overflow = 0;
    switch (op) {
        case AOT_AND: r = a & b; break;
        case AOT_EOR: r = a ^ b; break;
        case AOT_ORR: r = a | b; break;
        case AOT_MOV: r = b; break;
        case AOT_BIC: r = a & ~b; break;
        case AOT_MVN: r = ~b; break;
        case AOT_ADD: {
            uint64_t wide = (uint64_t)a + (uint64_t)b;
            r = (uint32_t)wide;
            arithmetic = 1;
            carry = (wide >> 32) != 0;
            overflow = ((~(a ^ b) & (a ^ r)) & AOT_N) != 0;
            break;
        }
        case AOT_RSB:
        case AOT_SUB:
            if (op == AOT_RSB) {
                uint32_t tmp = a; a = b; b = tmp;
            }
            r = a - b;
            arithmetic = 1;
            carry = a >= b;
            overflow = (((a ^ b) & (a ^ r)) & AOT_N) != 0;
            break;
    }
    if (flags) {
        s->cpsr &= ~(AOT_N | AOT_Z);
        s->cpsr |= (r & AOT_N) | (r == 0 ? AOT_Z : 0);
        if (arithmetic) {
            s->cpsr &= ~(AOT_C | AOT_V);
            s->cpsr |= (carry ? AOT_C : 0) | (overflow ? AOT_V : 0);
        } else if (carry_in >= 0) {
            s->cpsr = (s->cpsr & ~AOT_C) | (carry_in ? AOT_C : 0);
        }
    }
    return r;
}

enum AotShift { AOT_LSL, AOT_LSR, AOT_ASR, AOT_ROR };

/* Thumb flag-setting shifts. All C shifts have a count below 32.
 * Amount zero preserves carry; V and all other CPSR bits remain unchanged.
 */
static inline uint32_t aot_shift(AotState *s, enum AotShift op,
                                 uint32_t value, unsigned amount) {
    uint32_t result = value, carry = (s->cpsr & AOT_C) != 0;
    if (amount) {
        switch (op) {
        case AOT_LSL:
            carry = amount <= 32 ? (value >> (32 - amount)) & 1u : 0u;
            result = amount < 32 ? value << amount : 0u;
            break;
        case AOT_LSR:
            carry = amount <= 32 ? (value >> (amount - 1)) & 1u : 0u;
            result = amount < 32 ? value >> amount : 0u;
            break;
        case AOT_ASR:
            if (amount >= 32) {
                carry = value >> 31;
                result = carry ? UINT32_MAX : 0u;
            } else {
                carry = (value >> (amount - 1)) & 1u;
                result = value >> amount;
                if (value & AOT_N) result |= UINT32_MAX << (32 - amount);
            }
            break;
        case AOT_ROR: {
            unsigned n = amount & 31u;
            if (n) result = (value >> n) | (value << (32 - n));
            carry = result >> 31;
            break;
        }
        }
    }
    s->cpsr = (s->cpsr & ~(AOT_N | AOT_Z | AOT_C)) |
              (result & AOT_N) | (result == 0 ? AOT_Z : 0) |
              (carry ? AOT_C : 0);
    return result;
}

static inline int aot_read32(const AotMemory *m, uint32_t address, uint32_t *value) {
    return !(address & 3u) && m && m->read32 &&
        m->read32(m->context, address, value) == 1;
}

static inline int aot_write32(const AotMemory *m, uint32_t address, uint32_t value) {
    return !(address & 3u) && m && m->write32 &&
        m->write32(m->context, address, value) == 1;
}

static inline int aot_write_words(const AotMemory *m, uint32_t address,
                                  const uint32_t *values, uint32_t count) {
    return !(address & 3u) && count >= 1u && count <= 9u &&
        address <= UINT32_MAX - 4u * (count - 1u) &&
        m && m->write_words && m->write_words(m->context, address, values, count) == 1;
}

/* Return false for the architecturally unpredictable ARM target ending in
 * binary 10; the caller then falls back before changing any guest registers.
 */
static inline int aot_bx(AotState *s, uint32_t target) {
    if ((target & 3u) == 2u) return 0;
    s->cpsr = (s->cpsr & ~AOT_CPSR_T) | ((target & 1u) ? AOT_CPSR_T : 0);
    s->r[15] = target & ~UINT32_C(1);
    return 1;
}
#endif
