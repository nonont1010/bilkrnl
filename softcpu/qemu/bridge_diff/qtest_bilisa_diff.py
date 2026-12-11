#!/usr/bin/env python3
"""QEMU `bil-bilisa` <-> Verilator BilISA RTL differential (qtest; no guest firmware).

  1. vectors  : bil-softcpu-rtl tb/bilisa_vectors (24 named + 256 corpus) driven as raw MMIO into
                `-device bil-bilisa` (C model) and `-device bil-bilisa,backend=...` (RTL); every
                read must be identical and the results must match the vector goldens.
  2. protocol : command precedence, BEGIN/COMMIT errors, LD_DATA drop, zeroize, debug windows;
                the two read transcripts must be identical.
  3. goldens  : the pinned bilkrnl fixtures (tests/bilisa), including XL_GFX, on the C model only
                (the RTL has no custom-0).
Without --server only 3 runs. Sim only: this is not a board claim.
"""
import argparse, hashlib, os, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from qtest_bridge_diff import QTest, load_vec  # noqa: E402

CTRL, STATUS, ERR, TARIFF, CAPS, ENTRY = 0x08, 0x0C, 0x10, 0x14, 0x18, 0x1C
MAXCYC_LO, MAXCYC_HI, MAX_OUT, MAX_PAGES, LD_DATA = 0x20, 0x24, 0x28, 0x2C, 0x30
BEGIN, COMMIT, RUN, ZEROIZE = 1, 2, 4, 8
IDLE, LOAD, LOADED, DONE, ERRST = 0, 2, 4, 7, 8
BUSY = (1, 3, 5, 6)  # CLEAR / COMMIT / RUN / DIGEST: only the RTL exposes these
RESULTS = (STATUS, ERR, 0x40, 0x44, 0x48, 0x4C, 0x50, 0x54, 0x58, 0x5C, 0x60, 0x64)


class Dev:
    def __init__(self, q):
        self.q = q

    def wr(self, off, val):
        self.q.wr(off, val & 0xffffffff)

    def rd(self, off):
        return self.q.rd(off, 4)

    def wait(self):
        """Poll past the RTL's transient states without recording the polls."""
        for _ in range(2_000_000):
            st = self.q.rd(STATUS, 4)
            self.q.log.pop()
            if st & 0xf not in BUSY:
                return st & 0xf
        raise RuntimeError("device stuck busy")

    def ctrl(self, v):
        self.wr(CTRL, v)
        return self.wait()

    def digest(self, off):
        return "".join("%08x" % self.rd(off + 4 * i) for i in range(8))

    def config(self, tariff, caps, entry, max_cycles, max_out, pages):
        for off, v in ((TARIFF, tariff), (CAPS, caps), (ENTRY, entry), (MAXCYC_LO, max_cycles),
                       (MAXCYC_HI, max_cycles >> 32), (MAX_OUT, max_out), (MAX_PAGES, pages)):
            self.wr(off, v)

    def load(self, code):
        for b in code:
            self.wr(LD_DATA, b)

    def results(self):
        return {off: self.rd(off) for off in RESULTS}

    def window(self, addr_reg, start, n):
        self.wr(addr_reg, start)
        return bytes(self.rd(addr_reg + 4) for _ in range(n))

    def regs(self):
        out = []
        for i in range(32):
            self.wr(0x100, i)
            out.append(self.rd(0x104))
        return out


def run_vector(d, v, full_state):
    code = bytes.fromhex(v["code"])
    pages = int(v["max_pages"])
    d.ctrl(ZEROIZE)
    d.config(int(v["tariff"]), int(v["caps"]), int(v["entry"]), int(v["max_cycles"]),
             int(v["max_out"]), pages)
    d.ctrl(BEGIN)
    d.load(code)
    res = {"code_digest": None}
    if d.ctrl(COMMIT) == LOADED:
        res["code_digest"] = d.digest(0x80)
        d.ctrl(RUN)
    r = d.results()
    res.update(exit_tag=r[0x40], fault_code=r[0x44], cycles=r[0x4C] | (r[0x50] << 32),
               out_digest=d.digest(0xA0), artifact_digest=d.digest(0xC0))
    regs = d.regs()
    d.window(0x110, 0, min(r[0x60], 64) + 2)
    mem = d.window(0x108, 0, pages * 4096 if full_state else 64)
    if full_state:
        blob = b"".join(x.to_bytes(4, "little") for x in regs) + r[0x64].to_bytes(4, "little")
        res["state_digest"] = hashlib.sha256(blob + hashlib.sha256(mem).digest()).hexdigest()
    d.ctrl(ZEROIZE)
    d.results()
    d.digest(0xC0)
    d.regs()
    d.window(0x108, 0, 64)
    d.window(0x110, 0, 8)
    return res


