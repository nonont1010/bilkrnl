# Host SoftISA harness (no QEMU). PARITY.md fixtures.
# Also: BilISA `bilisa/2` C second body (3A M2) lockstep harness,
# and the DRAFT (unsealed) `bilisa64/draft` RV64I C body lockstep harness.
CC ?= cc
CFLAGS ?= -O2 -Wall -Wextra -std=c11
OBJS = bil_isa.o sha256.o test_bil_isa.o
BILISA_OBJS = bil_bilisa.o bil_isa.o sha256.o test_bil_bilisa.o
BILISA64_OBJS = bil_bilisa64.o bil_isa.o sha256.o test_bil_bilisa64.o
SPIKE_DIFF_DIR = spike_diff
SPIKE_DIFF = $(SPIKE_DIFF_DIR)/bilisa_spike_diff
QEMU_DIFF_DIR = qemu_diff
QEMU_DIFF = $(QEMU_DIFF_DIR)/bilisa_qemu_diff
NATIVE_DIFF = $(SPIKE_DIFF_DIR)/bilisa_native_diff
REF64_DIFF = ref64_diff/bilisa64_ref_diff

.PHONY: mmio-link all test-isa test-bilisa test-bilisa64 spike-diff qemu-diff native-diff ref64-diff clean

all: test-isa

test-isa: test_bil_isa
	./test_bil_isa

# C body vs Rust oracle on tests/bilisa/{fixtures,golden}.
test-bilisa: test_bil_bilisa
	./test_bil_bilisa ../../tests/bilisa

# DRAFT bilisa64/draft C body vs Rust BilVm64 oracle on tests/bilisa64/fixtures.
test-bilisa64: test_bil_bilisa64
	./test_bil_bilisa64 ../../tests/bilisa64

spike-diff: $(SPIKE_DIFF)
qemu-diff: $(QEMU_DIFF)
native-diff: $(NATIVE_DIFF)
# DRAFT bilisa64/draft vs Spike / qemu-system-riscv64 (scripts/bilisa64-ref-diff.sh).
ref64-diff: $(REF64_DIFF)

test_bil_isa: $(OBJS)
	$(CC) $(CFLAGS) -o $@ $(OBJS)

test_bil_bilisa: $(BILISA_OBJS)
	$(CC) $(CFLAGS) -o $@ $(BILISA_OBJS)

test_bil_bilisa64: $(BILISA64_OBJS)
	$(CC) $(CFLAGS) -o $@ $(BILISA64_OBJS)

$(SPIKE_DIFF): $(SPIKE_DIFF_DIR)/bilisa_spike_diff.c bil_bilisa.c bil_isa.c sha256.c
	$(CC) $(CFLAGS) -o $@ $(SPIKE_DIFF_DIR)/bilisa_spike_diff.c bil_bilisa.c bil_isa.c sha256.c

$(QEMU_DIFF): $(QEMU_DIFF_DIR)/bilisa_qemu_diff.c bil_bilisa.c bil_isa.c sha256.c
	$(CC) $(CFLAGS) -o $@ $(QEMU_DIFF_DIR)/bilisa_qemu_diff.c bil_bilisa.c bil_isa.c sha256.c

$(NATIVE_DIFF): $(SPIKE_DIFF_DIR)/bilisa_native_diff.c bil_bilisa.c bil_isa.c sha256.c
	$(CC) $(CFLAGS) -o $@ $(SPIKE_DIFF_DIR)/bilisa_native_diff.c bil_bilisa.c bil_isa.c sha256.c

$(REF64_DIFF): ref64_diff/bilisa64_ref_diff.c ref64_diff/xl_intercept_blob.h bil_bilisa64.c bil_isa.c sha256.c bil_bilisa64.h
	$(CC) $(CFLAGS) -o $@ ref64_diff/bilisa64_ref_diff.c bil_bilisa64.c bil_isa.c sha256.c

# QEMU <-> Verilator MMIO bridge host test (scripts/bilisa-board-bridge.sh drives it).
mmio-link: test_mmio_link
test_mmio_link: bil_mmio_link.c bil_mmio_link.h test_mmio_link.c sha256.c sha256.h
	$(CC) $(CFLAGS) -D_GNU_SOURCE -o $@ bil_mmio_link.c test_mmio_link.c sha256.c

%.o: %.c bil_isa.h bil_bilisa.h bil_bilisa64.h sha256.h
	$(CC) $(CFLAGS) -c -o $@ $<

clean:
	rm -f $(OBJS) $(BILISA_OBJS) $(BILISA64_OBJS) test_bil_isa test_bil_bilisa test_bil_bilisa64 $(SPIKE_DIFF) $(QEMU_DIFF) $(NATIVE_DIFF) $(REF64_DIFF)
	rm -f $(SPIKE_DIFF_DIR)/payload.bin $(SPIKE_DIFF_DIR)/payload.elf
	rm -f $(QEMU_DIFF_DIR)/payload.bin $(QEMU_DIFF_DIR)/qemu.log
