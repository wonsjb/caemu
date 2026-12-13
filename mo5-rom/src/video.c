#include "mo5.h"

unsigned char vid_fg;
unsigned char vid_bg;
unsigned char vid_border;
unsigned char cur_col;
unsigned char cur_row;

static unsigned char cursor_drawn;

static unsigned int cell_offset(unsigned char col, unsigned char row)
{
    return (unsigned int)row * 320u + (unsigned int)col;
}

static void select_couleur(void)
{
    PIA_PRA = (unsigned char)((vid_border & 0x0F) << 1);
}

static void select_forme(void)
{
    PIA_PRA = (unsigned char)(((vid_border & 0x0F) << 1) | 0x01);
}

static void toggle_cursor_xor(void)
{
    unsigned int off = cell_offset(cur_col, cur_row);
    unsigned char line;
    select_forme();
    for (line = 0; line < 8; ++line) {
        MO5_VRAM[off] ^= 0xFF;
        off += SCREEN_COLS;
    }
}

void vid_show_cursor(unsigned char visible)
{
    unsigned char want = visible ? 1 : 0;
    if (cursor_drawn != want) {
        toggle_cursor_xor();
        cursor_drawn = want;
    }
}

void vid_init(void)
{
    vid_fg = COLOR_BLUE;
    vid_bg = COLOR_CYAN;
    vid_border = COLOR_CYAN;
    vid_cls();
}

void vid_cls(void)
{
    unsigned char attr = MO5_ATTR(vid_fg, vid_bg);
    cursor_drawn = 0;
    cur_col = 0;
    cur_row = 0;
    select_couleur();
    vid_fill_plane(((unsigned int)attr << 8) | (unsigned int)attr);
    select_forme();
    vid_fill_plane(0x0000);
}

void vid_set_colors(unsigned char fg, unsigned char bg, unsigned char border)
{
    vid_fg = fg & 0x0F;
    vid_bg = bg & 0x0F;
    vid_border = border & 0x0F;
    select_forme();
}

void vid_locate(unsigned char col, unsigned char row)
{
    unsigned char prev = cursor_drawn;
    vid_show_cursor(0);
    cur_col = (col < SCREEN_COLS) ? col : (SCREEN_COLS - 1);
    cur_row = (row < SCREEN_ROWS) ? row : (SCREEN_ROWS - 1);
    vid_show_cursor(prev);
}

static void vid_scroll_up(void)
{
    unsigned char attr = MO5_ATTR(vid_fg, vid_bg);
    select_couleur();
    vid_scroll_plane(((unsigned int)attr << 8) | (unsigned int)attr);
    select_forme();
    vid_scroll_plane(0x0000);
}

void vid_draw_char(unsigned char col, unsigned char row, unsigned char ch, unsigned char attr)
{
    vid_draw_cell(cell_offset(col, row), font_glyph(ch), attr, (unsigned char)((vid_border & 0x0F) << 1));
}

static void advance_line(void)
{
    cur_col = 0;
    ++cur_row;
    if (cur_row >= SCREEN_ROWS) {
        vid_scroll_up();
        cur_row = SCREEN_ROWS - 1;
    }
}

void vid_putc(unsigned char ch)
{
    vid_show_cursor(0);

    if (ch == '\r') { cur_col = 0; return; }
    if (ch == '\n') {
        advance_line();
    } else if (ch == 0x08) {
        if (cur_col > 0) --cur_col;
        else if (cur_row > 0) { --cur_row; cur_col = SCREEN_COLS - 1; }
        vid_draw_char(cur_col, cur_row, ' ', MO5_ATTR(vid_fg, vid_bg));
    } else if (ch == 0x09) {
        do { vid_putc(' '); } while (cur_col & 7);
    } else if (ch == 0x0C) {
        vid_cls();
    } else if (ch == 0x07) {
        io_beep();
    } else if (ch >= 0x20 && ch <= 0x7E) {
        vid_draw_char(cur_col, cur_row, ch, MO5_ATTR(vid_fg, vid_bg));
        if (++cur_col >= SCREEN_COLS) advance_line();
    }
}

