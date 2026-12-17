//! Plain-language explanations of an instruction using the current machine state, and the
//! split of its 32 bits into format fields. Used by the IDE to teach what each step does.

use crate::asm::REG_NAMES;
use crate::cpu::Cpu;
use crate::disasm::disasm;

/// One field of an instruction word, e.g. `rs` = 5 bits = `$t1`.
pub struct Field {
    pub name: &'static str,
    pub bits: u32,
    pub width: u32,
    pub meaning: String,
}

/// The instruction format ("R", "I", "J" or "FR" for coprocessor 1) and its fields, left to right.
pub fn fields(w: u32, pc: u32) -> (&'static str, Vec<Field>) {
    let mnemonic = disasm(w, pc).split_whitespace().next().unwrap_or("").to_string();
    let reg = |n: u32| format!("${}", REG_NAMES[n as usize]);
    let f = |name, shift: u32, width: u32, meaning: String| Field {
        name,
        bits: (w >> shift) & ((1u32 << width) - 1),
        width,
        meaning,
    };
    let op = w >> 26;
    let (rs, rt, rd) = ((w >> 21) & 31, (w >> 16) & 31, (w >> 11) & 31);
    match op {
        0 | 28 => (
            "R",
            vec![
                f("op", 26, 6, if op == 0 { "R-type".into() } else { "SPECIAL2".into() }),
                f("rs", 21, 5, reg(rs)),
                f("rt", 16, 5, reg(rt)),
                f("rd", 11, 5, reg(rd)),
                f("shamt", 6, 5, ((w >> 6) & 31).to_string()),
                f("funct", 0, 6, mnemonic),
            ],
        ),
        2 | 3 => {
            let target = (pc.wrapping_add(4) & 0xf000_0000) | (w & 0x3ff_ffff) << 2;
            ("J", vec![f("op", 26, 6, mnemonic), f("target", 0, 26, format!("0x{target:08x} ÷ 4"))])
        }
        17 => (
            "FR",
            vec![
                f("op", 26, 6, "COP1".into()),
                f("fmt", 21, 5, mnemonic),
                f("ft", 16, 5, format!("$f{rt}")),
                f("fs", 11, 5, format!("$f{rd}")),
                f("fd", 6, 5, format!("$f{}", (w >> 6) & 31)),
                f("funct", 0, 6, String::new()),
            ],
        ),
        _ => {
            let imm = w & 0xffff;
            let branch = matches!(op, 1 | 4..=7);
            let meaning = if branch {
                format!("{} words", imm as u16 as i16)
            } else if (12..=15).contains(&op) {
                format!("0x{imm:04x}")
            } else {
                (imm as u16 as i16).to_string()
            };
            let rt_meaning = if op == 1 { "condition".into() } else if matches!(op, 49 | 53 | 57 | 61) { format!("$f{rt}") } else { reg(rt) };
            (
                "I",
                vec![
                    f("op", 26, 6, mnemonic),
                    f("rs", 21, 5, reg(rs)),
                    f("rt", 16, 5, rt_meaning),
                    f(if branch { "offset" } else { "immediate" }, 0, 16, meaning),
                ],
            )
        }
    }
}

