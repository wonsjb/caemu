#include "mo5.h"

#define PROG_ADDR  BASIC_PROG_ADDR
#define PROG_LIMIT BASIC_PROG_LIMIT

#define ERR_NONE 0
#define ERR_SN   1
#define ERR_FC   2
#define ERR_UL   3
#define ERR_NF   4
#define ERR_RG   5
#define ERR_BS   6
#define ERR_OM   7
#define ERR_DZ   8
#define ERR_IO   9
#define ERR_OD   10

#define MAX_FOR   8
#define MAX_GOSUB 12

struct ForFrame {
    unsigned char var_idx;
    int end_val;
    int step_val;
    unsigned char *line_ptr;
    const char *stmt_pc;
    unsigned int line_num;
};

struct GosubFrame {
    unsigned char *line_ptr;
    const char *stmt_pc;
    unsigned int line_num;
};

static int vars[26];
static char str_vars[26][32];
static int arr_pool[256];
static unsigned int arr_off[26];
static unsigned int arr_len[26];
static unsigned int arr_used;

static struct ForFrame for_stack[MAX_FOR];
static unsigned char for_sp;

static struct GosubFrame gosub_stack[MAX_GOSUB];
static unsigned char gosub_sp;

static unsigned char *prog_end_ptr;
static unsigned char *run_line_ptr;
static const char *pc;
static unsigned int run_line_num;
static unsigned char running;
static unsigned char stop_exec;
static unsigned char jump_taken;
static unsigned char err_code;

static unsigned char *cont_line_ptr;
static const char *cont_pc;
static unsigned int cont_line_num;

static unsigned char *data_line_ptr;
static const char *data_pc;

static unsigned int rnd_seed;
static char str_tmp1[64];
static char str_tmp2[40];
static int cx0, cy0;
static unsigned char var_is_str;

#define IS_SPACE(c) ((c) == ' ' || (c) == '\t')
#define IS_DIGIT(c) ((c) >= '0' && (c) <= '9')
#define IS_ALPHA(c) (((c) >= 'A' && (c) <= 'Z') || ((c) >= 'a' && (c) <= 'z'))

#define MATCH_KW(kw) (match_kw_list(kw "\0") == 0)

static void skip_sp(void) { while (IS_SPACE(*pc)) ++pc; }

static unsigned char match_ch(char ch)
{
    skip_sp();
    if (*pc == ch) { ++pc; return 1; }
    return 0;
}

static signed char match_kw_list(const char *list)
{
    signed char idx = 0;
    skip_sp();
    while (*list) {
        const char *p = pc;
        while (*list && str_upper((unsigned char)*p) == (unsigned char)*list) { ++p; ++list; }
        if (*list == 0 && !IS_ALPHA(*p) && !IS_DIGIT(*p) && *p != '$') {
            pc = p;
            return idx;
        }
        while (*list++) {}
        ++idx;
    }
    return -1;
}

static void raise_err(unsigned char code)
{
    if (err_code == ERR_NONE) err_code = code;
}

static int sn0(void) { raise_err(ERR_SN); return 0; }

static unsigned char need_ch(char ch)
{
    if (!match_ch(ch)) { raise_err(ERR_SN); return 0; }
    return 1;
}

static void print_in_line(const char *prefix)
{
    vid_puts(prefix);
    if (running && run_line_num > 0) {
        vid_puts(" IN ");
        vid_put_uint(run_line_num);
    }
    vid_putc('\n');
}

static void basic_break(void)
{
    cont_line_ptr = run_line_ptr;
    cont_pc = pc;
    cont_line_num = run_line_num;
    print_in_line("BREAK");
}

static void print_error(void)
{
    if (err_code == ERR_NONE) return;
    vid_putc('?');
    vid_putc((unsigned char)"  SNFCULNFRGBSOMDZIOOD"[err_code * 2]);
    vid_putc((unsigned char)"  SNFCULNFRGBSOMDZIOOD"[err_code * 2 + 1]);
    print_in_line(" ERROR");
}

static unsigned int line_num_at(const unsigned char *p)
{
    return ((unsigned int)p[0] << 8) | p[1];
}

static unsigned char *find_line(unsigned int lnum)
{
    unsigned char *p = PROG_ADDR;
    while (p < prog_end_ptr) {
        unsigned int cur = line_num_at(p);
        if (cur == 0 || cur >= lnum) return p;
        p += p[2];
    }
    return prog_end_ptr;
}

static unsigned int str_len(const char *s)
{
    unsigned int n = 0;
    while (s[n]) ++n;
    return n;
}

static void append_str(char *dst, unsigned char *pos, unsigned char max_len, const char *src)
{
    while (*src && *pos + 1 < max_len) dst[(*pos)++] = *src++;
    dst[*pos] = 0;
}

static void clear_vars_only(void)
{
    unsigned char i;
    for (i = 0; i < 26; ++i) {
        vars[i] = 0;
        str_vars[i][0] = 0;
        arr_off[i] = 0;
        arr_len[i] = 0;
    }
    arr_used = 0;
    for_sp = 0;
    gosub_sp = 0;
    cont_line_ptr = 0;
    data_line_ptr = PROG_ADDR;
    data_pc = 0;
}

