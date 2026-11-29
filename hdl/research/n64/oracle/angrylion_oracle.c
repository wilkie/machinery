// An oracle for the display processor: angrylion's software rasteriser
// (the one held to the console's own output) run over the command lists
// our board was given, from the memory it was given them in. It is ours
// only in this file: the rasteriser is fetched beside the test ROMs
// (`media/cache/angrylion`, never committed; its licence is MAME's old
// one: no commercial use), and built here by `build.sh`.
//
//     angrylion_oracle TRACE THEIRS
//
// TRACE is what the board's harness writes (`KROM_TRACE`): "DPTR1", then
// for each list the registers (start, end, current, status; 32 bits each,
// least significant byte first), the signal processor's data memory
// (4 KB), and memory (8 MB) before the list and after ours made it.
// ("DPTR2" and a 32-bit size: only so much of memory, the rest nothing; the
// harness's `fuzz` writes these, with more after the registers: the board's
// random state after the list and 18 numbers a dot leaves behind for the
// next (the combined colour, the two texels, memory's colour, the level's
// fraction, the noise), texture memory's 4 KB, and memory's ninth bits (two
// to a 16-bit word, a byte each, with the eight the rasteriser remembers for
// late ones), which the rasteriser's are held to as well.) THEIRS gets memory after angrylion made each list. The rasteriser
// keeps its own state (modes, texture memory, the ninth bits) from list
// to list, as ours does; memory before each list is ours.
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
// (The rasteriser as part of this file, for a look at its random state.)
#include "n64video.c"

#define SIZE 0x800000
static uint8_t rdram[SIZE], dmem[0x1000], before[SIZE], after[SIZE];
static uint32_t dp[DP_NUM_REG], vi[VI_NUM_REG], mi_intr;
static uint32_t *dp_ptr[DP_NUM_REG], *vi_ptr[VI_NUM_REG];

void msg_error(const char *e, ...) { va_list a; va_start(a, e); vfprintf(stderr, e, a); va_end(a); fputc('\n', stderr); exit(2); }
void msg_warning(const char *e, ...) { va_list a; va_start(a, e); vfprintf(stderr, e, a); va_end(a); fputc('\n', stderr); }
void msg_debug(const char *e, ...) { (void)e; }
void parallel_init(uint32_t n, bool b) { (void)n; (void)b; }
void parallel_run(void task(uint32_t)) { task(0); }
uint32_t parallel_num_workers(void) { return 1; }
void parallel_close(void) {}
static void interrupt(void) {}

// (The rasteriser has memory as the host's 32-bit words.)
static void words(uint8_t *to, const uint8_t *from, size_t n) {
    for (size_t i = 0; i < n; i += 4) { to[i] = from[i + 3]; to[i + 1] = from[i + 2]; to[i + 2] = from[i + 1]; to[i + 3] = from[i]; }
}

