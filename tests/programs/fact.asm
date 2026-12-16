# Recursive factorial using the stack, jal and jr. Drops off the bottom at the end.
        .text
main:   li   $a0, 10
        jal  fact
        move $a0, $v0
        li   $v0, 1
        syscall
        j    end

fact:   addiu $sp, $sp, -8
        sw   $ra, 4($sp)
        sw   $a0, 0($sp)
        li   $v0, 1
        blez $a0, ret
        addi $a0, $a0, -1
        jal  fact
        lw   $a0, 0($sp)
        mul  $v0, $v0, $a0
ret:    lw   $ra, 4($sp)
        addiu $sp, $sp, 8
        jr   $ra
end:
