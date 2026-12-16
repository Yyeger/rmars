# Pseudo-instructions and the extra print syscalls.
        .eqv  PRINT_INT 1
        .data
nl:     .asciiz "\n"
bytes:  .byte 1, 2, 3
        .align 2
words:  .word 0:3, 0x7fffffff
        .text
        li   $t0, 0x12345678
        jal  hex
        li   $t0, -100000
        jal  int
        li   $t1, 7
        li   $t2, -7
        seq  $t0, $t1, 7
        jal  int
        sne  $t0, $t1, $t2
        jal  int
        sge  $t0, $t2, $t1
        jal  int
        sgt  $t0, $t1, $t2
        jal  int
        sgtu $t0, $t1, $t2          # unsigned: -7 is huge
        jal  int
        sle  $t0, $t2, -7
        jal  int
        abs  $t0, $t2
        jal  int
        neg  $t0, $t1
        jal  int
        not  $t0, $zero
        jal  int
        div  $t0, $t2, 2            # -3 (truncates toward zero)
        jal  int
        rem  $t0, $t2, 2            # -1
        jal  int
        divu $t0, $t1, $t1
        jal  int
        li   $t3, 0x80000001
        rol  $t0, $t3, 1            # 0x00000003
        jal  hex
        ror  $t0, $t3, 4            # 0x18000000
        jal  hex
        li   $t4, 4
        ror  $t0, $t3, $t4
        jal  hex
        lw   $t0, words+12
        jal  hex
        la   $t5, bytes
        lbu  $t0, 2($t5)
        jal  int
        addi $t0, $t1, 100000       # immediate too big for one word
        jal  int
        ori  $t0, $zero, 0x10000    # same, for logical ops
        jal  hex
        li   $t6, 0xffffffff
        mulu $t0, $t6, $t1          # low word of 0xffffffff*7
        jal  hex
        mfhi $t0                    # high word: 6
        jal  int
        li   $v0, 36                # print unsigned
        li   $a0, -1
        syscall
        li   $v0, 4
        la   $a0, nl
        syscall
        li   $v0, 35                # print binary
        li   $a0, 5
        syscall
        li   $v0, 10
        syscall

int:    li   $v0, PRINT_INT
        move $a0, $t0
        syscall
        j    newline
hex:    li   $v0, 34
        move $a0, $t0
        syscall
newline: li  $v0, 4
        la   $a0, nl
        syscall
        jr   $ra
