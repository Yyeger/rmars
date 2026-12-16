# Bubble sort over a .word array, printed space-separated.
        .data
arr:    .word 5, -3, 9, 0, 12, 7, -8, 1
n:      .word 8
sp:     .asciiz " "
        .text
        la   $s0, arr
        lw   $s1, n
outer:  li   $t0, 0              # swapped = 0
        li   $t1, 1              # i = 1
inner:  bge  $t1, $s1, check
        sll  $t2, $t1, 2
        add  $t2, $t2, $s0
        lw   $t3, -4($t2)
        lw   $t4, 0($t2)
        ble  $t3, $t4, next
        sw   $t4, -4($t2)
        sw   $t3, 0($t2)
        li   $t0, 1
next:   addi $t1, $t1, 1
        j    inner
check:  bnez $t0, outer
        li   $t1, 0
print:  beq  $t1, $s1, done
        sll  $t2, $t1, 2
        lw   $a0, arr($t2)
        li   $v0, 1
        syscall
        la   $a0, sp
        li   $v0, 4
        syscall
        addiu $t1, $t1, 1
        b    print
done:   li   $v0, 10
        syscall
