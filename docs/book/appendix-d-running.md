# Appendix D: Running and Extending the System

Commands are run from the repository root on a Linux host.

## D.1 Prerequisites

```bash
rustup target add aarch64-unknown-uefi
sudo apt-get install -y qemu-system-arm qemu-efi-aarch64 inkscape
```

The Rust toolchain builds the kernel; QEMU and the AAVMF firmware boot it; `inkscape` is used when the documentation graphics are regenerated. The formal stages additionally need `bil` and Lean's `lake`, and are skipped with a message if those are missing.

## D.2 Boot the kernel

```bash
cargo build -p bilkrnl --target aarch64-unknown-uefi --release
INTERACTIVE=1 ./scripts/run-qemu.sh
```

The serial console shows `bilkrnl: ready`, then one `RATIFIED` line with a 64-digit digest for each SoftISA job, a `cli: RATIFIED` line for `policy`, and `bilkrnl: halt`. The script writes the same text to `target/qemu-serial.log`.

| Variable | Default | Effect |
|---|---|---|
| `BUILD_MODE` | `release` | Which build to boot |
| `TIMEOUT_SEC` | 30 | How long QEMU may run |
| `SERIAL_LOG` | `target/qemu-serial.log` | Where the console is written |
| `SOFTCPU` | 0 | Attach the SoftISA device (needs the patched QEMU) |
| `MONITOR` | 0 | Rebuild with the interactive monitor |
| `QEMU_BIN` | `qemu-system-aarch64` | Which QEMU to use |

## D.3 The monitor

The monitor is a small command loop in the kernel, compiled in only with the `monitor` feature, so the default image does not contain it.

```bash
MONITOR=1 INTERACTIVE=1 ./scripts/run-qemu.sh
```

| Command | Effect |
|---|---|
| `help` | List commands |
| `jobs` | List the named jobs |
| `blast [job]` | Load, run, dispose and ratify a job (default `policy`) |
| `log` | Show the in-memory attestation log |
| `quit` | Leave the monitor and halt |

`blast bilisa2_xl_tile_small` runs the tensor job of the worked example. The attestation log holds 32 records, is lost at halt and is not signed.

## D.4 The soft-CPU device

```bash
./scripts/build-qemu-bil-softcpu.sh
SOFTCPU=1 ./scripts/run-qemu.sh
```

The first command builds a patched QEMU under `target/`. With it, the kernel reports `softcpu: probed` and each SoftISA job runs on the C body behind MMIO. The digests must equal the in-kernel ones, and `verify.sh` checks all seven when the patched QEMU exists.

## D.5 The gate

```bash
./scripts/verify.sh            # everything
./scripts/verify.sh --quick    # a faster subset
```

The full run regenerates documentation graphics, so it may leave files under `assets/` and `docs/assets/` modified.

## D.6 Host tools

```bash
# Step a job in a browser; bind to the local host only
cargo run -p bilvis -- serve --host 127.0.0.1 --open

# Assemble SoftISA from text, or lower a restricted bil program
cargo run -p bil1asm -- assemble prog.bil1.ir -o prog.bil1
cargo run -p bil1asm -- dump prog.bil1
```

A program for the assembler:

```text
.caps   IoOutBounded
.budget cycles=64 out=8 pages=1
.entry  start
.byte   0x2A                  ; data prefix, covered by code_digest
start:
    ldi 0x4f
    out
    halt
```

## D.7 Adding a sealed job

A job is a program, a rule for accepting its result and a name. In outline:

1. Write the program as a fixture function returning `(entry, bytes)`, with its inputs inside the bytes.
2. Write the failing twin: the same program with one sealed byte changed. A rule that cannot reject anything checks nothing.
3. Derive the expected output **independently** of the interpreter.
4. Register the name and its `RatifySpec` in `PolicyStore`.
5. Add the dispatch arm in the kernel's command-line code, and golden tests.
6. If the job should run on the other bodies, export fixtures and extend the lockstep harness.
7. Run `scripts/verify.sh`, then `scripts/build-book.sh`: the generator fails on a `PolicyStore` name it does not know how to run.

The cycle budget is part of the rule, so choose it from the measured count with a stated margin.