void basic_new(void)
{
    PROG_ADDR[0] = 0;
    PROG_ADDR[1] = 0;
    prog_end_ptr = PROG_ADDR;
    clear_vars_only();
}

void basic_init(void)
{
    rnd_seed = 0x5A3D;
    running = 0;
    err_code = ERR_NONE;
    basic_new();
}

unsigned int basic_free_bytes(void)
{
    return (unsigned int)(PROG_LIMIT - prog_end_ptr - 2);
}

static void store_line(unsigned int lnum, const char *text)
{
    unsigned char *pos;
    unsigned char *tail;
    unsigned int cur;
    unsigned char old_len = 0;
    unsigned char new_len;
    unsigned char tlen;
    unsigned int tlen_u;

    while (IS_SPACE(*text)) ++text;
    tlen_u = str_len(text);
    if (tlen_u > 246u) { raise_err(ERR_OM); return; }
    tlen = (unsigned char)tlen_u;
    new_len = (unsigned char)(tlen > 0 ? (tlen + 4u) : 0u);

    pos = find_line(lnum);
    cur = (pos < prog_end_ptr) ? line_num_at(pos) : 0u;
    if (cur == lnum) old_len = pos[2];

    if (new_len > old_len && prog_end_ptr + (new_len - old_len) + 2 >= PROG_LIMIT) {
        raise_err(ERR_OM);
        return;
    }

    tail = prog_end_ptr + 2;
    if (new_len < old_len) {
        unsigned char *src = pos + old_len;
        unsigned char *dst = pos + new_len;
        while (src < tail) *dst++ = *src++;
        prog_end_ptr -= (old_len - new_len);
    } else if (new_len > old_len) {
        unsigned char diff = (unsigned char)(new_len - old_len);
        unsigned char *src = tail;
        unsigned char *dst = tail + diff;
        unsigned char *stop_at = pos + old_len;
        while (src > stop_at) *--dst = *--src;
        prog_end_ptr += diff;
    }

    if (new_len > 0) {
        unsigned char i;
        pos[0] = (unsigned char)(lnum >> 8);
        pos[1] = (unsigned char)(lnum & 0xFF);
        pos[2] = new_len;
        for (i = 0; i <= tlen; ++i) pos[3 + i] = (unsigned char)text[i];
    }
    cont_line_ptr = 0;
    data_line_ptr = PROG_ADDR;
    data_pc = 0;
}

static unsigned int parse_uint_from(const char **sp)
{
    const char *p = *sp;
    unsigned int val = 0;
    while (IS_DIGIT(*p)) val = val * 10u + (unsigned int)(*p++ - '0');
    *sp = p;
    return val;
}

unsigned char basic_insert_ascii_line(const char *line)
{
    unsigned int lnum;
    const char *p = line;
    while (IS_SPACE(*p)) ++p;
    if (!IS_DIGIT(*p)) return 0;
    lnum = parse_uint_from(&p);
    if (lnum == 0) return 0;
    store_line(lnum, p);
    return 1;
}

void basic_list(unsigned int start_line, unsigned int end_line)
{
    unsigned char *p = PROG_ADDR;
    while (p < prog_end_ptr) {
        unsigned int cur = line_num_at(p);
        if (cur == 0) break;
        if (cur >= start_line && (end_line == 0 || cur <= end_line)) {
            vid_put_uint(cur);
            vid_putc(' ');
            vid_puts((const char *)(p + 3));
            vid_putc('\n');
        }
        if (io_stop_pressed()) { vid_puts("BREAK\n"); break; }
        p += p[2];
    }
}

/* ---------- Expression Evaluator ---------- */

static int eval_expr(void);
static void eval_str_expr(char *out, unsigned char max_len);
static void parse_coord(void);

static void eval_str1(void) { eval_str_expr(str_tmp1, sizeof(str_tmp1)); }

static int expect_paren_expr(void)
{
    int v;
    if (!need_ch('(')) return 0;
    v = eval_expr();
    (void)need_ch(')');
    return v;
}

static int hex_val(char c)
{
    unsigned char u = str_upper((unsigned char)c);
    if (u >= '0' && u <= '9') return (int)(u - '0');
    if (u >= 'A' && u <= 'F') return (int)(10 + u - 'A');
    return -1;
}

static unsigned int next_rnd(void)
{
    rnd_seed ^= rnd_seed << 7;
    rnd_seed ^= rnd_seed >> 9;
    rnd_seed ^= rnd_seed << 8;
    return rnd_seed;
}

static int parse_var_index(void)
{
    unsigned char c;
    skip_sp();
    c = str_upper((unsigned char)*pc);
    if (c < 'A' || c > 'Z') return -1;
    ++pc;
    while (IS_ALPHA(*pc) || IS_DIGIT(*pc)) ++pc;
    if (*pc == '$') { ++pc; var_is_str = 1; } else var_is_str = 0;
    return (int)(c - 'A');
}

static int *alloc_array(unsigned char idx, int count)
{
    if (count <= 0) { raise_err(ERR_FC); return 0; }
    if (arr_used + (unsigned int)count > 256u) { raise_err(ERR_OM); return 0; }
    arr_off[idx] = arr_used;
    arr_len[idx] = (unsigned int)count;
    while (count-- > 0) arr_pool[arr_used++] = 0;
    return &arr_pool[arr_off[idx]];
}

