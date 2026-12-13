# caemu

A cycle-accurate, event-driven electronic hardware simulator written in Rust, featuring a pin-level **Thomson MO5** microcomputer emulator (`caemu-mo5`) and an open-source C/6809 **MO5 BASIC 1.0 ROM** (`mo5-rom`).

---

## Features

### Event-Driven Simulation Core (`caemu`, `caemu-macro`, `caemu-components`, `caemu-8bitcpus`)
- **Pin- & wire-level circuit modeling**: Components declare typed input/output pins and tri-state buses via the `comp!` macro (`#[derive]`-style code generation) and wire together onto a `Board` compiled into a `CompleteBoard`.
- **Event-driven nanosecond scheduling**: Signal changes propagate with per-component propagation delays (`Delay`) through an ordered event queue (`BinaryHeap` in `CompleteBoard`).
- **Multi-driver bus resolution**: Shared tri-state buses compute wired-AND states across all active drivers.
- **VCD logic analyzer output**: Export pin/net signal transitions to Value Change Dump (`.vcd`) files for GTKWave or similar viewers.
- **Live circuit introspection & KiCad export**: Query every component, pin level, net name, and real-time wire activity count, or export any `CompleteBoard` into a KiCad schematic + netlist project.
- **Built-in IC & CPU library**:
  - CPUs: cycle-accurate Motorola `MC6809E` (external E/Q clocks), `MC6809`, and MOS `CPU6502`
  - Memories: `AS6C62256` (32 KB SRAM), `SRAM8K` (8 KB SRAM), `EPROM27128` (16 KB EPROM), `AT28C256` (32 KB EEPROM)
  - Peripherals & glue logic: `MC6821` PIA, `SN74LS00N`, `SN74LS04N`, `HC138`, `SN74LS77`, `Clock`, `LogicSource`, `Terminal`

### Thomson MO5 Emulator (`caemu-mo5`)
- **Accurate EFGJ03L Gate Array & PAL Video (`352×232`)**:
  - Generates the 4 MHz → 1 MHz `E`/`Q` clocks, 64 E-cycles/line × 312 scanlines (`19,968` E-cycles/frame at 50 Hz PAL), and 50 Hz VBL signal on PIA `CB1`.
  - Renders the `320×200` active display (`8×1` pixel attribute cells from bank-switched `Forme` and `Couleur` 8 KB VRAM) plus 16-pixel border using the 16-color MO5 palette.
- **Authentic Hardware Subsystems**:
  - Full `MC6821` PIA (`$A7C0..=$A7C3`) handling VRAM bank switching, border color, 50 Hz IRQ, keyboard matrix scanning, 1-bit buzzer, and cassette I/O (`CA2` motor, `PA6` write, `PA7` read).
  - Full Thomson MO5 keyboard matrix (`58` keys including `SHIFT`, `CNT`, `BASIC`, `ACC`, `EFF`, `INS`, `HOME`, `RAZ`, `STOP`).
  - AC-coupled 1-bit buzzer + cassette audio output at 44.1 kHz via SDL2.
  - External 4 KB/16 KB system ROM loading (`--rom`), built-in fallback ROM, and optional MEMO5 cartridge slot (`--cart`, mapped at `$B000..=$EFFF`).
- **Interactive Cassette Deck & Signal Scope**:
  - Loads Thomson MO5 `.k7`, `.k5`, and PCM `.wav` (8-bit and 16-bit) tape images, plus blank-tape insertion for recording (`SAVE` / `SAVEM` exported back to `.k7`).
  - Cycle-accurate 1200-baud MFM flux encoding/decoding (`416.5 µs` / `833 µs` half-bits) with optional **Turbo** fast-load mode (`F10`) and **Tape Audio Monitor** (`F11`).
  - Supports file drag-and-drop onto the window, interactive transport controls (`REC`, `PLAY`, `REW`, `FF`, `STOP/EJECT`, `PAUSE`), clickable/draggable seek bar with time & directory counter, and collapsible side rail (`F2` / `--tape-collapsed`).
  - Dual-mode live signal scope (`F4` or click the scope): **MFM Flux + Pulse Histogram** or **Audio Oscilloscope**.
