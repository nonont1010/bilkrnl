#!/usr/bin/env python3
"""QEMU <-> Verilator bridge differential (qtest; no guest firmware).

Drives the SoftISA PARITY vectors (bil-softcpu-rtl tb/vectors/*.vec) as raw MMIO through two
QEMU `bil-softcpu` instances on `-machine virt`:
  local   : the built-in C SoftISA model            (-device bil-softcpu)
  bridge  : the same device, MMIO forwarded over TCP to the Verilator RTL server
            (-device bil-softcpu,backend=127.0.0.1:PORT)
Every read is recorded; the two transcripts must be identical AND the bridge results must match
the vector goldens (exit/fault/cycles/mem_hw/caps/out/code+out digests). Sub-word guest accesses
(byte IMG_FIFO stores, byte/word OUT_DATA pops, byte digest reads) are part of the script.
Sim only: this is not a board claim.
"""
import argparse, hashlib, os, subprocess, sys, tempfile

BASE = 0x0C000000  # QEMU virt platform-bus window; device is the only dynamic sysbus device


class QTest:
    def __init__(self, qemu, extra):
        self.p = subprocess.Popen(
            [qemu, "-machine", "virt", "-accel", "qtest", "-qtest", "stdio", "-display", "none",
             "-serial", "none", "-monitor", "none"] + extra,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, bufsize=1)
        self.log = []

    def cmd(self, line):
        self.p.stdin.write(line + "\n"); self.p.stdin.flush()
        while True:
            r = self.p.stdout.readline()
            if not r:
                raise RuntimeError("qemu exited")
            if r.startswith("OK") or r.startswith("FAIL"):
                return r.split()
            # async lines (IRQ etc.) are ignored

    def rd(self, off, size):
        v = int(self.cmd("read%s 0x%x" % ({1: "b", 2: "w", 4: "l"}[size], BASE + off))[1], 16)
        self.log.append(("r", off, size, v))
        return v

    def wr(self, off, val, size=4):
        self.cmd("write%s 0x%x 0x%x" % ({1: "b", 2: "w", 4: "l"}[size], BASE + off, val))
        self.log.append(("w", off, size, val))

    def close(self):
        self.p.terminate()  # qtest has no clean quit; all state is checked before this
        try:
            self.p.wait(timeout=5)
        except Exception:
            self.p.kill()


def load_vec(path):
    kv = {}
    for line in open(path):
        if line.startswith("#") or "=" not in line:
            continue
        k, v = line.rstrip("\n").split("=", 1); kv[k] = v
    return kv


