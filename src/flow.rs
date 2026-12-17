//! What an instruction does on the datapath: its kind, the textbook control signals, the
//! locations it reads and writes (for "where did this value come from"), and a one-line
//! summary with the current values.

use crate::asm::REG_NAMES;
use crate::cpu::Cpu;
use crate::disasm::disasm;

/// A place that holds a value. `Mem` is a word address.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Loc {
    Reg(u8),
    Hi,
    Lo,
    F(u8),
    Fcc,
    Mem(u32),
}

impl std::fmt::Display for Loc {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match *self {
            Loc::Reg(r) => write!(f, "${}", REG_NAMES[r as usize]),
            Loc::Hi => write!(f, "hi"),
            Loc::Lo => write!(f, "lo"),
            Loc::F(r) => write!(f, "$f{r}"),
            Loc::Fcc => write!(f, "FP flags"),
            Loc::Mem(a) => write!(f, "mem[0x{a:08x}]"),
        }
    }
}

/// The datapath route an instruction takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Alu,
    Shift,
    Imm,
    Lui,
    Load,
    Store,
    Branch,
    Jump,
    JumpReg,
    MulDiv,
    FromHiLo,
    Syscall,
    Fp,
    Other,
}

pub struct Flow {
    pub kind: Kind,
    pub mnemonic: &'static str,
    pub reads: Vec<Loc>,
    pub writes: Vec<Loc>,
}

/// Decodes `w` with the registers of `c` as they are before it runs (memory addresses
/// depend on them).
pub fn flow(w: u32, c: &Cpu) -> Flow {
    flow_named(w, mnemonic(w), c)
}

/// The mnemonic of `w` ("addiu", "c.eq.s", "nop"...).
pub fn mnemonic(w: u32) -> &'static str {
    // Mnemonics are a small fixed set: intern them so callers can cache by address.
    use std::sync::Mutex;
    static NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let text = disasm(w, 0);
    let m = text.split_whitespace().next().unwrap_or("");
    let mut names = NAMES.lock().unwrap();
    match names.iter().find(|n| **n == m) {
        Some(n) => n,
        None => {
            let n: &'static str = Box::leak(m.to_string().into_boxed_str());
            names.push(n);
            n
        }
    }
}