static int *array_elem_ptr(unsigned char idx, int ai)
{
    if (arr_len[idx] == 0 && !alloc_array(idx, 11)) return 0;
    if (ai < 0 || (unsigned int)ai >= arr_len[idx]) { raise_err(ERR_BS); return 0; }
    return &arr_pool[arr_off[idx] + (unsigned int)ai];
}

static void set_str_var(unsigned char idx, const char *s)
{
    unsigned char p = 0;
    append_str(str_vars[idx], &p, 32, s);
}

static char *eval_substr_fn(signed char id, char *dst, char *end)
{
    char sbuf[40];
    unsigned char slen, start = 0, cnt = 255;
    int a1, a2 = 255;
    if (!need_ch('(')) return dst;
    eval_str_expr(sbuf, sizeof(sbuf));
    slen = (unsigned char)str_len(sbuf);
    a1 = need_ch(',') ? eval_expr() : 0;
    if (id == 6 && match_ch(',')) a2 = eval_expr();
    (void)need_ch(')');
    if (err_code != ERR_NONE) return dst;
    if (id == 6) {
        if (a1 < 1) { raise_err(ERR_FC); return dst; }
        start = (unsigned char)(a1 > 255 ? 255 : (a1 - 1));
        cnt = (unsigned char)(a2 <= 0 ? 0 : (a2 > 255 ? 255 : a2));
    } else {
        if (a1 < 0) a1 = 0;
        if ((unsigned int)a1 < 255u) cnt = (unsigned char)a1;
        if (id == 5) {
            if (cnt > slen) cnt = slen;
            start = (unsigned char)(slen - cnt);
        }
    }
    while (start < slen && cnt > 0 && dst < end) {
        *dst++ = sbuf[start++];
        --cnt;
    }
    return dst;
}

static unsigned char eval_one_str_atom(char *out, unsigned char max_len)
{
    char *dst = out;
    char *end = out + max_len - 1;
    signed char id;
    skip_sp();
    if (*pc == '"') {
        ++pc;
        while (*pc && *pc != '"') { if (dst < end) *dst++ = *pc; ++pc; }
        if (*pc == '"') ++pc;
        goto done_s;
    }
    id = match_kw_list("CHR$\0HEX$\0INKEY$\0STR$\0LEFT$\0RIGHT$\0MID$\0");
    if (id == 0 || id == 1 || id == 3) {
        int v = expect_paren_expr();
        if (id == 0) {
            if (dst < end) *dst++ = (char)v;
        } else if (id == 1) {
            unsigned int uv = (unsigned int)v;
            unsigned char started = 0, i;
            for (i = 0; i < 4; ++i) {
                unsigned char nib = (unsigned char)((uv >> 12) & 0x0F);
                uv <<= 4;
                if ((nib || started || i == 3) && dst < end) {
                    started = 1;
                    *dst++ = (char)(nib + (nib < 10 ? '0' : ('A' - 10)));
                }
            }
        } else {
            char tmp[6];
            unsigned char ti = fmt_uint((unsigned int)(v < 0 ? -v : v), tmp);
            if (dst < end) *dst++ = (char)(v < 0 ? '-' : ' ');
            while (ti > 0 && dst < end) *dst++ = tmp[--ti];
        }
        goto done_s;
    }
    if (id == 2) {
        unsigned char k = io_poll_key();
        if (k != 0 && dst < end) *dst++ = (char)k;
        goto done_s;
    }
    if (id >= 4) {
        dst = eval_substr_fn(id, dst, end);
        goto done_s;
    }
    if (IS_ALPHA(*pc)) {
        const char *save = pc;
        int idx = parse_var_index();
        if (idx >= 0 && var_is_str) {
            const char *src = str_vars[idx];
            while (*src && dst < end) *dst++ = *src++;
            goto done_s;
        }
        pc = save;
    }
    out[0] = 0;
    return 0;

done_s:
    *dst = 0;
    return 1;
}

static void eval_str_expr(char *out, unsigned char max_len)
{
    unsigned char pos = 0;
    out[0] = 0;
    do {
        if (!eval_one_str_atom(str_tmp2, sizeof(str_tmp2))) { raise_err(ERR_SN); return; }
        append_str(out, &pos, max_len, str_tmp2);
    } while (match_ch('+'));
}

static unsigned char looks_like_str_expr(void)
{
    const char *p;
    skip_sp();
    p = pc;
    if (*p == '"') return 1;
    if (IS_ALPHA(*p)) {
        while (IS_ALPHA(*p) || IS_DIGIT(*p)) ++p;
        if (*p == '$') return 1;
    }
    return 0;
}

static int eval_expr_str(const char *s)
{
    const char *save = pc;
    int v;
    pc = s;
    v = eval_expr();
    pc = save;
    return v;
}

