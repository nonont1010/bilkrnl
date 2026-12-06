/*
 * test_mmio_link — drive the SoftISA PARITY vectors (bil-softcpu-rtl tb/vectors, *.vec) through
 * bil_mmio_link into the Verilator MMIO server, exactly as the QEMU `bil-softcpu` device would
 * forward a guest's accesses (guest-visible sub-word paths included via bil_mmio_link_load/store).
 *
 *   test_mmio_link <host:port> <vector-dir>        (or: --probe <host:port> for MAGIC only)
 *
 * SPDX-License-Identifier: GPL-2.0-or-later
 */
#include "bil_mmio_link.h"
#include "sha256.h"

#include <dirent.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define OFF_MAGIC 0x00u
#define OFF_STATUS 0x0cu
#define OFF_CMD 0x10u
#define OFF_LOAD_ERR 0x14u
#define OFF_IMG_LEN 0x18u
#define OFF_IMG_FIFO 0x1cu
#define OFF_EXIT 0x20u
#define OFF_FAULT 0x24u
#define OFF_CYC_LO 0x28u
#define OFF_CYC_HI 0x2cu
#define OFF_MEMHW 0x30u
#define OFF_OUT_LEN 0x34u
#define OFF_OUT_IDX 0x38u
#define OFF_OUT_DATA 0x3cu
#define OFF_CODE_DIG 0x40u
#define OFF_OUT_DIG 0x60u

enum { ST_LOADING = 1, ST_LOADED = 2, ST_RUNNING = 3, ST_DONE = 4, ST_FAULTED = 5 };
enum { CMD_BEGIN = 1, CMD_COMMIT = 2, CMD_STEP = 3, CMD_RUN = 4, CMD_ZERO = 5 };

static int g_fail, g_checks;
static BilMmioLink L;

#define CHECK(c, ...) do { g_checks++; if (!(c)) { g_fail++; \
    printf("FAIL: " __VA_ARGS__); printf("\n"); } } while (0)

static uint32_t rd(uint32_t a) { return (uint32_t)bil_mmio_link_load(&L, a, 4); }
static void wr(uint32_t a, uint32_t v) { bil_mmio_link_store(&L, a, v, 4); }

typedef struct {
    char name[96];
    uint8_t *image; size_t image_len;
    uint8_t *out; size_t out_len;
    uint8_t code_d[32], out_d[32], art_d[32];
    uint32_t exit_kind, fault, mem_hw, caps;
    uint64_t cycles;
} Vec;

static int unhex(const char *s, uint8_t **out, size_t *n)
{
    size_t l = strlen(s), i;
    *out = malloc(l / 2 + 1);
    *n = l / 2;
    for (i = 0; i + 1 < l; i += 2) {
        unsigned v;
        if (sscanf(s + i, "%2x", &v) != 1) return -1;
        (*out)[i / 2] = (uint8_t)v;
    }
    return 0;
}

static int load_vec(const char *path, Vec *v)
{
    FILE *f = fopen(path, "r");
    char *line = NULL; size_t cap = 0;
    int have = 0;
    if (!f) return -1;
    memset(v, 0, sizeof(*v));
    while (getline(&line, &cap, f) > 0) {
        char *eq = strchr(line, '=');
        char *val;
        if (line[0] == '#' || !eq) continue;
        *eq = 0; val = eq + 1;
        val[strcspn(val, "\r\n")] = 0;
        if (!strcmp(line, "name")) snprintf(v->name, sizeof v->name, "%s", val);
        else if (!strcmp(line, "image")) { unhex(val, &v->image, &v->image_len); have |= 1; }
        else if (!strcmp(line, "out")) { unhex(val, &v->out, &v->out_len); have |= 2; }
        else if (!strcmp(line, "exit_kind")) v->exit_kind = strtoul(val, 0, 0);
        else if (!strcmp(line, "fault_detail")) v->fault = strtoul(val, 0, 0);
        else if (!strcmp(line, "cycles")) v->cycles = strtoull(val, 0, 0);
        else if (!strcmp(line, "mem_high_water")) v->mem_hw = strtoul(val, 0, 0);
        else if (!strcmp(line, "caps_at_exit")) v->caps = strtoul(val, 0, 0);
        else if (!strcmp(line, "code_digest") || !strcmp(line, "out_digest") ||
                 !strcmp(line, "artifact_digest")) {
            uint8_t *b; size_t n;
            unhex(val, &b, &n);
            if (n == 32) memcpy(line[0] == 'c' ? v->code_d : line[0] == 'o' ? v->out_d : v->art_d, b, 32);
            free(b);
        }
    }
    free(line); fclose(f);
    return have == 3 ? 0 : -1;
}

