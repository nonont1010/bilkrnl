/*
 * bil-bilisa — SysBus MMIO BilISA `bilisa/2` device for bilkrnl.
 *
 * SPDX-License-Identifier: GPL-2.0-or-later
 *
 * Register map and command rules mirror the RTL host bridge (bil-softcpu-rtl
 * rtl/bil_bilisa_req_bridge.sv + bil_bilisa_top.sv, docs/bilisa-host-bridge.md),
 * so one guest driver runs on this device, the Verilator sim and a board.
 * Execution is the C body bil_bilisa.c. Commands complete synchronously: the
 * transient states CLEAR/COMMIT/RUN/DIGEST are never visible here.
 *
 * 32-bit aligned accesses only (the RTL rejects partial writes). No IRQ line:
 * poll STATUS.
 */
#include "qemu/osdep.h"
#include "hw/qdev-properties.h"
#include "hw/sysbus.h"
#include "qemu/module.h"
#include "qapi/error.h"
#include "hw/misc/bil_bilisa_dev.h"

#include "bil_bilisa.h"
#include "bil_mmio_link.h"
#include "sha256.h"

#define BILISA_MMIO_SIZE 0x10000u
#define BILISA_MAGIC 0x42494C32u /* "BIL2" */

enum {
    R_MAGIC = 0x000, R_VERSION = 0x004, R_CTRL = 0x008, R_STATUS = 0x00C,
    R_ERR = 0x010, R_TARIFF = 0x014, R_CAPS = 0x018, R_ENTRY = 0x01C,
    R_MAXCYC_LO = 0x020, R_MAXCYC_HI = 0x024, R_MAX_OUT = 0x028,
    R_MAX_PAGES = 0x02C, R_LD_DATA = 0x030, R_EXIT_KIND = 0x040,
    R_FAULT = 0x044, R_FPAYLOAD = 0x048, R_CYC_LO = 0x04C, R_CYC_HI = 0x050,
    R_MEM_HW = 0x054, R_CAPS_EXIT = 0x058, R_TARIFF_O = 0x05C,
    R_OUT_LEN = 0x060, R_PC = 0x064, R_CODE_DIG = 0x080, R_OUT_DIG = 0x0A0,
    R_ART_DIG = 0x0C0, R_DBG_REG_SEL = 0x100, R_DBG_REG_DATA = 0x104,
    R_DBG_MEM_ADDR = 0x108, R_DBG_MEM_DATA = 0x10C, R_DBG_OUT_ADDR = 0x110,
    R_DBG_OUT_DATA = 0x114,
};

#define CTRL_BEGIN 1u
#define CTRL_COMMIT 2u
#define CTRL_RUN 4u
#define CTRL_ZEROIZE 8u

enum { ST_IDLE = 0, ST_LOAD = 2, ST_LOADED = 4, ST_DONE = 7, ST_ERR = 8 };

#define ERR_ENTRY 2u
#define ERR_MEM 3u
#define ERR_LIMITS 0x100u
#define ERR_CAPS 0x101u
#define ERR_TARIFF 0x102u

struct BilBilisaState {
    SysBusDevice parent_obj;
    MemoryRegion mmio;

    /* Properties: same meaning as the RTL build parameters. */
    uint16_t max_pages;
    uint32_t out_depth;
    char *backend; /* "host:port": forward MMIO to a Verilator/board server */
    BilMmioLink link;
    int link_live;

    /* Host CSRs (persist across begin/zeroize). */
    uint16_t cfg_tariff;
    uint8_t cfg_caps;
    uint32_t cfg_entry;
    uint64_t cfg_max_cycles;
    uint32_t cfg_max_out;
    uint16_t cfg_max_pages;
    uint32_t dbg_reg_sel, dbg_mem_addr, dbg_out_addr;