static int eval_primary(void)
{
    signed char fn;
    skip_sp();
    if (*pc == '(') return expect_paren_expr();
    if ((pc[0] == '&' && str_upper((unsigned char)pc[1]) == 'H') || *pc == '$') {
        unsigned int val = 0;
        int d;
        pc += (*pc == '$') ? 1 : 2;
        if (hex_val(*pc) < 0) return sn0();
        while ((d = hex_val(*pc)) >= 0) { val = (val << 4) | (unsigned int)d; ++pc; }
        return (int)val;
    }
    if (IS_DIGIT(*pc)) return (int)parse_uint_from(&pc);
    fn = match_kw_list("ABS\0SGN\0INT\0RND\0PEEK\0POINT\0FRE\0TIMER\0POS\0CSRLIN\0ASC\0LEN\0VAL\0");
    if (fn >= 0) {
        int v;
        if (fn == 7) return (int)(vbl_ticks16 & 0x7FFF);
        if (fn == 6 || fn == 8 || fn == 9) {
            if (match_ch('(')) { (void)eval_expr(); (void)need_ch(')'); }
            if (fn == 8) return (int)cur_col + 1;
            if (fn == 9) return (int)cur_row + 1;
            return (int)basic_free_bytes();
        }
        if (fn == 5) {
            parse_coord();
            return vid_point(cx0, cy0);
        }
        if (fn >= 10) {
            if (!need_ch('(')) return 0;
            eval_str1();
            (void)need_ch(')');
            if (fn == 11) return (int)str_len(str_tmp1);
            if (fn == 12) return eval_expr_str(str_tmp1);
            if (str_tmp1[0] == 0) { raise_err(ERR_FC); return 0; }
            return (int)(unsigned char)str_tmp1[0];
        }
        v = expect_paren_expr();
        if (fn == 0) return (v < 0) ? -v : v;
        if (fn == 1) return (v > 0) ? 1 : (v < 0 ? -1 : 0);
        if (fn == 2) return v;
        if (fn == 3) return (v <= 1) ? (int)(next_rnd() & 0x7FFF) : (int)(next_rnd() % (unsigned int)v);
        return (int)(*(unsigned char *)(unsigned int)v);
    }
    if (IS_ALPHA(*pc)) {
        int idx = parse_var_index();
        if (idx < 0 || var_is_str) return sn0();
        if (match_ch('(')) {
            int ai = eval_expr(), *slot;
            (void)need_ch(')');
            slot = array_elem_ptr((unsigned char)idx, ai);
            return slot ? *slot : 0;
        }
        return vars[idx];
    }
    return sn0();
}

static int eval_unary(void);

static int eval_pow(void)
{
    int base = eval_primary();
    if (match_ch('^')) {
        int exp = eval_unary();
        int res = 1;
        if (exp < 0) return 0;
        while (exp > 0) {
            if (exp & 1) res *= base;
            base *= base;
            exp >>= 1;
        }
        return res;
    }
    return base;
}

static int eval_unary(void)
{
    skip_sp();
    if (*pc == '-') { ++pc; return -eval_unary(); }
    if (*pc == '+') { ++pc; return eval_unary(); }
    if (MATCH_KW("NOT")) return ~eval_unary();
    return eval_pow();
}

static int eval_mul(void)
{
    int v = eval_unary();
    for (;;) {
        skip_sp();
        if (*pc == '*') { ++pc; v *= eval_unary(); }
        else if (*pc == '/' || MATCH_KW("MOD")) {
            unsigned char is_mod = (unsigned char)(*pc != '/');
            int rhs;
            if (!is_mod) ++pc;
            rhs = eval_unary();
            if (rhs == 0) { raise_err(ERR_DZ); return 0; }
            if (is_mod) v %= rhs; else v /= rhs;
        } else break;
    }
    return v;
}

static int eval_add(void)
{
    int v = eval_mul();
    for (;;) {
        skip_sp();
        if (*pc == '+') { ++pc; v += eval_mul(); }
        else if (*pc == '-') { ++pc; v -= eval_mul(); }
        else break;
    }
    return v;
}

static unsigned char read_rel_mask(void)
{
    unsigned char mask = 0;
    skip_sp();
    while (*pc == '<' || *pc == '=' || *pc == '>') {
        if (*pc == '<') mask |= 1;
        else if (*pc == '=') mask |= 2;
        else mask |= 4;
        ++pc;
    }
    return mask;
}

static int eval_cmp(void)
{
    int lhs;
    if (looks_like_str_expr()) {
        const char *save = pc;
        unsigned char mask, i = 0, a, b, cbit;
        char rhs_s[36];
        eval_str_expr(str_tmp1, sizeof(str_tmp1));
        mask = read_rel_mask();
        if (mask == 0) { pc = save; goto numeric; }
        eval_str_expr(rhs_s, sizeof(rhs_s));
        while (str_tmp1[i] && str_tmp1[i] == rhs_s[i]) ++i;
        a = (unsigned char)str_tmp1[i];
        b = (unsigned char)rhs_s[i];
        cbit = (unsigned char)((a < b) ? 1 : (a == b ? 2 : 4));
        return (mask & cbit) ? -1 : 0;
    }

numeric:
    lhs = eval_add();
    for (;;) {
        unsigned char mask = read_rel_mask();
        int rhs;
        unsigned char cbit;
        if (mask == 0) break;
        rhs = eval_add();
        cbit = (unsigned char)((lhs < rhs) ? 1 : (lhs == rhs ? 2 : 4));
        lhs = (mask & cbit) ? -1 : 0;
    }
    return lhs;
}