def check_expect(tag, side, got, v, keys):
    fails = n = 0
    for k in keys:
        if k not in v or k not in got:
            continue
        want = v[k] if k.endswith("digest") else int(v[k])
        n += 1
        if got[k] != want:
            print("FAIL %s: %s %s = %s want %s" % (tag, side, k, got[k], want))
            fails += 1
    return fails, n


KEYS = ("exit_tag", "fault_code", "cycles", "code_digest", "out_digest", "artifact_digest",
        "state_digest")


def compare(tag, a, b):
    if a == b:
        return 0
    for i, (x, y) in enumerate(zip(a, b)):
        if x != y:
            print("FAIL %s: transcript diverges at #%d local=%s rtl=%s" % (tag, i, x, y))
            return 1
    print("FAIL %s: transcript length %d vs %d" % (tag, len(a), len(b)))
    return 1


def protocol(d):
    """State-machine edges. Everything read here is compared local vs RTL."""
    halt = (0x00100073).to_bytes(4, "little")

    def snap():
        d.results()
        for off in (TARIFF, CAPS, ENTRY, MAXCYC_LO, MAXCYC_HI, MAX_OUT, MAX_PAGES):
            d.rd(off)

    d.rd(0x00), d.rd(0x04), d.rd(0xF0)
    d.ctrl(ZEROIZE), snap()
    d.wr(LD_DATA, 0x13), snap()                       # LD outside LOAD: sticky drop
    d.ctrl(RUN), d.ctrl(COMMIT), snap()               # ignored in IDLE
    for tariff, pages, out in ((0, 1, 8), (3, 1, 8), (1, 0, 8), (1, 257, 8), (1, 32, 8),
                               (1, 1, 4097), (0x10001, 1, 8)):
        d.config(tariff, 2, 0, 64, out, pages)
        d.ctrl(BEGIN), snap()
        d.wr(LD_DATA, 1), snap()
        d.ctrl(RUN), snap()
    for entry, caps, code in ((4, 2, halt), (2, 2, halt * 2), (0, 3, halt),
                              (0, 2, halt * 1025), (2, 2, b"")):
        d.config(1, caps, entry, 64, 8, 1)
        d.ctrl(BEGIN), snap()
        d.load(code)
        d.ctrl(COMMIT), snap(), d.digest(0x80)
        d.ctrl(RUN), snap()
    d.config(1, 2, 0, 64, 8, 1)                        # empty image runs
    d.ctrl(BEGIN), d.ctrl(COMMIT), d.digest(0x80), d.ctrl(RUN), snap(), d.digest(0xC0)
    d.ctrl(BEGIN), d.load(halt)
    d.ctrl(BEGIN | ZEROIZE | COMMIT | RUN), snap()    # begin wins
    d.load(halt)
    d.ctrl(ZEROIZE | COMMIT), snap()                  # zeroize beats commit
    d.ctrl(BEGIN), d.load(halt)
    d.ctrl(COMMIT | RUN), snap()                      # commit only
    d.wr(LD_DATA, 7), snap()
    d.config(2, 0, 0, 64, 8, 1)                        # CSR writes after BEGIN do not apply
    snap()
    d.ctrl(RUN), snap(), d.digest(0xC0)
    d.ctrl(RUN), snap(), d.digest(0xC0)                # no second run from DONE
    d.window(0x108, 0, 8), d.window(0x110, 0, 4)
    d.ctrl(BEGIN), snap(), d.digest(0xC0)              # caps 0: faults at the first retire
    d.load(halt), d.ctrl(COMMIT), d.ctrl(RUN), snap(), d.digest(0xC0)
    d.ctrl(ZEROIZE), snap(), d.digest(0x80)


