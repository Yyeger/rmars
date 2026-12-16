# Strings, integers and characters through syscalls.
        .data
msg:    .asciiz "Hello, MIPS!\n"
        .text
main:   li   $v0, 4
        la   $a0, msg
        syscall
        li   $v0, 1
        li   $a0, -42
        syscall
        li   $v0, 11
        li   $a0, '\n'
        syscall
        li   $v0, 10
        syscall