int main(int argc, char **argv) {
    if (argc < 3) { fprintf(stderr, "usage: angrylion_oracle TRACE THEIRS\n"); return 1; }
    FILE *in = fopen(argv[1], "rb"), *out = fopen(argv[2], "wb");
    char magic[5];
    if (!in || !out || fread(magic, 1, 5, in) != 5 || (memcmp(magic, "DPTR1", 5) && memcmp(magic, "DPTR2", 5))) { fprintf(stderr, "not a trace\n"); return 1; }
    uint32_t part = SIZE;
    if (magic[4] == '2' && (fread(&part, 4, 1, in) != 1 || part > SIZE)) { fprintf(stderr, "not a trace\n"); return 1; }
    for (int i = 0; i < DP_NUM_REG; i++) dp_ptr[i] = &dp[i];
    for (int i = 0; i < VI_NUM_REG; i++) vi_ptr[i] = &vi[i];
    struct n64video_config config;
    n64video_config_init(&config);
    config.gfx.rdram = rdram; config.gfx.rdram_size = SIZE; config.gfx.dmem = dmem;
    config.gfx.vi_reg = vi_ptr; config.gfx.dp_reg = dp_ptr; config.gfx.mi_intr_reg = &mi_intr; config.gfx.mi_intr_cb = interrupt;
    config.parallel = false; config.num_workers = 1;
    n64video_init(&config);
    // (As fetched, the first of the rasteriser's states is never set up when it runs on one thread
    // (its set-up loop starts at the second): a tile that no command has set would not clamp, and
    // the combiner's inputs would point nowhere until a command names them. Set up here.)
    rdp_init(&state[0]);
    state[0].stride = 1; state[0].offset = 0; state[0].rseed = 3;
    uint32_t regs[4], seed_after = 0;
    int32_t left[18];
    static uint8_t texture[0x1000], ninth[SIZE / 2], ninth_old[8];
    static uint8_t raw[0x1000];
    for (int list = 0; fread(regs, 4, 4, in) == 4; list++) {
        if (magic[4] == '2' && (fread(&seed_after, 4, 1, in) != 1 || fread(left, 4, 18, in) != 18 || fread(texture, 1, sizeof texture, in) != sizeof texture || fread(ninth_old, 1, 8, in) != 8 || fread(ninth, 1, part / 2, in) != part / 2)) return 1;
        if (fread(raw, 1, sizeof raw, in) != sizeof raw || fread(before, 1, part, in) != part || fread(after, 1, part, in) != part) { fprintf(stderr, "a list cut short\n"); return 1; }
        words(rdram, before, SIZE);
        words(dmem, raw, sizeof raw);
        dp[DP_START] = regs[0]; dp[DP_END] = regs[1]; dp[DP_CURRENT] = regs[2]; dp[DP_STATUS] = regs[3];
        n64video_process_list();
        words(before, rdram, SIZE);
        size_t differ = 0, first = 0, last = 0;
        for (size_t i = 0; i < part; i++) if (before[i] != after[i]) { if (!differ) first = i; last = i; differ++; }
        printf("list %d (%06x to %06x): %zu bytes of memory differ", list, regs[2], regs[1], differ);
        if (differ) printf(" (%06zx to %06zx)", first, last);
        if (magic[4] == '2' && seed_after != state[0].rseed) printf("; and the random states part (%08x here, %08x the board's)", state[0].rseed, seed_after);
        if (magic[4] == '2') {
            struct rdp_state *w = &state[0];
            int32_t mine[18] = { w->combined_color.r, w->combined_color.g, w->combined_color.b, w->combined_color.a, w->texel0_color.r, w->texel0_color.g, w->texel0_color.b, w->texel0_color.a,
                w->texel1_color.r, w->texel1_color.g, w->texel1_color.b, w->texel1_color.a, w->memory_color.r, w->memory_color.g, w->memory_color.b, w->memory_color.a, w->lod_frac, w->noise };
            for (int k = 0; k < 0x1000; k++) if (w->tmem[k ^ 3] != texture[k]) { printf("; and texture memory parts (at %03x: %02x here, %02x the board's)", k, w->tmem[k ^ 3], texture[k]); break; }
            // (The board keeps "not yet written" as 0 and the rasteriser as 4: the bit the other way up.)
            for (uint32_t k = 0; k < part / 2; k++) if ((rdram_hidden[k] ^ 4) != ninth[k]) { printf("; and memory's ninth bits part (word %06x: %x here, %x the board's)", k << 1, rdram_hidden[k] ^ 4, ninth[k]); break; }
            for (int k = 0; k < 8; k++) if (rdram_hidden_old[k] != ninth_old[k]) { printf("; and the remembered ninth bits part (%d: %x here, %x the board's)", k, rdram_hidden_old[k], ninth_old[k]); break; }
            // (Not the level's fraction: where no level is taken it is left as it fell, and is not used.)
            for (int k = 0; k < 18; k++) if (k != 16 && mine[k] != left[k]) { printf("; and what is left behind parts (number %d: %x here, %x the board's)", k, mine[k], left[k]); break; }
        }
        printf("\n");
        fwrite(before, 1, part, out);
    }
    return 0;
}
