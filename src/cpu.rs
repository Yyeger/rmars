//! MIPS32 simulator: decodes and executes the assembled machine words. No delay slots, as in MARS.

use crate::asm::TEXT_BASE;
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, Read, Write};
use std::time::{SystemTime, UNIX_EPOCH};

/// Sparse little-endian memory; unwritten bytes read as zero.
#[derive(Default, Clone)]
pub struct Memory {
    pages: HashMap<u32, Box<[u8; 4096]>>,
}

impl Memory {
    pub fn get(&self, a: u32) -> u8 {
        self.pages.get(&(a >> 12)).map_or(0, |p| p[(a & 0xfff) as usize])
    }
    pub fn set(&mut self, a: u32, v: u8) {
        self.pages.entry(a >> 12).or_insert_with(|| Box::new([0; 4096]))[(a & 0xfff) as usize] = v;
    }
    pub fn word(&self, a: u32) -> u32 {
        u32::from_le_bytes([0, 1, 2, 3].map(|k| self.get(a.wrapping_add(k))))
    }
    pub fn set_word(&mut self, a: u32, v: u32) {
        for (k, b) in v.to_le_bytes().into_iter().enumerate() {
            self.set(a.wrapping_add(k as u32), b);
        }
    }
}

const HEAP_BASE: u32 = 0x1004_0000;
const DATA_LIMIT: u32 = 0x1000_0000;

pub struct Cpu {
    pub regs: [u32; 32],
    pub hi: u32,
    pub lo: u32,
    pub pc: u32,
    pub mem: Memory,
    text_end: u32,
    heap: u32,
    files: HashMap<u32, File>,
    rngs: HashMap<u32, JavaRandom>,
}

/// A runtime error at instruction address `pc`.
pub struct Fault {
    pub pc: u32,
    pub msg: String,
}

type Res<T> = Result<T, String>;

impl Cpu {
    pub fn new(mem: Memory, text_end: u32) -> Self {
        let mut regs = [0; 32];
        regs[28] = 0x1000_8000; // $gp
        regs[29] = 0x7fff_effc; // $sp
        Cpu {
            regs,
            hi: 0,
            lo: 0,
            pc: TEXT_BASE,
            mem,
            text_end,
            heap: HEAP_BASE,
            files: HashMap::new(),
            rngs: HashMap::new(),
        }
    }

    /// Executes one instruction. `Ok(Some(code))` means the program exited.
    pub fn step(&mut self, inp: &mut impl BufRead, out: &mut impl Write) -> Result<Option<i32>, Fault> {
        let pc = self.pc;
        if pc == self.text_end {
            return Ok(Some(0)); // dropped off the bottom
        }
        let r = if pc < TEXT_BASE || pc > self.text_end || pc & 3 != 0 {
            Err(format!("invalid program counter value 0x{pc:08x}"))
        } else {
            self.pc = pc + 4;
            self.exec(self.mem.word(pc), pc, inp, out)
        };
        self.regs[0] = 0;
        r.map_err(|msg| Fault { pc, msg })
    }

