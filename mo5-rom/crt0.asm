        section boot

_start           EXPORT
_vbl_ticks       EXPORT
_vbl_ticks16     EXPORT
_exec_code       EXPORT
_k7_next_edge    EXPORT
_k7_read_bit     EXPORT
_k7_read_byte    EXPORT
_k7_write_byte   EXPORT
_k7_write_zero   EXPORT
_k7_delay_halfbit EXPORT
_io_tone         EXPORT
_vid_fill_plane  EXPORT
_vid_scroll_plane EXPORT
_vid_draw_cell   EXPORT
_irq_handler     EXPORT
_swi_handler     EXPORT

_mo5_main        IMPORT
_mon_swi_dispatch IMPORT
_vid_border      IMPORT
_k7_wr_lvl       IMPORT
s_bss            IMPORT
l_bss            IMPORT

_start:
        ORCC    #$50            ; Mask IRQ and FIRQ during startup
        LDS     #$9FFF          ; Stack at top of 32 KB user RAM
        CLRA
        TFR     A,DP            ; DP = $00

        ; Zero the entire BSS segment linked by lwlink
        LDX     #s_bss
        LDY     #l_bss
        BEQ     _bss_done
_clr_bss:
        CLR     ,X+
        LEAY    -1,Y
        BNE     _clr_bss
_bss_done:

        JSR     _mo5_main

_exit:
        BRA     _exit

; void exec_code(unsigned int addr)
; CMOC pushes 16-bit arg before JSR: stack = [ret_hi, ret_lo, addr_hi, addr_lo]
_exec_code:
        JSR     [2,S]
        RTS

; unsigned int k7_next_edge(unsigned char *pol)
; 16 us/iter polling PA7 ($A7C0 bit 7). Updates *pol and returns tick count, or 0 on timeout.
_k7_next_edge:
        LDX     2,S
_k7_ne_x:
        LDY     #$0001
        LDA     ,X
        BMI     _k7_wait_lo
_k7_wait_hi:
        LDA     $A7C0
        BMI     _k7_got_hi
        LEAY    1,Y
        BNE     _k7_wait_hi
        CLRA
        CLRB
        RTS
_k7_got_hi:
        LDA     #$80
        STA     ,X
        TFR     Y,D
        RTS
_k7_wait_lo:
        LDA     $A7C0
        BPL     _k7_got_lo
        LEAY    1,Y
        BNE     _k7_wait_lo
        CLRA
        CLRB
        RTS
_k7_got_lo:
        CLR     ,X
        TFR     Y,D
        RTS

; Internal helper: X = &pol (preserved). Returns B = 0, 1, or $FF on timeout.
_k7_rb_x:
        BSR     _k7_ne_x
        CMPD    #0
        BEQ     _k7_rb_to
        CMPD    #32             ; threshold = 32 * 16 us = 512 us (between 417 and 833 us)
        BHS     _k7_rb_0
        BSR     _k7_ne_x        ; second half-bit of '1'
        CMPD    #0
        BEQ     _k7_rb_to
        LDB     #1
        RTS
_k7_rb_0:
        CLRB
        RTS
_k7_rb_to:
        LDB     #$FF
        RTS

; unsigned char k7_read_bit(unsigned char *pol)
_k7_read_bit:
        LDX     2,S
        BRA     _k7_rb_x

; int k7_read_byte(unsigned char *pol) -> 0..255 in D, or -1 ($FFFF) on timeout
_k7_read_byte:
        LDX     2,S
        LDA     #8
        PSHS    A               ; 1,S = bit counter (once val byte pushed)
        CLR     ,-S             ; 0,S = accumulated byte
_k7_rby_lp:
        BSR     _k7_rb_x
        CMPB    #$FF
        BEQ     _k7_rby_err
        LSL     ,S
        ORB     ,S
        STB     ,S
        DEC     1,S
        BNE     _k7_rby_lp
        LDB     ,S
        CLRA
        LEAS    2,S
        RTS
_k7_rby_err:
        LDD     #$FFFF
        LEAS    2,S
        RTS

; void k7_delay_halfbit(void) (~417 us @ 1 MHz)
_k7_delay_halfbit:
        LDB     #81
_k7_hb_lp:
        DECB
        BNE     _k7_hb_lp
        RTS

; Toggle PA6 tape output preserving border color in _vid_border
_k7_tog:
        LDA     _k7_wr_lvl
        EORA    #$40
        STA     _k7_wr_lvl
        LDA     _vid_border
        ANDA    #$0F
        ASLA
        ORA     _k7_wr_lvl
        ORA     #$01
        STA     $A7C0
        RTS

; void k7_write_zero(void)
_k7_write_zero:
        CLRA
        CLRB
        BRA     _k7_wbit_d

