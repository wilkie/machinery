// The 486's new instructions run on the host: op width eax ebx ecx -> eax ebx ecx flags.
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#define RUN(INSN) __asm__ volatile("pushfq\n andq $~0x8D5, (%%rsp)\n popfq\n" INSN "\n pushfq\n popq %%rdx" : "+a"(a), "+b"(b), "+c"(c), "=d"(f) : : "cc")
int main(void) {
    static const uint32_t edge[] = {0, 1, 0x7F, 0x80, 0xFF, 0x7FFF, 0x8000, 0xFFFF, 0x7FFFFFFF, 0x80000000, 0xFFFFFFFF, 0x12345678};
    srand(486);
    for (int op = 0; op < 3; op++) for (int w = 8; w <= 32; w *= 2) for (int i = 0; i < 16; i++) {
        if (op == 0 && w != 32) continue;
        uint64_t a, b, c, f = 0;
        if (i < 6) { a = edge[(i * 5 + op) % 12]; b = edge[(i * 7 + w) % 12]; c = edge[(i * 3 + 1) % 12]; }
        else { a = (uint32_t)rand() << 16 ^ rand(); b = (uint32_t)rand() << 16 ^ rand(); c = (uint32_t)rand() << 16 ^ rand(); }
        if (op == 2 && i % 2 == 0) b = (b & ~(w == 32 ? 0xFFFFFFFFull : (1ull << w) - 1)) | (a & (w == 32 ? 0xFFFFFFFFull : (1ull << w) - 1));
        a &= 0xFFFFFFFF; b &= 0xFFFFFFFF; c &= 0xFFFFFFFF;
        uint64_t a0 = a, b0 = b, c0 = c;
        if (op == 0) RUN("bswap %%ebx");
        else if (op == 1 && w == 8) RUN("xadd %%cl, %%bl");
        else if (op == 1 && w == 16) RUN("xadd %%cx, %%bx");
        else if (op == 1) RUN("xadd %%ecx, %%ebx");
        else if (w == 8) RUN("cmpxchg %%cl, %%bl");
        else if (w == 16) RUN("cmpxchg %%cx, %%bx");
        else RUN("cmpxchg %%ecx, %%ebx");
        printf("%d %d %08x %08x %08x %08x %08x %08x %03x\n", op, w, (unsigned)a0, (unsigned)b0, (unsigned)c0, (unsigned)a, (unsigned)b, (unsigned)c, (unsigned)(f & 0x8D5));
    }
    return 0;
}