    fn exec(&mut self, w: u32, pc: u32, inp: &mut impl BufRead, out: &mut impl Write) -> Res<Option<i32>> {
        let op = w >> 26;
        let (rs, rt, rd) = ((w >> 21) as usize & 31, (w >> 16) as usize & 31, (w >> 11) as usize & 31);
        let sh = (w >> 6) & 31;
        let imm = w & 0xffff;
        let simm = imm as u16 as i16 as i32 as u32;
        let (s, t) = (self.regs[rs], self.regs[rt]);
        let branch = pc.wrapping_add(4).wrapping_add(simm << 2);
        let addr = s.wrapping_add(simm);
        let ovf = || "arithmetic overflow".to_string();
        match op {
            0 => match w & 63 {
                0 => self.regs[rd] = t << sh,
                2 => self.regs[rd] = t >> sh,
                3 => self.regs[rd] = ((t as i32) >> sh) as u32,
                4 => self.regs[rd] = t << (s & 31),
                6 => self.regs[rd] = t >> (s & 31),
                7 => self.regs[rd] = ((t as i32) >> (s & 31)) as u32,
                8 => self.pc = s,
                9 => {
                    self.regs[rd] = pc + 4;
                    self.pc = s;
                }
                10 if t == 0 => self.regs[rd] = s,
                11 if t != 0 => self.regs[rd] = s,
                10 | 11 => {}
                12 => return self.syscall(inp, out),
                13 => return Err(format!("break instruction executed; code = {}.", (w >> 6) & 0xfffff)),
                16 => self.regs[rd] = self.hi,
                17 => self.hi = s,
                18 => self.regs[rd] = self.lo,
                19 => self.lo = s,
                24 => self.set_hilo((s as i32 as i64 * t as i32 as i64) as u64),
                25 => self.set_hilo(s as u64 * t as u64),
                // Division by zero leaves HI and LO unchanged, as in MARS.
                26 if t != 0 => {
                    self.lo = (s as i32).wrapping_div(t as i32) as u32;
                    self.hi = (s as i32).wrapping_rem(t as i32) as u32;
                }
                27 if t != 0 => {
                    self.lo = s / t;
                    self.hi = s % t;
                }
                26 | 27 => {}
                32 => self.regs[rd] = (s as i32).checked_add(t as i32).ok_or_else(ovf)? as u32,
                33 => self.regs[rd] = s.wrapping_add(t),
                34 => self.regs[rd] = (s as i32).checked_sub(t as i32).ok_or_else(ovf)? as u32,
                35 => self.regs[rd] = s.wrapping_sub(t),
                36 => self.regs[rd] = s & t,
                37 => self.regs[rd] = s | t,
                38 => self.regs[rd] = s ^ t,
                39 => self.regs[rd] = !(s | t),
                42 => self.regs[rd] = ((s as i32) < (t as i32)) as u32,
                43 => self.regs[rd] = (s < t) as u32,
                _ => return Err(reserved(w)),
            },
            1 => {
                // MARS links only when the branch is taken.
                let taken = match rt {
                    0 | 16 => (s as i32) < 0,
                    1 | 17 => (s as i32) >= 0,
                    _ => return Err(reserved(w)),
                };
                if taken {
                    if rt >= 16 {
                        self.regs[31] = pc + 4;
                    }
                    self.pc = branch;
                }
            }
            2 | 3 => {
                if op == 3 {
                    self.regs[31] = pc + 4;
                }
                self.pc = (pc.wrapping_add(4) & 0xf000_0000) | (w & 0x3ff_ffff) << 2;
            }
            4..=7 => {
                let taken = match op {
                    4 => s == t,
                    5 => s != t,
                    6 => (s as i32) <= 0,
                    _ => (s as i32) > 0,
                };
                if taken {
                    self.pc = branch;
                }
            }
            8 => self.regs[rt] = (s as i32).checked_add(simm as i32).ok_or_else(ovf)? as u32,
            9 => self.regs[rt] = s.wrapping_add(simm),
            10 => self.regs[rt] = ((s as i32) < (simm as i32)) as u32,
            11 => self.regs[rt] = (s < simm) as u32,
            12 => self.regs[rt] = s & imm,
            13 => self.regs[rt] = s | imm,
            14 => self.regs[rt] = s ^ imm,
            15 => self.regs[rt] = imm << 16,
            28 => match w & 63 {
                2 => {
                    let p = s as i32 as i64 * t as i32 as i64;
                    self.regs[rd] = p as u32;
                    self.set_hilo(p as u64); // MARS (like SPIM) also sets HI/LO
                }
                f @ (0 | 1 | 4 | 5) => {
                    let p = if f & 1 == 0 { (s as i32 as i64 * t as i32 as i64) as u64 } else { s as u64 * t as u64 };
                    let acc = (self.hi as u64) << 32 | self.lo as u64;
                    self.set_hilo(if f < 4 { acc.wrapping_add(p) } else { acc.wrapping_sub(p) });
                }
                32 => self.regs[rd] = s.leading_zeros(),
                33 => self.regs[rd] = s.leading_ones(),
                _ => return Err(reserved(w)),
            },
            32 => self.regs[rt] = self.load(addr, 1)? as i8 as u32,
            33 => self.regs[rt] = self.load(addr, 2)? as i16 as u32,
            35 | 48 => self.regs[rt] = self.load(addr, 4)?,
            36 => self.regs[rt] = self.load(addr, 1)?,
            37 => self.regs[rt] = self.load(addr, 2)?,
            // lwl/lwr/swl/swr: byte loops as in MARS (little-endian).
            34 => {
                let mut v = t.to_le_bytes();
                for k in 0..=addr % 4 {
                    v[3 - k as usize] = self.load(addr.wrapping_sub(k), 1)? as u8;
                }
                self.regs[rt] = u32::from_le_bytes(v);
            }
            38 => {
                let mut v = t.to_le_bytes();
                for k in 0..=3 - addr % 4 {
                    v[k as usize] = self.load(addr.wrapping_add(k), 1)? as u8;
                }
                self.regs[rt] = u32::from_le_bytes(v);
            }
            40 => self.store(addr, 1, t)?,
            41 => self.store(addr, 2, t)?,
            43 => self.store(addr, 4, t)?,
            42 => {
                for k in 0..=addr % 4 {
                    self.store(addr.wrapping_sub(k), 1, t >> (8 * (3 - k)))?;
                }
            }
            46 => {
                for k in 0..=3 - addr % 4 {
                    self.store(addr.wrapping_add(k), 1, t >> (8 * k))?;
                }
            }
            56 => {
                self.store(addr, 4, t)?;
                self.regs[rt] = 1; // sc always succeeds: single-threaded
            }
            _ => return Err(reserved(w)),
        }
        Ok(None)
    }