def goldens(qemu, fixtures):
    """Pinned bilkrnl fixtures on the C model alone."""
    golden = os.path.join(fixtures, "..", "golden")
    fails = checks = count = 0
    q = QTest(qemu, ["-device", "bil-bilisa"])
    d = Dev(q)
    try:
        for manifest in ("manifest.txt", "manifest_gfx.txt", "manifest_multipage.txt"):
            for line in open(os.path.join(fixtures, manifest)):
                if line.startswith("#") or not line.strip():
                    continue
                name, caps, cyc, out, pages, tag_, fault, cycles, state = line.split()
                v = {"code": open(os.path.join(fixtures, name + ".bin"), "rb").read().hex(),
                     "tariff": 1, "caps": caps, "entry": 0, "max_cycles": cyc, "max_out": out,
                     "max_pages": pages, "exit_tag": tag_, "fault_code": fault, "cycles": cycles,
                     "state_digest": state}
                for k in ("code_digest", "out_digest", "artifact_digest"):
                    v[k] = open(os.path.join(golden, name + "." + k)).read().strip()
                f, n = check_expect(name, "local", run_vector(d, v, True), v, KEYS)
                fails, checks, count = fails + f, checks + n, count + 1
                q.log.clear()
    finally:
        q.close()
    return fails, checks, count


def rtl_vectors(vectors):
    for fn in sorted(os.listdir(vectors)):
        if fn.endswith(".vec"):
            yield load_vec(os.path.join(vectors, fn)), True
    n = 0
    for line in open(os.path.join(vectors, "corpus.txt")):
        if line.startswith("#") or not line.strip():
            continue
        f = line.split()
        yield {"name": "corpus_%d" % n, "tariff": 1, "caps": f[0], "max_cycles": f[1],
               "max_out": f[2], "max_pages": f[3], "entry": 0, "exit_tag": f[4],
               "fault_code": f[5], "cycles": f[6], "artifact_digest": f[7],
               "code": f[9] if len(f) > 9 else ""}, False
        n += 1


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--qemu", required=True)
    ap.add_argument("--fixtures", required=True, help="bilkrnl tests/bilisa/fixtures")
    ap.add_argument("--server", help="Verilator Vtb_bilisa_wb_top (make -C sim bilisa-mmio-server)")
    ap.add_argument("--vectors", help="bil-softcpu-rtl tb/bilisa_vectors")
    ap.add_argument("--inject", action="store_true", help="negative control: corrupt RTL reads")
    a = ap.parse_args()

    fails, checks, ngold = goldens(a.qemu, a.fixtures)
    print("goldens: %d fixtures, %d checks, %d failed (C model only)" % (ngold, checks, fails))
    if not a.server:
        print("BILISA QEMU %s (no RTL server: NO DIFFERENTIAL CLAIM)" % ("FAILED" if fails else "OK"))
        return 1 if fails else 0

    srv = subprocess.Popen([a.server], stdout=subprocess.PIPE, text=True)
    nvec = 0
    qs = []
    try:
        port = srv.stdout.readline().split()[1]
        # One QEMU each for all cases: exercises reuse across ZEROIZE too.
        qs.append(QTest(a.qemu, ["-device", "bil-bilisa"]))
        qs.append(QTest(a.qemu, ["-device", "bil-bilisa,backend=127.0.0.1:" + port]))
        local, rtl = Dev(qs[0]), Dev(qs[1])
        if a.inject:
            good = qs[1].rd

            def bad(off, size):
                v = good(off, size)
                if off == 0xC0:
                    qs[1].log[-1] = ("r", off, size, v ^ 1)
                    return v ^ 1
                return v
            qs[1].rd = bad

        def both(tag, fn):
            qs[0].log.clear(), qs[1].log.clear()
            rl, rr = fn(local), fn(rtl)
            return compare(tag, qs[0].log, qs[1].log), rl, rr, len(qs[0].log)

        f, _, _, n = both("protocol", protocol)
        fails, checks = fails + f, checks + 1
        print("protocol: %d accesses, %s" % (n, "FAIL" if f else "identical"))
        for v, full in rtl_vectors(a.vectors):
            f, rl, rr, _ = both(v["name"], lambda d: run_vector(d, v, full))
            fails, checks, nvec = fails + f, checks + 1, nvec + 1
            for side, got in (("local", rl), ("rtl", rr)):
                f, n = check_expect(v["name"], side, got, v, KEYS)
                fails, checks = fails + f, checks + n
            if fails > 20:
                break
    finally:
        for q in qs:
            q.close()
        srv.kill()
    if fails:
        print("BILISA BRIDGE DIFF FAILED (%d of %d checks, %d vectors run)" % (fails, checks, nvec))
        return 1
    print("BILISA BRIDGE DIFF OK (%d checks, %d vectors, QEMU C model == QEMU+Verilator)"
          % (checks, nvec))
    return 0


if __name__ == "__main__":
    sys.exit(main())
