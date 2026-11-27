// The x87's transcendental instructions run on a host's x87: cases for
// `fp80_trans.machine`, a `test` each.
//
//     gcc -O1 -o host_trans host_trans.c -lm && ./host_trans N TOL > cases.machine
//
// A result is to be within TOL units in the last place of the host's
// (0: the same). Hosts differ from one another, and from a 486, in the
// last bit of these, so 0 is not expected to pass throughout.
#define _GNU_SOURCE
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>

typedef struct { uint64_t sig; uint16_t se; } __attribute__((packed)) f80;
static uint64_t r64(void) { return ((uint64_t)rand() << 42) ^ ((uint64_t)rand() << 21) ^ rand(); }
static f80 from(long double v) { f80 x; memcpy(&x, &v, 10); return x; }
static long double to(f80 x) { long double v = 0; memcpy(&v, &x, 10); return v; }
static f80 rnd(int lo, int hi) { f80 x; x.sig = r64() | 0x8000000000000000ull; x.se = (0x3FFF + lo + rand() % (hi - lo + 1)) | ((rand() & 1) << 15); return x; }
static void lit(char *s, f80 a) { sprintf(s, "Fp80 { sign: %d, exp: 0x%04X, sig: 0x%016llX }", a.se >> 15, a.se & 0x7FFF, (unsigned long long)a.sig); }
static int tol;
static void near(const char *v, f80 r) {
    if ((r.se & 0x7FFF) == 0x7FFF || !tol) { printf("    expect { %s.sign == %d; %s.exp == 0x%04X; %s.sig == 0x%016llX; }\n", v, r.se >> 15, v, r.se & 0x7FFF, v, (unsigned long long)r.sig); return; }
    printf("    let d_%s: u64 = if %s.sig > 0x%016llX { %s.sig - 0x%016llX } else { 0x%016llX - %s.sig };\n", v, v, (unsigned long long)r.sig, v, (unsigned long long)r.sig, (unsigned long long)r.sig, v);
    printf("    expect { %s.sign == %d; %s.exp == 0x%04X; d_%s <= %d; }\n", v, r.se >> 15, v, r.se & 0x7FFF, v, tol);
}

