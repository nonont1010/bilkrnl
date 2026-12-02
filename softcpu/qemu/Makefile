# Host SoftISA harness (no QEMU). PARITY.md fixtures.
# Also: BilISA `bilisa/2` C second body (3A M2) lockstep harness.
CC ?= cc
CFLAGS ?= -O2 -Wall -Wextra -std=c11
OBJS = bil_isa.o sha256.o test_bil_isa.o
BILISA_OBJS = bil_bilisa.o bil_isa.o sha256.o test_bil_bilisa.o

.PHONY: all test-isa test-bilisa clean

all: test-isa

test-isa: test_bil_isa
	./test_bil_isa

# C body vs Rust oracle on tests/bilisa/{fixtures,golden}.
test-bilisa: test_bil_bilisa
	./test_bil_bilisa ../../tests/bilisa

test_bil_isa: $(OBJS)
	$(CC) $(CFLAGS) -o $@ $(OBJS)

test_bil_bilisa: $(BILISA_OBJS)
	$(CC) $(CFLAGS) -o $@ $(BILISA_OBJS)

%.o: %.c bil_isa.h bil_bilisa.h sha256.h
	$(CC) $(CFLAGS) -c -o $@ $<

clean:
	rm -f $(OBJS) $(BILISA_OBJS) test_bil_isa test_bil_bilisa