    /* Device state, latched at BEGIN. */
    uint32_t state;
    uint16_t err;
    uint16_t tariff;
    uint8_t caps;
    uint32_t entry;
    uint32_t mem_limit; /* max_pages * page at BEGIN */
    uint8_t *staging;   /* image bytes, max_pages * page */
    uint32_t ld_count;
    int ld_drop;
    int zero_verified;

    BilIsaVm vm;
    int vm_live;
    BilIsaResult res;
    uint8_t art_digest[32];
};

static uint32_t dev_mem_bytes(const BilBilisaState *s)
{
    return (uint32_t)s->max_pages * BIL_PAGE_SIZE;
}

/* Drop the run: scrub the VM and the staged image, clear every result register. */
static void scrub(BilBilisaState *s)
{
    int clean = 1;
    uint32_t i;

    if (s->vm_live) {
        bil_bilisa_zeroize(&s->vm);
        clean = bil_bilisa_residue_clear(&s->vm);
        bil_bilisa_free(&s->vm);
        s->vm_live = 0;
    }
    if (s->res.out) {
        memset(s->res.out, 0, s->res.out_len);
    }
    bil_bilisa_result_free(&s->res);
    memset(s->art_digest, 0, sizeof(s->art_digest));
    if (s->staging) {
        memset(s->staging, 0, dev_mem_bytes(s));
        for (i = 0; i < dev_mem_bytes(s); i++) {
            clean &= s->staging[i] == 0;
        }
    }
    s->ld_count = 0;
    s->zero_verified = clean;
}

static void cmd_begin(BilBilisaState *s)
{
    uint16_t err = 0;

    scrub(s);
    s->zero_verified = 0;
    s->tariff = s->cfg_tariff;
    s->caps = s->cfg_caps;
    s->entry = s->cfg_entry;
    s->mem_limit = (uint32_t)s->cfg_max_pages * BIL_PAGE_SIZE;

    if (s->cfg_tariff != BILISA_TARIFF_FLAT1 &&
        s->cfg_tariff != BILISA_TARIFF_XL_PULSE) {
        err = ERR_TARIFF;
    } else if (s->cfg_max_pages == 0 || s->cfg_max_pages > 256) {
        err = ERR_MEM;
    } else if (s->cfg_max_pages > s->max_pages ||
               s->cfg_max_out > s->out_depth) {
        err = ERR_LIMITS;
    }
    s->err = err;
    s->state = err ? ST_ERR : ST_LOAD;
}

static void cmd_zeroize(BilBilisaState *s)
{
    scrub(s);
    s->err = 0;
    s->caps = 0;
    s->entry = 0;
    s->state = ST_IDLE;
}

static void cmd_commit(BilBilisaState *s)
{
    BilBudget budget;
    uint16_t err = 0;

    if (s->ld_count != 0 && s->entry >= s->ld_count) {
        err = ERR_ENTRY;
    } else if (s->ld_count > s->mem_limit) {
        err = ERR_MEM;
    } else if (s->entry & 3u) {
        err = ERR_ENTRY;
    } else if (s->caps > BIL_CAP_IO_OUT_BOUNDED) {
        err = ERR_CAPS;
    }
    if (!err) {
        budget.max_cycles = s->cfg_max_cycles;
        budget.max_out_bytes = s->cfg_max_out;
        budget.max_mem_pages = (uint16_t)(s->mem_limit / BIL_PAGE_SIZE);
        if (bil_bilisa_init_tariff(&s->vm, s->staging, s->ld_count, s->entry,
                                   budget, s->caps, (uint8_t)s->tariff) != 0) {
            err = ERR_MEM; /* allocation failure: the checks above passed */
        } else {
            s->vm_live = 1;
        }
    }
    s->err = err;
    s->state = err ? ST_ERR : ST_LOADED;
}

static void cmd_run(BilBilisaState *s)
{
    bil_bilisa_run(&s->vm, &s->res);
    bil_bilisa_artifact_digest(&s->res, s->art_digest);
    s->state = ST_DONE;
}