static void read_digest(uint32_t base, uint8_t d[32])
{
    int i;
    for (i = 0; i < 8; i++) {
        uint32_t w = rd(base + 4 * i);
        d[4 * i] = (uint8_t)w; d[4 * i + 1] = (uint8_t)(w >> 8);
        d[4 * i + 2] = (uint8_t)(w >> 16); d[4 * i + 3] = (uint8_t)(w >> 24);
    }
}

static void run_vec(const Vec *v, int step_mode)
{
    char tag[128];
    uint8_t cd[32], od[32], ad[32], sh[32];
    uint8_t *out;
    uint64_t cyc, steps = 0;
    uint32_t olen, mh;
    size_t i;
    BilSha256 c;

    snprintf(tag, sizeof tag, "%s/%s", v->name, step_mode ? "step" : "run");
    wr(OFF_CMD, CMD_BEGIN);
    CHECK(rd(OFF_STATUS) == ST_LOADING, "%s BEGIN status", tag);
    wr(OFF_IMG_LEN, (uint32_t)v->image_len);
    /* byte-wide stores exercise the guest-visible IMG_FIFO sub-word path */
    for (i = 0; i < v->image_len; i++) bil_mmio_link_store(&L, OFF_IMG_FIFO, v->image[i], 1);
    wr(OFF_CMD, CMD_COMMIT);
    CHECK(rd(OFF_LOAD_ERR) == 0, "%s LOAD_ERR %u", tag, rd(OFF_LOAD_ERR));
    CHECK(rd(OFF_STATUS) == ST_LOADED, "%s COMMIT status", tag);
    read_digest(OFF_CODE_DIG, cd);
    CHECK(!memcmp(cd, v->code_d, 32), "%s CODE_DIGEST after commit", tag);

    if (step_mode) {
        for (;;) {
            uint32_t st;
            wr(OFF_CMD, CMD_STEP); steps++;
            st = rd(OFF_STATUS);
            if (st == ST_DONE || st == ST_FAULTED) break;
            if (st != ST_RUNNING || steps > 2000000) { CHECK(0, "%s STEP runaway", tag); break; }
        }
        CHECK(steps == v->cycles, "%s steps %llu != cycles %llu", tag,
              (unsigned long long)steps, (unsigned long long)v->cycles);
    } else {
        wr(OFF_CMD, CMD_RUN);
    }
    CHECK(rd(OFF_STATUS) == (v->exit_kind == 2 ? ST_FAULTED : ST_DONE), "%s STATUS", tag);
    CHECK(rd(OFF_EXIT) == v->exit_kind, "%s EXIT_KIND", tag);
    CHECK(rd(OFF_FAULT) == v->fault, "%s FAULT_DETAIL", tag);
    cyc = ((uint64_t)rd(OFF_CYC_HI) << 32) | rd(OFF_CYC_LO);
    CHECK(cyc == v->cycles, "%s CYCLES %llu want %llu", tag, (unsigned long long)cyc,
          (unsigned long long)v->cycles);
    mh = rd(OFF_MEMHW);
    CHECK((mh & 0xffff) == v->mem_hw && ((mh >> 16) & 0xff) == v->caps, "%s MEM_HW/CAPS", tag);
    olen = rd(OFF_OUT_LEN);
    CHECK(olen == v->out_len, "%s OUT_LEN %u want %zu", tag, olen, v->out_len);

    /* drain OUT through the byte-stream path: bytes in odd-sized chunks, then a word */
    wr(OFF_OUT_IDX, 0);
    out = calloc(olen + 8, 1);
    for (i = 0; i < olen; i++) {
        if (i % 5 == 4 && i + 4 <= olen) {
            uint32_t w = (uint32_t)bil_mmio_link_load(&L, OFF_OUT_DATA, 4);
            memcpy(out + i, &w, 4); i += 3;
        } else {
            out[i] = (uint8_t)bil_mmio_link_load(&L, OFF_OUT_DATA, 1);
        }
    }
    CHECK(olen == v->out_len && !memcmp(out, v->out, olen), "%s out bytes", tag);

    read_digest(OFF_CODE_DIG, cd);
    read_digest(OFF_OUT_DIG, od);
    CHECK(!memcmp(cd, v->code_d, 32), "%s CODE_DIGEST", tag);
    CHECK(!memcmp(od, v->out_d, 32), "%s OUT_DIGEST", tag);
    bil_sha256(out, olen, sh);
    CHECK(!memcmp(sh, od, 32), "%s OUT_DIGEST == sha256(out)", tag);

    /* artifact_digest = sha256(exit_kind | cycles LE64 | out_len LE32 | out | code_d | out_d) */
    bil_sha256_init(&c);
    { uint8_t h[13]; int k; h[0] = (uint8_t)rd(OFF_EXIT);
      for (k = 0; k < 8; k++) h[1 + k] = (uint8_t)(cyc >> (8 * k));
      for (k = 0; k < 4; k++) h[9 + k] = (uint8_t)(olen >> (8 * k));
      bil_sha256_update(&c, h, 13); }
    bil_sha256_update(&c, out, olen);
    bil_sha256_update(&c, cd, 32);
    bil_sha256_update(&c, od, 32);
    bil_sha256_final(&c, ad);
    CHECK(!memcmp(ad, v->art_d, 32), "%s ARTIFACT_DIGEST", tag);

    wr(OFF_CMD, CMD_ZERO);
    free(out);
}