void vid_puts(const char *s)
{
    while (*s) {
        vid_putc((unsigned char)*s++);
    }
}

unsigned char fmt_uint(unsigned int v, char *buf6)
{
    unsigned char i = 0;
    do {
        buf6[i++] = (char)('0' + (v % 10u));
        v /= 10u;
    } while (v > 0);
    return i;
}

void vid_put_uint(unsigned int v)
{
    char buf[6];
    unsigned char i = fmt_uint(v, buf);
    while (i > 0) {
        vid_putc((unsigned char)buf[--i]);
    }
}

void vid_put_int(int v)
{
    if (v < 0) {
        vid_putc('-');
        v = -v;
    }
    vid_put_uint((unsigned int)v);
}

/* ---------- 320x200 Pixel Graphics ---------- */

static unsigned int px_off;
static unsigned char px_mask;

static unsigned char px_addr(int x, int y)
{
    if (x < 0 || x >= SCREEN_PX_W || y < 0 || y >= SCREEN_PX_H) return 0;
    px_off = (unsigned int)y * 40u + ((unsigned int)x >> 3);
    px_mask = (unsigned char)(0x80 >> (x & 7));
    return 1;
}

void vid_pset(int x, int y, unsigned char color)
{
    if (!px_addr(x, y)) return;
    if (color == 0xFF) {
        select_forme();
        MO5_VRAM[px_off] &= (unsigned char)(~px_mask);
    } else {
        select_couleur();
        MO5_VRAM[px_off] = (unsigned char)((MO5_VRAM[px_off] & 0x0F) | ((color & 0x0F) << 4));
        select_forme();
        MO5_VRAM[px_off] |= px_mask;
    }
}

int vid_point(int x, int y)
{
    unsigned char pix;
    unsigned char attr;
    if (!px_addr(x, y)) return -1;
    select_forme();
    pix = MO5_VRAM[px_off] & px_mask;
    select_couleur();
    attr = MO5_VRAM[px_off];
    return pix ? (int)(attr >> 4) : (int)(attr & 0x0F);
}

void vid_line(int x0, int y0, int x1, int y1, unsigned char color)
{
    int dx = (x1 >= x0) ? (x1 - x0) : (x0 - x1);
    int sx = (x0 < x1) ? 1 : -1;
    int dy = -((y1 >= y0) ? (y1 - y0) : (y0 - y1));
    int sy = (y0 < y1) ? 1 : -1;
    int err = dx + dy;
    int e2;

    for (;;) {
        vid_pset(x0, y0, color);
        if (x0 == x1 && y0 == y1) break;
        e2 = err << 1;
        if (e2 >= dy) { err += dy; x0 += sx; }
        if (e2 <= dx) { err += dx; y0 += sy; }
    }
}

void vid_rect(int x0, int y0, int x1, int y1, unsigned char color, unsigned char fill)
{
    if (fill) {
        int t;
        if (y0 > y1) { t = y0; y0 = y1; y1 = t; }
        for (t = y0; t <= y1; ++t) vid_line(x0, t, x1, t, color);
    } else {
        vid_line(x0, y0, x1, y0, color);
        vid_line(x0, y1, x1, y1, color);
        vid_line(x0, y0, x0, y1, color);
        vid_line(x1, y0, x1, y1, color);
    }
}

static int cir_cx, cir_cy;
static unsigned char cir_c;

static void plot4(int dx, int dy)
{
    vid_pset(cir_cx + dx, cir_cy + dy, cir_c);
    vid_pset(cir_cx - dx, cir_cy + dy, cir_c);
    vid_pset(cir_cx + dx, cir_cy - dy, cir_c);
    vid_pset(cir_cx - dx, cir_cy - dy, cir_c);
}

void vid_circle(int cx, int cy, int r, unsigned char color)
{
    int x = 0;
    int y = r;
    int d = 1 - r;
    if (r < 0) return;
    cir_cx = cx;
    cir_cy = cy;
    cir_c = color;
    while (x <= y) {
        plot4(x, y);
        plot4(y, x);
        if (d < 0) {
            d += (x << 1) + 3;
        } else {
            d += ((x - y) << 1) + 5;
            --y;
        }
        ++x;
    }
}