/// `flow` with the mnemonic already known.
pub fn flow_named(w: u32, mnemonic: &'static str, c: &Cpu) -> Flow {
    use Kind::*;
    use Loc::*;
    let (rs, rt, rd) = (((w >> 21) & 31) as u8, ((w >> 16) & 31) as u8, ((w >> 11) & 31) as u8);
    let ea = c.regs[rs as usize].wrapping_add(w as u16 as i16 as i32 as u32) & !3;
    let (kind, mut reads, mut writes) = match mnemonic {
        "add" | "addu" | "sub" | "subu" | "and" | "or" | "xor" | "nor" | "slt" | "sltu" | "mul" | "movz" | "movn" => {
            (Alu, vec![Reg(rs), Reg(rt)], vec![Reg(rd)])
        }
        "clz" | "clo" => (Alu, vec![Reg(rs)], vec![Reg(rd)]),
        "movf" | "movt" => (Alu, vec![Reg(rs), Fcc], vec![Reg(rd)]),
        "sll" | "srl" | "sra" => (Shift, vec![Reg(rt)], vec![Reg(rd)]),
        "sllv" | "srlv" | "srav" => (Shift, vec![Reg(rt), Reg(rs)], vec![Reg(rd)]),
        "addi" | "addiu" | "slti" | "sltiu" | "andi" | "ori" | "xori" => (Imm, vec![Reg(rs)], vec![Reg(rt)]),
        "lui" => (Lui, vec![], vec![Reg(rt)]),
        "lw" | "lh" | "lhu" | "lb" | "lbu" | "ll" => (Load, vec![Reg(rs), Mem(ea)], vec![Reg(rt)]),
        "lwl" | "lwr" => (Load, vec![Reg(rs), Reg(rt), Mem(ea)], vec![Reg(rt)]),
        "lwc1" => (Load, vec![Reg(rs), Mem(ea)], vec![F(rt)]),
        "ldc1" => (Load, vec![Reg(rs), Mem(ea), Mem(ea.wrapping_add(4))], vec![F(rt), F(rt | 1)]),
        "sw" | "sh" | "sb" | "swl" | "swr" => (Store, vec![Reg(rs), Reg(rt)], vec![Mem(ea)]),
        "sc" => (Store, vec![Reg(rs), Reg(rt)], vec![Mem(ea), Reg(rt)]),
        "swc1" => (Store, vec![Reg(rs), F(rt)], vec![Mem(ea)]),
        "sdc1" => (Store, vec![Reg(rs), F(rt), F(rt | 1)], vec![Mem(ea), Mem(ea.wrapping_add(4))]),
        "beq" | "bne" => (Branch, vec![Reg(rs), Reg(rt)], vec![]),
        "blez" | "bgtz" | "bltz" | "bgez" => (Branch, vec![Reg(rs)], vec![]),
        "bltzal" | "bgezal" => (Branch, vec![Reg(rs)], vec![Reg(31)]),
        "bc1t" | "bc1f" => (Branch, vec![Fcc], vec![]),
        "j" => (Jump, vec![], vec![]),
        "jal" => (Jump, vec![], vec![Reg(31)]),
        "jr" => (JumpReg, vec![Reg(rs)], vec![]),
        "jalr" => (JumpReg, vec![Reg(rs)], vec![Reg(rd)]),
        "mult" | "multu" | "div" | "divu" => (MulDiv, vec![Reg(rs), Reg(rt)], vec![Hi, Lo]),
        "madd" | "maddu" | "msub" | "msubu" => (MulDiv, vec![Reg(rs), Reg(rt), Hi, Lo], vec![Hi, Lo]),
        "mthi" => (MulDiv, vec![Reg(rs)], vec![Hi]),
        "mtlo" => (MulDiv, vec![Reg(rs)], vec![Lo]),
        "mfhi" => (FromHiLo, vec![Hi], vec![Reg(rd)]),
        "mflo" => (FromHiLo, vec![Lo], vec![Reg(rd)]),
        "syscall" => syscall(c),
        "mfc1" => (Fp, vec![F(rd)], vec![Reg(rt)]),
        "mtc1" => (Fp, vec![Reg(rt)], vec![F(rd)]),
        m if w >> 26 == 17 => fp(m, w),
        _ => (Other, vec![], vec![]),
    };
    reads.retain(|&l| l != Reg(0));
    writes.retain(|&l| l != Reg(0));
    Flow { kind, mnemonic, reads, writes }
}

fn fp(m: &str, w: u32) -> (Kind, Vec<Loc>, Vec<Loc>) {
    let (ft, fs, fd) = (((w >> 16) & 31) as u8, ((w >> 11) & 31) as u8, ((w >> 6) & 31) as u8);
    let parts: Vec<&str> = m.split('.').collect();
    let x = *parts.last().unwrap();
    let regs = |r: u8, x: &str| if x == "d" { vec![Loc::F(r), Loc::F(r | 1)] } else { vec![Loc::F(r)] };
    let (reads, writes) = match parts[0] {
        "c" => ([regs(fs, x), regs(ft, x)].concat(), vec![Loc::Fcc]),
        "add" | "sub" | "mul" | "div" => ([regs(fs, x), regs(ft, x)].concat(), regs(fd, x)),
        "cvt" | "round" | "trunc" | "ceil" | "floor" => (regs(fs, parts[2]), regs(fd, parts[1])),
        "movt" | "movf" => ([regs(fs, x), vec![Loc::Fcc]].concat(), regs(fd, x)),
        "movz" | "movn" => ([regs(fs, x), vec![Loc::Reg(ft)]].concat(), regs(fd, x)),
        "bc1t" | "bc1f" => (vec![Loc::Fcc], vec![]),
        _ => (regs(fs, x), regs(fd, x)),
    };
    (Kind::Fp, reads, writes)
}

