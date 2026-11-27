// The 486DX's FPU instructions run on a host's x87: a test for
// `i486dx.machine` an instruction, a stack and a control word.
//
//     gcc -O1 -o host_dx host_dx.c && ./host_dx N > cases.machine
//
// Each ESC opcode the description has (but the control instructions that
// store or load the environment, and FNSTSW AX) is run from a stack of
// two numbers, of one and of none, with a memory operand where it takes
// one; the host runs the same opcode bytes from a stub. What is compared:
// the status word, which registers are empty, every register that is
// not, and the memory operand after.
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>

typedef struct { uint64_t sig; uint16_t se; } __attribute__((packed)) f80;
static uint64_t r64(void) { return ((uint64_t)rand() << 42) ^ ((uint64_t)rand() << 21) ^ rand(); }

static f80 pick(int i) {
    static const f80 edge[] = {
        {0, 0}, {0, 0x8000}, {0x8000000000000000ull, 0x7FFF}, {0x8000000000000000ull, 0xFFFF},
        {0x8000000000000000ull, 0x3FFF}, {0x8000000000000000ull, 0xBFFF}, {0xFFFFFFFFFFFFFFFFull, 0x7FFE},
        {0x8000000000000000ull, 0x0001}, {0x0000000000000001ull, 0x0000}, {0xC000000000000000ull, 0x7FFF},
        {0xA000000000000001ull, 0x7FFF}, {0x4000000000000000ull, 0x4000}, {0xC000000000000000ull, 0x4000},
    };
    if (i % 4 == 0) return edge[rand() % (sizeof edge / sizeof edge[0])];
    f80 x;
    x.sig = r64() | 0x8000000000000000ull;
    if (rand() % 3 == 0) x.sig &= ~0ull << (rand() % 64);
    x.se = (0x3FFF + rand() % 80 - 20) | ((rand() & 1) << 15);
    return x;
}

// What the description has for an opcode: 0 nothing, 1 an instruction,
// with `mem` the bytes of its memory operand (negative: it writes them).
static int has(int e, int mod3, int r, int i, int *mem) {
    *mem = 0;
    if (!mod3) {
        static const int size[8] = {4, 0, 4, 0, 8, 0, 2, 0};
        if (!(e & 1)) { *mem = size[e]; return 1; }
        if (e == 1) { if (r == 0) { *mem = 4; return 1; } if (r == 2 || r == 3) { *mem = -4; return 1; } return 0; }
        if (e == 3) { if (r == 0) { *mem = 4; return 1; } if (r == 2 || r == 3) { *mem = -4; return 1; } if (r == 5) { *mem = 10; return 1; } if (r == 7) { *mem = -10; return 1; } return 0; }
        if (e == 5) { if (r == 0) { *mem = 8; return 1; } if (r == 2 || r == 3) { *mem = -8; return 1; } return 0; }
        if (r == 0) { *mem = 2; return 1; } if (r == 2 || r == 3) { *mem = -2; return 1; }
        if (r == 4) { *mem = 10; return 1; } if (r == 5) { *mem = 8; return 1; } if (r == 6) { *mem = -10; return 1; } if (r == 7) { *mem = -8; return 1; }
        return 0;
    }
    switch (e) {
    case 0: case 4: case 6: return e != 6 || r != 3 || i == 1;
    case 1:
        if (r < 2 || r == 3) return 1;
        if (r == 2) return i == 0;
        if (r == 4) return i == 0 || i == 1 || i == 4 || i == 5;
        if (r == 5) return i < 7;
        return 1;
    case 2: return r == 5 && i == 1;
    case 3: return r == 4 && (i == 2 || i == 3);
    case 5: return r < 6;
    default: return r == 0;
    }
}

