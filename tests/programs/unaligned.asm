        .data
x:      .byte 1
        .text
        la   $t0, x
        lw   $t1, 1($t0)
