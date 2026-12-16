# Coprocessor 1: arithmetic, conversions, comparisons and FP syscalls.
        .data
a:      .float 1.5
b:      .float 0.25
one:    .double 1.0
three:  .double 3
big:    .float 1e10
vals:   .float 2.5, 3.5, -1.5
        .text
        l.s   $f0, a
        l.s   $f1, b
        add.s $f12, $f0, $f1         # 1.75
        jal   pf
        li    $t0, 4
        mtc1  $t0, $f2
        cvt.s.w $f2, $f2
        mul.s $f3, $f12, $f2         # 7.0
        mov.s $f12, $f3
        jal   pf
        neg.s $f12, $f12             # -7.0
        jal   pf
        abs.s $f12, $f12             # 7.0
        jal   pf
        l.s   $f12, big              # 1.0E10
        jal   pf
        l.d   $f4, one
        l.d   $f6, three
        div.d $f12, $f4, $f6         # 0.3333333333333333
        jal   pd
        add.d $f8, $f4, $f4
        sqrt.d $f12, $f8             # 1.4142135623730951
        jal   pd
        cvt.d.s $f12, $f0            # 1.5
        jal   pd
        la    $s0, vals
        l.s   $f10, 0($s0)
        round.w.s $f11, $f10         # 2 (ties to even)
        jal   pw
        l.s   $f10, 4($s0)
        round.w.s $f11, $f10         # 4
        jal   pw
        l.s   $f10, 8($s0)
        floor.w.s $f11, $f10         # -2
        jal   pw
        ceil.w.s $f11, $f10          # -1
        jal   pw
        trunc.w.s $f11, $f3          # 7
        jal   pw
        c.lt.s $f1, $f0              # 0.25 < 1.5
        bc1f  wrong
        c.eq.s 2, $f0, $f1
        bc1t  2, wrong
        movt.s $f12, $f1, 2          # flag 2 is clear: no move
        movf.s $f12, $f0, 2          # moves 1.5
        jal   pf
        li    $v0, 6                 # read float, print it doubled
        syscall
        add.s $f12, $f0, $f0
        jal   pf
        li    $v0, 10
        syscall
wrong:  li    $v0, 17
        li    $a0, 3
        syscall

pf:     li    $v0, 2
        syscall
        j     nl
pd:     li    $v0, 3
        syscall
        j     nl
pw:     mfc1  $a0, $f11
        li    $v0, 1
        syscall
nl:     li    $v0, 11
        li    $a0, 10
        syscall
        jr    $ra
