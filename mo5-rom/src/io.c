#include "mo5.h"

/* Unshifted MO5 keymap indexed by (scancode >> 1) for scancodes 0x00..0x6E */
static const unsigned char KEY_NORMAL[56] = {
    'N',  0x08, 'J',  'H',  'U',  'Y',  '7',  '6',
    ',',  0,    'K',  'G',  'I',  'T',  '8',  '5',
    '.',  0,    'L',  'F',  'O',  'R',  '9',  '4',
    '@',  KEY_CODE_RIGHT, 'M', 'D', 'P', 'E', '0', '3',
    ' ',  KEY_CODE_DOWN,  'B', 'S', '/', 'Z', '-', '2',
    'X',  KEY_CODE_LEFT,  'V', 'Q', '*', 'A', '=', '1',
    'W',  KEY_CODE_UP,    'C', 0x0C, 0x0D, 0,  0,  0x03
};

/* Shifted MO5 keymap indexed by (scancode >> 1) */
static const unsigned char KEY_SHIFT[56] = {
    'N',  0x08, 'J',  'H',  'U',  'Y',  '\'', '&',
    ';',  0,    'K',  'G',  'I',  'T',  '(',  '%',
    ':',  0,    'L',  'F',  'O',  'R',  ')',  '$',
    '^',  KEY_CODE_RIGHT, 'M', 'D', 'P', 'E', '`', '#',
    ' ',  KEY_CODE_DOWN,  'B', 'S', '?', 'Z', '_', '"',
    'X',  KEY_CODE_LEFT,  'V', 'Q', ':', 'A', '+', '!',
    'W',  KEY_CODE_UP,    'C', 0x0C, 0x0D, 0,  0,  0x03
};

/* Octave-1 half-period delay iterations for C..B (12 semitones) */
static const unsigned int NOTE_HALF_OCT1[12] = {
    1700, 1604, 1514, 1430, 1350, 1274, 1202, 1134, 1070, 1010, 954, 900
};

static const char FR_NAMES[] = "DO\0RE\0MI\0FA\0SOL\0LA\0SI\0";
static const signed char FR_NOTES[7] = { 0, 2, 4, 5, 7, 9, 11 };

/* English 1-char notes A..G -> semitone index */
static const signed char ENG_NOTE[7] = { 9, 11, 0, 2, 4, 5, 7 };

static unsigned char last_sc;
static unsigned char repeat_timer;
static unsigned char prev_scan_tick;

void io_init(void)
{
    PIA_CRA = 0x00;
    PIA_PRA = 0x5F;
    PIA_CRA = 0x3C;

    PIA_CRB = 0x00;
    PIA_PRB = 0x7F;
    PIA_CRB = 0x07;

    last_sc = 0xFF;
    repeat_timer = 0;
    prev_scan_tick = 0;

    asm {
        ANDCC #$EF
    }
}

#define RAW_KEY_DOWN(sc) (PIA_PRB = (sc), (PIA_PRB & 0x80) == 0)

unsigned char str_upper(unsigned char c)
{
    return (c >= 'a' && c <= 'z') ? (unsigned char)(c - 'a' + 'A') : c;
}

unsigned char io_stop_pressed(void)
{
    return (unsigned char)RAW_KEY_DOWN(0x6E);
}

static unsigned char scan_raw_scancode(void)
{
    unsigned char sc;
    for (sc = 0; sc <= 0x6E; sc += 2) {
        if (sc == 0x6A || sc == 0x6C) continue;
        if (RAW_KEY_DOWN(sc)) return sc;
    }
    return 0xFF;
}

unsigned char io_poll_key(void)
{
    unsigned char sc = scan_raw_scancode();
    unsigned char t = vbl_ticks;
    unsigned char tick_diff = (unsigned char)(t - prev_scan_tick);
    unsigned char ch;

    prev_scan_tick = t;
    if (sc == 0xFF) {
        last_sc = 0xFF;
        repeat_timer = 0;
        return 0;
    }

    if (sc == last_sc) {
        if (tick_diff == 0) return 0;
        if (repeat_timer > tick_diff) {
            repeat_timer = (unsigned char)(repeat_timer - tick_diff);
            return 0;
        }
        repeat_timer = 4;
    } else {
        last_sc = sc;
        repeat_timer = 22;
    }

    if (RAW_KEY_DOWN(0x6A) && (sc == 0x10 || sc == 0x20)) {
        ch = (unsigned char)((sc == 0x10) ? '<' : '>');
    } else if ((sc >> 1) < 56) {
        ch = RAW_KEY_DOWN(0x70) ? KEY_SHIFT[sc >> 1] : KEY_NORMAL[sc >> 1];
    } else {
        ch = 0;
    }

    if (ch != 0) io_key_click();
    return ch;
}