/* One CTRL write. Precedence as in bil_bilisa_top: begin > zeroize > commit/run. */
static void write_ctrl(BilBilisaState *s, uint32_t v)
{
    if (v & (CTRL_BEGIN | CTRL_ZEROIZE)) {
        s->ld_drop = 0;
    }
    if (v & CTRL_BEGIN) {
        cmd_begin(s);
    } else if (v & CTRL_ZEROIZE) {
        cmd_zeroize(s);
    } else if ((v & CTRL_COMMIT) && s->state == ST_LOAD) {
        cmd_commit(s);
    } else if ((v & CTRL_RUN) && s->state == ST_LOADED) {
        cmd_run(s);
    }
}

/* Digest word i, big-endian: byte 0 of the digest is bits 31:24 of word 0. */
static uint32_t dig_word(const uint8_t *d, uint32_t i)
{
    return ((uint32_t)d[4 * i] << 24) | ((uint32_t)d[4 * i + 1] << 16) |
           ((uint32_t)d[4 * i + 2] << 8) | d[4 * i + 3];
}

static uint8_t dbg_mem_byte(const BilBilisaState *s, uint32_t addr)
{
    addr %= dev_mem_bytes(s);
    if (s->vm_live) {
        return addr < s->vm.mem_bytes ? s->vm.mem[addr] : 0;
    }
    return s->staging[addr];
}

static uint32_t read_reg(BilBilisaState *s, uint32_t addr)
{
    int done = s->state == ST_DONE;
    uint32_t v = 0;

    switch (addr) {
    case R_MAGIC:
        return BILISA_MAGIC;
    case R_VERSION:
        return 1;
    case R_STATUS:
        return s->state | ((uint32_t)done << 5) |
               ((uint32_t)s->zero_verified << 6) |
               ((uint32_t)(s->state == ST_LOAD) << 7) |
               ((uint32_t)s->ld_drop << 8) | ((uint32_t)(s->err != 0) << 9);
    case R_ERR:
        return s->err;
    case R_TARIFF:
        return s->cfg_tariff;
    case R_CAPS:
        return s->cfg_caps;
    case R_ENTRY:
        return s->cfg_entry;
    case R_MAXCYC_LO:
        return (uint32_t)s->cfg_max_cycles;
    case R_MAXCYC_HI:
        return (uint32_t)(s->cfg_max_cycles >> 32);
    case R_MAX_OUT:
        return s->cfg_max_out;
    case R_MAX_PAGES:
        return s->cfg_max_pages;
    case R_EXIT_KIND:
        return done ? s->res.exit_kind : 0;
    case R_FAULT:
        return done && s->res.exit_kind == BIL_EXIT_FAULT ? s->res.fault_kind : 0;
    case R_FPAYLOAD:
        return done ? s->res.fault_payload : 0;
    case R_CYC_LO:
        return done ? (uint32_t)s->res.cycles : 0;
    case R_CYC_HI:
        return done ? (uint32_t)(s->res.cycles >> 32) : 0;
    case R_MEM_HW:
        return done ? s->res.mem_high_water : 0;
    case R_CAPS_EXIT: /* the RTL shows the live capability */
        return done ? s->res.caps_at_exit : s->caps;
    case R_TARIFF_O:
        return s->tariff;
    case R_OUT_LEN:
        return done ? s->res.out_len : 0;
    case R_PC:
        return s->vm_live ? s->vm.pc : s->entry;
    case R_DBG_REG_SEL:
        return s->dbg_reg_sel;
    case R_DBG_REG_DATA:
        return s->vm_live ? s->vm.x[s->dbg_reg_sel] : 0;
    case R_DBG_MEM_ADDR:
        return s->dbg_mem_addr;
    case R_DBG_MEM_DATA:
        return dbg_mem_byte(s, s->dbg_mem_addr++);
    case R_DBG_OUT_ADDR:
        return s->dbg_out_addr;
    case R_DBG_OUT_DATA: {
        uint32_t i = s->dbg_out_addr++ % s->out_depth;
        return done && i < s->res.out_len ? s->res.out[i] : 0;
    }
    default:
        break;
    }
    if (addr >= R_CODE_DIG && addr < R_CODE_DIG + 32) {
        if (s->vm_live) {
            v = dig_word(s->vm.code_digest, (addr - R_CODE_DIG) / 4);
        }
    } else if (addr >= R_OUT_DIG && addr < R_OUT_DIG + 32) {
        if (done) {
            v = dig_word(s->res.out_digest, (addr - R_OUT_DIG) / 4);
        }
    } else if (addr >= R_ART_DIG && addr < R_ART_DIG + 32) {
        v = dig_word(s->art_digest, (addr - R_ART_DIG) / 4);
    }
    return v;
}