fn syscall(c: &Cpu) -> (Kind, Vec<Loc>, Vec<Loc>) {
    let r = |k: &[u8]| k.iter().map(|&n| Loc::Reg(n)).collect::<Vec<_>>();
    let (mut reads, writes) = match c.regs[2] {
        1 | 4 | 11 | 16 | 17 | 32 | 34..=36 => (r(&[4]), vec![]),
        2 => (vec![Loc::F(12)], vec![]),
        3 => (vec![Loc::F(12), Loc::F(13)], vec![]),
        5 | 12 => (vec![], r(&[2])),
        6 => (vec![], vec![Loc::F(0)]),
        7 => (vec![], vec![Loc::F(0), Loc::F(1)]),
        8 | 40 => (r(&[4, 5]), vec![]),
        9 => (r(&[4]), r(&[2])),
        13..=15 => (r(&[4, 5, 6]), r(&[2])),
        30 => (vec![], r(&[4, 5])),
        41 => (r(&[4]), r(&[4])),
        42 => (r(&[4, 5]), r(&[4])),
        43 => (r(&[4]), vec![Loc::F(0)]),
        44 => (r(&[4]), vec![Loc::F(0), Loc::F(1)]),
        _ => (vec![], vec![]),
    };
    reads.insert(0, Loc::Reg(2));
    (Kind::Syscall, reads, writes)
}

pub const SIGNALS: [&str; 9] = ["RegDst", "ALUSrc", "MemtoReg", "RegWrite", "MemRead", "MemWrite", "Branch", "Jump", "ALUOp"];

/// Control signal values in the order of `SIGNALS`; "X" means "don't care".
pub fn signals(f: &Flow) -> [&'static str; 9] {
    use Kind::*;
    let links = !f.writes.is_empty();
    match f.kind {
        Alu | Shift => ["1", "0", "0", "1", "0", "0", "0", "0", "10"],
        Imm | Lui => ["0", "1", "0", "1", "0", "0", "0", "0", if f.mnemonic.starts_with("addi") { "00" } else { "11" }],
        Load => ["0", "1", "1", "1", "1", "0", "0", "0", "00"],
        Store => ["X", "1", "X", "0", "0", "1", "0", "0", "00"],
        Branch if links => ["$ra", "0", "PC+4", "1", "0", "0", "1", "0", "01"],
        Branch => ["X", "0", "X", "0", "0", "0", "1", "0", "01"],
        Jump | JumpReg if !links => ["X", "X", "X", "0", "0", "0", "0", "1", "XX"],
        Jump => ["$ra", "X", "PC+4", "1", "0", "0", "0", "1", "XX"],
        JumpReg => ["1", "X", "PC+4", "1", "0", "0", "0", "1", "XX"],
        MulDiv => ["X", "0", "X", "0", "0", "0", "0", "0", "10"],
        FromHiLo => ["1", "X", "HI/LO", "1", "0", "0", "0", "0", "XX"],
        Syscall | Fp | Other => {
            let reg_write = if f.writes.iter().any(|l| matches!(l, Loc::Reg(_))) { "1" } else { "0" };
            ["X", "X", "X", reg_write, "0", "0", "0", "0", "XX"]
        }
    }
}