- **Interactive Motherboard Visualizer (`--board` / `F3`)**:
  - Live IC schematic diagram displaying all motherboard chips (`U1`–`U10`, `J1`–`J2`, `SP1`, `PWR1`–`PWR2`, `SW1`, `JP1`), animated signal activity highlights, and a live Picture-in-Picture (PiP) video screen preview.
  - Click any IC to inspect every pin's name, live logic state (`0`/`1`/`Z`), and connected net.
  - Simulation transport controls: **Pause/Resume**, **Step Cycle** (single E-cycle), **Step Frame**, **Screen View**, and one-click **Export KiCad**.
- **KiCad Project Export (`--export-kicad <DIR>` or UI button)**:
  - Generates a complete KiCad project (`thomson_mo5.kicad_pro`, `thomson_mo5.kicad_sch`, `thomson_mo5.net`, symbol library + `sym-lib-table`, custom footprints + `fp-lib-table`) directly from the simulated board connectivity.

### Open-Source MO5 BASIC 1.0 ROM (`mo5-rom`)
- Standalone 16 KB (`$C000..=$FFFF`) ROM written in C + 6809 assembly (`cmoc` + `lwtools`) with **24,574 bytes free** (`$3000..=$8FFF`):
  - **BASIC 1.0 interpreter**: `DATA`/`READ`/`RESTORE`, `DIM` and auto-11 arrays, `FOR`/`NEXT` (`STEP`), `GOSUB`/`RETURN`, `ON ... GOTO/GOSUB`, multi-statement `IF ... THEN ... ELSE ...`, `CONT`, `LIST`, `RUN`, `NEW`, `CLEAR`, `END`, `STOP`, `REM`/`'`.
  - **Math, strings & I/O**: `^` power, `AND`/`OR`/`XOR`/`NOT`/`MOD`, `ABS`/`SGN`/`INT`/`RND`/`PEEK`/`POKE`/`EXEC`, `&H` and `$` hex literals, `LEFT$`/`RIGHT$`/`MID$`/`STR$`/`VAL`/`CHR$`/`HEX$`/`ASC`/`LEN`/`INKEY$`, string comparisons, `PRINT` (`TAB`/`SPC`/`;`/`,`), `INPUT` (with expression evaluation), `POS()`, `CSRLIN`, `FRE()`, `MEM`, `TIMER`, `WAIT`.
  - **Graphics & sound**: `CLS`, `COLOR [fg],[bg],[border]`, `SCREEN`, `LOCATE`, `PSET`/`PRESET`/`POINT`, `LINE`, `BOX`/`BOXF` (filled boxes via `,F` or `,BF`), `CIRCLE`, `BEEP`, and `PLAY` (French/English MML notes, octaves, tempo, rests).
  - **Cassette & Monitor**: 1200-baud MFM `LOAD`, `RUN ""`, `SAVE`, `LOADM`, `SAVEM`, `DIR`/`CAT`, plus Thomson MO5 Monitor `SWI` vector dispatch (`$02`, `$0A`, `$0C`, `$14`, `$20`, `$22`).

---

## Architecture

### Workspace Structure

