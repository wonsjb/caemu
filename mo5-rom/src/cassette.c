#include "mo5.h"

unsigned char k7_wr_lvl;
static unsigned char k7_pol;
static unsigned char blk_buf[256];
static unsigned char blk_len;
static char k7_line_buf[80];

void k7_motor_on(void)
{
    PIA_CRA = 0x34; /* CA2 = 0 (motor ON), ORA selected */
    k7_pol = (unsigned char)(PIA_PRA & 0x80);
    k7_wr_lvl = 0;
}

void k7_motor_off(void)
{
    PIA_CRA = 0x3C; /* CA2 = 1 (motor OFF), ORA selected */
}

static unsigned char k7_read_block(void)
{
    unsigned int sync = 0;
    unsigned char typ, raw_len, sz2, i, *bp;
    unsigned char sum = 0;
    unsigned char retries = 0;

    asm {
        ORCC #$50
    }
    k7_pol = (unsigned char)(PIA_PRA & 0x80);
    PIA_PRB = 0x6E;
    if (k7_next_edge(&k7_pol) == 0) goto rx_err;

    for (;;) {
        unsigned char b = k7_read_bit(&k7_pol);
        if (b == 0xFF) {
            if (++retries >= 3 || (PIA_PRB & 0x80) == 0) goto rx_err;
            continue;
        }
        sync = (sync << 1) | (unsigned int)b;
        if (sync == 0x3C5A) break;
        if ((PIA_PRB & 0x80) == 0) goto rx_err;
    }

    {
        int t = k7_read_byte(&k7_pol);
        if (t < 0) goto rx_err;
        typ = (unsigned char)t;
        t = k7_read_byte(&k7_pol);
        if (t < 0) goto rx_err;
        raw_len = (unsigned char)t;
    }

    sz2 = (unsigned char)(raw_len - 1);
    bp = blk_buf;
    for (i = 0; i < sz2; ++i) {
        int v = k7_read_byte(&k7_pol);
        if (v < 0) goto rx_err;
        *bp++ = (unsigned char)v;
    }

    asm {
        ANDCC #$EF
    }

    blk_len = (unsigned char)(sz2 > 0 ? (sz2 - 1) : 0);
    if (typ == 0x01 && sz2 > 0) {
        for (i = 0; (unsigned char)(i + 1) < sz2; ++i) sum = (unsigned char)(sum + blk_buf[i]);
        if ((unsigned char)(sum + blk_buf[sz2 - 1]) != 0) return 0xFE;
    }
    return typ;

rx_err:
    asm {
        ANDCC #$EF
    }
    return 0xFE;
}

static void k7_write_block(unsigned char typ, const unsigned char *data, unsigned char len)
{
    unsigned int zeros = (typ == 0x01) ? 120u : 400u;
    unsigned char i;
    unsigned char sum = 0;

    asm {
        ORCC #$50
    }
    while (zeros--) k7_write_zero();
    for (i = 0; i < 12; ++i) k7_write_byte(0x01);
    k7_write_byte(0x3C);
    k7_write_byte(0x5A);
    k7_write_byte(typ);
    k7_write_byte((unsigned char)(len + 2));
    for (i = 0; i < len; ++i) {
        k7_write_byte(data[i]);
        sum = (unsigned char)(sum + data[i]);
    }
    k7_write_byte((unsigned char)(0 - sum));
    asm {
        ANDCC #$EF
    }
}

static void format_hdr_name(char *out13)
{
    unsigned char i, p = 0;
    for (i = 0; i < 11; ++i) {
        unsigned char c = blk_buf[i];
        if (c < 0x20 || c >= 0x7F) c = ' ';
        if (i == 8) out13[p++] = '.';
        if (i >= 8 || c != ' ') out13[p++] = (char)c;
    }
    out13[p] = 0;
}

static unsigned char name_matches(const char *filter, const char *hdr_name)
{
    if (filter == 0) return 1;
    while (*filter) {
        if (str_upper((unsigned char)*filter++) != (unsigned char)*hdr_name++) return 0;
    }
    return 1;
}

static void make_header_payload(const char *name, const char *ext3, unsigned char ftype)
{
    unsigned char i;
    for (i = 0; i < 16; ++i) blk_buf[i] = (unsigned char)(i < 8 ? ' ' : (i < 11 ? ext3[i - 8] : 0));
    for (i = 0; i < 8 && *name && *name != '.'; ++i) blk_buf[i] = str_upper((unsigned char)*name++);
    blk_buf[11] = ftype;
}

static unsigned char k7_scan(const char *filter, unsigned char want_type)
{
    unsigned char count = 0;
    vid_puts("Searching...\n");
    for (;;) {
        unsigned char typ = k7_read_block();
        if (typ == 0xFE) return count;
        if (typ == 0x00 && blk_len >= 12) {
            char name[14];
            format_hdr_name(name);
            if (want_type == 0xFE) {
                vid_puts(name);
                vid_putc('\n');
                ++count;
            } else if (name_matches(filter, name) && blk_buf[11] == want_type) {
                vid_puts("Found: ");
                vid_puts(name);
                vid_putc('\n');
                return 1;
            }
        }
    }
}

unsigned char k7_dir(void)
{
    unsigned char c;
    k7_motor_on();
    c = k7_scan(0, 0xFE);
    k7_motor_off();
    return c;
}