static int eval_and(void)
{
    int v = eval_cmp();
    while (MATCH_KW("AND")) v &= eval_cmp();
    return v;
}

static int eval_expr(void)
{
    int v = eval_and();
    for (;;) {
        signed char op = match_kw_list("OR\0XOR\0");
        if (op == 0) v |= eval_and();
        else if (op == 1) v ^= eval_and();
        else break;
    }
    return v;
}

/* ---------- Statement Execution ---------- */

static void set_run_pos(unsigned char *lp, const char *p, unsigned int lnum)
{
    run_line_ptr = lp;
    pc = p;
    run_line_num = lnum;
    running = 1;
    jump_taken = 1;
}

static void jump_to_line(unsigned int target)
{
    unsigned char *p = find_line(target);
    if (p >= prog_end_ptr || line_num_at(p) != target) { raise_err(ERR_UL); return; }
    set_run_pos(p, (const char *)(p + 3), target);
}

static void push_gosub(void)
{
    struct GosubFrame *g;
    if (!running) { raise_err(ERR_FC); return; }
    if (gosub_sp >= MAX_GOSUB) { raise_err(ERR_OM); return; }
    g = &gosub_stack[gosub_sp++];
    g->line_ptr = run_line_ptr;
    g->stmt_pc = pc;
    g->line_num = run_line_num;
}

static void exec_stmt_list(unsigned char stop_on_else);

static const char KW_ELSE[] = "ELSE\0";

static void skip_to_else_or_end(void)
{
    unsigned char in_q = 0;
    while (*pc) {
        if (*pc == '"') { in_q ^= 1; ++pc; continue; }
        if (!in_q && !IS_ALPHA(pc[-1]) && match_kw_list(KW_ELSE) == 0) return;
        ++pc;
    }
}

static void parse_coord(void)
{
    if (!need_ch('(')) return;
    cx0 = eval_expr();
    if (!need_ch(',')) return;
    cy0 = eval_expr();
    (void)need_ch(')');
}

static unsigned char advance_to_next_data(void)
{
    const char *save = pc;
    for (;;) {
        if (data_pc != 0) {
            pc = data_pc;
            skip_sp();
            if (*pc != 0 && *pc != ':') { data_pc = pc; pc = save; return 1; }
            if (*pc == ':') { ++pc; goto scan_stmt; }
            data_line_ptr += data_line_ptr[2];
            data_pc = 0;
        }
        if (data_line_ptr >= prog_end_ptr || line_num_at(data_line_ptr) == 0) { pc = save; return 0; }
        pc = (const char *)(data_line_ptr + 3);
    scan_stmt:
        while (*pc) {
            unsigned char in_q = 0;
            if (MATCH_KW("DATA")) { data_pc = pc; pc = save; return 1; }
            while (*pc) {
                if (*pc == '"') in_q ^= 1;
                else if (!in_q && *pc == ':') { ++pc; break; }
                ++pc;
            }
        }
        data_line_ptr += data_line_ptr[2];
        data_pc = 0;
    }
}

static void stmt_read(void)
{
    for (;;) {
        int idx = parse_var_index();
        unsigned char is_s = var_is_str;
        int *slot = 0;
        const char *save_pc;
        if (idx < 0) { raise_err(ERR_SN); return; }
        if (!is_s && match_ch('(')) {
            int ai = eval_expr();
            if (!need_ch(')')) return;
            slot = array_elem_ptr((unsigned char)idx, ai);
            if (!slot) return;
        }
        if (!advance_to_next_data()) { raise_err(ERR_OD); return; }
        save_pc = pc;
        pc = data_pc;
        skip_sp();
        if (is_s) {
            if (*pc == '"') {
                eval_str1();
                set_str_var((unsigned char)idx, str_tmp1);
            } else {
                char *dst = str_vars[idx];
                unsigned char p = 0;
                while (*pc && *pc != ',' && *pc != ':' && p < 31) dst[p++] = *pc++;
                while (p > 0 && IS_SPACE(dst[p - 1])) --p;
                dst[p] = 0;
            }
        } else {
            int val = eval_expr();
            if (slot) *slot = val; else vars[idx] = val;
        }
        (void)match_ch(',');
        data_pc = pc;
        pc = save_pc;
        if (err_code != ERR_NONE || !match_ch(',')) break;
    }
}

static void stmt_print(void)
{
    unsigned char trailing_semi = 0;
    skip_sp();
    while (*pc && *pc != ':' && match_kw_list(KW_ELSE) < 0) {
        signed char fmt;
        int v;
        trailing_semi = 0;
        fmt = match_kw_list("TAB\0SPC\0");
        if (fmt >= 0) {
            int n = expect_paren_expr();
            if (err_code != ERR_NONE) return;
            if (fmt == 0) { while ((int)cur_col < n && cur_col + 1 < SCREEN_COLS) vid_putc(' '); }
            else { while (n-- > 0) vid_putc(' '); }
        } else if (looks_like_str_expr()) {
            const char *save = pc;
            eval_str1();
            skip_sp();
            if (*pc == '<' || *pc == '=' || *pc == '>') {
                pc = save;
                goto print_num;
            }
            vid_puts(str_tmp1);
        } else {
        print_num:
            v = eval_expr();
            if (v >= 0) vid_putc(' ');
            vid_put_int(v);
        }
        if (err_code != ERR_NONE) return;
        if (match_ch(';')) trailing_semi = 1;
        else if (match_ch(',')) {
            vid_putc('\t');
            trailing_semi = 1;
        } else break;
        skip_sp();
    }
    if (!trailing_semi) vid_putc('\n');
}