/// What the instruction at `pc` will do, with the current values. `label` names an address.
pub fn explain(w: u32, pc: u32, c: &Cpu, label: &dyn Fn(u32) -> Option<String>) -> String {
    let text = disasm(w, pc);
    let m = text.split_whitespace().next().unwrap_or("");
    let op = w >> 26;
    let (rs, rt, rd) = ((w >> 21) as usize & 31, (w >> 16) as usize & 31, (w >> 11) as usize & 31);
    let sh = (w >> 6) & 31;
    let (s, t) = (c.regs[rs], c.regs[rt]);
    let imm = w & 0xffff;
    let simm = imm as u16 as i16 as i32 as u32;
    let n = |r: usize| format!("${}", REG_NAMES[r]);
    let d = |v: u32| (v as i32).to_string();
    let x = |v: u32| format!("0x{v:08x}");
    let at = |a: u32| match label(a) {
        Some(l) => format!("{l} (0x{a:08x})"),
        None => format!("0x{a:08x}"),
    };
    let next = pc.wrapping_add(4);
    let target = next.wrapping_add(simm << 2);
    let ea = s.wrapping_add(simm);
    let taken = |cond: String, yes: bool| {
        if yes {
            format!("{cond} is true, so the branch is taken: execution continues at {}.", at(target))
        } else {
            format!("{cond} is false, so the branch is not taken: execution continues with the next instruction.")
        }
    };
    let link = |r: usize| format!("{} = {} (the return address, the instruction after this one)", n(r), x(next));

    
    match m {
        "add" | "addu" | "sub" | "subu" => {
            let plus = m.starts_with("add");
            let (sym, r) = if plus { ("+", s.wrapping_add(t)) } else { ("-", s.wrapping_sub(t)) };
            let ovf = if plus {
                (s as i32).checked_add(t as i32).is_none()
            } else {
                (s as i32).checked_sub(t as i32).is_none()
            };
            let mut e = format!("{} = {} {sym} {} = {} {sym} {} = {}.", n(rd), n(rs), n(rt), d(s), d(t), d(r));
            if ovf && !m.ends_with('u') {
                e += &format!(" The result does not fit in a signed 32-bit number, so {m} stops with an overflow error ({m}u would wrap around).");
            }
            e
        }
        "and" | "or" | "xor" | "nor" => {
            let (sym, r) = match m {
                "and" => ("&", s & t),
                "or" => ("|", s | t),
                "xor" => ("^", s ^ t),
                _ => ("nor", !(s | t)),
            };
            format!("{} = {} {sym} {} = {} {sym} {} = {} (bit by bit).", n(rd), n(rs), n(rt), x(s), x(t), x(r))
        }
        "slt" | "sltu" => {
            let lt = if m == "slt" { (s as i32) < (t as i32) } else { s < t };
            let (a, b) = if m == "slt" { (d(s), d(t)) } else { (s.to_string(), t.to_string()) };
            let kind = if m == "slt" { "signed" } else { "unsigned" };
            format!("{} = 1 if {} < {} ({kind}), else 0. {a} < {b} is {lt}, so {} = {}.", n(rd), n(rs), n(rt), n(rd), lt as u32)
        }
        "sll" | "srl" | "sra" | "sllv" | "srlv" | "srav" => {
            let amount = if m.ends_with('v') { s & 31 } else { sh };
            let by = if m.ends_with('v') { format!("{} (= {amount})", n(rs)) } else { amount.to_string() };
            let (r, note) = match &m[..3] {
                "sll" => (t << amount, format!("shifting left by {amount} multiplies by 2^{amount}")),
                "srl" => (t >> amount, "zeros come in from the left".to_string()),
                _ => (((t as i32) >> amount) as u32, "copies of the sign bit come in from the left".to_string()),
            };
            format!("{} = {} shifted by {by} = {} → {} ({note}).", n(rd), n(rt), x(t), x(r))
        }
        "addi" | "addiu" => {
            let r = s.wrapping_add(simm);
            let mut e = format!("{} = {} + {} = {} + {} = {}.", n(rt), n(rs), d(simm), d(s), d(simm), d(r));
            if m == "addi" && (s as i32).checked_add(simm as i32).is_none() {
                e += " This overflows a signed 32-bit number, so addi stops with an error.";
            }
            if rs == 0 {
                e += &format!(" Adding to $zero is how a small constant is loaded into {}.", n(rt));
            }
            e
        }
        "slti" | "sltiu" => {
            let lt = if m == "slti" { (s as i32) < (simm as i32) } else { s < simm };
            format!("{} = 1 if {} < {} else 0: {} < {} is {lt}, so {} = {}.", n(rt), n(rs), d(simm), d(s), d(simm), n(rt), lt as u32)
        }
        "andi" | "ori" | "xori" => {
            let (sym, r) = match m {
                "andi" => ("&", s & imm),
                "ori" => ("|", s | imm),
                _ => ("^", s ^ imm),
            };
            format!(
                "{} = {} {sym} 0x{imm:04x} = {} {sym} {} = {}. The 16-bit constant is zero-extended (the upper half is 0).",
                n(rt),
                n(rs),
                x(s),
                x(imm),
                x(r)
            )
        }
        "lui" => format!(
            "{} = 0x{imm:04x} << 16 = {}: the constant goes in the upper half, the lower half becomes 0. Usually followed by ori to fill the lower half.",
            n(rt),
            x(imm << 16)
        ),
        "mult" | "multu" => {
            let p = if m == "mult" { (s as i32 as i64 * t as i32 as i64) as u64 } else { s as u64 * t as u64 };
            format!(
                "hi:lo = {} × {} = {} × {} = {} as a 64-bit number: hi = {} (upper half), lo = {} (lower half). Read them with mfhi and mflo.",
                n(rs),
                n(rt),
                d(s),
                d(t),
                if m == "mult" { (p as i64).to_string() } else { p.to_string() },
                x((p >> 32) as u32),
                x(p as u32)
            )
        }
        "div" | "divu" => {
            if t == 0 {
                format!("Division by zero ({} = 0): MIPS does not stop, hi and lo keep their old values.", n(rt))
            } else if m == "div" {
                let (q, r) = ((s as i32).wrapping_div(t as i32), (s as i32).wrapping_rem(t as i32));
                format!("lo = {} / {} = {} / {} = {q} (quotient), hi = {} % {} = {r} (remainder). Read them with mflo and mfhi.", n(rs), n(rt), d(s), d(t), n(rs), n(rt))
            } else {
                format!("lo = {s} / {t} = {} (quotient), hi = {s} % {t} = {} (remainder), unsigned.", s / t, s % t)
            }
        }
        "mfhi" => format!("{} = hi = {} (the upper half of a product, or the remainder of a division).", n(rd), d(c.hi)),
        "mflo" => format!("{} = lo = {} (the lower half of a product, or the quotient of a division).", n(rd), d(c.lo)),
        "mthi" => format!("hi = {} = {}.", n(rs), d(s)),
        "mtlo" => format!("lo = {} = {}.", n(rs), d(s)),
        "mul" => format!("{} = {} × {} = {} × {} = {} (the low 32 bits of the product).", n(rd), n(rs), n(rt), d(s), d(t), d(s.wrapping_mul(t))),
        "madd" | "maddu" | "msub" | "msubu" => format!("hi:lo {}= {} × {} ({} × {}).", if m.starts_with("madd") { "+" } else { "-" }, n(rs), n(rt), d(s), d(t)),
        "clz" | "clo" => {
            let k = if m == "clz" { s.leading_zeros() } else { s.leading_ones() };
            format!("{} = number of leading {} bits in {} = {k}.", n(rd), if m == "clz" { "0" } else { "1" }, x(s))
        }
        "movz" | "movn" => {
            let yes = (t == 0) == (m == "movz");
            let cond = if m == "movz" { "==" } else { "!=" };
            format!("If {} {cond} 0 then {} = {}. {} is {}, so {}.", n(rt), n(rd), n(rs), n(rt), d(t), if yes { format!("{} becomes {}", n(rd), d(s)) } else { "nothing changes".into() })
        }
        "lw" | "lh" | "lhu" | "lb" | "lbu" | "ll" | "lwl" | "lwr" => {
            let (size, what) = match m {
                "lh" => (2, "halfword (2 bytes), sign-extended"),
                "lhu" => (2, "halfword (2 bytes), zero-extended"),
                "lb" => (1, "byte, sign-extended"),
                "lbu" => (1, "byte, zero-extended"),
                "lwl" | "lwr" => (1, "part of an unaligned word"),
                _ => (4, "word (4 bytes)"),
            };
            let mut e = format!("Load the {what} at address {} + {} = {} + {} = {}", n(rs), d(simm), x(s), d(simm), at(ea));
            if ea % size != 0 {
                e += &format!(". The address is not a multiple of {size}, so this stops with an alignment error.");
            } else {
                let v: u32 = (0..size).map(|k| (c.mem.get(ea.wrapping_add(k)) as u32) << (8 * k)).sum();
                let v = match m {
                    "lh" => v as u16 as i16 as i32 as u32,
                    "lb" => v as u8 as i8 as i32 as u32,
                    _ => v,
                };
                if size >= 2 || m == "lb" || m == "lbu" {
                    e += &format!(" into {}: {} = {} ({}).", n(rt), n(rt), d(v), x(v));
                } else {
                    e += &format!(" into {}.", n(rt));
                }
            }
            e
        }
        "sw" | "sh" | "sb" | "sc" | "swl" | "swr" => {
            let (size, what, v) = match m {
                "sh" => (2, "lower halfword", t & 0xffff),
                "sb" => (1, "lower byte", t & 0xff),
                "swl" | "swr" => (1, "part", t),
                _ => (4, "word", t),
            };
            let mut e = format!("Store the {what} of {} ({}) at address {} + {} = {}", n(rt), x(v), n(rs), d(simm), at(ea));
            if ea % size != 0 {
                e += &format!(". The address is not a multiple of {size}, so this stops with an alignment error.");
            } else if ea < 0x1000_0000 {
                e += ". That is outside the data segment, so this stops with an error.";
            } else {
                e += &format!(". The word there is now {}.", x(c.mem.word(ea & !3)));
            }
            if m == "sc" {
                e += &format!(" Then {} = 1 (store-conditional always succeeds here).", n(rt));
            }
            e
        }
        "beq" | "bne" => {
            let sym = if m == "beq" { "==" } else { "!=" };
            taken(format!("{} {sym} {} ({} {sym} {})", n(rs), n(rt), d(s), d(t)), (s == t) == (m == "beq"))
        }
        "blez" | "bgtz" | "bltz" | "bgez" | "bltzal" | "bgezal" => {
            let (sym, yes) = match &m[..4] {
                "blez" => ("<=", (s as i32) <= 0),
                "bgtz" => (">", (s as i32) > 0),
                "bltz" => ("<", (s as i32) < 0),
                _ => (">=", (s as i32) >= 0),
            };
            let mut e = taken(format!("{} {sym} 0 ({} {sym} 0)", n(rs), d(s)), yes);
            if m.ends_with("al") && yes {
                e += &format!(" It also sets {}.", link(31));
            }
            e
        }
        "j" | "jal" => {
            let t = (next & 0xf000_0000) | (w & 0x3ff_ffff) << 2;
            if m == "j" {
                format!("Jump to {}.", at(t))
            } else {
                format!("Call {}: {}, then jump. The callee returns with jr $ra.", at(t), link(31))
            }
        }
        "jr" if rs == 31 => format!("Return from a function: jump to the address in $ra = {}.", at(s)),
        "jr" => format!("Jump to the address in {} = {}.", n(rs), at(s)),
        "jalr" => format!("Call the function at {} = {}: {}.", n(rs), at(s), link(rd)),
        "syscall" => syscall(c),
        "break" => "Stop the program with an error. The div/rem pseudo-instructions use it when dividing by zero.".into(),
        "nop" => "Do nothing. It is encoded as sll $zero, $zero, 0.".into(),
        "mfc1" => format!("{} = the bits of $f{} = {} (no conversion).", n(rt), rd, x(c.f[rd])),
        "mtc1" => format!("$f{} = the bits of {} = {} (no conversion: use cvt.s.w to turn an integer into a float).", rd, n(rt), x(t)),
        "bc1t" | "bc1f" => {
            let cc = (rt >> 2) as u32;
            let flag = c.fcc >> cc & 1 == 1;
            taken(format!("FP condition flag {cc} == {} (it is {flag})", m == "bc1t"), flag == (m == "bc1t"))
        }
        "lwc1" | "ldc1" => format!("Load a {} from address {} + {} = {} into $f{rt}.", if m == "lwc1" { "float (4 bytes)" } else { "double (8 bytes)" }, n(rs), d(simm), at(ea)),
        "swc1" | "sdc1" => format!("Store $f{rt} as a {} at address {} + {} = {}.", if m == "swc1" { "float" } else { "double" }, n(rs), d(simm), at(ea)),
        _ if op == 17 => fp(w, c, m),
        _ => text,
    }
}

