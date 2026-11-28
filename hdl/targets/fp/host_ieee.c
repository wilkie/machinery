// IEEE single and double arithmetic run on the host's own: cases for
// `ieee.machine`'s units, as `test` blocks.
//
//     gcc -O0 -frounding-math -o host_ieee host_ieee.c -lm && ./host_ieee N > ieee_cases.machine
//
// For each operation, width and rounding mode: N operands (a third from
// the edges: zeroes, infinities, NaNs, denormals, the largest and least,
// numbers a bit apart), the result's bits and the exception flags. A NaN
// result is checked only as being one (the units carry no payload), and
// the units' "denormal operand" flag, which the host has not, is left out.
#include <fenv.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#pragma STDC FENV_ACCESS ON

static uint64_t r64(void) { return ((uint64_t)rand() << 42) ^ ((uint64_t)rand() << 21) ^ rand(); }
static double d_of(uint64_t b) { double d; memcpy(&d, &b, 8); return d; }
static uint64_t b_of(double d) { uint64_t b; memcpy(&b, &d, 8); return b; }
static float f_of(uint32_t b) { float f; memcpy(&f, &b, 4); return f; }
static uint32_t c_of(float f) { uint32_t b; memcpy(&b, &f, 4); return b; }

static uint64_t pick64(int i) {
    static const uint64_t edge[] = {
        0, 0x8000000000000000ull, 0x7FF0000000000000ull, 0xFFF0000000000000ull, 0x3FF0000000000000ull, 0xBFF0000000000000ull,
        0x7FEFFFFFFFFFFFFFull, 0x0010000000000000ull, 0x0000000000000001ull, 0x000FFFFFFFFFFFFFull, 0x7FF8000000000000ull,
        0x7FF4000000000001ull, 0xFFF8000000000000ull, 0x4000000000000000ull, 0x3FF8000000000000ull, 0x3FF0000000000001ull,
        0x3FEFFFFFFFFFFFFFull, 0x0020000000000000ull, 0x8000000000000001ull, 0x0008000000000000ull, 0x43E0000000000000ull,
        0xC3E0000000000000ull, 0x41E0000000000000ull, 0xC1E0000000000000ull, 0x3FE0000000000000ull, 0x4004000000000000ull,
    };
    if (i % 3 == 0) return edge[rand() % (sizeof edge / sizeof edge[0])];
    uint64_t frac = r64() & 0xFFFFFFFFFFFFFull;
    if (rand() % 4 == 0) frac &= 0xFFFFFFFFFFFFFull << (rand() % 50);
    int k = rand() % 10;
    uint64_t e = k < 6 ? 1023 + (rand() % 140) - 70 : k < 7 ? 1 + rand() % 60 : k < 8 ? 2046 - rand() % 60 : rand() % 2047;
    if (k == 9) e = 0;
    return ((uint64_t)(rand() & 1) << 63) | (e << 52) | frac;
}
static uint32_t pick32(int i) {
    static const uint32_t edge[] = {
        0, 0x80000000, 0x7F800000, 0xFF800000, 0x3F800000, 0xBF800000, 0x7F7FFFFF, 0x00800000, 0x00000001, 0x007FFFFF,
        0x7FC00000, 0x7FA00001, 0xFFC00000, 0x40000000, 0x3FC00000, 0x3F800001, 0x3F7FFFFF, 0x01000000, 0x80000001,
        0x00400000, 0x5F000000, 0xDF000000, 0x4F000000, 0xCF000000, 0x3F000000, 0x40200000,
    };
    if (i % 3 == 0) return edge[rand() % (sizeof edge / sizeof edge[0])];
    uint32_t frac = (uint32_t)r64() & 0x7FFFFF;
    if (rand() % 4 == 0) frac &= 0x7FFFFFu << (rand() % 22);
    int k = rand() % 10;
    uint32_t e = k < 6 ? 127 + (rand() % 60) - 30 : k < 7 ? 1 + rand() % 30 : k < 8 ? 254 - rand() % 30 : rand() % 255;
    if (k == 9) e = 0;
    return ((uint32_t)(rand() & 1) << 31) | (e << 23) | frac;
}

