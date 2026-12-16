# Reads an integer and a string, echoes both.
        .data
buf:    .space 16
        .text
        li   $v0, 5
        syscall
        move $t0, $v0
        li   $v0, 8
        la   $a0, buf
        li   $a1, 16
        syscall
        li   $v0, 1
        addi $a0, $t0, 1
        syscall
        li   $v0, 11
        li   $a0, ' '
        syscall
        li   $v0, 4
        la   $a0, buf
        syscall
