        section boot

_start          EXPORT
_vbl_ticks      EXPORT
_irq_handler    EXPORT
INILIB          EXPORT
_exit           EXPORT
_main           IMPORT

_start:
        ORCC    #$50            ; Mask IRQ and FIRQ during startup
        LDS     #$9FFF          ; Place stack at top of 32 KB user RAM
        CLRA
        TFR     A,DP            ; DP = $00

        ; Zero BSS workspace ($2100..$22FF)
        LDX     #$2100
_clr_bss:
        CLR     ,X+
        CMPX    #$2300
        BNE     _clr_bss

        JSR     _main

_exit:
        BRA     _exit

INILIB:
        RTS

_irq_handler:
        LDA     $A7C1           ; Reading PIA Port B clears IRQB1 flag
        INC     _vbl_ticks
        RTI

_dummy_isr:
        RTI

        endsection

        section bss
_vbl_ticks:
        RMB     1
        endsection

        section vectors
        FDB     $0000           ; $FFF0: Reserved
        FDB     _dummy_isr      ; $FFF2: SWI3
        FDB     _dummy_isr      ; $FFF4: SWI2
        FDB     _dummy_isr      ; $FFF6: FIRQ
        FDB     _irq_handler    ; $FFF8: IRQ
        FDB     _dummy_isr      ; $FFFA: SWI
        FDB     _dummy_isr      ; $FFFC: NMI
        FDB     _start          ; $FFFE: RESET
        endsection