static void stmt_input(void)
{
    char ibuf[64];
    int idx;
    skip_sp();
    if (*pc == '"') {
        eval_str1();
        vid_puts(str_tmp1);
        if (!match_ch(';')) (void)match_ch(',');
    }
    vid_puts("? ");
    idx = parse_var_index();
    if (idx < 0) { raise_err(ERR_SN); return; }
    if (io_read_line(ibuf, sizeof(ibuf)) != 1) { stop_exec = 1; return; }
    if (var_is_str) {
        set_str_var((unsigned char)idx, ibuf);
    } else {
        vars[idx] = eval_expr_str(ibuf);
    }
}

static void stmt_gfx(signed char kw)
{
    if (kw == 22) { vid_cls(); return; }
    if (kw <= 24) {
        unsigned char cols[3];
        unsigned char i;
        cols[0] = vid_fg; cols[1] = vid_bg; cols[2] = vid_border;
        for (i = 0; i < 3; ++i) {
            skip_sp();
            if (*pc && *pc != ':' && *pc != ',') cols[i] = (unsigned char)eval_expr();
            if (i == 2 || !match_ch(',')) break;
        }
        vid_set_colors(cols[0], cols[1], cols[2]);
        return;
    }
    if (kw == 25) {
        int c = eval_expr();
        int r = match_ch(',') ? eval_expr() : 0;
        vid_locate((unsigned char)(c < 0 ? 0 : c), (unsigned char)(r < 0 ? 0 : r));
        return;
    }
    parse_coord();
    if (kw <= 27) {
        unsigned char c = vid_fg;
        if (kw == 27) c = 0xFF;
        else if (match_ch(',')) c = (unsigned char)eval_expr();
        vid_pset(cx0, cy0, c);
        return;
    }
    if (kw == 31) {
        int r;
        unsigned char c = vid_fg;
        int ox = cx0, oy = cy0;
        if (!need_ch(',')) return;
        r = eval_expr();
        if (match_ch(',')) c = (unsigned char)eval_expr();
        vid_circle(ox, oy, r, c);
        return;
    }
    {
        unsigned char box_mode = (unsigned char)(kw == 30 ? 2 : (kw == 29 ? 1 : 0));
        int x0 = cx0, y0 = cy0;
        unsigned char c = vid_fg;
        if (!match_ch('-') && !match_ch(',')) { raise_err(ERR_SN); return; }
        parse_coord();
        if (match_ch(',')) {
            unsigned char ch;
            skip_sp();
            ch = str_upper((unsigned char)*pc);
            if (*pc != ',' && ch != 'B' && ch != 'F') c = (unsigned char)eval_expr();
            if (match_ch(',')) {
                skip_sp();
                ch = str_upper((unsigned char)*pc);
                if (ch == 'B' || ch == 'F') {
                    box_mode = (unsigned char)((ch == 'F') ? 2 : 1);
                    ++pc;
                    if (box_mode == 1 && str_upper((unsigned char)*pc) == 'F') { ++pc; box_mode = 2; }
                }
            }
        }
        if (box_mode) vid_rect(x0, y0, cx0, cy0, c, (unsigned char)(box_mode - 1));
        else vid_line(x0, y0, cx0, cy0, c);
    }
}

static void stmt_k7(signed char kw)
{
    if (kw <= 38) {
        unsigned char is_m = (unsigned char)(kw == 37);
        unsigned int off = 0;
        unsigned char auto_run = 0;
        str_tmp1[0] = 0;
        skip_sp();
        if (looks_like_str_expr()) eval_str1();
        if (is_m && match_ch(',')) {
            skip_sp();
            if (*pc != ',' && str_upper((unsigned char)*pc) != 'R') off = (unsigned int)eval_expr();
            if (match_ch(',')) {
                skip_sp();
                if (str_upper((unsigned char)*pc) == 'R') { ++pc; auto_run = 1; }
            }
        }
        if (!(is_m ? k7_loadm(str_tmp1, off, auto_run) : k7_load_basic(str_tmp1))) raise_err(ERR_IO);
    } else if (kw == 39) {
        unsigned int s, e, x = 0;
        eval_str1();
        if (!need_ch(',')) return;
        s = (unsigned int)eval_expr();
        if (!need_ch(',')) return;
        e = (unsigned int)eval_expr();
        if (match_ch(',')) x = (unsigned int)eval_expr();
        k7_savem(str_tmp1, s, e, x);
    } else if (kw == 40) {
        eval_str1();
        k7_save_basic(str_tmp1);
    } else {
        (void)k7_dir();
    }
}

