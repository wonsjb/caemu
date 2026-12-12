#ifndef MO5_H
#define MO5_H

/* System MC6821 PIA registers */
#define PIA_PRA (*(unsigned char *)0xA7C0)
#define PIA_PRB (*(unsigned char *)0xA7C1)
#define PIA_CRA (*(unsigned char *)0xA7C2)
#define PIA_CRB (*(unsigned char *)0xA7C3)

/* 8 KB bank-switched Video RAM window ($0000..$1F3F) */
#define MO5_VRAM ((unsigned char *)0x0000)

/* Thomson MO5 16-color palette indices */
#define COLOR_BLACK        0
#define COLOR_RED          1
#define COLOR_GREEN        2
#define COLOR_YELLOW       3
#define COLOR_BLUE         4
#define COLOR_MAGENTA      5
#define COLOR_CYAN         6
#define COLOR_WHITE        7
#define COLOR_GRAY         8
#define COLOR_PINK         9
#define COLOR_LIGHT_GREEN  10
#define COLOR_LIGHT_YELLOW 11
#define COLOR_LIGHT_BLUE   12
#define COLOR_PURPLE       13
#define COLOR_LIGHT_CYAN   14
#define COLOR_ORANGE       15

/* Bits 7..4 = foreground, bits 3..0 = background */
#define MO5_ATTR(fg, bg) ((unsigned char)(((fg) << 4) | ((bg) & 0x0F)))

#define SCREEN_COLS 40
#define SCREEN_ROWS 25
#define VRAM_SIZE   8000

/* Incremented at 50 Hz by _irq_handler in crt0.asm */
extern unsigned char vbl_ticks;

const unsigned char *font_glyph(unsigned char ch);

#endif
