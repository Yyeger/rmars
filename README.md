# rmars

A MIPS32 assembler and simulator written in Rust, compatible with
[MARS](https://dpetersanderson.github.io/) (the MIPS Assembler and Runtime Simulator
by Pete Sanderson and Kenneth Vollmar, Missouri State University).

The goal is to run the `.asm` files written for MARS in computer architecture courses
unchanged, with the same output, from a single native binary with no JVM.

Run `rmars` with no arguments for the desktop IDE, or give it a file to run it in the terminal:

```console
$ rmars hello.asm
Hello, MIPS!
```

## The IDE

- **Edit**: code editor with line numbers and syntax colours. Assembly errors are listed
  under Messages; click one to jump to its line. Files can be dropped on the window.
- **Execute**: the Text Segment (breakpoints, address, machine code, real instruction,
  source line; the next instruction is highlighted), the Data Segment (8 words per row,
  `.data`/heap/`$gp`/`$sp`/`.text`/MMIO or any address, hex, decimal or ASCII; words
  written by the last instruction are highlighted) and the Labels list.
- **Datapath**: the single-cycle CPU with the path of the last instruction lit up stage
  by stage (IF, ID, EX, MEM, WB), the values on the wires and the control signals on the
  units they drive. Hover a wire for its name and value; click a stage to stop there.
- **Pipeline**: the same run on a classic 5-stage pipeline. A chart with one row per
  instruction and one column per cycle shows stalls, forwarding and the fetches thrown
  away after jumps and taken branches, with the cycle count and CPI. Pick a cycle to see
  what each stage holds, drawn on the datapath in each instruction's colour. Forwarding
  can be turned off.
- **Trace**: the last 5000 steps and what each changed; click one to go back to it.
- **Where a value comes from**: click a register or memory word to see the chain of
  instructions that produced it. Hovering the next instruction shows its effect with the
  current values (`$t2 = 5 + 3 = 8`, `5 == 3 → not taken`).
- **Registers** and **Coproc 1**: changed registers are highlighted; double-click a value
  to edit it. Doubles are shown for each even/odd pair, with the eight condition flags.
- **Run controls**: Assemble (F3), Go (F5), Step (F7), Backstep (F8, undoes memory writes
  too, up to 5000 steps), Pause (F9), Stop (F11), Reset (F12), run speed slider.
- **Run I/O**: program output and keyboard input. When the program reads, it waits for a
  line; input can also be typed ahead.
- **Tools > Bitmap Display**: draws memory as pixels (0x00RRGGBB per word).
- **Help**: how each panel works, plus searchable references for every instruction,
  pseudo-instruction, directive, syscall and shortcut.

## Install

```sh
cargo install --git https://github.com/eduardperreca/rmars
```

For a terminal-only build with no GUI dependencies, add `--no-default-features`.

## Usage

```
rmars                        open the IDE
rmars [options] <file.asm>   assemble and run in the terminal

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
`.include`, the keyboard and display MMIO tool, multiple editor tabs, and editing memory
cells in the Data Segment.

## License

MIT
