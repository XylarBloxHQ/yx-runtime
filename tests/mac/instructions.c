#include "posix.h"

typedef struct {
    u64 half[2];
} Vector;

#define THREE(name, words)                                                 \
    static Vector name(Vector a, Vector b, Vector c) {                     \
        Vector result;                                                     \
        __asm__ volatile("ldr q1, %1\n ldr q2, %2\n ldr q3, %3\n" words \
                         "str q0, %0"                                      \
                         : "=m"(result)                                    \
                         : "m"(a), "m"(b), "m"(c)                          \
                         : "v0", "v1", "v2", "v3");                        \
        return result;                                                     \
    }

#ifdef __aarch64__
THREE(eor3, "eor3 v0.16b, v1.16b, v2.16b, v3.16b\n")
THREE(bcax, "bcax v0.16b, v1.16b, v2.16b, v3.16b\n")
THREE(rax1, "rax1 v0.2d, v1.2d, v2.2d\n")
THREE(xar, "xar v0.2d, v1.2d, v2.2d, #11\n")
THREE(row, "eor3 v0.16b, v1.16b, v2.16b, v3.16b\n xar v0.2d, v0.2d, v3.2d, #63\n"
           "eor3 v0.16b, v0.16b, v0.16b, v0.16b\n")

typedef union {
    float single[4];
    double wide[2];
    Vector vector;
} Numbers;

THREE(quarter, "fcadd v0.4s, v1.4s, v2.4s, #90\n")
THREE(three_quarters, "fcadd v0.4s, v1.4s, v2.4s, #270\n")
THREE(quarter_pair, "fcadd v0.2s, v1.2s, v2.2s, #90\n")
THREE(quarter_wide, "fcadd v0.2d, v1.2d, v2.2d, #90\n")

#define LOAD(name, instruction, register)                                       \
    static u64 name(const void *from) {                                         \
        u64 value = 0;                                                          \
        __asm__ volatile(instruction " %" register "0, [%1, #-8]"               \
                         : "=r"(value)                                          \
                         : "r"((const char *)from + 8)                          \
                         : "memory");                                           \
        return value;                                                           \
    }

LOAD(load_8, "ldapurb", "w")
LOAD(load_16, "ldapurh", "w")
LOAD(load_32, "ldapur", "w")
LOAD(load_64, "ldapur", "x")
LOAD(load_signed_8, "ldapursb", "x")
LOAD(load_signed_16, "ldapursh", "w")
LOAD(load_signed_32, "ldapursw", "x")

static void ordered(void) {
    u64 memory[4] = {0x8182838485868788, 0, 0, 0};
    OK(load_8(memory) == 0x88);
    OK(load_16(memory) == 0x8788);
    OK(load_32(memory) == 0x85868788);
    OK(load_64(memory) == memory[0]);
    OK(load_signed_8(memory) == 0xffffffffffffff88);
    OK((u32)load_signed_16(memory) == 0xffff8788);
    OK(load_signed_32(memory) == 0xffffffff85868788);
    memory[1] = memory[2] = ~0ull;
    __asm__ volatile("stlurb %w1, [%0, #8]\n stlurh %w1, [%0, #10]\n stlur %w1, [%0, #12]\n"
                     "stlur xzr, [%0, #16]\n stlur %1, [%0, #24]"
                     :
                     : "r"(memory), "r"(0x1122334455667788ull)
                     : "memory");
    OK(memory[1] == 0x556677887788ff88);
    OK(memory[2] == 0);
    OK(memory[3] == 0x1122334455667788);
}

static void complex_numbers(void) {
    Numbers a = {{1, 2, 3, 4}}, b = {{10, 20, 30, 40}}, r;
    r.vector = quarter(a.vector, b.vector, b.vector);
    OK(r.single[0] == -19 && r.single[1] == 12 && r.single[2] == -37 && r.single[3] == 34);
    r.vector = three_quarters(a.vector, b.vector, b.vector);
    OK(r.single[0] == 21 && r.single[1] == -8 && r.single[2] == 43 && r.single[3] == -26);
    r.vector = quarter_pair(a.vector, b.vector, b.vector);
    OK(r.single[0] == -19 && r.single[1] == 12 && r.single[2] == 0 && r.single[3] == 0);
    Numbers c = {.wide = {1.5, 2.5}}, d = {.wide = {0.25, 0.75}};
    r.vector = quarter_wide(c.vector, d.vector, d.vector);
    OK(r.wide[0] == 0.75 && r.wide[1] == 2.75);
}

static u64 left(u64 value, int turn) {
    return value << turn | value >> (64 - turn);
}
#endif

int main(void) {
#ifdef __aarch64__
    Vector a = {{0x0123456789abcdef, 0xfedcba9876543210}};
    Vector b = {{0x1111222233334444, 0x5555666677778888}};
    Vector c = {{0xf0f0f0f00f0f0f0f, 0x00ff00ff12345678}};
    Vector three = eor3(a, b, c), clear = bcax(a, b, c), turned = rax1(a, b, c), both = xar(a, b, c),
           all = row(a, b, c);
    for (int i = 0; i < 2; i++) {
        u64 x = a.half[i], y = b.half[i], z = c.half[i];
        OK(three.half[i] == (x ^ y ^ z));
        OK(clear.half[i] == (x ^ (y & ~z)));
        OK(turned.half[i] == (x ^ left(y, 1)));
        OK(both.half[i] == left(x ^ y, 53));
        OK(all.half[i] == left(x ^ y, 1));
    }
    ordered();
    complex_numbers();
    u64 start = mach_absolute_time();
    for (int i = 0; i < 100000; i++)
        a = eor3(a, b, c);
    printf("one instruction takes %llu ns\n", (mach_absolute_time() - start) / 100000);
#endif
    printf(bad ? "%d bad\n" : "instructions ok\n", bad);
    return bad != 0;
}