def scenario(q, kv, step):
    img = bytes.fromhex(kv["image"])
    q.wr(0x10, 1)                                  # BEGIN_LOAD
    q.rd(0x0C, 4)
    q.wr(0x18, len(img))
    for b in img:
        q.wr(0x1C, b, 1)                           # byte stores into IMG_FIFO
    q.wr(0x10, 2)                                  # COMMIT
    q.rd(0x14, 4); q.rd(0x0C, 4)
    if step:
        n = 0
        while True:
            q.wr(0x10, 3); n += 1
            st = q.rd(0x0C, 4)
            if st in (4, 5) or n > 5000:
                break
    else:
        q.wr(0x10, 4)                              # RUN
    res = {"status": q.rd(0x0C, 4), "exit": q.rd(0x20, 4), "fault": q.rd(0x24, 4)}
    res["cycles"] = q.rd(0x28, 4) | (q.rd(0x2C, 4) << 32)
    res["mem_hw"] = q.rd(0x30, 2)
    res["caps"] = q.rd(0x32, 1)
    olen = q.rd(0x34, 4)
    q.wr(0x38, 0)
    out = bytearray(); i = 0
    while i < olen:
        if i % 3 == 2 and i + 4 <= olen:
            out += q.rd(0x3C, 4).to_bytes(4, "little"); i += 4
        else:
            out.append(q.rd(0x3C, 1)); i += 1
    res["out"] = bytes(out)
    res["out_idx"] = q.rd(0x38, 4)
    cd = bytearray(); od = bytearray()
    for i in range(0, 32, 4):
        cd += q.rd(0x40 + i, 4).to_bytes(4, "little")
        od += q.rd(0x60 + i, 4).to_bytes(4, "little")
    res["code_d"], res["out_d"] = bytes(cd), bytes(od)
    q.rd(0x40, 1); q.rd(0x61, 1); q.rd(0x43, 1)    # byte digest reads
    q.wr(0x10, 5)                                  # ZEROIZE
    q.rd(0x0C, 4); q.rd(0x80, 4)
    res["steps"] = n if step else None
    return res


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--qemu", required=True)
    ap.add_argument("--server", required=True, help="Verilator Vtb_wb_top (make -C sim mmio-server)")
    ap.add_argument("--vectors", required=True)
    ap.add_argument("--step-max", type=int, default=300, help="also STEP-drive vectors up to N cycles")
    ap.add_argument("--litex-python", help="python with litex; route the backend through the real LiteX stack: "
                    "QEMU -> bil_mmio_link -> tools/litex_mmio_shim.py -> RemoteClient -> litex RemoteServer "
                    "(tools/litex_server_sim.py) -> Verilator. Needs --litex-tools DIR (bil-softcpu-rtl/tools)")
    ap.add_argument("--litex-tools")
    ap.add_argument("--inject", action="store_true", help="negative control: corrupt bridge digest reads")
    a = ap.parse_args()

    srv = subprocess.Popen([a.server], stdout=subprocess.PIPE, text=True)
    port = srv.stdout.readline().split()[1]
    procs = [srv]
    if a.litex_python:
        def spawn(argv, key):
            pr = subprocess.Popen(argv, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
            procs.append(pr)
            for line in pr.stdout:
                if line.startswith(key):
                    return line.split()[1]
            raise SystemExit("litex chain: %s did not report %s" % (argv[1], key))
        lport = spawn([a.litex_python, os.path.join(a.litex_tools, "litex_server_sim.py"),
                       "--mmio", "127.0.0.1:" + port], "LITEX_PORT")
        port = spawn([a.litex_python, os.path.join(a.litex_tools, "litex_mmio_shim.py"),
                      "--litex", "127.0.0.1:" + lport], "PORT")
    fails = checks = 0
    names = sorted(f for f in os.listdir(a.vectors) if f.endswith(".vec"))
    try:
        for fn in names:
            kv = load_vec(os.path.join(a.vectors, fn))
            for step in (False, True):
                if step and int(kv["cycles"]) > a.step_max:
                    continue
                tag = "%s/%s" % (kv["name"], "step" if step else "run")
                ql = QTest(a.qemu, ["-device", "bil-softcpu"])
                qb = QTest(a.qemu, ["-device", "bil-softcpu,backend=127.0.0.1:" + port])
                try:
                    rl, rb = scenario(ql, kv, step), scenario(qb, kv, step)
                finally:
                    ql.close(); qb.close()
                if a.inject:
                    rb["out_d"] = bytes([rb["out_d"][0] ^ 1]) + rb["out_d"][1:]
                exp = {"exit": int(kv["exit_kind"], 0), "fault": int(kv["fault_detail"], 0),
                       "cycles": int(kv["cycles"]), "mem_hw": int(kv["mem_high_water"], 0),
                       "caps": int(kv["caps_at_exit"], 0), "out": bytes.fromhex(kv["out"]),
                       "code_d": bytes.fromhex(kv["code_digest"]), "out_d": bytes.fromhex(kv["out_digest"]),
                       "status": 5 if int(kv["exit_kind"], 0) == 2 else 4}
                checks += 1
                if ql.log != qb.log:
                    # first divergence only
                    for i, (x, y) in enumerate(zip(ql.log, qb.log)):
                        if x != y:
                            print("FAIL %s: transcript diverges at #%d local=%s bridge=%s" % (tag, i, x, y)); break
                    else:
                        print("FAIL %s: transcript length %d vs %d" % (tag, len(ql.log), len(qb.log)))
                    fails += 1
                for k, v in exp.items():
                    checks += 1
                    if rb[k] != v:
                        print("FAIL %s: bridge %s = %r want %r" % (tag, k, rb[k], v)); fails += 1
                    checks += 1
                    if rl[k] != v:
                        print("FAIL %s: local %s = %r want %r" % (tag, k, rl[k], v)); fails += 1
                print("%-34s %5d accesses  %s" % (tag, len(qb.log), "ok" if not fails else "..."))
    finally:
        for pr in procs:
            pr.kill()
    if fails:
        print("BRIDGE DIFF FAILED (%d of %d checks)" % (fails, checks)); return 1
    print("BRIDGE DIFF OK (%d checks, %d vectors, QEMU C model == QEMU+%s)" % (checks, len(names), "LiteX shim+Verilator" if a.litex_python else "Verilator"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