    fn set_hilo(&mut self, v: u64) {
        self.hi = (v >> 32) as u32;
        self.lo = v as u32;
    }

    fn check(&self, a: u32, size: u32, store: bool) -> Res<()> {
        let kind = if store { "store" } else { "fetch" };
        if a % size != 0 {
            let unit = if size == 2 { "halfword" } else { "word" };
            return Err(format!("{kind} address not aligned on {unit} boundary 0x{a:08x}"));
        }
        // Text is readable but not writable (MARS default: no self-modifying code).
        if a < TEXT_BASE || (store && a < DATA_LIMIT) || a.checked_add(size - 1).is_none() {
            return Err(format!("address out of range 0x{a:08x}"));
        }
        Ok(())
    }

    pub fn load(&self, a: u32, size: u32) -> Res<u32> {
        self.check(a, size, false)?;
        Ok((0..size).fold(0, |v, k| v | (self.mem.get(a + k) as u32) << (8 * k)))
    }

    pub fn store(&mut self, a: u32, size: u32, v: u32) -> Res<()> {
        self.check(a, size, true)?;
        for k in 0..size {
            self.mem.set(a + k, (v >> (8 * k)) as u8);
        }
        Ok(())
    }

    fn cstr(&self, mut a: u32) -> Res<Vec<u8>> {
        let mut s = Vec::new();
        loop {
            match self.load(a, 1)? as u8 {
                0 => return Ok(s),
                b => s.push(b),
            }
            a = a.wrapping_add(1);
        }
    }

    fn store_bytes(&mut self, a: u32, bytes: &[u8]) -> Res<()> {
        for (k, b) in bytes.iter().enumerate() {
            self.store(a.wrapping_add(k as u32), 1, *b as u32)?;
        }
        Ok(())
    }