unsigned char io_wait_key(void)
{
    unsigned char prev_t = vbl_ticks;
    unsigned char blink = 0;
    unsigned char cur_on = 1;

    vid_show_cursor(1);
    for (;;) {
        unsigned char k = io_poll_key();
        if (k != 0) {
            vid_show_cursor(0);
            return k;
        }
        if (vbl_ticks != prev_t) {
            prev_t = vbl_ticks;
            if (++blink >= 25) {
                blink = 0;
                cur_on ^= 1;
                vid_show_cursor(cur_on);
            }
        }
    }
}

unsigned char io_read_line(char *buf, unsigned char max_len)
{
    unsigned char pos = 0;
    for (;;) {
        unsigned char ch = io_wait_key();
        if (ch == 0x0D) {
            buf[pos] = 0;
            vid_putc('\n');
            return 1;
        }
        if (ch == 0x03) {
            buf[0] = 0;
            return 0;
        }
        if (ch == 0x0C) {
            buf[0] = 0;
            return 2;
        }
        if (ch == 0x08) {
            if (pos > 0) {
                --pos;
                vid_putc(0x08);
            }
        } else if (ch >= 0x20 && ch < 0x7F && pos + 1 < max_len) {
            buf[pos++] = (char)ch;
            vid_putc(ch);
        }
    }
}

void io_key_click(void)
{
    io_tone(64, 5);
}

void io_beep(void)
{
    io_tone(85, 95);
}

static unsigned char parse_small_num(const char **sp, unsigned char def_v)
{
    const char *s = *sp;
    unsigned char v = 0;
    if (*s < '0' || *s > '9') return def_v;
    while (*s >= '0' && *s <= '9') {
        v = (unsigned char)(v * 10 + (*s++ - '0'));
    }
    *sp = s;
    return v ? v : def_v;
}

void io_play_mml(const char *s)
{
    unsigned char octave = 3;
    unsigned char default_len = 4;
    unsigned char tempo = 5;

    while (*s) {
        unsigned char c = str_upper((unsigned char)*s++);
        signed char note = -1;
        unsigned char len, sh;
        unsigned int cycles;
        unsigned int half;
        unsigned int d;
        unsigned char is_rest;

        if (c == ' ' || c == ',' || c == ';') continue;

        if (c == 'O' || c == 'L' || c == 'T') {
            len = parse_small_num(&s, 0);
            if (len >= 1) {
                if (c == 'O' && len <= 5) octave = len;
                else if (c == 'L' && len <= 16) default_len = len;
                else if (c == 'T' && len <= 9) tempo = len;
            }
            continue;
        }
        is_rest = (unsigned char)(c == 'P' || (c == 'R' && str_upper((unsigned char)*s) != 'E'));
        if (!is_rest) {
            const char *fn = FR_NAMES;
            unsigned char i;
            for (i = 0; i < 7; ++i) {
                const char *sp = s;
                if (*fn == c) {
                    const char *p = fn + 1;
                    while (*p) {
                        if (str_upper((unsigned char)*sp++) != (unsigned char)*p++) goto next_fr;
                    }
                    s = sp;
                    note = FR_NOTES[i];
                    break;
                }
            next_fr:
                while (*fn++) {}
            }
            if (note < 0) {
                if (c >= 'A' && c <= 'G') note = ENG_NOTE[c - 'A'];
                else continue;
            }
            if (*s == '#' || *s == '+') { ++s; if (note < 11) ++note; }
            else if (*s == '-') { ++s; if (note > 0) --note; }
        }

        len = parse_small_num(&s, default_len);
        cycles = 540u / ((unsigned int)len * (unsigned int)tempo);
        if (is_rest) {
            for (d = (cycles + 4u) << 5; d > 0; --d) {}
            continue;
        }

        sh = (unsigned char)(octave - 1);
        half = NOTE_HALF_OCT1[note] >> sh;
        if (half < 20) half = 20;
        if (cycles < 12) cycles = 12;
        cycles <<= sh;
        if (cycles > 600) cycles = 600;

        io_tone(half, cycles);
        for (d = 180; d > 0; --d) {}
    }
}
