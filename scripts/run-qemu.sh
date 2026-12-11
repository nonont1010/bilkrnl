#!/usr/bin/env bash
# Boot bilkrnl.efi under QEMU aarch64 virt + AAVMF UEFI.
# Opt-in soft-CPU: SOFTCPU=1 (or QEMU_BIN pointing at the forked binary) appends
# -device bil-softcpu,max-pages=256. Stock path (default) is unchanged.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BUILD_MODE="${BUILD_MODE:-release}"
TARGET="aarch64-unknown-uefi"
EFI_SRC="$ROOT/target/$TARGET/$BUILD_MODE/bilkrnl.efi"
ESP="$ROOT/target/esp"
FIRMWARE_CODE="${FIRMWARE_CODE:-/usr/share/AAVMF/AAVMF_CODE.fd}"
FIRMWARE_VARS_TEMPLATE="${FIRMWARE_VARS_TEMPLATE:-/usr/share/AAVMF/AAVMF_VARS.fd}"
VARS_COPY="$ROOT/target/AAVMF_VARS.fd"
TIMEOUT_SEC="${TIMEOUT_SEC:-30}"
SERIAL_LOG="${SERIAL_LOG:-$ROOT/target/qemu-serial.log}"
FORKED_QEMU="$ROOT/target/qemu-bil-softcpu/bin/qemu-system-aarch64"
QEMU_BIN="${QEMU_BIN:-qemu-system-aarch64}"
SOFTCPU="${SOFTCPU:-0}"
MONITOR="${MONITOR:-0}"

# Opt-in chamber monitor: rebuild EFI with --features monitor so the guest
# enters an interactive REPL after the boot demos (use with INTERACTIVE=1).
if [[ "$MONITOR" == "1" ]]; then
  echo "MONITOR=1: building bilkrnl with --features monitor" >&2
  BUILD_FLAGS=( -p bilkrnl --target aarch64-unknown-uefi --features monitor -q )
  if [[ "$BUILD_MODE" == "release" ]]; then
    BUILD_FLAGS+=( --release )
  fi
  cargo build "${BUILD_FLAGS[@]}"
fi

if [[ "$SOFTCPU" == "1" ]]; then
  if [[ -z "${QEMU_BIN:-}" || "$QEMU_BIN" == "qemu-system-aarch64" ]]; then
    if [[ -x "$FORKED_QEMU" ]]; then
      QEMU_BIN="$FORKED_QEMU"
    else
      echo "SOFTCPU=1 requires forked QEMU at $FORKED_QEMU" >&2
      echo "Build with: ./scripts/build-qemu-bil-softcpu.sh" >&2
      exit 1
    fi
  fi
fi

# If QEMU_BIN already points at the fork, enable the device even without SOFTCPU=1.
if [[ "$QEMU_BIN" == *"qemu-bil-softcpu"* ]]; then
  SOFTCPU=1
fi

if [[ ! -f "$EFI_SRC" ]]; then
  echo "missing EFI: $EFI_SRC (build kernel first)" >&2
  exit 1
fi

if [[ ! -f "$FIRMWARE_CODE" ]]; then
  echo "missing UEFI firmware: $FIRMWARE_CODE" >&2
  exit 1
fi

rm -rf "$ESP"
mkdir -p "$ESP/EFI/BOOT"
cp "$EFI_SRC" "$ESP/EFI/BOOT/BOOTAA64.EFI"
cp "$FIRMWARE_VARS_TEMPLATE" "$VARS_COPY"

# The guest finds bil-softcpu through the device tree, and AAVMF only passes the
# tree on when ACPI is off.
MACHINE=virt
if [[ "$SOFTCPU" == "1" ]]; then
  MACHINE=virt,acpi=off
fi

ARGS=(
  "$QEMU_BIN"
  -machine "$MACHINE"
  -cpu cortex-a72
  -m 256M
  -nographic
  -drive if=pflash,format=raw,readonly=on,file="$FIRMWARE_CODE"
  -drive if=pflash,format=raw,file="$VARS_COPY"
  -drive format=raw,file="fat:rw:$ESP"
)

if [[ "$SOFTCPU" == "1" ]]; then
  ARGS+=(-device bil-softcpu,max-pages=256)
fi

if [[ "${INTERACTIVE:-0}" == "1" ]]; then
  exec "${ARGS[@]}"
fi

# Non-interactive: capture serial, enforce timeout, always tear down.
set +e
timeout --signal=KILL "$TIMEOUT_SEC" "${ARGS[@]}" >"$SERIAL_LOG" 2>&1
rc=$?
set -e

if [[ $rc -eq 124 || $rc -eq 137 ]]; then
  echo "qemu timed out after ${TIMEOUT_SEC}s" >&2
  exit 1
fi

# UEFI shutdown often yields non-zero; success is defined by serial markers.
exit 0