fn fp(w: u32, c: &Cpu, m: &str) -> String {
    let (fmt, ft, fs, fd) = ((w >> 21) & 31, (w >> 16) as usize & 31, (w >> 11) as usize & 31, (w >> 6) as usize & 31);
    let val = |r: usize| match fmt {
        16 => f32::from_bits(c.f[r]).to_string(),
        17 if r < 31 => f64::from_bits((c.f[r + 1] as u64) << 32 | c.f[r] as u64).to_string(),
        _ => (c.f[r] as i32).to_string(),
    };
    let kind = if fmt == 17 { "double" } else { "single" };
    let base = m.split('.').next().unwrap_or("");
    match base {
        "add" | "sub" | "mul" | "div" => {
            let sym = match base {
                "add" => "+",
                "sub" => "-",
                "mul" => "×",
                _ => "/",
            };
            format!("$f{fd} = $f{fs} {sym} $f{ft} = {} {sym} {} ({kind} precision).", val(fs), val(ft))
        }
        "c" => {
            let cc = fd >> 2;
            format!("Compare $f{fs} = {} with $f{ft} = {} and store the answer in FP condition flag {cc} (tested by bc1t / bc1f).", val(fs), val(ft))
        }
        "cvt" => format!("Convert $f{fs} = {} to another format and put it in $f{fd} ({m}: to.from; s = single, d = double, w = integer).", val(fs)),
        "mov" => format!("$f{fd} = $f{fs} = {}.", val(fs)),
        "neg" => format!("$f{fd} = -$f{fs} = -({}).", val(fs)),
        "abs" => format!("$f{fd} = |$f{fs}| = |{}|.", val(fs)),
        "sqrt" => format!("$f{fd} = √$f{fs} = √{}.", val(fs)),
        "round" | "trunc" | "ceil" | "floor" => format!("$f{fd} = {base}($f{fs}) = {base}({}) as a 32-bit integer (read it with mfc1).", val(fs)),
        _ => disasm(w, 0),
    }
}