; Internal: write bit in Carry=B&1? Uses D non-zero for 1, 0 for 0
_k7_wbit_0:
        BSR     _k7_tog
        BSR     _k7_delay_halfbit
        BRA     _k7_delay_halfbit
_k7_wbit_d:
        TSTB
        BEQ     _k7_wbit_0
        BSR     _k7_tog
        BSR     _k7_delay_halfbit
        BSR     _k7_tog
        BRA     _k7_delay_halfbit

; void k7_write_byte(unsigned char b)
_k7_write_byte:
        LDA     3,S
        LDB     #8
_k7_wb_lp:
        PSHS    A,B
        ANDA    #$80
        TFR     A,B
        BSR     _k7_wbit_d
        PULS    A,B
        ASLA
        DECB
        BNE     _k7_wb_lp
        RTS

; void io_tone(unsigned int half_period_iters, unsigned int cycles)
; Stack: [ret(2), half(2), cycles(2)]
_io_tone:
        LDX     2,S             ; half_period_iters
        BEQ     _tone_done
        LDY     4,S             ; cycles
        BEQ     _tone_done
        ORCC    #$50
_tone_lp:
        LDA     #$01
        STA     $A7C1
        TFR     X,D
_tone_d1:
        SUBD    #1
        BNE     _tone_d1
        CLR     $A7C1
        TFR     X,D
_tone_d2:
        SUBD    #1
        BNE     _tone_d2
        LEAY    -1,Y
        BNE     _tone_lp
        ANDCC   #$EF
_tone_done:
        RTS

; void vid_fill_plane(unsigned int val)
_vid_fill_plane:
        LDX     #$0000
        LDD     2,S
_vfp_lp:
        STD     ,X++
        CMPX    #$1F40
        BLO     _vfp_lp
        RTS

; void vid_scroll_plane(unsigned int fill)
_vid_scroll_plane:
        LDX     #$0000
_vsp_cp:
        LDD     320,X
        STD     ,X++
        CMPX    #$1E00
        BLO     _vsp_cp
        LDD     2,S
_vsp_fl:
        STD     ,X++
        CMPX    #$1F40
        BLO     _vsp_fl
        RTS

; void vid_draw_cell(unsigned int off, const unsigned char *glyph, unsigned char attr, unsigned char pra_base)
; Stack: [ret(2), off(2), glyph(2), attr(2), pra_base(2)]
_vid_draw_cell:
        LDA     9,S             ; pra_base = (vid_border & 0x0F) << 1 (couleur bank)
        STA     $A7C0
        LDX     2,S             ; off
        LDB     7,S             ; attr
        LDA     #8
_vdc_c:
        STB     ,X
        LEAX    40,X
        DECA
        BNE     _vdc_c
        LDA     9,S
        ORA     #$01            ; forme bank
        STA     $A7C0
        LDX     2,S             ; off
        LDY     4,S             ; glyph
        LDA     #8
_vdc_f:
        LDB     ,Y+
        STB     ,X
        LEAX    40,X
        DECA
        BNE     _vdc_f
        RTS

; 50 Hz VBL IRQ handler triggered by PIA CB1 rising edge
_irq_handler:
        LDA     $A7C1           ; Read PRB to clear CB1 interrupt flag
        INC     _vbl_ticks
        LDD     _vbl_ticks16
        ADDD    #1
        STD     _vbl_ticks16
        RTI

; Thomson MO5 Monitor SWI call: SWI followed by FCB fn_code
; Frame at S: 0=CC, 1=A, 2=B, 3=DP, 4..5=X, 6..7=Y, 8..9=U, 10..11=PC
_swi_handler:
        LDX     10,S
        LDB     ,X+             ; B = inline SWI function code (1 byte)
        STX     10,S            ; Advance return PC past function byte
        CLRA                    ; D = (unsigned int)fn_code
        TFR     S,X             ; X = struct SwiFrame *
        PSHS    X               ; 2nd arg: frame pointer
        PSHS    D               ; 1st arg: function code
        JSR     _mon_swi_dispatch
        LEAS    4,S
        RTI

_dummy_isr:
        RTI

        endsection

        section bss
_vbl_ticks:
        RMB     1
_vbl_ticks16:
        RMB     2
        endsection

        section vectors
        FDB     $0000           ; $FFF0: Reserved
        FDB     _dummy_isr      ; $FFF2: SWI3
        FDB     _dummy_isr      ; $FFF4: SWI2
        FDB     _dummy_isr      ; $FFF6: FIRQ
        FDB     _irq_handler    ; $FFF8: IRQ
        FDB     _swi_handler    ; $FFFA: SWI
        FDB     _dummy_isr      ; $FFFC: NMI
        FDB     _start          ; $FFFE: RESET
        endsection