    fn syscall(&mut self, inp: &mut impl BufRead, out: &mut impl Write) -> Res<Option<i32>> {
        let [a0, a1, a2] = [self.regs[4], self.regs[5], self.regs[6]];
        let io = |e: std::io::Error| e.to_string();
        match self.regs[2] {
            1 => write!(out, "{}", a0 as i32).map_err(io)?,
            4 => out.write_all(&self.cstr(a0)?).map_err(io)?,
            5 => {
                out.flush().map_err(io)?;
                let line = read_line(inp)?;
                self.regs[2] = line.trim().parse::<i32>().map_err(|_| "invalid integer input (syscall 5)")? as u32;
            }
            8 => {
                // MARS: copy up to a1-1 bytes, add '\n' if there is room, then NUL.
                out.flush().map_err(io)?;
                let max = (a1 as i32 - 1).max(0) as usize;
                let line = read_line(inp)?;
                let mut s = line.as_bytes()[..line.len().min(max)].to_vec();
                if s.len() < max {
                    s.push(b'\n');
                }
                if a1 as i32 >= 1 {
                    s.push(0);
                }
                self.store_bytes(a0, &s)?;
            }
            9 => {
                if (a0 as i32) < 0 {
                    return Err(format!("request ({}) is negative heap amount", a0 as i32));
                }
                self.regs[2] = self.heap;
                self.heap = self.heap.wrapping_add(a0).next_multiple_of(4);
            }
            10 => return Ok(Some(0)),
            11 => out.write_all(&[a0 as u8]).map_err(io)?,
            12 => {
                out.flush().map_err(io)?;
                let mut b = [0];
                inp.read_exact(&mut b).map_err(|_| "invalid char input (syscall 12)")?;
                self.regs[2] = b[0] as u32;
            }
            13 => {
                let name = String::from_utf8_lossy(&self.cstr(a0)?).into_owned();
                let f = match a1 {
                    0 => File::open(&name),
                    1 => File::create(&name),
                    9 => OpenOptions::new().append(true).create(true).open(&name),
                    _ => Err(std::io::ErrorKind::InvalidInput.into()),
                };
                self.regs[2] = match f {
                    Ok(f) => {
                        let fd = (3..).find(|fd| !self.files.contains_key(fd)).unwrap();
                        self.files.insert(fd, f);
                        fd
                    }
                    Err(_) => u32::MAX,
                };
            }
            14 => {
                let mut buf = vec![0; a2 as usize];
                let n = match (a0, self.files.get_mut(&a0)) {
                    (0, _) => inp.read(&mut buf).ok(),
                    (_, Some(f)) => f.read(&mut buf).ok(),
                    _ => None,
                };
                if let Some(n) = n {
                    self.store_bytes(a1, &buf[..n])?;
                }
                self.regs[2] = n.map_or(u32::MAX, |n| n as u32);
            }
            15 => {
                let mut buf = Vec::with_capacity(a2 as usize);
                for k in 0..a2 {
                    buf.push(self.load(a1.wrapping_add(k), 1)? as u8);
                }
                let ok = match (a0, self.files.get_mut(&a0)) {
                    (1, _) => out.write_all(&buf).is_ok(),
                    (2, _) => std::io::stderr().write_all(&buf).is_ok(),
                    (_, Some(f)) => f.write_all(&buf).is_ok(),
                    _ => false,
                };
                self.regs[2] = if ok { a2 } else { u32::MAX };
            }
            16 => {
                self.files.remove(&a0);
            }
            17 => return Ok(Some(a0 as i32)),
            30 => {
                let ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
                self.regs[4] = ms as u32;
                self.regs[5] = (ms >> 32) as u32;
            }
            32 => {
                out.flush().map_err(io)?;
                std::thread::sleep(std::time::Duration::from_millis(a0 as u64));
            }
            34 => write!(out, "0x{a0:08x}").map_err(io)?,
            35 => write!(out, "{a0:032b}").map_err(io)?,
            36 => write!(out, "{a0}").map_err(io)?,
            40 => {
                self.rngs.insert(a0, JavaRandom::new(a1 as i32 as i64));
            }
            41 | 42 => {
                let rng = self.rngs.entry(a0).or_insert_with(|| {
                    JavaRandom::new(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos() as i64)
                });
                self.regs[4] = if self.regs[2] == 41 {
                    rng.next(32) as u32
                } else if (a1 as i32) > 0 {
                    rng.next_bounded(a1 as i32) as u32
                } else {
                    return Err("upper bound of range cannot be negative (syscall 42)".into());
                };
            }
            n => return Err(format!("invalid or unimplemented syscall service: {n}")),
        }
        Ok(None)
    }
}

fn reserved(w: u32) -> String {
    format!("undefined instruction 0x{w:08x}")
}

fn read_line(inp: &mut impl BufRead) -> Res<String> {
    let mut s = String::new();
    inp.read_line(&mut s).map_err(|e| e.to_string())?;
    Ok(s.trim_end_matches(['\n', '\r']).to_string())
}

/// java.util.Random, so seeded programs print the same numbers as in MARS.
struct JavaRandom(u64);

impl JavaRandom {
    const MASK: u64 = (1 << 48) - 1;
    fn new(seed: i64) -> Self {
        JavaRandom((seed as u64 ^ 0x5_DEEC_E66D) & Self::MASK)
    }
    fn next(&mut self, bits: u32) -> i32 {
        self.0 = (self.0.wrapping_mul(0x5_DEEC_E66D).wrapping_add(0xB)) & Self::MASK;
        (self.0 >> (48 - bits)) as i32
    }
    fn next_bounded(&mut self, bound: i32) -> i32 {
        if bound & -bound == bound {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let v = bits % bound;
            if bits.wrapping_sub(v).wrapping_add(bound - 1) >= 0 {
                return v;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn java_random_matches_jdk() {
        // Reference values from the JDK: new Random(42), then nextInt(100) x3, nextInt(), nextInt(7), nextInt(64).
        let mut r = super::JavaRandom::new(42);
        let got = [r.next_bounded(100), r.next_bounded(100), r.next_bounded(100), r.next(32), r.next_bounded(7), r.next_bounded(64)];
        assert_eq!(got, [30, 63, 48, 205897768, 5, 60]);
    }
}
