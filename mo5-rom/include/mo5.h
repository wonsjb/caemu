#ifndef MO5_H
#define MO5_H

/* System MC6821 PIA registers ($A7C0..$A7C3) */
#define PIA_PRA (*(unsigned char *)0xA7C0)
#define PIA_PRB (*(unsigned char *)0xA7C1)
#define PIA_CRA (*(unsigned char *)0xA7C2)
#define PIA_CRB (*(unsigned char *)0xA7C3)

/* 8 KB bank-switched Video RAM window ($0000..$1F3F) */
#define MO5_VRAM ((unsigned char *)0x0000)

/* MO5 BASIC program store ($3000..$8FFF = 24,576 bytes; stack top $9FFF) */
#define BASIC_PROG_ADDR  ((unsigned char *)0x3000)
#define BASIC_PROG_LIMIT ((unsigned char *)0x9000)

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
#define SCREEN_PX_W 320
#define SCREEN_PX_H 200
#define VRAM_SIZE   8000

/* Key codes beyond ASCII returned by io_poll_key / io_wait_key */
#define KEY_CODE_UP    0x80
#define KEY_CODE_DOWN  0x81
#define KEY_CODE_RIGHT 0x82
#define KEY_CODE_LEFT  0x83

/* Stacked 6809 SWI register frame passed to mon_swi_dispatch */
struct SwiFrame {
    unsigned char cc;
    unsigned char a;
    unsigned char b;
    unsigned char dp;
    unsigned int x;
    unsigned int y;
    unsigned int u;
    unsigned int pc;
};

/* Incremented at 50 Hz by _irq_handler in crt0.asm */
extern unsigned char vbl_ticks;
extern unsigned int vbl_ticks16;

extern void exec_code(unsigned int addr);
extern unsigned int k7_next_edge(unsigned char *pol);
extern unsigned char k7_read_bit(unsigned char *pol);
extern int k7_read_byte(unsigned char *pol);
extern void k7_write_zero(void);
extern void k7_write_byte(unsigned char b);
extern void k7_delay_halfbit(void);
extern void vid_fill_plane(unsigned int val);
extern void vid_scroll_plane(unsigned int fill);
extern void vid_draw_cell(unsigned int off, const unsigned char *glyph, unsigned char attr, unsigned char pra_base);

/* font.c */
const unsigned char *font_glyph(unsigned char ch);

/* video.c */
extern unsigned char vid_fg;
extern unsigned char vid_bg;
extern unsigned char vid_border;
extern unsigned char cur_col;
extern unsigned char cur_row;

void vid_init(void);
void vid_cls(void);
void vid_set_colors(unsigned char fg, unsigned char bg, unsigned char border);
void vid_locate(unsigned char col, unsigned char row);
void vid_show_cursor(unsigned char visible);
void vid_draw_char(unsigned char col, unsigned char row, unsigned char ch, unsigned char attr);
void vid_putc(unsigned char ch);
void vid_puts(const char *s);
unsigned char fmt_uint(unsigned int v, char *buf6);
void vid_put_uint(unsigned int v);
void vid_put_int(int v);

void vid_pset(int x, int y, unsigned char color);
#define vid_preset(x, y) vid_pset((x), (y), 0xFF)
int  vid_point(int x, int y);
void vid_line(int x0, int y0, int x1, int y1, unsigned char color);
void vid_rect(int x0, int y0, int x1, int y1, unsigned char color, unsigned char fill);
void vid_circle(int cx, int cy, int r, unsigned char color);

/* io.c */
void io_init(void);
unsigned char str_upper(unsigned char c);
unsigned char io_poll_key(void);
unsigned char io_wait_key(void);
unsigned char io_read_line(char *buf, unsigned char max_len);
unsigned char io_stop_pressed(void);
extern void io_tone(unsigned int half_period_iters, unsigned int cycles);
void io_key_click(void);
void io_beep(void);
void io_play_mml(const char *s);

/* cassette.c */
void k7_motor_on(void);
void k7_motor_off(void);
unsigned char k7_dir(void);
unsigned char k7_load_basic(const char *filter);
unsigned char k7_save_basic(const char *name);
unsigned char k7_loadm(const char *filter, unsigned int offset, unsigned char auto_run);
unsigned char k7_savem(const char *name, unsigned int start, unsigned int end, unsigned int exec_addr);

/* basic.c */
void basic_init(void);
void basic_new(void);
unsigned int basic_free_bytes(void);
void basic_list(unsigned int start_line, unsigned int end_line);
unsigned char basic_insert_ascii_line(const char *line);
void basic_exec_command_line(const char *line);

#endif