/// What the instruction at `pc` will do, in one line with the current values.
pub fn live(w: u32, pc: u32, c: &Cpu, label: &dyn Fn(u32) -> Option<String>) -> String {
    let m = disasm(w, pc);
    let m = m.split_whitespace().next().unwrap_or("");
    let (rs, rt, rd) = ((w >> 21) as usize & 31, (w >> 16) as usize & 31, (w >> 11) as usize & 31);
    let (s, t) = (c.regs[rs], c.regs[rt]);
    let imm = w & 0xffff;
    let simm = imm as u16 as i16 as i32 as u32;
    let sh = (w >> 6) & 31;
    let n = |r: usize| format!("${}", REG_NAMES[r]);
    let d = |v: u32| (v as i32).to_string();
    let x = |v: u32| format!("0x{v:08x}");
    let at = |a: u32| label(a).unwrap_or_else(|| x(a));
    let next = pc.wrapping_add(4);
    let target = next.wrapping_add(simm << 2);
    let ea = s.wrapping_add(simm);
    let go = |yes: bool| if yes { format!("→ jumps to {}", at(target)) } else { "→ not taken".to_string() };
    let word = |a: u32, size: u32| (0..size).fold(0u32, |v, k| v | (c.mem.get(a.wrapping_add(k)) as u32) << (8 * k));
    match m {
        "add" | "addu" => format!("{} = {} + {} = {}", n(rd), d(s), d(t), d(s.wrapping_add(t))),
        "sub" | "subu" => format!("{} = {} - {} = {}", n(rd), d(s), d(t), d(s.wrapping_sub(t))),
        "and" => format!("{} = {} & {} = {}", n(rd), x(s), x(t), x(s & t)),
        "or" => format!("{} = {} | {} = {}", n(rd), x(s), x(t), x(s | t)),
        "xor" => format!("{} = {} ^ {} = {}", n(rd), x(s), x(t), x(s ^ t)),
        "nor" => format!("{} = ~({} | {}) = {}", n(rd), x(s), x(t), x(!(s | t))),
        "slt" => format!("{} = ({} < {}) = {}", n(rd), d(s), d(t), ((s as i32) < (t as i32)) as u32),
        "sltu" => format!("{} = ({s} < {t}) = {}", n(rd), (s < t) as u32),
        "mul" => format!("{} = {} × {} = {}", n(rd), d(s), d(t), d(s.wrapping_mul(t))),
        "sll" => format!("{} = {} << {sh} = {}", n(rd), x(t), x(t << sh)),
        "srl" => format!("{} = {} >> {sh} = {}", n(rd), x(t), x(t >> sh)),
        "sra" => format!("{} = {} >> {sh} = {} (keeps the sign)", n(rd), x(t), x(((t as i32) >> sh) as u32)),
        "sllv" => format!("{} = {} << {} = {}", n(rd), x(t), s & 31, x(t << (s & 31))),
        "srlv" => format!("{} = {} >> {} = {}", n(rd), x(t), s & 31, x(t >> (s & 31))),
        "srav" => format!("{} = {} >> {} = {}", n(rd), x(t), s & 31, x(((t as i32) >> (s & 31)) as u32)),
        "addi" | "addiu" => format!("{} = {} + {} = {}", n(rt), d(s), d(simm), d(s.wrapping_add(simm))),
        "andi" => format!("{} = {} & 0x{imm:04x} = {}", n(rt), x(s), x(s & imm)),
        "ori" => format!("{} = {} | 0x{imm:04x} = {}", n(rt), x(s), x(s | imm)),
        "xori" => format!("{} = {} ^ 0x{imm:04x} = {}", n(rt), x(s), x(s ^ imm)),
        "slti" => format!("{} = ({} < {}) = {}", n(rt), d(s), d(simm), ((s as i32) < (simm as i32)) as u32),
        "sltiu" => format!("{} = ({s} < {simm}) = {}", n(rt), (s < simm) as u32),
        "lui" => format!("{} = 0x{imm:04x} << 16 = {}", n(rt), x(imm << 16)),
        "lw" | "ll" => format!("{} ← mem[{}] = {}", n(rt), at(ea), d(word(ea, 4))),
        "lh" => format!("{} ← half at {} = {}", n(rt), at(ea), word(ea, 2) as u16 as i16),
        "lhu" => format!("{} ← half at {} = {}", n(rt), at(ea), word(ea, 2)),
        "lb" => format!("{} ← byte at {} = {}", n(rt), at(ea), word(ea, 1) as u8 as i8),
        "lbu" => format!("{} ← byte at {} = {}", n(rt), at(ea), word(ea, 1)),
        "lwl" | "lwr" => format!("{} ← part of the unaligned word at {}", n(rt), x(ea)),
        "sw" | "sc" => format!("mem[{}] ← {} = {}", at(ea), n(rt), d(t)),
        "sh" => format!("half at {} ← low half of {} = {}", at(ea), n(rt), t as u16 as i16),
        "sb" => format!("byte at {} ← low byte of {} = {}", at(ea), n(rt), t as u8 as i8),
        "swl" | "swr" => format!("part of {} → unaligned word at {}", n(rt), x(ea)),
        "lwc1" => format!("$f{rt} ← mem[{}] = {}", at(ea), f32::from_bits(word(ea, 4))),
        "ldc1" => format!("$f{rt} ← double at {}", at(ea)),
        "swc1" => format!("mem[{}] ← $f{rt} = {}", at(ea), f32::from_bits(c.f[rt])),
        "sdc1" => format!("double at {} ← $f{rt}", at(ea)),
        "beq" => format!("{} == {} {}", d(s), d(t), go(s == t)),
        "bne" => format!("{} != {} {}", d(s), d(t), go(s != t)),
        "blez" => format!("{} <= 0 {}", d(s), go(s as i32 <= 0)),
        "bgtz" => format!("{} > 0 {}", d(s), go(s as i32 > 0)),
        "bltz" | "bltzal" => format!("{} < 0 {}", d(s), go((s as i32) < 0)),
        "bgez" | "bgezal" => format!("{} >= 0 {}", d(s), go(s as i32 >= 0)),
        "bc1t" | "bc1f" => {
            let flag = c.fcc >> (rt >> 2) & 1;
            format!("FP flag {} = {flag} {}", rt >> 2, go((flag == 1) == (m == "bc1t")))
        }
        "j" => format!("→ {}", at((next & 0xf000_0000) | (w & 0x3ff_ffff) << 2)),
        "jal" => format!("$ra = {}, → {}", x(next), at((next & 0xf000_0000) | (w & 0x3ff_ffff) << 2)),
        "jr" => format!("→ {}", at(s)),
        "jalr" => format!("{} = {}, → {}", n(rd), x(next), at(s)),
        "mult" => format!("hi:lo = {} × {} = {}", d(s), d(t), s as i32 as i64 * t as i32 as i64),
        "multu" => format!("hi:lo = {s} × {t} = {}", s as u64 * t as u64),
        "div" | "divu" if t == 0 => "division by zero: hi and lo keep their values".into(),
        "div" => format!("lo = {} / {} = {}, hi = remainder {}", d(s), d(t), (s as i32).wrapping_div(t as i32), (s as i32).wrapping_rem(t as i32)),
        "divu" => format!("lo = {s} / {t} = {}, hi = remainder {}", s / t, s % t),
        "mfhi" => format!("{} = hi = {}", n(rd), d(c.hi)),
        "mflo" => format!("{} = lo = {}", n(rd), d(c.lo)),
        "mthi" => format!("hi = {}", d(s)),
        "mtlo" => format!("lo = {}", d(s)),
        "movz" => format!("{} == 0 → {}", d(t), if t == 0 { format!("{} = {}", n(rd), d(s)) } else { "no change".into() }),
        "movn" => format!("{} != 0 → {}", d(t), if t != 0 { format!("{} = {}", n(rd), d(s)) } else { "no change".into() }),
        "clz" => format!("{} = leading zeros of {} = {}", n(rd), x(s), s.leading_zeros()),
        "clo" => format!("{} = leading ones of {} = {}", n(rd), x(s), s.leading_ones()),
        "mfc1" => format!("{} = bits of $f{rd} = {}", n(rt), x(c.f[rd])),
        "mtc1" => format!("$f{rd} = bits of {} = {}", n(rt), x(t)),
        "syscall" => syscall_line(c),
        "nop" => "does nothing".into(),
        "break" => "stops the program with an error".into(),
        _ if w >> 26 == 17 => fp_line(w, m, c),
        _ => m.to_string(),
    }
}