static void exec_statement(void)
{
    signed char kw;

    skip_sp();
    if (*pc == 0 || *pc == ':' || *pc == '\'') {
        if (*pc == '\'') while (*pc) ++pc;
        return;
    }
    if (*pc == '?') { ++pc; stmt_print(); return; }

    kw = match_kw_list(
        "REM\0DATA\0RESTORE\0READ\0PRINT\0INPUT\0LET\0"
        "IF\0GOTO\0GOSUB\0RETURN\0ON\0FOR\0NEXT\0END\0STOP\0NEW\0CLEAR\0LIST\0RUN\0CONT\0DIM\0"
        "CLS\0COLOR\0SCREEN\0LOCATE\0PSET\0PRESET\0LINE\0BOX\0BOXF\0CIRCLE\0"
        "BEEP\0PLAY\0POKE\0EXEC\0WAIT\0LOADM\0LOAD\0SAVEM\0SAVE\0DIR\0CAT\0MEM\0FRE\0"
    );
    if (kw < 0) goto assign_var;
    if (kw >= 22 && kw <= 31) { stmt_gfx(kw); return; }
    if (kw >= 37 && kw <= 42) { stmt_k7(kw); return; }

    switch (kw) {
    case 0: while (*pc) ++pc; break;
    case 1: {
        unsigned char in_q = 0;
        while (*pc && (in_q || *pc != ':')) { if (*pc == '"') in_q ^= 1; ++pc; }
        break;
    }
    case 2:
        skip_sp();
        data_line_ptr = (*pc && *pc != ':') ? find_line((unsigned int)eval_expr()) : PROG_ADDR;
        data_pc = 0;
        break;
    case 3: stmt_read(); break;
    case 4: stmt_print(); break;
    case 5: stmt_input(); break;
    case 6:
    assign_var:
        if (IS_ALPHA(*pc)) {
            int idx = parse_var_index();
            if (idx < 0) { raise_err(ERR_SN); return; }
            if (var_is_str) {
                if (!need_ch('=')) return;
                eval_str1();
                if (err_code == ERR_NONE) set_str_var((unsigned char)idx, str_tmp1);
                return;
            }
            if (match_ch('(')) {
                int ai = eval_expr(), val, *slot;
                if (!need_ch(')') || !need_ch('=')) return;
                val = eval_expr();
                slot = array_elem_ptr((unsigned char)idx, ai);
                if (slot) *slot = val;
                return;
            }
            if (!need_ch('=')) return;
            vars[idx] = eval_expr();
        } else {
            raise_err(ERR_SN);
        }
        break;
    case 7: {
        int cond = eval_expr();
        if (err_code != ERR_NONE) return;
        if (!MATCH_KW("THEN")) (void)MATCH_KW("GOTO");
        if (!cond) skip_to_else_or_end();
        skip_sp();
        if (IS_DIGIT(*pc)) jump_to_line((unsigned int)eval_expr());
        else if (*pc) {
            exec_stmt_list((unsigned char)(cond != 0));
            if (cond && !jump_taken) while (*pc) ++pc;
        }
        break;
    }
    case 8:
    case 9: {
        unsigned int t = (unsigned int)eval_expr();
        if (err_code == ERR_NONE) {
            if (kw == 9) push_gosub();
            if (err_code == ERR_NONE) jump_to_line(t);
        }
        break;
    }
    case 10: {
        struct GosubFrame *g;
        if (gosub_sp == 0) { raise_err(ERR_RG); return; }
        g = &gosub_stack[--gosub_sp];
        set_run_pos(g->line_ptr, g->stmt_pc, g->line_num);
        break;
    }
    case 11: {
        int idx = eval_expr(), cur = 1;
        signed char kind = match_kw_list("GOTO\0GOSUB\0");
        unsigned int chosen = 0;
        if (kind < 0) { raise_err(ERR_SN); return; }
        do {
            unsigned int ln = (unsigned int)eval_expr();
            if (cur++ == idx) chosen = ln;
        } while (match_ch(','));
        if (chosen > 0) { if (kind == 1) push_gosub(); if (err_code == ERR_NONE) jump_to_line(chosen); }
        break;
    }
    case 12: {
        int vidx = parse_var_index();
        int start_v, end_v, step_v = 1;
        struct ForFrame *f;
        if (vidx < 0 || var_is_str || !need_ch('=')) { raise_err(ERR_SN); return; }
        start_v = eval_expr();
        if (!MATCH_KW("TO")) { raise_err(ERR_SN); return; }
        end_v = eval_expr();
        if (MATCH_KW("STEP")) step_v = eval_expr();
        if (err_code != ERR_NONE) return;
        vars[vidx] = start_v;
        if (!running) { raise_err(ERR_FC); return; }
        if (for_sp > 0 && for_stack[for_sp - 1].var_idx == (unsigned char)vidx) --for_sp;
        if (for_sp >= MAX_FOR) { raise_err(ERR_OM); return; }
        f = &for_stack[for_sp++];
        f->var_idx = (unsigned char)vidx;
        f->end_val = end_v;
        f->step_val = step_v;
        f->line_ptr = run_line_ptr;
        f->stmt_pc = pc;
        f->line_num = run_line_num;
        break;
    }
    case 13: {
        int vidx = -1, next_val;
        struct ForFrame *f;
        skip_sp();
        if (IS_ALPHA(*pc)) {
            vidx = parse_var_index();
            if (var_is_str) { raise_err(ERR_SN); return; }
        }
        while (for_sp > 0 && vidx >= 0 && for_stack[for_sp - 1].var_idx != (unsigned char)vidx) --for_sp;
        if (for_sp == 0) { raise_err(ERR_NF); return; }
        f = &for_stack[for_sp - 1];
        next_val = vars[f->var_idx] + f->step_val;
        vars[f->var_idx] = next_val;
        if ((f->step_val >= 0 && next_val <= f->end_val) ||
            (f->step_val < 0 && next_val >= f->end_val)) {
            set_run_pos(f->line_ptr, f->stmt_pc, f->line_num);
        } else {
            --for_sp;
        }
        break;
    }
    case 15:
        if (running) basic_break();
    case 14:
        stop_exec = 1;
        break;
    case 16: basic_new(); stop_exec = 1; break;
    case 17: clear_vars_only(); break;
    case 18: {
        unsigned int a, b;
        skip_sp();
        a = IS_DIGIT(*pc) ? (unsigned int)eval_expr() : 0u;
        b = match_ch('-') ? (IS_DIGIT(*pc) ? (unsigned int)eval_expr() : 0u) : a;
        basic_list(a, b);
        break;
    }
    case 19: {
        unsigned int target = 0;
        skip_sp();
        if (*pc == '"') {
            eval_str1();
            if (!k7_load_basic(str_tmp1)) { raise_err(ERR_IO); return; }
        } else if (IS_DIGIT(*pc)) {
            target = (unsigned int)eval_expr();
        }
        clear_vars_only();
        if (target > 0) {
            running = 1;
            jump_to_line(target);
        } else if (prog_end_ptr > PROG_ADDR) {
            set_run_pos(PROG_ADDR, (const char *)(PROG_ADDR + 3), line_num_at(PROG_ADDR));
        }
        break;
    }
    case 20:
        if (cont_line_ptr != 0) {
            set_run_pos(cont_line_ptr, cont_pc, cont_line_num);
        } else raise_err(ERR_FC);
        break;
    case 21:
        do {
            int idx = parse_var_index();
            int n;
            if (idx < 0 || var_is_str || !need_ch('(')) { raise_err(ERR_SN); return; }
            n = eval_expr() + 1;
            if (!need_ch(')')) return;
            if (!alloc_array((unsigned char)idx, n)) return;
        } while (match_ch(','));
        break;
    case 32: io_beep(); break;
    case 33: eval_str1(); if (err_code == ERR_NONE) io_play_mml(str_tmp1); break;
    case 34: {
        unsigned int addr = (unsigned int)eval_expr();
        if (need_ch(',')) *(unsigned char *)addr = (unsigned char)eval_expr();
        break;
    }
    case 35: {
        unsigned int addr = (unsigned int)eval_expr();
        if (err_code == ERR_NONE) exec_code(addr);
        break;
    }
    case 36: {
        int frames = eval_expr();
        unsigned int start = vbl_ticks16;
        if (frames < 0) frames = 0;
        while ((unsigned int)(vbl_ticks16 - start) < (unsigned int)frames) {
            if (io_stop_pressed()) { stop_exec = 1; break; }
        }
        break;
    }
    default:
        vid_put_uint(basic_free_bytes());
        vid_puts(" FREE\n");
        break;
    }
}

