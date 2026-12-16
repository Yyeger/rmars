# Seeded random numbers match java.util.Random, as in MARS.
        .text
        li   $v0, 40
        li   $a0, 0
        li   $a1, 42
        syscall
        li   $t0, 3
loop:   li   $v0, 42
        li   $a0, 0
        li   $a1, 100
        syscall
        li   $v0, 1
        syscall
        li   $v0, 11
        li   $a0, ' '
        syscall
        addi $t0, $t0, -1
        bgtz $t0, loop