| Crate / Directory | Role |
|---|---|
| [`caemu/`](caemu/) | Event-driven hardware kernel (`Board`, `CompleteBoard`, `Bus`, `Wire`, `Signal`, `Delay`, VCD `Logger`, `Tester`, `kicad` exporter) |
| [`caemu-macro/`](caemu-macro/) | Procedural `comp!` macro generating `Component` structs, pin accessors, and bus bindings |
| [`caemu-components/`](caemu-components/) | Reusable hardware IC models (`MC6821`, `AS6C62256`, `SRAM8K`, `EPROM27128`, `AT28C256`, `SN74LS00N`, `SN74LS04N`, `HC138`, `SN74LS77`, `Clock`, `LogicSource`, `Terminal`) |
| [`caemu-8bitcpus/`](caemu-8bitcpus/) | Cycle-accurate 8-bit microprocessor cores (`CPU6809E`, `CPU6809`, `CPU6502`) |
| [`caemu-mo5/`](caemu-mo5/) | Thomson MO5 machine wiring, EFGJ03L gate array, keyboard matrix, buzzer, `.k7`/`.wav` cassette deck, SDL2 UI, board visualizer |
| [`caemu-testboard/`](caemu-testboard/) | Minimal 6502 + EEPROM + SRAM + Terminal test board example |
| [`caemu-misc/`](caemu-misc/) | Helper utilities |
| [`mo5-rom/`](mo5-rom/) | Open-source C + 6809 assembly MO5 BASIC 1.0 ROM (`crt0.asm`, `src/*.c`, toolchain scripts, `srec2rom.py`) |

### Simulation Engine Flow

```
  User components (comp! macro)
         │
         ▼
    Board::socket / wire   ──►  Board::complete() (resolves nets, drivers & pin table)
                                       │
                                       ├──► CompleteBoard::run(duration)
                                       │       1. Pop earliest SignalEvent from priority queue
                                       │       2. Update Wire -> resolve wired-AND Bus state
                                       │       3. Trigger dependent Component::update()
                                       │       4. Schedule new outputs at t + Delay
                                       │       5. Optionally record VCD & wire transition counts
                                       │
                                       └──► CompleteBoard::export_kicad_project(...)
                                               Generates .kicad_pro / .kicad_sch / .net / libs
```

### Thomson MO5 Hardware Block Diagram

```
                 +-------------------+
                 |  U10: 4MHz XTAL   |
                 +---------+---------+
                           |
                           v
                 +-------------------+     CS / WE / OE    +----------------------------+
  VBL (50Hz) --->|   U2: EFGJ03L     |-------------------->| U8: HM6264 Forme VRAM (8K) |
  E / Q Clocks   |    Gate Array     |  VSEL ($A7C0 bit 0) | U9: HM6264 Couleur (8K)    |
                 |  Video & Address  |                     +----------------------------+
                 |     Decoder       |-------------------->| U5: AS6C62256 User RAM(32K)|
                 +---------+---------+                     | U6: 27128 SysROM (16K)     |
                           |                               | U7: 27128 MEMO5 Cart (16K) |
                           v                               +----------------------------+
                 +-------------------+     $A7C0..$A7C3    +-------------------+
                 |   U1: MC6809E     |<------------------->|   U3: MC6821P     |
                 |   1 MHz CPU       |     IRQ / CA2 / PB  |       PIA         |
                 +-------------------+                     +----+----+----+----+
                                                                |    |    |
                                      +-------------------------+    |    +------------------+
                                      v                              v                       v
                            +-------------------+          +-------------------+   +-------------------+
                            | J1: MO5 Keyboard  |          | SP1: 1-bit Buzzer |   | J2: MFM Cassette  |
                            |  (58-key matrix)  |          |  (PB0 -> Audio)   |   | (CA2/PA6/PA7 K7)  |
                            +-------------------+          +-------------------+   +-------------------+
```

### Thomson MO5 Memory Map & Timing

- **Clocks**: `4 MHz` master oscillator divided by 4 into `1 MHz` quadrature clocks `E` and `Q`.
- **Video frame**: `64` E-cycles per scanline × `312` lines = `19,968` E-cycles per frame (~`50.08 Hz` PAL). Lines `56..255` carry the active `320×200` display framed by a `16 px` border (`352×232` total), with VBL pulsed at scanline `256`.