static void exec_stmt_list(unsigned char stop_on_else)
{
    for (;;) {
        jump_taken = 0;
        exec_statement();
        if (err_code != ERR_NONE || stop_exec || jump_taken) return;
        if (stop_on_else && match_kw_list(KW_ELSE) == 0) return;
        if (!match_ch(':')) return;
        if (stop_on_else && match_kw_list(KW_ELSE) == 0) return;
    }
}

static void run_loop(void)
{
    while (running && !stop_exec && err_code == ERR_NONE) {
        if (io_stop_pressed()) { basic_break(); break; }
        jump_taken = 0;
        exec_statement();
        if (err_code != ERR_NONE || stop_exec) break;
        if (jump_taken || match_ch(':')) continue;
        run_line_ptr += run_line_ptr[2];
        if (run_line_ptr >= prog_end_ptr || line_num_at(run_line_ptr) == 0) break;
        run_line_num = line_num_at(run_line_ptr);
        pc = (const char *)(run_line_ptr + 3);
    }
    print_error();
    running = 0;
}

void basic_exec_command_line(const char *line)
{
    const char *p = line;
    err_code = ERR_NONE;
    stop_exec = 0;

    while (IS_SPACE(*p)) ++p;
    if (*p == 0) return;
    if (IS_DIGIT(*p)) {
        if (!basic_insert_ascii_line(p)) raise_err(ERR_SN);
        print_error();
        return;
    }

    running = 0;
    run_line_num = 0;
    pc = p;
    exec_stmt_list(0);
    if (err_code == ERR_NONE && running && !stop_exec) {
        run_loop();
        return;
    }
    print_error();
}
