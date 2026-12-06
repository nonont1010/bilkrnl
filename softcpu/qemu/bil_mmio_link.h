/*
 * bil_mmio_link — word-MMIO client for the QEMU <-> board/Verilator bridge.
 *
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Speaks the 8-byte request/response protocol of the Verilator server
 * (bil-softcpu-rtl tb/mmio_server_main.cpp; `make -C sim mmio-server`). The same
 * protocol is the target of a LiteX `litex_server` shim for a real board. Plain
 * libc + POSIX sockets, no QEMU headers, so the host test links it standalone.
 *
 * Request : u8 op | u8 rsvd | u16 addr | u32 data   (LE)  op 1 READ, 2 WRITE, 3 RESET, 4 BYE
 * Response: u8 status | u8 idle | u16 rsvd | u32 data (LE) status 0 OK, 1 BUS_ERR, 2 BAD_REQ
 */
#ifndef BIL_MMIO_LINK_H
#define BIL_MMIO_LINK_H

#include <stdint.h>

#define BIL_LINK_OK      0
#define BIL_LINK_BUS_ERR 1
#define BIL_LINK_BAD_REQ 2
#define BIL_LINK_IO     (-1) /* transport failure; link is closed */

typedef struct BilMmioLink {
    int fd;
    uint8_t idle;        /* core idle bit from the last response */
    uint8_t out_cache[4];
    uint8_t out_cached;  /* bytes still unread in out_cache (OUT_DATA stream) */
} BilMmioLink;

/* "host:port" or "tcp:host:port" (IPv4). Returns 0 or -1. */
int bil_mmio_link_open(BilMmioLink *l, const char *spec);
void bil_mmio_link_close(BilMmioLink *l); /* sends BYE */

/* Word ops at a 4-aligned byte offset. Return a BIL_LINK_* status. */
int bil_mmio_link_read32(BilMmioLink *l, uint16_t addr, uint32_t *out);
int bil_mmio_link_write32(BilMmioLink *l, uint16_t addr, uint32_t val);
int bil_mmio_link_reset(BilMmioLink *l);

/*
 * Guest-visible access of 1/2/4 bytes at any offset, with the C model's semantics
 * (bil-softcpu.c): OUT_DATA is a byte stream (a 4-byte read == 4 pops, a 1-byte read == 1 pop,
 * refilled one device word at a time); other sub-word reads extract from the aligned word;
 * the only sub-word write accepted is a byte to IMG_FIFO. Bus errors read as 0 / drop writes.
 */
uint64_t bil_mmio_link_load(BilMmioLink *l, uint32_t addr, unsigned size);
void bil_mmio_link_store(BilMmioLink *l, uint32_t addr, uint64_t val, unsigned size);

#endif
