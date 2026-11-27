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
    printf("// By `host_cases.c` on a host's x87. Do not edit.\n\nuse fp80::{Fp80, Fp80Add, Fp80Mul, Fp80Div, Fp80Sqrt, Fp80Narrow, Fp80Widen, Fp80ToInt, Fp80RoundInt, Fp80FromInt, Fp80Compare, Fp80Rem, Fp80Scale, Fp80Extract};\n");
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
    // The other formats, integers and comparison.
    for (int rc = 0; rc < 4; rc++) {
        uint16_t cw = 0x033F | (rc << 10), sw;
        for (int i = 0; i < n; i++) {
            // (A test of 25 cases: a compiler chokes on a longer one.)
            if (i % 25 == 0) printf("%s\ntest \"x87 formats, rounding %d, part %d\" {\n", i ? "}\n" : "", rc, i / 25);
            f80 a = pick(i), b = pick(i + 1), r;
            if (i % 2) { a.se = (a.se & 0x8000) | (0x3FFF + rand() % 70 - 3); a.sig |= 0x8000000000000000ull; if (i % 4 == 1) a.sig &= ~0ull << (rand() % 64); }
            if (i % 5 == 2) b = a;
            char A[96], B[96];
            sprintf(A, "Fp80 { sign: %d, exp: 0x%04X, sig: 0x%016llX }", a.se >> 15, a.se & 0x7FFF, (unsigned long long)a.sig);
            sprintf(B, "Fp80 { sign: %d, exp: 0x%04X, sig: 0x%016llX }", b.se >> 15, b.se & 0x7FFF, (unsigned long long)b.sig);
            // Narrowed to a single and a double (a store's own C1).
            uint32_t f; uint64_t d;
            __asm__ volatile("fninit\n fldcw %0\n fldt %1\n fstps %2\n fnstsw %3" : : "m"(cw), "m"(a), "m"(f), "m"(sw));
            printf("    let n%d = Fp80Narrow(%s, 32, %d);\n    expect { n%d.bits == 0x%08X; n%d.flags == 0x%02X; n%d.up == %s; }\n", i, A, rc, i, f, i, sw & 0x3F, i, (sw & 0x200) ? "true" : "false");
            __asm__ volatile("fninit\n fldcw %0\n fldt %1\n fstpl %2\n fnstsw %3" : : "m"(cw), "m"(a), "m"(d), "m"(sw));
            printf("    let m%d = Fp80Narrow(%s, 64, %d);\n    expect { m%d.bits == 0x%016llX; m%d.flags == 0x%02X; m%d.up == %s; }\n", i, A, rc, i, (unsigned long long)d, i, sw & 0x3F, i, (sw & 0x200) ? "true" : "false");
            // Widened from a single and a double of random bits.
            f = (uint32_t)r64(); if (i % 3 == 0) f &= 0x807FFFFF; if (i % 7 == 0) f |= 0x7F800000;
            __asm__ volatile("fninit\n fldcw %0\n flds %1\n fnstsw %3\n fstpt %2" : : "m"(cw), "m"(f), "m"(r), "m"(sw));
            printf("    let w%d = Fp80Widen(0x%08X, 32);\n    expect { w%d.r.sign == %d; w%d.r.exp == 0x%04X; w%d.r.sig == 0x%016llX; w%d.flags == 0x%02X; }\n", i, f, i, r.se >> 15, i, r.se & 0x7FFF, i, (unsigned long long)r.sig, i, sw & 0x3F);
            d = r64() ^ (r64() << 1); if (i % 3 == 0) d &= 0x800FFFFFFFFFFFFFull; if (i % 7 == 0) d |= 0x7FF0000000000000ull;
            __asm__ volatile("fninit\n fldcw %0\n fldl %1\n fnstsw %3\n fstpt %2" : : "m"(cw), "m"(d), "m"(r), "m"(sw));
            printf("    let v%d = Fp80Widen(0x%016llX, 64);\n    expect { v%d.r.sign == %d; v%d.r.exp == 0x%04X; v%d.r.sig == 0x%016llX; v%d.flags == 0x%02X; }\n", i, (unsigned long long)d, i, r.se >> 15, i, r.se & 0x7FFF, i, (unsigned long long)r.sig, i, sw & 0x3F);
            // To integers of each width, and to an integer in place.
            int16_t i16; int32_t i32; int64_t i64;
            __asm__ volatile("fninit\n fldcw %0\n fldt %1\n fistps %2\n fnstsw %3" : : "m"(cw), "m"(a), "m"(i16), "m"(sw));
            printf("    let a%d = Fp80ToInt(%s, 16, %d);\n    expect { (a%d.v as u64) == 0x%016llX; a%d.flags == 0x%02X; a%d.up == %s; }\n", i, A, rc, i, (unsigned long long)(int64_t)i16, i, sw & 0x3F, i, (sw & 0x200) ? "true" : "false");
            __asm__ volatile("fninit\n fldcw %0\n fldt %1\n fistpl %2\n fnstsw %3" : : "m"(cw), "m"(a), "m"(i32), "m"(sw));
            printf("    let b%d = Fp80ToInt(%s, 32, %d);\n    expect { (b%d.v as u64) == 0x%016llX; b%d.flags == 0x%02X; b%d.up == %s; }\n", i, A, rc, i, (unsigned long long)(int64_t)i32, i, sw & 0x3F, i, (sw & 0x200) ? "true" : "false");
            __asm__ volatile("fninit\n fldcw %0\n fldt %1\n fistpll %2\n fnstsw %3" : : "m"(cw), "m"(a), "m"(i64), "m"(sw));
            printf("    let c%d = Fp80ToInt(%s, 64, %d);\n    expect { (c%d.v as u64) == 0x%016llX; c%d.flags == 0x%02X; c%d.up == %s; }\n", i, A, rc, i, (unsigned long long)i64, i, sw & 0x3F, i, (sw & 0x200) ? "true" : "false");
            __asm__ volatile("fninit\n fldcw %0\n fldt %1\n frndint\n fnstsw %3\n fstpt %2" : : "m"(cw), "m"(a), "m"(r), "m"(sw));
            printf("    let d%d = Fp80RoundInt(%s, %d);\n    expect { d%d.r.sign == %d; d%d.r.exp == 0x%04X; d%d.r.sig == 0x%016llX; d%d.flags == 0x%02X; d%d.up == %s; }\n", i, A, rc, i, r.se >> 15, i, r.se & 0x7FFF, i, (unsigned long long)r.sig, i, sw & 0x3F, i, (sw & 0x200) ? "true" : "false");
            // From an integer.
            i64 = (int64_t)r64() >> (rand() % 64);
            __asm__ volatile("fninit\n fildll %0\n fstpt %1" : : "m"(i64), "m"(r));
            printf("    let e%d = Fp80FromInt((0x%016llX_u64) as i64);\n    expect { e%d.sign == %d; e%d.exp == 0x%04X; e%d.sig == 0x%016llX; }\n", i, (unsigned long long)i64, i, r.se >> 15, i, r.se & 0x7FFF, i, (unsigned long long)r.sig);
            // Compared (unordered: a quiet NaN is not invalid).
            __asm__ volatile("fninit\n fldt %1\n fldt %0\n fucompp\n fnstsw %2" : : "m"(a), "m"(b), "m"(sw));
            printf("    let f%d = Fp80Compare(%s, %s);\n    expect { f%d.c == %d; f%d.flags == 0x%02X; }\n", i, A, B, i, ((sw >> 12) & 4) | ((sw >> 9) & 2) | ((sw >> 8) & 1), i, sw & 0x3F);
        }
        printf("}\n");
    }
    // Remainders, scaling, taking apart.
    for (int rc = 0; rc < 4; rc++) {
        uint16_t cw = 0x033F | (rc << 10), sw;
        for (int i = 0; i < n; i++) {
            if (i % 25 == 0) printf("%s\ntest \"x87 remainders, rounding %d, part %d\" {\n", i ? "}\n" : "", rc, i / 25);
            f80 a = pick(i), b = pick(i + 1), r, r2;
            if (i % 3 == 1 && (a.se & 0x7FFF) > 200 && (a.se & 0x7FFF) != 0x7FFF) { b.se = (a.se & 0x7FFF) - rand() % 130 + 2; b.sig |= 0x8000000000000000ull; }
            char A[96], B[96];
            sprintf(A, "Fp80 { sign: %d, exp: 0x%04X, sig: 0x%016llX }", a.se >> 15, a.se & 0x7FFF, (unsigned long long)a.sig);
            sprintf(B, "Fp80 { sign: %d, exp: 0x%04X, sig: 0x%016llX }", b.se >> 15, b.se & 0x7FFF, (unsigned long long)b.sig);
            for (int near = 0; near < 2; near++) {
                if (near) __asm__ volatile("fninit\n fldcw %0\n fldt %2\n fldt %1\n fprem1\n fnstsw %4\n fstpt %3\n fstp %%st(0)" : : "m"(cw), "m"(a), "m"(b), "m"(r), "m"(sw));
                else __asm__ volatile("fninit\n fldcw %0\n fldt %2\n fldt %1\n fprem\n fnstsw %4\n fstpt %3\n fstp %%st(0)" : : "m"(cw), "m"(a), "m"(b), "m"(r), "m"(sw));
                int part = (sw >> 10) & 1, q = part ? 0 : (((sw >> 8) & 1) << 2) | (((sw >> 14) & 1) << 1) | ((sw >> 9) & 1);
                if ((sw & 1) || !(a.se & 0x7FFF) || (a.se & 0x7FFF) == 0x7FFF || !(b.se & 0x7FFF) || (b.se & 0x7FFF) == 0x7FFF) q = -1;
                printf("    let %c%d = Fp80Rem(%s, %s, %s);\n    expect { %c%d.r.sign == %d; %c%d.r.exp == 0x%04X; %c%d.r.sig == 0x%016llX; %c%d.flags == 0x%02X; %c%d.partial == %s;",
                       "pq"[near], i, A, B, near ? "true" : "false", "pq"[near], i, r.se >> 15, "pq"[near], i, r.se & 0x7FFF, "pq"[near], i, (unsigned long long)r.sig, "pq"[near], i, sw & 0x3F, "pq"[near], i, part ? "true" : "false");
                if (q >= 0) printf(" %c%d.q == %d;", "pq"[near], i, q);
                printf(" }\n");
            }
            __asm__ volatile("fninit\n fldcw %0\n fldt %2\n fldt %1\n fscale\n fnstsw %4\n fstpt %3\n fstp %%st(0)" : : "m"(cw), "m"(a), "m"(b), "m"(r), "m"(sw));
            printf("    let s%d = Fp80Scale(%s, %s, 3, %d);\n    expect { s%d.r.sign == %d; s%d.r.exp == 0x%04X; s%d.r.sig == 0x%016llX; s%d.flags == 0x%02X; s%d.up == %s; }\n", i, A, B, rc, i, r.se >> 15, i, r.se & 0x7FFF, i, (unsigned long long)r.sig, i, sw & 0x3F, i, (sw & 0x200) ? "true" : "false");
            __asm__ volatile("fninit\n fldcw %0\n fldt %1\n fxtract\n fnstsw %4\n fstpt %2\n fstpt %3" : : "m"(cw), "m"(a), "m"(r), "m"(r2), "m"(sw));
            printf("    let x%d = Fp80Extract(%s);\n    expect { x%d.sig.sign == %d; x%d.sig.exp == 0x%04X; x%d.sig.sig == 0x%016llX; x%d.exp.sign == %d; x%d.exp.exp == 0x%04X; x%d.exp.sig == 0x%016llX; x%d.flags == 0x%02X; }\n",
                   i, A, i, r.se >> 15, i, r.se & 0x7FFF, i, (unsigned long long)r.sig, i, r2.se >> 15, i, r2.se & 0x7FFF, i, (unsigned long long)r2.sig, i, sw & 0x3F);
        }
        printf("}\n");
    }
    return 0;
}