int main(int argc, char **argv) {
    int n = argc > 1 ? atoi(argv[1]) : 2, count = 0;
    unsigned char *stub = mmap(0, 4096, PROT_READ | PROT_WRITE | PROT_EXEC, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    srand(486);
    printf("// By `host_dx.c` on a host's x87. Do not edit.\n\nuse i486dx::{I486DX};\nuse fp80::{Fp80};\n");
    for (int e = 0; e < 8; e++) for (int mod3 = 0; mod3 < 2; mod3++) for (int r = 0; r < 8; r++) for (int i = 0; i < (mod3 ? 8 : 1); i++) {
        int mem;
        if (!has(e, mod3, r, i, &mem)) continue;
        if (mod3 && i > 2 && !(e == 1 && r >= 4)) continue;
        for (int k = 0; k < n; k++) for (int depth = 2; depth >= 0; depth -= (k ? 3 : 1)) {
            // (FXAM of an empty register reports the sign of what was left in it.)
            if (mod3 && e == 1 && r == 4 && i == 5 && depth == 0) continue;
            f80 a = pick(k + r), b = pick(k + i + 1);
            if (k % 3 == 2) b = a;
            unsigned char m[16] = {0}, m0[16], save[108];
            uint16_t cw = 0x003F | ((k % 3 == 1 ? 2 : 3) << 8) | ((k % 4) << 10);
            int w = mem < 0 ? -mem : mem;
            if (mem > 0) {
                if (w == 10 && e == 3) { f80 x = pick(k + 3); memcpy(m, &x, 10); }
                else if (w == 10) { for (int d = 0; d < 9; d++) m[d] = (rand() % 10) | ((rand() % 10) << 4); m[9] = (rand() & 1) << 7; }
                else if (e == 0) { float f = (float)(rand() % 2000 - 1000) / (1 << (rand() % 12)); if (k % 5 == 4) { uint32_t u = 0x7F800001u; memcpy(&f, &u, 4); } memcpy(m, &f, 4); }
                else if (e == 4 || (e == 5 && r == 0)) { double d = (double)(rand() % 200000 - 100000) / (1 << (rand() % 20)); memcpy(m, &d, 8); }
                else if (e == 1 && r == 0) { float f = (float)(rand() % 2000 - 1000) / 7; if (k % 5 == 4) { uint32_t u = 0x00000123u; memcpy(&f, &u, 4); } memcpy(m, &f, 4); }
                else { int64_t v = (int64_t)r64() >> (rand() % 64); memcpy(m, &v, 8); }
            }
            memcpy(m0, m, 16);
            // The stub: push rbx; mov rbx, rdi; the opcode; pop rbx; ret.
            int q = 0;
            stub[q++] = 0x53; stub[q++] = 0x48; stub[q++] = 0x89; stub[q++] = 0xFB;
            stub[q++] = 0xD8 + e; stub[q++] = mod3 ? (0xC0 | (r << 3) | i) : ((r << 3) | 3);
            stub[q++] = 0x5B; stub[q++] = 0xC3;
            __asm__ volatile("fninit\n fldcw %0" : : "m"(cw));
            if (depth == 2) __asm__ volatile("fldt %1\n fldt %0" : : "m"(a), "m"(b));
            if (depth == 1) __asm__ volatile("fldt %0" : : "m"(a));
            ((void (*)(void *))stub)(m);
            __asm__ volatile("fnsave %0" : "=m"(save));
            uint16_t sw, tw; memcpy(&sw, save + 4, 2); memcpy(&tw, save + 8, 2);
            int top = (sw >> 11) & 7, empty = 0;
            for (int j = 0; j < 8; j++) if (((tw >> (2 * j)) & 3) == 3) empty |= 1 << j;
            printf("\ntest \"%02X %02X, case %d, a stack of %d\" on I486DX {\n    given {\n", 0xD8 + e, mod3 ? (0xC0 | (r << 3) | i) : ((r << 3) | 7), k, depth);
            printf("        CS = real_mode_segment(0, false); EIP = 0x100; DS = real_mode_segment(0, false); EBX = 0x3000; CR0 = 0x10;\n");
            printf("        FCW = 0x%04X; FSW = 0x%04X; FEMPTY = 0x%02X;\n", cw, ((8 - depth) & 7) << 11, depth == 2 ? 0x3F : depth == 1 ? 0x7F : 0xFF);
            if (depth >= 1) printf("        FPR[%d] = Fp80 { sign: %d, exp: 0x%04X, sig: 0x%016llX };\n", 8 - depth, a.se >> 15, a.se & 0x7FFF, (unsigned long long)a.sig);
            if (depth == 2) printf("        FPR[7] = Fp80 { sign: %d, exp: 0x%04X, sig: 0x%016llX };\n", b.se >> 15, b.se & 0x7FFF, (unsigned long long)b.sig);
            if (w) { printf("       "); for (int d = 0; d < w; d++) printf(" mem[0x%04X] = 0x%02X;", 0x3000 + d, m0[d]); printf("\n"); }
            // (A transcendental: C1, the way its last bit was rounded, is not compared.)
            int trans = mod3 && e == 1 && ((r == 6 && i < 4) || (r == 7 && (i == 1 || i == 3 || i == 6 || i == 7)));
            printf("    }\n    run bytes [0x%02X, 0x%02X];\n    expect {\n        %s == 0x%04X; FEMPTY == 0x%02X;\n", 0xD8 + e, mod3 ? (0xC0 | (r << 3) | i) : ((r << 3) | 7), trans ? "(FSW & 0xFDFF)" : "FSW", trans ? sw & 0xFDFF : sw, empty);
            for (int j = 0; j < 8; j++) {
                int phys = (top + j) & 7;
                if (empty & (1 << phys)) continue;
                f80 x; memcpy(&x, save + 28 + 10 * j, 10);
                // (A transcendental's result: within one in the last place.)
                int loose = trans && (x.se & 0x7FFF) != 0x7FFF && (x.se & 0x7FFF);
                if (loose) printf("        FPR[%d].sign == %d; FPR[%d].exp == 0x%04X; (FPR[%d].sig - 0x%016llX + 1) <= 2;\n", phys, x.se >> 15, phys, x.se & 0x7FFF, phys, (unsigned long long)x.sig);
                else printf("        FPR[%d].sign == %d; FPR[%d].exp == 0x%04X; FPR[%d].sig == 0x%016llX;\n", phys, x.se >> 15, phys, x.se & 0x7FFF, phys, (unsigned long long)x.sig);
            }
            if (mem < 0) { printf("       "); for (int d = 0; d < w; d++) printf(" mem[0x%04X] == 0x%02X;", 0x3000 + d, m[d]); printf("\n"); }
            printf("    }\n}\n");
            count++;
        }
    }
    fprintf(stderr, "%d tests\n", count);
    return 0;
}
