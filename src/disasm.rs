//! Disassembler for the "Basic" column of the Execute view. Its output assembles back to the
//! same word (checked by the test below).

use crate::asm::REG_NAMES;

pub fn disasm(w: u32, pc: u32) -> String {
    let op = w >> 26;
    let (rs, rt, rd, sh, funct) = ((w >> 21) & 31, (w >> 16) & 31, (w >> 11) & 31, (w >> 6) & 31, w & 63);
    let imm = w & 0xffff;
    let simm = imm as u16 as i16 as i32;
    let r = |n: u32| format!("${}", REG_NAMES[n as usize]);
    let br = format!("0x{:08x}", pc.wrapping_add(4).wrapping_add((simm << 2) as u32));
    let mem = format!("{simm}({})", r(rs));
    let pick = |names: &[&str], i: u32| names.get(i as usize).copied().unwrap_or("").to_string();
    let unknown = || format!("(unknown 0x{w:08x})");

    match op {
        0 => match funct {
            0 if w == 0 => "nop".into(),
            0 | 2 | 3 => format!("{} {}, {}, {sh}", pick(&["sll", "", "srl", "sra"], funct), r(rd), r(rt)),
            1 => format!("mov{} {}, {}, {}", if rt & 1 == 1 { "t" } else { "f" }, r(rd), r(rs), rt >> 2),
            4 | 6 | 7 => format!("{} {}, {}, {}", pick(&["sllv", "", "srlv", "srav"], funct - 4), r(rd), r(rt), r(rs)),
            8 => format!("jr {}", r(rs)),
            9 => format!("jalr {}, {}", r(rd), r(rs)),
            10 | 11 => format!("{} {}, {}, {}", if funct == 10 { "movz" } else { "movn" }, r(rd), r(rs), r(rt)),
            12 => "syscall".into(),
            13 => match (w >> 6) & 0xfffff {
                0 => "break".into(),
                code => format!("break {code}"),
            },
            16 | 18 => format!("{} {}", if funct == 16 { "mfhi" } else { "mflo" }, r(rd)),
            17 | 19 => format!("{} {}", if funct == 17 { "mthi" } else { "mtlo" }, r(rs)),
            24..=27 => format!("{} {}, {}", pick(&["mult", "multu", "div", "divu"], funct - 24), r(rs), r(rt)),
            32..=39 | 42 | 43 => {
                let names = ["add", "addu", "sub", "subu", "and", "or", "xor", "nor", "", "", "slt", "sltu"];
                format!("{} {}, {}, {}", pick(&names, funct - 32), r(rd), r(rs), r(rt))
            }
            _ => unknown(),
        },
        1 => match rt {
            0 | 1 | 16 | 17 => {
                let name = match rt {
                    0 => "bltz",
                    1 => "bgez",
                    16 => "bltzal",
                    _ => "bgezal",
                };
                format!("{name} {}, {br}", r(rs))
            }
            _ => unknown(),
        },
        2 | 3 => {
            let t = (pc.wrapping_add(4) & 0xf000_0000) | (w & 0x3ff_ffff) << 2;
            format!("{} 0x{t:08x}", if op == 2 { "j" } else { "jal" })
        }
        4 | 5 => format!("{} {}, {}, {br}", if op == 4 { "beq" } else { "bne" }, r(rs), r(rt)),
        6 | 7 => format!("{} {}, {br}", if op == 6 { "blez" } else { "bgtz" }, r(rs)),
        8..=11 => format!("{} {}, {}, {simm}", pick(&["addi", "addiu", "slti", "sltiu"], op - 8), r(rt), r(rs)),
        12..=14 => format!("{} {}, {}, 0x{imm:04x}", pick(&["andi", "ori", "xori"], op - 12), r(rt), r(rs)),
        15 => format!("lui {}, 0x{imm:04x}", r(rt)),
        17 => cop1(w, &br).unwrap_or_else(unknown),
        28 => match funct {
            0 | 1 | 4 | 5 => format!("{} {}, {}", pick(&["madd", "maddu", "", "", "msub", "msubu"], funct), r(rs), r(rt)),
            2 => format!("mul {}, {}, {}", r(rd), r(rs), r(rt)),
            32 | 33 => format!("{} {}, {}", if funct == 32 { "clz" } else { "clo" }, r(rd), r(rs)),
            _ => unknown(),
        },
        32..=38 | 40..=43 | 46 | 48 | 56 => {
            let names = [
                "lb", "lh", "lwl", "lw", "lbu", "lhu", "lwr", "", "sb", "sh", "swl", "sw", "", "", "swr", "", "ll", "",
                "", "", "", "", "", "", "sc",
            ];
            format!("{} {}, {mem}", pick(&names, op - 32), r(rt))
        }
        49 | 53 | 57 | 61 => {
            let name = match op {
                49 => "lwc1",
                53 => "ldc1",
                57 => "swc1",
                _ => "sdc1",
            };
            format!("{name} $f{rt}, {mem}")
        }
        _ => unknown(),
    }
}

