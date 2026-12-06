/*
 * bil_mmio_link — see bil_mmio_link.h.
 *
 * SPDX-License-Identifier: GPL-2.0-or-later
 */
#include "bil_mmio_link.h"

#include <arpa/inet.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/types.h>
#include <unistd.h>
#include <stdlib.h>
#include <stdio.h>

#define OP_READ  1
#define OP_WRITE 2
#define OP_RESET 3
#define OP_BYE   4

#define OFF_IMG_FIFO     0x001cu
#define OFF_OUT_READ_IDX 0x0038u
#define OFF_OUT_DATA     0x003cu
#define OFF_CMD          0x0010u
#define MMIO_SIZE        0x10000u

static int xfer_all(int fd, void *p, size_t n, int sending)
{
    uint8_t *b = p;
    while (n) {
        ssize_t r = sending ? send(fd, b, n, MSG_NOSIGNAL) : recv(fd, b, n, 0);
        if (r <= 0) {
            return -1;
        }
        b += r;
        n -= (size_t)r;
    }
    return 0;
}

int bil_mmio_link_open(BilMmioLink *l, const char *spec)
{
    char host[128];
    const char *p = spec;
    const char *colon;
    struct sockaddr_in a;
    int one = 1;

    memset(l, 0, sizeof(*l));
    l->fd = -1;
    if (strncmp(p, "tcp:", 4) == 0) {
        p += 4;
    }
    colon = strrchr(p, ':');
    if (!colon || colon == p || (size_t)(colon - p) >= sizeof(host)) {
        return -1;
    }
    memcpy(host, p, (size_t)(colon - p));
    host[colon - p] = 0;
    memset(&a, 0, sizeof(a));
    a.sin_family = AF_INET;
    a.sin_port = htons((uint16_t)atoi(colon + 1));
    if (inet_pton(AF_INET, strcmp(host, "localhost") ? host : "127.0.0.1",
                  &a.sin_addr) != 1) {
        return -1;
    }
    l->fd = socket(AF_INET, SOCK_STREAM, 0);
    if (l->fd < 0) {
        return -1;
    }
    if (connect(l->fd, (struct sockaddr *)&a, sizeof(a)) != 0) {
        close(l->fd);
        l->fd = -1;
        return -1;
    }
    setsockopt(l->fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
    return 0;
}

static int rpc(BilMmioLink *l, uint8_t op, uint16_t addr, uint32_t data,
               uint32_t *rdata)
{
    uint8_t rq[8] = { op, 0, (uint8_t)addr, (uint8_t)(addr >> 8),
                      (uint8_t)data, (uint8_t)(data >> 8),
                      (uint8_t)(data >> 16), (uint8_t)(data >> 24) };
    uint8_t rs[8];

    if (l->fd < 0) {
        return BIL_LINK_IO;
    }
    if (xfer_all(l->fd, rq, 8, 1) || xfer_all(l->fd, rs, 8, 0)) {
        close(l->fd);
        l->fd = -1;
        return BIL_LINK_IO;
    }
    l->idle = rs[1];
    if (rdata) {
        *rdata = (uint32_t)rs[4] | ((uint32_t)rs[5] << 8) |
                 ((uint32_t)rs[6] << 16) | ((uint32_t)rs[7] << 24);
    }
    return rs[0];
}

void bil_mmio_link_close(BilMmioLink *l)
{
    if (l->fd >= 0) {
        uint8_t rq[8] = { OP_BYE, 0, 0, 0, 0, 0, 0, 0 };
        (void)xfer_all(l->fd, rq, 8, 1);
        close(l->fd);
        l->fd = -1;
    }
}

int bil_mmio_link_read32(BilMmioLink *l, uint16_t addr, uint32_t *out)
{
    return rpc(l, OP_READ, addr, 0, out);
}

int bil_mmio_link_write32(BilMmioLink *l, uint16_t addr, uint32_t val)
{
    return rpc(l, OP_WRITE, addr, val, NULL);
}

int bil_mmio_link_reset(BilMmioLink *l)
{
    l->out_cached = 0;
    return rpc(l, OP_RESET, 0, 0, NULL);
}

static uint8_t pop_out_byte(BilMmioLink *l)
{
    if (l->out_cached == 0) {
        uint32_t w = 0;
        if (bil_mmio_link_read32(l, OFF_OUT_DATA, &w) != BIL_LINK_OK) {
            return 0;
        }
        l->out_cache[0] = (uint8_t)w;
        l->out_cache[1] = (uint8_t)(w >> 8);
        l->out_cache[2] = (uint8_t)(w >> 16);
        l->out_cache[3] = (uint8_t)(w >> 24);
        l->out_cached = 4;
    }
    return l->out_cache[4 - l->out_cached--];
}

uint64_t bil_mmio_link_load(BilMmioLink *l, uint32_t addr, unsigned size)
{
    uint32_t w = 0;

    if (addr + size > MMIO_SIZE || (size != 1 && size != 2 && size != 4)) {
        return 0;
    }
    if (addr >= OFF_OUT_DATA && addr < OFF_OUT_DATA + 4 && (addr & 3) == 0 &&
        size != 2) {
        uint32_t v = 0;
        unsigned i;
        for (i = 0; i < size; i++) {
            v |= (uint32_t)pop_out_byte(l) << (8 * i);
        }
        return v;
    }
    if (size == 4 && (addr & 3) != 0) {
        return 0;
    }
    if (bil_mmio_link_read32(l, (uint16_t)(addr & ~3u), &w) != BIL_LINK_OK) {
        return 0;
    }
    if (size == 4) {
        return w;
    }
    return (w >> ((addr & 3) * 8)) & (size == 1 ? 0xffu : 0xffffu);
}

void bil_mmio_link_store(BilMmioLink *l, uint32_t addr, uint64_t val,
                         unsigned size)
{
    if (addr + size > MMIO_SIZE) {
        return;
    }
    if (addr == OFF_IMG_FIFO && size >= 1) {
        (void)bil_mmio_link_write32(l, OFF_IMG_FIFO, (uint32_t)(val & 0xff));
        return;
    }
    if (size != 4 || (addr & 3) != 0) {
        return; /* the C model ignores every other sub-word write */
    }
    if (addr == OFF_OUT_READ_IDX || addr == OFF_CMD) {
        l->out_cached = 0; /* stream position moves; drop the word cache */
    }
    (void)bil_mmio_link_write32(l, (uint16_t)addr, (uint32_t)val);
}