| Address Range | Device | Notes |
|---|---|---|
| `$0000..=$1FFF` | `U8` Forme / `U9` Couleur VRAM (8 KB each) | Bank selected by PIA Port A bit 0 (`VSEL`) |
| `$2000..=$9FFF` | `U5` User SRAM (32 KB) | Stack / BASIC workspace & program RAM |
| `$A7C0..=$A7C3` | `U3` MC6821 PIA | Port A (`$A7C0`: border, VRAM bank, K7 R/W), Port B (`$A7C1`: keyboard matrix, buzzer), CRA/CRB |
| `$B000..=$EFFF` | `U7` MEMO5 Cartridge (optional) | Active when `--cart` is provided (`CART_DETECT` asserted) |
| `$C000..=$FFFF` | `U6` System EPROM (16 KB) | Mirror/boot monitor & BASIC ROM (or external `--rom`) |

---

## How to Use

### Prerequisites
- **Rust toolchain** (`cargo`, `rustc`)
- **SDL2 development library** (e.g. `sudo apt install libsdl2-dev` on Debian/Ubuntu)
- Optional (to build `mo5-rom`): `make`, `python3`, `curl`, and standard host C build tools (`gcc`, `g++`, `bison`, `flex`) for building `cmoc` and `lwtools`

### Build the Simulator

```bash
cargo build --release --workspace
```

### Run the Thomson MO5 Emulator

Run with the built-in ROM:

```bash
cargo run --release -p caemu-mo5
```

Run with the open-source C BASIC ROM (after building `mo5-rom`):

```bash
cargo run --release -p caemu-mo5 -- --rom mo5-rom/build/mo5.rom
```

Run with a `.k7` or `.wav` cassette tape (automatically inserts and engages PLAY):

```bash
cargo run --release -p caemu-mo5 -- --rom <path/to/mo5.rom> --k7 <path/to/game.k7>
cargo run --release -p caemu-mo5 -- --rom <path/to/mo5.rom> --wav <path/to/tape.wav>
```

Run with a MEMO5 cartridge, start directly in the motherboard visualizer, or export a KiCad project:

```bash
cargo run --release -p caemu-mo5 -- --cart <path/to/cart.rom>
cargo run --release -p caemu-mo5 -- --board
cargo run --release -p caemu-mo5 -- --export-kicad ./mo5_kicad
```

Run headless for benchmarking, framebuffer capture, or VCD waveform tracing:

```bash
cargo run --release -p caemu-mo5 -- --rom mo5-rom/build/mo5.rom --headless --frames 40 --dump-ppm boot.ppm --vcd trace.vcd
```

### CLI Options (`caemu-mo5`)

| Option | Description |
|---|---|
| `--rom <PATH>` | Load an external 4 KB or 16 KB MO5 system ROM |
| `--cart <PATH>` | Load an optional MEMO5 cartridge ROM (`$B000..=$EFFF`) |
| `--k7 <PATH>` | Load a `.k7`, `.k5`, or `.wav` cassette image and press Play |
| `--wav <PATH>` | Alias for loading a PCM `.wav` cassette image and pressing Play |
| `--k7-out <PATH>` | Output path used by the **SAVE K7** button (default: `recorded.k7`) |
| `--no-tape-ui` | Hide the right-hand cassette deck panel |
| `--tape-collapsed` | Start GUI with the cassette deck collapsed into a slim side rail (`F2`) |
| `--board` | Start GUI directly in the live motherboard visualizer (`F3`) |
| `--export-kicad <DIR>` | Export a complete KiCad project (`.kicad_pro`, `.kicad_sch`, `.net`, libraries) and exit |
| `--headless` | Run without an SDL2 window |
| `--frames <N>` | Stop after `N` frames in `--headless` mode (default: `10`) |
| `--dump-ppm <PATH>` | Write the final `352×232` framebuffer to a PPM image |
| `--vcd <PATH>` | Record a `.vcd` logic trace of all board signals |
| `--scale <N>` | Integer scaling factor for the MO5 display window (default: `3`) |
| `--no-audio` | Disable SDL2 audio output |
| `-h`, `--help` | Show CLI help |