fn fp_line(w: u32, m: &str, c: &Cpu) -> String {
    let (fmt, ft, fs, fd) = ((w >> 21) & 31, (w >> 16) as usize & 31, (w >> 11) as usize & 31, (w >> 6) as usize & 31);
    let v = |r: usize| match fmt {
        17 => f64::from_bits((c.f[r | 1] as u64) << 32 | c.f[r] as u64),
        20 => c.f[r] as i32 as f64,
        _ => f32::from_bits(c.f[r]) as f64,
    };
    let (a, b) = (v(fs), v(ft));
    let parts: Vec<&str> = m.split('.').collect();
    match parts[0] {
        "add" => format!("$f{fd} = {a} + {b} = {}", a + b),
        "sub" => format!("$f{fd} = {a} - {b} = {}", a - b),
        "mul" => format!("$f{fd} = {a} × {b} = {}", a * b),
        "div" => format!("$f{fd} = {a} / {b} = {}", a / b),
        "sqrt" => format!("$f{fd} = √{a} = {}", a.sqrt()),
        "abs" => format!("$f{fd} = |{a}| = {}", a.abs()),
        "neg" => format!("$f{fd} = -({a}) = {}", -a),
        "mov" => format!("$f{fd} = {a}"),
        "c" => format!("compare {a} and {b} → FP flag {}", fd >> 2),
        "cvt" => format!("$f{fd} = {a} as {}", ["single", "double", "integer"][["s", "d", "w"].iter().position(|&k| k == parts[1]).unwrap_or(0)]),
        "round" => format!("$f{fd} = round({a}) = {}", a.round_ties_even()),
        "trunc" => format!("$f{fd} = trunc({a}) = {}", a.trunc()),
        "ceil" => format!("$f{fd} = ceil({a}) = {}", a.ceil()),
        "floor" => format!("$f{fd} = floor({a}) = {}", a.floor()),
        _ => m.to_string(),
    }
}