static uint64_t bil_bilisa_read(void *opaque, hwaddr addr, unsigned size)
{
    BilBilisaState *s = opaque;

    if (s->link_live) {
        uint32_t v = 0;
        if (bil_mmio_link_read32(&s->link, (uint16_t)addr, &v) != BIL_LINK_OK) {
            return 0;
        }
        return v;
    }
    return read_reg(s, (uint32_t)addr);
}

static void bil_bilisa_write(void *opaque, hwaddr addr, uint64_t value,
                             unsigned size)
{
    BilBilisaState *s = opaque;
    uint32_t v = (uint32_t)value;

    if (s->link_live) {
        (void)bil_mmio_link_write32(&s->link, (uint16_t)addr, v);
        return;
    }
    switch (addr) {
    case R_CTRL:
        write_ctrl(s, v);
        break;
    case R_TARIFF:
        s->cfg_tariff = (uint16_t)v;
        break;
    case R_CAPS:
        s->cfg_caps = (uint8_t)v;
        break;
    case R_ENTRY:
        s->cfg_entry = v;
        break;
    case R_MAXCYC_LO:
        s->cfg_max_cycles = (s->cfg_max_cycles & ~0xffffffffull) | v;
        break;
    case R_MAXCYC_HI:
        s->cfg_max_cycles = (s->cfg_max_cycles & 0xffffffffull) |
                            ((uint64_t)v << 32);
        break;
    case R_MAX_OUT:
        s->cfg_max_out = v;
        break;
    case R_MAX_PAGES:
        s->cfg_max_pages = (uint16_t)v;
        break;
    case R_LD_DATA:
        if (s->state != ST_LOAD) {
            s->ld_drop = 1;
            break;
        }
        /* Bytes past the limit are counted (COMMIT rejects) but not stored. */
        if (s->ld_count < s->mem_limit) {
            s->staging[s->ld_count] = (uint8_t)v;
        }
        if (s->ld_count != UINT32_MAX) {
            s->ld_count++;
        }
        break;
    case R_DBG_REG_SEL:
        s->dbg_reg_sel = v & 31u;
        break;
    case R_DBG_MEM_ADDR:
        s->dbg_mem_addr = v;
        break;
    case R_DBG_OUT_ADDR:
        s->dbg_out_addr = v;
        break;
    default:
        break;
    }
}

static const MemoryRegionOps bil_bilisa_ops = {
    .read = bil_bilisa_read,
    .write = bil_bilisa_write,
    .endianness = DEVICE_LITTLE_ENDIAN,
    .valid = { .min_access_size = 4, .max_access_size = 4 },
    .impl = { .min_access_size = 4, .max_access_size = 4 },
};