int main(int argc, char **argv) {
    int n = argc > 1 ? atoi(argv[1]) : 20;
    tol = argc > 2 ? atoi(argv[2]) : 1;
    uint16_t cw = 0x033F, sw;
    char A[96], B[96];
    srand(387);
    printf("// By `host_trans.c` on a host's x87, to within %d in the last place. Do not edit.\n\nuse fp80::{Fp80};\nuse fp80_trans::{Fp80SinCos, Fp80Tan, Fp80Atan, Fp80Yl2x, Fp80Yl2xp1, Fp80Exp2m1};\n", tol);
    for (int i = 0; i < n; i++) {
        f80 a = i % 4 == 0 ? rnd(-70, 62) : i % 4 == 1 ? rnd(-4, 6) : i % 4 == 2 ? from((long double)(rand() % 4000 - 2000) * M_PIl / 2 * (1 + (rand() % 3 - 1) * 1e-15L)) : rnd(-20, 30), s, c, t;
        if (i == 0) a = from(0.0L); if (i == 1) a = from(M_PIl); if (i == 2) a = from(M_PI_2l); if (i == 3) a = from(1e-4950L);
        lit(A, a);
        __asm__ volatile("fninit\n fldcw %0\n fldt %1\n fsincos\n fnstsw %4\n fstpt %3\n fstpt %2" : : "m"(cw), "m"(a), "m"(s), "m"(c), "m"(sw));
        printf("\ntest \"x87 sincos %d\" {\n    let r = Fp80SinCos(%s, 3, 0);\n    let s = r.sin;\n    let c = r.cos;\n", i, A);
        near("s", s); near("c", c);
        printf("    expect { (r.flags | r.sin_flags | r.cos_flags) == 0x%02X; }\n}\n", sw & 0x3F);
        __asm__ volatile("fninit\n fldcw %0\n fldt %1\n fptan\n fnstsw %3\n fstp %%st(0)\n fstpt %2" : : "m"(cw), "m"(a), "m"(t), "m"(sw));
        printf("\ntest \"x87 tan %d\" {\n    let r = Fp80Tan(%s, 3, 0);\n    let t = r.r;\n", i, A);
        near("t", t);
        printf("    expect { r.flags == 0x%02X; }\n}\n", sw & 0x3F);
    }
    static const f80 edge[] = {
        {0, 0}, {0, 0x8000}, {0x8000000000000000ull, 0x7FFF}, {0x8000000000000000ull, 0xFFFF},
        {0x8000000000000000ull, 0x3FFF}, {0x8000000000000000ull, 0xBFFF}, {0xC000000000000000ull, 0x7FFF},
        {0x8000000000000001ull, 0x3FFF}, {0xFFFFFFFFFFFFFFFFull, 0x3FFE}, {0x8000000000000000ull, 0x4000},
    };
    for (int i = 0; i < n; i++) {
        f80 x = i % 3 == 0 ? edge[rand() % 10] : rnd(-40, 40), y = i % 5 == 0 ? edge[rand() % 10] : rnd(-30, 30), r;
        if (i % 7 == 3) y = rnd(-3, 3), x = rnd(-3, 3);
        lit(A, x); lit(B, y);
        __asm__ volatile("fninit\n fldcw %0\n fldt %2\n fldt %1\n fpatan\n fnstsw %4\n fstpt %3" : : "m"(cw), "m"(x), "m"(y), "m"(r), "m"(sw));
        printf("\ntest \"x87 atan %d\" {\n    let r = Fp80Atan(%s, %s, 3, 0);\n    let t = r.r;\n", i, B, A);
        near("t", r);
        printf("    expect { r.flags == 0x%02X; }\n}\n", sw & 0x3F);
        // The logarithm: x positive mostly, near one often.
        f80 lx = i % 3 == 0 ? edge[rand() % 10] : i % 3 == 1 ? from(1.0L + (long double)(rand() % 2001 - 1000) / (1 << (10 + rand() % 40))) : rnd(-200, 200);
        if (i % 3 == 2) lx.se &= 0x7FFF;
        lit(A, lx);
        __asm__ volatile("fninit\n fldcw %0\n fldt %2\n fldt %1\n fyl2x\n fnstsw %4\n fstpt %3" : : "m"(cw), "m"(lx), "m"(y), "m"(r), "m"(sw));
        printf("\ntest \"x87 yl2x %d\" {\n    let r = Fp80Yl2x(%s, %s, 3, 0);\n    let t = r.r;\n", i, B, A);
        near("t", r);
        printf("    expect { r.flags == 0x%02X; }\n}\n", sw & 0x3F);
        // log2(1 + x) within the chip's range, and two to a power in its.
        f80 sx = from((long double)(rand() % 2001 - 1000) / 3500 / (1 << (rand() % 3 ? 0 : rand() % 50)));
        if (i % 9 == 0) sx = edge[rand() % 2];
        lit(A, sx);
        __asm__ volatile("fninit\n fldcw %0\n fldt %2\n fldt %1\n fyl2xp1\n fnstsw %4\n fstpt %3" : : "m"(cw), "m"(sx), "m"(y), "m"(r), "m"(sw));
        printf("\ntest \"x87 yl2xp1 %d\" {\n    let r = Fp80Yl2xp1(%s, %s, 3, 0);\n    let t = r.r;\n", i, B, A);
        near("t", r);
        printf("    expect { r.flags == 0x%02X; }\n}\n", sw & 0x3F);
        f80 px = from((long double)(rand() % 2001 - 1000) / 1000 / (1 << (rand() % 3 ? 0 : rand() % 60)));
        if (i % 9 == 0) px = edge[rand() % 6];
        lit(A, px);
        __asm__ volatile("fninit\n fldcw %0\n fldt %1\n f2xm1\n fnstsw %3\n fstpt %2" : : "m"(cw), "m"(px), "m"(r), "m"(sw));
        printf("\ntest \"x87 2xm1 %d\" {\n    let r = Fp80Exp2m1(%s, 3, 0);\n    let t = r.r;\n", i, A);
        near("t", r);
        printf("    expect { r.flags == 0x%02X; }\n}\n", sw & 0x3F);
    }
    (void)to;
    return 0;
}
