#include "mo5.h"

#define BORDER_CYAN_BITS ((unsigned char)(COLOR_CYAN << 1))
#define DEFAULT_ATTR     MO5_ATTR(COLOR_BLUE, COLOR_CYAN)

/* MO5 keyboard scancode -> ASCII (0 = unmapped/special, 0x08 = EFF, 0x0D = ENTER) */
static const unsigned char MO5_KEYMAP[64] = {
    'N',  0x08, 'J',  'H',  'U',  'Y',  '7',  '6',   /* 0x00..0x0E */
    ',',  0,    'K',  'G',  'I',  'T',  '8',  '5',   /* 0x10..0x1E */
    '.',  0,    'L',  'F',  'O',  'R',  '9',  '4',   /* 0x20..0x2E */
    '@',  0,    'M',  'D',  'P',  'E',  '0',  '3',   /* 0x30..0x3E */
    ' ',  0,    'B',  'S',  '/',  'Z',  '-',  '2',   /* 0x40..0x4E */
    'X',  0,    'V',  'Q',  '*',  'A',  '+',  '1',   /* 0x50..0x5E */
    'W',  0,    'C',  0,    0x0D, 0,    0,    0,     /* 0x60..0x6E */
    0,    0,    0,    0,    0,    0,    0,    0      /* 0x70..0x7E */
};

static unsigned char cur_col;
static unsigned char cur_row;
static unsigned char cursor_on;
static unsigned char last_scancode;

static unsigned int cell_offset(unsigned char col, unsigned char row)
{
    /* row * 320 + col = (row * 5) << 6 + col */
    unsigned int r = (unsigned int)row;
    unsigned int y = r << 3;
    unsigned int row_bytes = (y << 5) + (y << 3);
    return row_bytes + (unsigned int)col;
}

static void select_couleur(void)
{
    PIA_PRA = BORDER_CYAN_BITS;
}

static void select_forme(void)
{
    PIA_PRA = BORDER_CYAN_BITS | 0x01;
}

static void init_hardware(void)
{
    /* Port A: PA0 (Forme/Couleur) & PA1..PA4 (Border) outputs */
    PIA_CRA = 0x00;
    PIA_PRA = 0x5F;
    PIA_CRA = 0x04;
    select_couleur();

    /* Port B: PB0 (Buzzer) & PB1..PB6 (Kbd scan) outputs, PB7 input */
    PIA_CRB = 0x00;
    PIA_PRB = 0x7F;
    /* CRB = 0x07: select PRB, CB1 rising-edge VBL IRQ enabled */
    PIA_CRB = 0x07;

    asm {
        ANDCC #$EF
    }
}

static void clear_screen(void)
{
    unsigned int *p;
    unsigned int attr16 = ((unsigned int)DEFAULT_ATTR << 8) | (unsigned int)DEFAULT_ATTR;

    select_couleur();
    for (p = (unsigned int *)0x0000; p < (unsigned int *)VRAM_SIZE; ++p) {
        *p = attr16;
    }

    select_forme();
    for (p = (unsigned int *)0x0000; p < (unsigned int *)VRAM_SIZE; ++p) {
        *p = 0x0000;
    }
}

static void draw_char(unsigned char col, unsigned char row, unsigned char ch, unsigned char attr)
{
    const unsigned char *glyph = font_glyph(ch);
    unsigned int off = cell_offset(col, row);
    unsigned char line;

    select_couleur();
    for (line = 0; line < 8; ++line) {
        MO5_VRAM[off] = attr;
        off += SCREEN_COLS;
    }

    off = cell_offset(col, row);
    select_forme();
    for (line = 0; line < 8; ++line) {
        MO5_VRAM[off] = glyph[line];
        off += SCREEN_COLS;
    }
}

static void draw_str(unsigned char col, unsigned char row, const char *s, unsigned char attr)
{
    while (*s) {
        draw_char(col, row, (unsigned char)*s, attr);
        ++col;
        ++s;
    }
}

static void show_cursor(unsigned char visible)
{
    draw_char(cur_col, cur_row, visible ? 0x7F : ' ', DEFAULT_ATTR);
}

static void newline_prompt(void)
{
    show_cursor(0);
    cur_col = 0;
    ++cur_row;
    if (cur_row >= SCREEN_ROWS) {
        clear_screen();
        draw_str(0, 0, "MO5 BASIC 1.0", DEFAULT_ATTR);
        draw_str(0, 1, "(c) caemu-mo5 C ROM", DEFAULT_ATTR);
        cur_row = 2;
    }
    draw_str(0, cur_row, "OK", DEFAULT_ATTR);
    ++cur_row;
    if (cur_row >= SCREEN_ROWS) {
        cur_row = 3;
    }
    show_cursor(cursor_on);
}

static unsigned char scan_keyboard(void)
{
    unsigned char sc;
    for (sc = 0; sc < 0x74; sc += 2) {
        PIA_PRB = sc;
        if ((PIA_PRB & 0x80) == 0) {
            return sc;
        }
    }
    return 0xFF;
}

int main(void)
{
    unsigned char prev_tick = 0;
    unsigned char blink_cnt = 0;

    init_hardware();
    clear_screen();

    /* Classic Thomson MO5 boot screen (blue on cyan, without BASIC interpreter) */
    draw_str(0, 0, "MO5 BASIC 1.0", DEFAULT_ATTR);
    draw_str(0, 1, "(c) caemu-mo5 C ROM", DEFAULT_ATTR);
    draw_str(0, 2, "OK", DEFAULT_ATTR);

    cur_col = 0;
    cur_row = 3;
    cursor_on = 1;
    last_scancode = 0xFF;
    show_cursor(1);

    for (;;) {
        unsigned char t = vbl_ticks;
        unsigned char sc;

        if (t == prev_tick) {
            continue;
        }
        prev_tick = t;

        ++blink_cnt;
        if (blink_cnt >= 25) {
            blink_cnt = 0;
            cursor_on = (unsigned char)(cursor_on ^ 1);
            show_cursor(cursor_on);
        }

        sc = scan_keyboard();
        if (sc == 0xFF) {
            last_scancode = 0xFF;
            continue;
        }
        if (sc == last_scancode) {
            continue;
        }
        last_scancode = sc;

        {
            unsigned char ch = MO5_KEYMAP[sc >> 1];
            if (ch == 0x0D) {
                newline_prompt();
            } else if (ch == 0x08) {
                if (cur_col > 0) {
                    show_cursor(0);
                    --cur_col;
                    draw_char(cur_col, cur_row, ' ', DEFAULT_ATTR);
                    show_cursor(cursor_on);
                }
            } else if (ch != 0) {
                draw_char(cur_col, cur_row, ch, DEFAULT_ATTR);
                ++cur_col;
                if (cur_col >= SCREEN_COLS) {
                    cur_col = 0;
                    ++cur_row;
                    if (cur_row >= SCREEN_ROWS) {
                        cur_row = 3;
                    }
                }
                show_cursor(cursor_on);
            }
        }
    }

    return 0;
}