fn syscall_line(c: &Cpu) -> String {
    let [v0, a0, a1] = [c.regs[2], c.regs[4], c.regs[5]];
    let text = |a: u32| -> String {
        let s: String = (0..).map(|k| c.mem.get(a.wrapping_add(k))).take_while(|&b| b != 0).take(24).map(|b| b as char).collect();
        s.escape_default().to_string()
    };
    let call = match v0 {
        1 => format!("print_int({})", a0 as i32),
        2 => format!("print_float({})", f32::from_bits(c.f[12])),
        3 => "print_double($f12)".into(),
        4 => format!("print_string(\"{}\")", text(a0)),
        5 => "read_int → $v0".into(),
        6 => "read_float → $f0".into(),
        7 => "read_double → $f0".into(),
        8 => format!("read_string(at 0x{a0:08x}, max {})", a1 as i32),
        9 => format!("sbrk({} bytes) → $v0", a0 as i32),
        10 => "exit".into(),
        11 => format!("print_char('{}')", (a0 as u8 as char).escape_default()),
        12 => "read_char → $v0".into(),
        13 => format!("open(\"{}\") → $v0", text(a0)),
        14 => "read(file $a0) → $v0".into(),
        15 => "write(file $a0) → $v0".into(),
        16 => format!("close({})", a0 as i32),
        17 => format!("exit({})", a0 as i32),
        30 => "time → $a0, $a1".into(),
        32 => format!("sleep({} ms)", a0 as i32),
        34 => format!("print_hex(0x{a0:08x})"),
        35 => format!("print_binary({a0:b})"),
        36 => format!("print_unsigned({a0})"),
        40 => format!("set_seed({})", a1 as i32),
        41 => "random_int → $a0".into(),
        42 => format!("random_int(< {}) → $a0", a1 as i32),
        43 => "random_float → $f0".into(),
        44 => "random_double → $f0".into(),
        n => format!("unknown service {n}"),
    };
    format!("syscall {v0}: {call}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asm::{TEXT_BASE, assemble};

    #[test]
    fn textbook_signals_reads_writes_and_live_values() {
        let p = assemble("add $t2, $t0, $t1\nlw $t0, 4($sp)\nsw $t1, 0($gp)\nbeq $t0, $t1, x\nx: jal x", "t").unwrap();
        let mut c = Cpu::new(p.mem.clone(), p.text_end);
        c.regs[8] = 5;
        c.regs[9] = 3;
        let w = |k: u32| c.mem.word(TEXT_BASE + 4 * k);
        let f: Vec<Flow> = (0..5).map(|k| flow(w(k), &c)).collect();
        // Patterson & Hennessy, the single-cycle control table.
        assert_eq!(signals(&f[0]).join(" "), "1 0 0 1 0 0 0 0 10");
        assert_eq!(signals(&f[1]).join(" "), "0 1 1 1 1 0 0 0 00");
        assert_eq!(signals(&f[2]).join(" "), "X 1 X 0 0 1 0 0 00");
        assert_eq!(signals(&f[3]).join(" "), "X 0 X 0 0 0 1 0 01");
        assert_eq!((f[0].reads.clone(), f[0].writes.clone()), (vec![Loc::Reg(8), Loc::Reg(9)], vec![Loc::Reg(10)]));
        assert_eq!(f[1].reads, vec![Loc::Reg(29), Loc::Mem(0x7fff_f000)]);
        assert_eq!(f[2].writes, vec![Loc::Mem(0x1000_8000)]);
        assert_eq!(f[4].writes, vec![Loc::Reg(31)]);
        let none = |_| None;
        assert_eq!(live(w(0), TEXT_BASE, &c, &none), "$t2 = 5 + 3 = 8");
        assert_eq!(live(w(3), TEXT_BASE + 12, &c, &none), "5 == 3 → not taken");
    }
}
