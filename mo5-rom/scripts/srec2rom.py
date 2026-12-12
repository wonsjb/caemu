#!/usr/bin/env python3
"""Convert a Motorola S19 (.s19) file linked at $C000..$FFFF into a 16 KB MO5 ROM image."""

import sys

ROM_BASE = 0xC000
ROM_SIZE = 16384


def parse_s19(path: str) -> bytearray:
    rom = bytearray([0xFF] * ROM_SIZE)
    highest_code_end = ROM_BASE
    total_bytes = 0

    with open(path, "r", encoding="ascii") as f:
        for line_no, raw in enumerate(f, 1):
            line = raw.strip()
            if not line:
                continue
            rec_type = line[:2]
            if rec_type in ("S0", "S5", "S9"):
                continue
            if rec_type != "S1":
                raise ValueError(f"{path}:{line_no}: unsupported S-record type {rec_type}")

            byte_count = int(line[2:4], 16)
            addr = int(line[4:8], 16)
            data_len = byte_count - 3
            data = bytes.fromhex(line[8 : 8 + data_len * 2])
            if len(data) != data_len:
                raise ValueError(f"{path}:{line_no}: truncated S1 record")

            # Verify checksum
            raw_bytes = bytes.fromhex(line[2 : 4 + byte_count * 2])
            if (sum(raw_bytes) & 0xFF) != 0xFF:
                raise ValueError(f"{path}:{line_no}: bad S-record checksum")

            end_addr = addr + data_len
            if addr < ROM_BASE or end_addr > ROM_BASE + ROM_SIZE:
                raise ValueError(
                    f"{path}:{line_no}: initialized data at ${addr:04X}..${end_addr - 1:04X} "
                    f"is outside MO5 ROM ($C000..$FFFF); use const for ROM data or initialize in code"
                )

            offset = addr - ROM_BASE
            rom[offset : offset + data_len] = data
            total_bytes += data_len
            if addr < 0xFFF0 and end_addr > highest_code_end:
                highest_code_end = end_addr

    irq_vec = (rom[0x3FF8] << 8) | rom[0x3FF9]
    rst_vec = (rom[0x3FFE] << 8) | rom[0x3FFF]
    code_used = highest_code_end - ROM_BASE
    print(
        f"Packed {total_bytes} bytes into {ROM_SIZE}-byte ROM "
        f"(code+rodata: {code_used} B, reset=${rst_vec:04X}, irq=${irq_vec:04X})"
    )
    return rom


def main() -> int:
    if len(sys.argv) != 3:
        print(f"Usage: {sys.argv[0]} <input.s19> <output.rom>", file=sys.stderr)
        return 2
    rom = parse_s19(sys.argv[1])
    with open(sys.argv[2], "wb") as out:
        out.write(rom)
    return 0


if __name__ == "__main__":
    sys.exit(main())