static unsigned char k7_load_common(const char *filter, unsigned char is_bin, unsigned int offset, unsigned char auto_run)
{
    unsigned char lpos = 0, st = 0, flag = 0, have_exec = 0;
    unsigned int clen = 0, addr = 0, exec_addr = 0;

    k7_motor_on();
    if (!k7_scan(filter, (unsigned char)(is_bin ? 2 : 0))) {
        k7_motor_off();
        return 0;
    }

    if (!is_bin) basic_new();
    for (;;) {
        unsigned char i;
        unsigned char typ = k7_read_block();
        if (typ == 0xFF) break;
        if (typ == 0xFE) { k7_motor_off(); return 0; }
        if (typ != 0x01) continue;
        for (i = 0; i < blk_len; ++i) {
            unsigned char b = blk_buf[i];
            if (!is_bin) {
                if (b == '\r' || b == '\n') {
                    if (lpos > 0) {
                        k7_line_buf[lpos] = 0;
                        basic_insert_ascii_line(k7_line_buf);
                        lpos = 0;
                    }
                } else if (b >= 0x20 && b <= 0x7E && lpos < 78) {
                    k7_line_buf[lpos++] = (char)b;
                }
            } else if (st == 0) { flag = b; st = 1; }
            else if (st == 1) { clen = (unsigned int)b << 8; st = 2; }
            else if (st == 2) { clen |= (unsigned int)b; st = 3; }
            else if (st == 3) { addr = (unsigned int)b << 8; st = 4; }
            else if (st == 4) {
                addr |= (unsigned int)b;
                if (flag == 0xFF) { exec_addr = addr + offset; have_exec = 1; st = 6; }
                else st = (unsigned char)(clen ? 5 : 0);
            } else if (st == 5) {
                *(unsigned char *)(addr + offset) = b;
                ++addr;
                if (--clen == 0) st = 0;
            }
        }
    }
    if (!is_bin && lpos > 0) {
        k7_line_buf[lpos] = 0;
        basic_insert_ascii_line(k7_line_buf);
    }
    k7_motor_off();
    if (is_bin && auto_run && have_exec) exec_code(exec_addr);
    return 1;
}

unsigned char k7_load_basic(const char *filter)
{
    return k7_load_common(filter, 0, 0, 0);
}

static void k7_start_write(const char *name, const char *ext3, unsigned char ftype)
{
    k7_motor_on();
    make_header_payload(name, ext3, ftype);
    k7_write_block(0x00, blk_buf, 16);
}

static void k7_end_write(void)
{
    k7_write_block(0xFF, blk_buf, 0);
    k7_motor_off();
}

static unsigned char k7_flush_blk(unsigned char dlen)
{
    if (dlen > 0) k7_write_block(0x01, blk_buf, dlen);
    return 0;
}

unsigned char k7_save_basic(const char *name)
{
    unsigned char *prog = BASIC_PROG_ADDR;
    unsigned char dlen = 0;

    k7_start_write(name, "BAS", 0);

    for (;;) {
        unsigned int lnum = ((unsigned int)prog[0] << 8) | prog[1];
        unsigned char tlen = prog[2];
        unsigned char *txt = prog + 3;
        char tmp[6];
        unsigned char ti;

        if (lnum == 0) break;
        ti = fmt_uint(lnum, tmp);
        while (ti > 0) blk_buf[dlen++] = (unsigned char)tmp[--ti];
        blk_buf[dlen++] = ' ';
        while (*txt) {
            blk_buf[dlen++] = *txt++;
            if (dlen >= 240) dlen = k7_flush_blk(dlen);
        }
        blk_buf[dlen++] = '\r';
        if (dlen >= 180) dlen = k7_flush_blk(dlen);
        prog += tlen;
    }

    (void)k7_flush_blk(dlen);
    k7_end_write();
    return 1;
}

unsigned char k7_loadm(const char *filter, unsigned int offset, unsigned char auto_run)
{
    return k7_load_common(filter, 1, offset, auto_run);
}

static void k7_emit_bin_chunk(unsigned char flag, unsigned char n, unsigned int addr)
{
    blk_buf[0] = flag;
    blk_buf[1] = 0x00;
    blk_buf[2] = n;
    blk_buf[3] = (unsigned char)(addr >> 8);
    blk_buf[4] = (unsigned char)(addr & 0xFF);
}

unsigned char k7_savem(const char *name, unsigned int start, unsigned int end, unsigned int exec_addr)
{
    unsigned int cur = start;

    k7_start_write(name, "BIN", 2);

    while (cur <= end) {
        unsigned int rem = (end - cur) + 1;
        unsigned char n = (unsigned char)(rem > 192u ? 192u : rem);
        unsigned char i;
        k7_emit_bin_chunk(0x00, n, cur);
        for (i = 0; i < n; ++i) blk_buf[5 + i] = *(unsigned char *)(cur + i);
        k7_write_block(0x01, blk_buf, (unsigned char)(5 + n));
        cur += n;
        if (cur < start) break;
    }

    k7_emit_bin_chunk(0xFF, 0x00, exec_addr);
    k7_write_block(0x01, blk_buf, 5);
    k7_end_write();
    return 1;
}

/* ---------- Thomson MO5 Monitor SWI Dispatcher ---------- */

void mon_swi_dispatch(unsigned int fn_code, struct SwiFrame *f)
{
    switch ((unsigned char)fn_code) {
    case 0x02: vid_putc(f->b); break;
    case 0x0A: f->b = io_wait_key(); break;
    case 0x0C:
        f->b = io_poll_key();
        if (f->b != 0) f->cc |= 0x01; else f->cc &= 0xFE;
        break;
    case 0x14: io_beep(); break;
    case 0x20: {
        int v;
        k7_motor_on();
        v = k7_read_byte(&k7_pol);
        if (v < 0) f->cc |= 0x01;
        else { f->a = (unsigned char)v; f->cc &= 0xFE; }
        break;
    }
    case 0x22: k7_write_byte(f->a); break;
    default: break;
    }
}
