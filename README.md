# rmars

A MIPS32 assembler and simulator written in Rust, compatible with
[MARS](https://dpetersanderson.github.io/) (the MIPS Assembler and Runtime Simulator
by Pete Sanderson and Kenneth Vollmar, Missouri State University).

The goal is to run the `.asm` files written for MARS in computer architecture courses
unchanged, with the same output, from a single binary with no JVM and no dependencies.

```console
$ rmars hello.asm
Hello, MIPS!
```

## Install

```sh
cargo install --git https://github.com/eduardperreca/rmars
```

## Usage

```
rmars [--dump] [--regs] [--steps N] <file.asm>

  --dump      assemble only; print the text segment as hex words
  --regs      print the registers when the program ends
  --steps N   stop after N instructions
```

The exit status is the program's exit code (syscall 17), 1 on a runtime error and 2 on
an assembly error.

## What matches MARS

- Memory layout: `.text` at `0x00400000`, `.data` at `0x10010000`, heap at `0x10040000`,
  `$gp = 0x10008000`, `$sp = 0x7fffeffc`, little-endian.
- No branch delay slots (the MARS default). Execution starts at the first instruction
  and ends at syscall 10/17 or when it runs past the last instruction.
- Real machine code: instructions are encoded to 32-bit words and the simulator decodes
  those words. Basic instruction encodings were checked against `llvm-mc`.
- Basic instructions: integer ALU, shifts, `mult`/`div` and HI/LO, `mul`, `madd`/`msub`,
  `clz`/`clo`, `movz`/`movn`, all loads and stores including `lwl`/`lwr`/`swl`/`swr` and
  `ll`/`sc`, branches, jumps.
- Floating point (coprocessor 1): single and double arithmetic, `sqrt`/`abs`/`neg`/`mov`,
  `cvt`, `round`/`trunc`/`ceil`/`floor`, `c.eq`/`c.lt`/`c.le` with condition flags 0-7,
  `bc1t`/`bc1f`, conditional moves, `mfc1`/`mtc1`, `lwc1`/`swc1`/`ldc1`/`sdc1` and the
  `l.s`/`s.s`/`l.d`/`s.d` and `mfc1.d`/`mtc1.d` pseudo-instructions. Floats print like
  Java's `Float.toString`, as in MARS.
- Pseudo-instructions: `li`, `la`, `move`, `neg`, `not`, `abs`, `b`, `beqz`/`bnez`,
  `blt`/`bgt`/`ble`/`bge` (and unsigned), `seq`/`sne`/`sge`/`sgt`/`sle` (and unsigned),
  `rol`/`ror`, `mulu`, three-operand `div`/`rem`, `subi`, immediates of any size on ALU
  instructions and branches, and loads/stores from `label`, `label+4` or `label($reg)`.
- Directives: `.text`, `.data`, `.word`, `.half`, `.byte`, `.ascii`, `.asciiz`, `.space`,
  `.align`, `.float`, `.double`, `.eqv`, `.globl`, and `value:count` repetition.
- Syscalls 1–17, 30, 32, 34–36, 40–44. Seeded random numbers (40–44) use the
  same algorithm as `java.util.Random`, so they match MARS.
- Runtime errors (overflow on `add`/`addi`/`sub`, misaligned or out-of-range access,
  `break`) stop the program with a MARS-style message and the source line.

## Not yet

Exception handlers (`.ktext`, coprocessor 0), `.macro`,
`.include`, memory-mapped I/O, and the graphical interface.

## License

MIT