### GUI Controls & Keyboard Shortcuts

#### Emulator & Tape Deck Shortcuts
| Key | Action |
|---|---|
| `F2` | Collapse / expand the right-hand cassette deck panel |
| `F3` | Toggle between **MO5 Display** and **Live Motherboard Visualizer** |
| `F4` | Cycle tape scope mode (**MFM Flux + Spectrum** ↔ **Audio Oscilloscope**) |
| `F5` | Cassette **PLAY** |
| `F6` | Cassette **STOP / EJECT** (or insert blank tape if empty) |
| `F7` | Cassette **REWIND** |
| `F8` | Cassette **FAST-FORWARD** |
| `F9` | Cassette **PAUSE** |
| `F10` | Toggle **Turbo Tape** (fast load vs real-time 1200 baud) |
| `F11` | Toggle **Tape Audio Monitor** (hear FSK cassette audio on speakers) |
| `F12` | Reset MO5 (`RESET` line) |

- **Drag & drop** any `.k7`, `.k5`, or `.wav` file directly onto the emulator window to mount it with `PLAY` engaged.
- **Cassette window**: click the tape slot when empty to insert a blank cassette for recording (`SAVE "NAME"` / `SAVEM`), then click **SAVE K7** to write `--k7-out` (default `recorded.k7`).
- **Seek bar & directory**: click or drag along the green progress bar to seek through tape blocks/time.
- **Board view (`F3`)**: click any chip to inspect its pins and nets; click the PiP screen or **Screen View** to return; use **Pause**, **Step Cycle**, **Step Frame**, or **Export KiCad** directly from the toolbar.

#### MO5 Keyboard Mapping
Alphanumeric keys, digits, arrows, `Space`, `Return`/`Enter`, `,`, `.`, `/`, `-`, `=`, `*`, `@`/`[` map directly to the MO5 matrix, along with:

| Host Key | MO5 Key |
|---|---|
| `Esc` | `STOP` |
| `Backspace` | `EFF` |
| `Insert` | `INS` |
| `Home` | `HOME` |
| `Delete` | `RAZ` |
| `Shift` | `SHIFT` |
| `Ctrl` | `CNT` |
| `Alt` | `BASIC` |
| `Tab` | `ACC` |

### Loading & Saving Tapes in BASIC
Once a `.k7` or `.wav` file is loaded and **PLAY** is engaged (`F5` or `--k7`):
- Load & run a program: `RUN ""`
- Load BASIC program into memory: `LOAD ""` (then `LIST` / `RUN`), or `LOAD "NAME"`
- Load & auto-execute a machine-code program: `LOADM "",,R`
- List tape file headers: `DIR` or `CAT` (with `mo5-rom`)
- Record a BASIC program: insert blank cassette (click cassette slot or `F6`), press **REC** in the deck UI, run `SAVE "MYPROG"`, then click **SAVE K7** to save `recorded.k7` to disk.

### Building & Testing the Open C ROM (`mo5-rom`)

```bash
# One-time setup: downloads and builds lwtools 4.26 and cmoc 0.1.102 into mo5-rom/.toolchain
make -C mo5-rom toolchain

# Compile and link the 16 KB ROM (outputs mo5-rom/build/mo5.rom)
make -C mo5-rom all

# Boot headless for 40 frames and dump mo5-rom/build/boot.ppm
make -C mo5-rom test

# Build and launch directly in caemu-mo5 GUI
make -C mo5-rom run
```

### Running the Test Suite

```bash
cargo test --release --workspace
```

This runs unit and integration tests across the entire workspace, including 6809/6821 cycle accuracy tests, MFM `.k7`/`.wav` cassette roundtrip and PIA loading tests, buzzer audio tests, KiCad export tests, UI layout tests, and full end-to-end tests of `mo5-rom` inside `caemu-mo5`.
