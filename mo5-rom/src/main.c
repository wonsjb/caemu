#include "mo5.h"

void mo5_main(void)
{
    char line_buf[80];

    io_init();
    vid_init();
    basic_init();

    vid_puts("MO5 BASIC 1.0\n(C) 2026 CAEMU OPEN ROM\n");
    vid_put_uint(basic_free_bytes());
    vid_puts(" BYTES FREE\n");

    for (;;) {
        unsigned char r;
        vid_puts("OK\n");
        r = io_read_line(line_buf, sizeof(line_buf));
        if (r == 0) {
            vid_puts("\nBREAK\n");
        } else if (r == 2) {
            vid_cls();
        } else if (line_buf[0] != 0) {
            basic_exec_command_line(line_buf);
        }
    }
}
