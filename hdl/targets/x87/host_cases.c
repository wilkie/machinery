// The x87's arithmetic run on the host's own x87: cases for
// `fp80.machine`'s units, as `test` blocks.
//
//     gcc -O1 -o host_cases host_cases.c && ./host_cases N > cases.machine
//
// For each operation, rounding mode and precision: N pairs of operands
// (some drawn from the edges: zeroes, infinities, NaNs, denormals, the
// largest and least, numbers a bit apart), the result's sign, exponent
// and significand, the six exception flags and C1 (the status word read
// before the result is stored: a store sets C1 anew).
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

typedef struct { uint64_t sig; uint16_t se; } __attribute__((packed)) f80;

static uint64_t r64(void) { return ((uint64_t)rand() << 42) ^ ((uint64_t)rand() << 21) ^ rand(); }

static f80 pick(int i) {
    static const f80 edge[] = {
        {0, 0}, {0, 0x8000}, {0x8000000000000000ull, 0x7FFF}, {0x8000000000000000ull, 0xFFFF},
        {0x8000000000000000ull, 0x3FFF}, {0x8000000000000000ull, 0xBFFF}, {0xFFFFFFFFFFFFFFFFull, 0x7FFE},
        {0x8000000000000000ull, 0x0001}, {0x0000000000000001ull, 0x0000}, {0x7FFFFFFFFFFFFFFFull, 0x0000},
        {0xC000000000000000ull, 0x7FFF}, {0xA000000000000001ull, 0x7FFF}, {0xE000000000000000ull, 0xFFFF},
        {0x8000000000000001ull, 0x7FFF}, {0x4000000000000000ull, 0x4000}, {0xC000000000000000ull, 0x3FFF},
        {0x8000000000000001ull, 0x3FFF}, {0xFFFFFFFFFFFFFFFFull, 0x3FFE}, {0x8000010000000000ull, 0x3FFF},
        {0x8000000000000400ull, 0x3FFF}, {0xFFFFFFFFFFFFFFFFull, 0x0001}, {0x8000000000000000ull, 0x0000},
    };
    if (i % 3 == 0) return edge[rand() % (sizeof edge / sizeof edge[0])];
    f80 x;
    x.sig = r64() | 0x8000000000000000ull;
    if (rand() % 4 == 0) x.sig &= 0xFFFFFFFFFF000000ull << (rand() % 30);
    int k = rand() % 10;
    uint16_t e = k < 6 ? 0x3FFF + (rand() % 140) - 70 : k < 7 ? 1 + rand() % 80 : k < 8 ? 0x7FFE - rand() % 80 : rand() % 0x7FFF;
    if (k == 9) { e = 0; x.sig = r64() >> (rand() % 60); }
    x.se = e | ((rand() & 1) << 15);
    return x;
}

int main(int argc, char **argv) {
    int n = argc > 1 ? atoi(argv[1]) : 8;
    static const char *name[] = {"add", "sub", "mul", "div", "sqrt"};
    srand(8087);
    printf("// By `host_cases.c` on a host's x87. Do not edit.\n\nuse fp80::{Fp80, Fp80Add, Fp80Mul, Fp80Div, Fp80Sqrt};\n");
    for (int op = 0; op < 5; op++) for (int rc = 0; rc < 4; rc++) for (int pc = 0; pc < 4; pc++) {
        if (pc == 1) continue;
        printf("\ntest \"x87 %s, rounding %d, precision %d\" {\n", name[op], rc, pc);
        for (int i = 0; i < n; i++) {
            f80 a = pick(i + op), b = pick(i + rc + 1), r;
            if (op < 2 && i % 4 == 1 && (a.se & 0x7FFF) && (a.se & 0x7FFF) != 0x7FFF) { b.se = (a.se & 0x7FFF) - rand() % 70; if ((int16_t)b.se <= 0) b.se = 1; b.se |= (rand() & 1) << 15; b.sig |= 0x8000000000000000ull; }
            uint16_t cw = 0x003F | (pc << 8) | (rc << 10), sw;
            __asm__ volatile("fninit\n fldcw %0" : : "m"(cw));
            if (op == 4) __asm__ volatile("fldt %0\n fsqrt\n fnstsw %2\n fstpt %1" : : "m"(a), "m"(r), "m"(sw));
            else if (op == 0) __asm__ volatile("fldt %0\n fldt %1\n faddp\n fnstsw %3\n fstpt %2" : : "m"(a), "m"(b), "m"(r), "m"(sw));
            else if (op == 1) __asm__ volatile("fldt %0\n fldt %1\n fsubrp\n fnstsw %3\n fstpt %2" : : "m"(a), "m"(b), "m"(r), "m"(sw));
            else if (op == 2) __asm__ volatile("fldt %0\n fldt %1\n fmulp\n fnstsw %3\n fstpt %2" : : "m"(a), "m"(b), "m"(r), "m"(sw));
            else __asm__ volatile("fldt %0\n fldt %1\n fdivrp\n fnstsw %3\n fstpt %2" : : "m"(a), "m"(b), "m"(r), "m"(sw));
            char A[96], B[96];
            sprintf(A, "Fp80 { sign: %d, exp: 0x%04X, sig: 0x%016llX }", a.se >> 15, a.se & 0x7FFF, (unsigned long long)a.sig);
            sprintf(B, "Fp80 { sign: %d, exp: 0x%04X, sig: 0x%016llX }", b.se >> 15, b.se & 0x7FFF, (unsigned long long)b.sig);
            if (op == 4) printf("    let r%d = Fp80Sqrt(%s, %d, %d);\n", i, A, pc, rc);
            else if (op < 2) printf("    let r%d = Fp80Add(%s, %s, %s, %d, %d);\n", i, A, B, op ? "true" : "false", pc, rc);
            else printf("    let r%d = Fp80%s(%s, %s, %d, %d);\n", i, op == 2 ? "Mul" : "Div", A, B, pc, rc);
            printf("    expect { r%d.r.sign == %d; r%d.r.exp == 0x%04X; r%d.r.sig == 0x%016llX; r%d.flags == 0x%02X; r%d.up == %s; }\n",
                   i, r.se >> 15, i, r.se & 0x7FFF, i, (unsigned long long)r.sig, i, sw & 0x3F, i, (sw & 0x200) ? "true" : "false");
        }
        printf("}\n");
    }
    return 0;
}