static int cmp(const void *a, const void *b) { return strcmp(*(char **)a, *(char **)b); }

int main(int argc, char **argv)
{
    int soft = argc >= 2 && !strcmp(argv[1], "--soft-reset"); /* board via litex shim: RESET = zeroize */
    if (soft) { argv++; argc--; }
    int probe = argc >= 3 && !strcmp(argv[1], "--probe");
    const char *spec = probe ? argv[2] : (argc > 1 ? argv[1] : NULL);
    if (!spec || (!probe && argc < 3)) {
        fprintf(stderr, "usage: %s [--soft-reset] <host:port> <vector-dir> | --probe <host:port>\n", argv[0]);
        return 2;
    }
    if (bil_mmio_link_open(&L, spec)) { fprintf(stderr, "connect %s failed\n", spec); return 2; }
    CHECK(rd(OFF_MAGIC) == 0x314c4942u || probe, "SoftISA MAGIC 0x%08x", rd(OFF_MAGIC));
    if (probe) {
        printf("PROBE MAGIC=0x%08x VERSION=0x%08x idle=%d\n", rd(0), rd(4), L.idle);
        bil_mmio_link_close(&L);
        return 0;
    }
    CHECK(rd(4) == 0x00010000u, "VERSION");
    {
        DIR *d = opendir(argv[2]);
        struct dirent *e;
        char **names = NULL; size_t n = 0, i;
        if (!d) { perror("vector dir"); return 2; }
        while ((e = readdir(d))) {
            size_t l = strlen(e->d_name);
            if (l > 4 && !strcmp(e->d_name + l - 4, ".vec")) {
                names = realloc(names, (n + 1) * sizeof *names);
                names[n++] = strdup(e->d_name);
            }
        }
        closedir(d);
        qsort(names, n, sizeof *names, cmp);
        for (i = 0; i < n; i++) {
            char p[512]; Vec v;
            snprintf(p, sizeof p, "%s/%s", argv[2], names[i]);
            if (load_vec(p, &v)) { printf("FAIL: parse %s\n", p); g_fail++; continue; }
            run_vec(&v, 0);
            run_vec(&v, 1);
        }
        printf("vectors: %zu files x {run,step}\n", n);
    }
    /* RESET op returns the device to idle */
    wr(OFF_CMD, CMD_BEGIN);
    bil_mmio_link_reset(&L);
    if (soft) {
        printf("note: --soft-reset: link RESET is RESET_ZEROIZE (no power cycle); STATUS idle check skipped\n");
    } else {
        CHECK(rd(OFF_STATUS) == 0, "STATUS idle after link RESET");
    }
    bil_mmio_link_close(&L);
    if (g_fail) { printf("MMIO LINK FAILED (%d of %d checks)\n", g_fail, g_checks); return 1; }
    printf("MMIO LINK OK (%d checks)\n", g_checks);
    return 0;
}
