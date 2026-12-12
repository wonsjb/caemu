TOOLCHAIN_DIR := $(CURDIR)/.toolchain
BIN_DIR       := $(TOOLCHAIN_DIR)/bin
BUILD_DIR     := $(CURDIR)/build

export PATH := $(BIN_DIR):$(PATH)

CMOC   := $(BIN_DIR)/cmoc
LWASM  := $(BIN_DIR)/lwasm
LWLINK := $(BIN_DIR)/lwlink

CMOC_FLAGS := --void-target -I$(CURDIR)/include -O2

ROM := $(BUILD_DIR)/mo5_c_demo.rom
S19 := $(BUILD_DIR)/mo5_c_demo.s19
MAP := $(BUILD_DIR)/mo5_c_demo.map

OBJS := $(BUILD_DIR)/crt0.o $(BUILD_DIR)/font.o $(BUILD_DIR)/main.o

.PHONY: all toolchain run test clean

all: $(ROM)

toolchain:
	@./scripts/install-toolchain.sh

$(CMOC) $(LWASM) $(LWLINK):
	@./scripts/install-toolchain.sh

$(BUILD_DIR):
	@mkdir -p $(BUILD_DIR)

$(BUILD_DIR)/crt0.o: crt0.asm | $(BUILD_DIR) $(LWASM)
	$(LWASM) --obj -o $@ $<

$(BUILD_DIR)/font.o: src/font.c include/mo5.h | $(BUILD_DIR) $(CMOC)
	$(CMOC) $(CMOC_FLAGS) -c -o $@ $<

$(BUILD_DIR)/main.o: src/main.c include/mo5.h | $(BUILD_DIR) $(CMOC)
	$(CMOC) $(CMOC_FLAGS) -c -o $@ $<

$(S19): $(OBJS) mo5_rom.link | $(LWLINK)
	$(LWLINK) --format=srec --script=mo5_rom.link --map=$(MAP) -o $@ $(OBJS)

$(ROM): $(S19) scripts/srec2rom.py
	python3 scripts/srec2rom.py $< $@

run: $(ROM)
	cargo run --manifest-path ../Cargo.toml --release -p caemu-mo5 -- --rom $(ROM)

test: $(ROM)
	cargo run --manifest-path ../Cargo.toml --release -p caemu-mo5 -- --rom $(ROM) --headless --frames 40 --dump-ppm $(BUILD_DIR)/boot.ppm

clean:
	rm -rf $(BUILD_DIR)