static void bil_bilisa_realize(DeviceState *dev, Error **errp)
{
    BilBilisaState *s = BIL_BILISA(dev);

    if (s->max_pages == 0 || s->max_pages > 256 || !is_power_of_2(s->max_pages)) {
        error_setg(errp, "bil-bilisa.max-pages must be a power of two in 1..256");
        return;
    }
    if (s->out_depth < 4 || s->out_depth > BIL_MAX_LINEAR_BYTES ||
        !is_power_of_2(s->out_depth)) {
        error_setg(errp, "bil-bilisa.out-depth must be a power of two in 4..%u",
                   BIL_MAX_LINEAR_BYTES);
        return;
    }

    if (s->backend && s->backend[0]) {
        uint32_t magic = 0;
        if (bil_mmio_link_open(&s->link, s->backend) != 0) {
            error_setg(errp, "bil-bilisa.backend: cannot connect to '%s'",
                       s->backend);
            return;
        }
        if (bil_mmio_link_read32(&s->link, R_MAGIC, &magic) != BIL_LINK_OK ||
            magic != BILISA_MAGIC) {
            error_setg(errp, "bil-bilisa.backend: '%s' is not a BilISA device "
                       "(MAGIC 0x%08x)", s->backend, magic);
            bil_mmio_link_close(&s->link);
            return;
        }
        s->link_live = 1;
    }
    s->staging = g_malloc0(dev_mem_bytes(s));

    memory_region_init_io(&s->mmio, OBJECT(s), &bil_bilisa_ops, s,
                          TYPE_BIL_BILISA, BILISA_MMIO_SIZE);
    sysbus_init_mmio(SYS_BUS_DEVICE(s), &s->mmio);
}

static void bil_bilisa_reset_hold(Object *obj, ResetType type)
{
    BilBilisaState *s = BIL_BILISA(obj);
    (void)type;

    if (s->link_live) {
        bil_mmio_link_reset(&s->link);
        return;
    }
    cmd_zeroize(s);
    s->zero_verified = 0;
    s->ld_drop = 0;
    s->tariff = s->cfg_tariff = BILISA_TARIFF_FLAT1;
    s->cfg_caps = 0;
    s->cfg_entry = 0;
    s->cfg_max_cycles = 0;
    s->cfg_max_out = 0;
    s->cfg_max_pages = 0;
    s->dbg_reg_sel = s->dbg_mem_addr = s->dbg_out_addr = 0;
}

static void bil_bilisa_finalize(Object *obj)
{
    BilBilisaState *s = BIL_BILISA(obj);

    if (s->link_live) {
        bil_mmio_link_close(&s->link);
        s->link_live = 0;
    }
    if (s->vm_live) {
        bil_bilisa_free(&s->vm);
    }
    bil_bilisa_result_free(&s->res);
    g_free(s->staging);
    g_free(s->backend);
}

static const Property bil_bilisa_props[] = {
    DEFINE_PROP_UINT16("max-pages", BilBilisaState, max_pages, 16),
    DEFINE_PROP_UINT32("out-depth", BilBilisaState, out_depth, 4096),
    DEFINE_PROP_STRING("backend", BilBilisaState, backend),
};

static void bil_bilisa_class_init(ObjectClass *oc, const void *data)
{
    DeviceClass *dc = DEVICE_CLASS(oc);
    ResettableClass *rc = RESETTABLE_CLASS(oc);
    (void)data;

    device_class_set_props(dc, bil_bilisa_props);
    dc->realize = bil_bilisa_realize;
    dc->desc = "bilkrnl BilISA (bilisa/2) MMIO device";
    dc->user_creatable = true;
    rc->phases.hold = bil_bilisa_reset_hold;
}

static const TypeInfo bil_bilisa_info = {
    .name = TYPE_BIL_BILISA,
    .parent = TYPE_SYS_BUS_DEVICE,
    .instance_size = sizeof(BilBilisaState),
    .instance_finalize = bil_bilisa_finalize,
    .class_init = bil_bilisa_class_init,
};

static void bil_bilisa_register_types(void)
{
    type_register_static(&bil_bilisa_info);
}

type_init(bil_bilisa_register_types)