fn cop1(w: u32, br: &str) -> Option<String> {
    let (fmt, ft, fs, fd, funct) = ((w >> 21) & 31, (w >> 16) & 31, (w >> 11) & 31, (w >> 6) & 31, w & 63);
    let rn = |n: u32| REG_NAMES[n as usize];
    let cc = |c: u32| if c == 0 { String::new() } else { format!("{c}, ") };
    let s = match fmt {
        0 => format!("mfc1 ${}, $f{fs}", rn(ft)),
        4 => format!("mtc1 ${}, $f{fs}", rn(ft)),
        8 => format!("bc1{} {}{br}", if ft & 1 == 1 { "t" } else { "f" }, cc(ft >> 2)),
        20 if funct == 32 || funct == 33 => format!("cvt.{}.w $f{fd}, $f{fs}", if funct == 32 { "s" } else { "d" }),
        16 | 17 => {
            let x = if fmt == 16 { "s" } else { "d" };
            match funct {
                0..=3 => format!("{}.{x} $f{fd}, $f{fs}, $f{ft}", ["add", "sub", "mul", "div"][funct as usize]),
                4..=7 => format!("{}.{x} $f{fd}, $f{fs}", ["sqrt", "abs", "mov", "neg"][funct as usize - 4]),
                12..=15 => format!("{}.w.{x} $f{fd}, $f{fs}", ["round", "trunc", "ceil", "floor"][funct as usize - 12]),
                17 => format!("mov{}.{x} $f{fd}, $f{fs}, {}", if ft & 1 == 1 { "t" } else { "f" }, ft >> 2),
                18 | 19 => format!("mov{}.{x} $f{fd}, $f{fs}, ${}", if funct == 18 { "z" } else { "n" }, rn(ft)),
                32 | 33 | 36 => format!("cvt.{}.{x} $f{fd}, $f{fs}", ["s", "d", "", "", "w"][funct as usize - 32]),
                48..=63 => {
                    let conds = [
                        "f", "un", "eq", "ueq", "olt", "ult", "ole", "ule", "sf", "ngle", "seq", "ngl", "lt", "nge", "le",
                        "ngt",
                    ];
                    format!("c.{}.{x} {}$f{fs}, $f{ft}", conds[funct as usize - 48], cc(fd >> 2))
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(s)
}

#[cfg(test)]
mod tests {
    use crate::asm::{TEXT_BASE, assemble};

    #[test]
    fn disassembly_reassembles_to_the_same_words() {
        let src = "
            start: add $t0, $t1, $t2
            addu $s0, $s1, $s2
            sub $v0, $a0, $a1
            nor $10, $11, $12
            sltu $16, $17, $18
            sll $t0, $t1, 4
            sra $t0, $t1, 1
            srav $t0, $t1, $t2
            nop
            jr $ra
            jalr $t9
            movn $t0, $t1, $t2
            syscall
            break 7
            mfhi $t0
            mtlo $t3
            divu $t0, $t1
            msubu $t0, $t1
            mul $t0, $t1, $t2
            clo $t0, $t1
            addi $t0, $t1, -5
            sltiu $t0, $t1, 100
            andi $t0, $t1, 0xffff
            lui $at, 0x1001
            lb $t0, -4($sp)
            lwr $t0, 0($a0)
            sw $ra, 28($sp)
            sc $t0, 0($a0)
            beq $t0, $t1, start
            bgezal $t0, end
            blez $a0, start
            j end
            jal start
            movf $t0, $t1, 2
            add.s $f0, $f1, $f2
            div.d $f6, $f8, $f10
            neg.d $f2, $f4
            floor.w.d $f1, $f2
            cvt.d.w $f2, $f1
            cvt.w.s $f1, $f2
            c.le.s 3, $f1, $f2
            c.eq.d $f2, $f4
            bc1t 2, start
            bc1f end
            movt.s $f1, $f2, 1
            movz.d $f2, $f4, $t0
            mtc1 $t0, $f1
            ldc1 $f2, 8($sp)
            swc1 $f1, -4($sp)
            end: nop
        ";
        let words = |p: &crate::asm::Program| {
            (TEXT_BASE..p.text_end).step_by(4).map(|a| p.mem.word(a)).collect::<Vec<_>>()
        };
        let first = words(&assemble(src, "t").unwrap_or_else(|e| panic!("{e:?}")));
        let text: Vec<String> =
            first.iter().enumerate().map(|(k, w)| super::disasm(*w, TEXT_BASE + 4 * k as u32)).collect();
        let again = assemble(&text.join("\n"), "t").unwrap_or_else(|e| panic!("{e:?}\n{}", text.join("\n")));
        assert_eq!(first, words(&again), "\n{}", text.join("\n"));
    }
}