static const int modes[4] = { FE_TONEAREST, FE_DOWNWARD, FE_UPWARD, FE_TOWARDZERO };
static const char *ops[] = { "Add", "Sub", "Mul", "Div", "Sqrt" };
static int flags(void) { return fetestexcept(FE_ALL_EXCEPT) & 0x3D; }

static void result(const char *call, uint64_t bits, int w, int fl, int is_nan) {
    if (is_nan) printf("        IeeeUnpack(%s.bits, %d, false).class == FpClass::QNaN; (%s.flags & 0x3D) == 0x%02x;\n", call, w, call, fl);
    else printf("        %s.bits == 0x%llx; (%s.flags & 0x3D) == 0x%02x;\n", call, (unsigned long long)bits, call, fl);
}

int main(int argc, char **argv) {
    int n = argc > 1 ? atoi(argv[1]) : 24;
    srand(12345);
    printf("// Made by host_ieee.c: the host's own IEEE arithmetic, for ieee.machine's units.\nuse fp80::{FpClass};\nuse ieee::{IeeeUnpack, IeeeAdd, IeeeMul, IeeeDiv, IeeeSqrt, IeeeConvert, IeeeFromInt, IeeeToInt, IeeeCompare};\n\n");
    for (int w = 32; w <= 64; w += 32) for (int op = 0; op < 5; op++) for (int rc = 0; rc < 4; rc++) {
        printf("test \"ieee %s, %d bits, rounding %d\" {\n    expect {\n", ops[op], w, rc);
        for (int i = 0; i < n; i++) {
            char call[160];
            fesetround(modes[rc]);
            if (w == 64) {
                uint64_t a = pick64(i), b = pick64(i + 1);
                volatile double x = d_of(a), y = d_of(b), r;
                feclearexcept(FE_ALL_EXCEPT);
                r = op == 0 ? x + y : op == 1 ? x - y : op == 2 ? x * y : op == 3 ? x / y : sqrt(x);
                int fl = flags();
                if (op < 2) snprintf(call, sizeof call, "IeeeAdd(0x%llx, 0x%llx, %s, 64, %d, false)", (unsigned long long)a, (unsigned long long)b, op ? "true" : "false", rc);
                else if (op == 4) snprintf(call, sizeof call, "IeeeSqrt(0x%llx, 64, %d, false)", (unsigned long long)a, rc);
                else snprintf(call, sizeof call, "Ieee%s(0x%llx, 0x%llx, 64, %d, false)", ops[op], (unsigned long long)a, (unsigned long long)b, rc);
                result(call, b_of(r), 64, fl, r != r);
            } else {
                uint32_t a = pick32(i), b = pick32(i + 1);
                volatile float x = f_of(a), y = f_of(b), r;
                feclearexcept(FE_ALL_EXCEPT);
                r = op == 0 ? x + y : op == 1 ? x - y : op == 2 ? x * y : op == 3 ? x / y : sqrtf(x);
                int fl = flags();
                if (op < 2) snprintf(call, sizeof call, "IeeeAdd(0x%x, 0x%x, %s, 32, %d, false)", a, b, op ? "true" : "false", rc);
                else if (op == 4) snprintf(call, sizeof call, "IeeeSqrt(0x%x, 32, %d, false)", a, rc);
                else snprintf(call, sizeof call, "Ieee%s(0x%x, 0x%x, 32, %d, false)", ops[op], a, b, rc);
                result(call, c_of(r), 32, fl, r != r);
            }
        }
        printf("    }\n}\n");
    }
    // Between the widths, to and from integers, and comparisons.
    for (int rc = 0; rc < 4; rc++) {
        printf("test \"ieee conversions, rounding %d\" {\n    expect {\n", rc);
        for (int i = 0; i < n; i++) {
            char call[160];
            fesetround(modes[rc]);
            uint64_t a = pick64(i); uint32_t c = pick32(i);
            { volatile double x = d_of(a); volatile float r; feclearexcept(FE_ALL_EXCEPT); r = (float)x; int fl = flags();
              snprintf(call, sizeof call, "IeeeConvert(0x%llx, 64, 32, %d, false)", (unsigned long long)a, rc); result(call, c_of(r), 32, fl, r != r); }
            { volatile float x = f_of(c); volatile double r; feclearexcept(FE_ALL_EXCEPT); r = (double)x; int fl = flags();
              snprintf(call, sizeof call, "IeeeConvert(0x%x, 32, 64, %d, false)", c, rc); result(call, b_of(r), 64, fl, r != r); }
            { volatile int64_t v = (int64_t)r64() >> (rand() % 60); volatile double r; volatile float s; feclearexcept(FE_ALL_EXCEPT); r = (double)v; int fl = flags();
              printf("        IeeeFromInt(%lld, 64, %d).bits == 0x%llx; IeeeFromInt(%lld, 64, %d).flags == 0x%02x;\n", (long long)v, rc, (unsigned long long)b_of(r), (long long)v, rc, fl);
              feclearexcept(FE_ALL_EXCEPT); s = (float)v; fl = flags();
              printf("        IeeeFromInt(%lld, 32, %d).bits == 0x%x; IeeeFromInt(%lld, 32, %d).flags == 0x%02x;\n", (long long)v, rc, c_of(s), (long long)v, rc, fl); }
            { volatile double x = d_of(a); volatile long long v; feclearexcept(FE_ALL_EXCEPT); v = llrint(x); int fl = flags();
              if (fl & 1) printf("        IeeeToInt(0x%llx, 64, 64, %d, false).flags == 0x01;\n", (unsigned long long)a, rc);
              else printf("        IeeeToInt(0x%llx, 64, 64, %d, false).v == %lld; IeeeToInt(0x%llx, 64, 64, %d, false).flags == 0x%02x;\n", (unsigned long long)a, rc, v, (unsigned long long)a, rc, fl); }
            { volatile float x = f_of(c); volatile long long v; feclearexcept(FE_ALL_EXCEPT); v = llrintf(x); int fl = flags();
              // (A 32-bit integer: what fits in 64 and not in 32 is invalid too.)
              if ((fl & 1) || v > 2147483647LL || v < -2147483648LL) printf("        IeeeToInt(0x%x, 32, 32, %d, false).flags == 0x01;\n", c, rc);
              else printf("        IeeeToInt(0x%x, 32, 32, %d, false).v == %lld; IeeeToInt(0x%x, 32, 32, %d, false).flags == 0x%02x;\n", c, rc, v, c, rc, fl); }
        }
        printf("    }\n}\n");
    }
    printf("test \"ieee comparisons\" {\n    expect {\n");
    for (int i = 0; i < 4 * n; i++) {
        uint64_t a = pick64(i), b = (i % 5 == 0) ? a : pick64(i + 1);
        double x = d_of(a), y = d_of(b);
        printf("        IeeeCompare(0x%llx, 0x%llx, 64, false).less == %s; IeeeCompare(0x%llx, 0x%llx, 64, false).equal == %s; IeeeCompare(0x%llx, 0x%llx, 64, false).unordered == %s;\n",
               (unsigned long long)a, (unsigned long long)b, x < y ? "true" : "false", (unsigned long long)a, (unsigned long long)b, x == y ? "true" : "false", (unsigned long long)a, (unsigned long long)b, (x != x || y != y) ? "true" : "false");
        uint32_t c = pick32(i), d = (i % 5 == 0) ? c : pick32(i + 1);
        float p = f_of(c), q = f_of(d);
        printf("        IeeeCompare(0x%x, 0x%x, 32, false).less == %s; IeeeCompare(0x%x, 0x%x, 32, false).equal == %s; IeeeCompare(0x%x, 0x%x, 32, false).unordered == %s;\n",
               c, d, p < q ? "true" : "false", c, d, p == q ? "true" : "false", c, d, (p != p || q != q) ? "true" : "false");
    }
    printf("    }\n}\n");
    return 0;
}