fn syscall(c: &Cpu) -> String {
    let [v0, a0, a1] = [c.regs[2], c.regs[4], c.regs[5]];
    let preview = |a: u32| {
        let s: String = (0..)
            .map(|k| c.mem.get(a.wrapping_add(k)))
            .take_while(|&b| b != 0)
            .take(40)
            .map(|b| if b == b'\n' { "\\n".to_string() } else { (b as char).to_string() })
            .collect();
        s
    };
    let what = match v0 {
        1 => format!("print the integer in $a0 = {}", a0 as i32),
        2 => format!("print the float in $f12 = {}", f32::from_bits(c.f[12])),
        3 => "print the double in $f12".into(),
        4 => format!("print the string at $a0 = 0x{a0:08x}: \"{}\"", preview(a0)),
        5 => "read an integer from the keyboard into $v0".into(),
        6 => "read a float from the keyboard into $f0".into(),
        7 => "read a double from the keyboard into $f0".into(),
        8 => format!("read a line from the keyboard into the buffer at $a0 = 0x{a0:08x}, at most $a1 - 1 = {} characters", (a1 as i32 - 1).max(0)),
        9 => format!("allocate $a0 = {} bytes on the heap; $v0 will hold the address", a0 as i32),
        10 => "end the program".into(),
        11 => format!("print the character in $a0 = '{}'", (a0 as u8 as char).escape_default()),
        12 => "read one character from the keyboard into $v0".into(),
        13 => format!("open the file named at $a0 (\"{}\"); $v0 will hold the descriptor", preview(a0)),
        14 => "read from a file: $a0 = descriptor, $a1 = buffer, $a2 = max bytes".into(),
        15 => "write to a file: $a0 = descriptor, $a1 = buffer, $a2 = bytes".into(),
        16 => "close the file in $a0".into(),
        17 => format!("end the program with exit code $a0 = {}", a0 as i32),
        30 => "get the system time in milliseconds into $a0 (low) and $a1 (high)".into(),
        32 => format!("sleep for $a0 = {} ms", a0 as i32),
        34 => format!("print $a0 in hexadecimal: 0x{a0:08x}"),
        35 => format!("print $a0 in binary: {a0:032b}"),
        36 => format!("print $a0 as an unsigned integer: {a0}"),
        40 => format!("seed random generator {a0} with $a1 = {}", a1 as i32),
        41 => format!("put a random integer from generator {a0} in $a0"),
        42 => format!("put a random integer in [0, {}) from generator {a0} in $a0", a1 as i32),
        43 | 44 => "put a random number in [0, 1) in $f0".into(),
        n => format!("service {n}, which does not exist, so this stops with an error"),
    };
    format!("System call {v0} (chosen by $v0): {what}.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asm::{TEXT_BASE, assemble};

    #[test]
    fn explains_with_live_values() {
        let p = assemble("li $t0, 5\nli $t1, 3\nadd $t2, $t0, $t1\nbeq $t0, $t1, end\nend: nop", "t").unwrap();
        let mut c = Cpu::new(p.mem.clone(), p.text_end);
        c.regs[8] = 5;
        c.regs[9] = 3;
        let at = |k: u32| TEXT_BASE + 4 * k;
        let ex = |k: u32| explain(c.mem.word(at(k)), at(k), &c, &|_| None);
        assert_eq!(ex(2), "$t2 = $t0 + $t1 = 5 + 3 = 8.");
        assert!(ex(3).starts_with("$t0 == $t1 (5 == 3) is false"), "{}", ex(3));
        let (format, f) = fields(c.mem.word(at(2)), at(2));
        assert_eq!(format, "R");
        assert_eq!(f.iter().map(|f| f.width).sum::<u32>(), 32);
        assert_eq!(f[5].meaning, "add");
    }
}
