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
    /// Coprocessor 1 registers; a double uses an even/odd pair, low word in the even one.
    pub f: [u32; 32],
    /// Coprocessor 1 condition flags 0-7.
    pub fcc: u8,
    pub mem: Memory,
    text_end: u32,
    pub heap: u32,
    /// When set, every byte overwritten by a store is logged as (address, old value): the GUI
    /// uses it to undo a step and to highlight written memory.
    pub journal: Option<Vec<(u32, u8)>>,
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
            f: [0; 32],
            fcc: 0,
            mem,
            text_end,
            heap: HEAP_BASE,
            journal: None,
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
                1 => {
                    if self.flag(rt >> 2) == (rt & 1 == 1) {
                        self.regs[rd] = s; // movf / movt
                    }
                }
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
            17 => self.cop1(w, branch)?,
            49 => self.f[rt] = self.load(addr, 4)?,
            57 => self.store(addr, 4, self.f[rt])?,
            53 => {
                self.check(addr, 8, false)?;
                let v = (self.load(addr.wrapping_add(4), 4)? as u64) << 32 | self.load(addr, 4)? as u64;
                self.dset(rt, v)?;
            }
            61 => {
                self.check(addr, 8, true)?;
                let v = self.dget(rt)?;
                self.store(addr, 4, v as u32)?;
                self.store(addr.wrapping_add(4), 4, (v >> 32) as u32)?;
            }
            56 => {
                self.store(addr, 4, t)?;
                self.regs[rt] = 1; // sc always succeeds: single-threaded
            }
            _ => return Err(reserved(w)),
        }
        Ok(None)
    }

    fn cop1(&mut self, w: u32, branch: u32) -> Res<()> {
        let fmt = (w >> 21) & 31;
        let (ft, fs, fd) = ((w >> 16) as usize & 31, (w >> 11) as usize & 31, (w >> 6) as usize & 31);
        let funct = w & 63;
        match (fmt, funct) {
            (0, _) => self.regs[ft] = self.f[fs], // mfc1
            (4, _) => self.f[fs] = self.regs[ft], // mtc1
            (8, _) => {
                if self.flag(ft >> 2) == (ft & 1 == 1) {
                    self.pc = branch; // bc1t / bc1f
                }
            }
            (16 | 17, 0..=4 | 5 | 7) => {
                let a = self.fget(fs, fmt)?;
                let b = if funct < 4 { self.fget(ft, fmt)? } else { 0.0 };
                // Singles are computed in f64 and rounded once: exact for + - * / sqrt.
                let v = [a + b, a - b, a * b, a / b, a.sqrt(), a.abs(), 0.0, -a][funct as usize];
                self.fset(fd, fmt, v)?;
            }
            (16 | 17, 6) => self.fmov(fd, fs, fmt)?,
            (16 | 17, 17) if self.flag(ft >> 2) == (ft & 1 == 1) => self.fmov(fd, fs, fmt)?,
            (16 | 17, 18) if self.regs[ft] == 0 => self.fmov(fd, fs, fmt)?,
            (16 | 17, 19) if self.regs[ft] != 0 => self.fmov(fd, fs, fmt)?,
            (16 | 17, 17..=19) => {}
            (16 | 17, 12..=15) => {
                let a = self.fget(fs, fmt)?;
                let v = match funct {
                    12 => a.round_ties_even(),
                    13 => a.trunc(),
                    14 => a.ceil(),
                    _ => a.floor(),
                };
                // MARS gives Integer.MAX_VALUE for NaN and out-of-range values.
                let ok = (i32::MIN as f64..=i32::MAX as f64).contains(&v);
                self.f[fd] = if ok { v as i32 as u32 } else { i32::MAX as u32 };
            }
            (16 | 17 | 20, 32 | 33) => self.fset(fd, funct - 16, self.fget(fs, fmt)?)?,
            (16 | 17, 36) => self.f[fd] = self.fget(fs, fmt)? as i32 as u32, // saturating, like Java's (int)
            (16 | 17, 48..=63) => {
                let (a, b) = (self.fget(fs, fmt)?, self.fget(ft, fmt)?);
                let c = funct & 15;
                let r = (c & 4 != 0 && a < b) || (c & 2 != 0 && a == b) || (c & 1 != 0 && (a.is_nan() || b.is_nan()));
                let bit = 1 << (fd >> 2);
                self.fcc = if r { self.fcc | bit } else { self.fcc & !bit };
            }
            _ => return Err(reserved(w)),
        }
        Ok(())
    }

    fn flag(&self, cc: usize) -> bool {
        self.fcc >> cc & 1 == 1
    }

    fn dget(&self, r: usize) -> Res<u64> {
        even(r)?;
        Ok((self.f[r + 1] as u64) << 32 | self.f[r] as u64)
    }

    fn dset(&mut self, r: usize, v: u64) -> Res<()> {
        even(r)?;
        self.f[r] = v as u32;
        self.f[r + 1] = (v >> 32) as u32;
        Ok(())
    }

    /// Reads a register as single (16), double (17) or word (20).
    fn fget(&self, r: usize, fmt: u32) -> Res<f64> {
        Ok(match fmt {
            16 => f32::from_bits(self.f[r]) as f64,
            20 => self.f[r] as i32 as f64,
            _ => f64::from_bits(self.dget(r)?),
        })
    }

    fn fset(&mut self, r: usize, fmt: u32, v: f64) -> Res<()> {
        if fmt == 16 {
            self.f[r] = (v as f32).to_bits();
            Ok(())
        } else {
            self.dset(r, v.to_bits())
        }
    }

    fn fmov(&mut self, fd: usize, fs: usize, fmt: u32) -> Res<()> {
        if fmt == 17 {
            let v = self.dget(fs)?;
            self.dset(fd, v)
        } else {
            self.f[fd] = self.f[fs];
            Ok(())
        }
    }

    fn rng(&mut self, id: u32) -> &mut JavaRandom {
        self.rngs.entry(id).or_insert_with(|| {
            JavaRandom::new(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos() as i64)
        })
    }

    fn set_hilo(&mut self, v: u64) {
        self.hi = (v >> 32) as u32;
        self.lo = v as u32;
    }

    fn check(&self, a: u32, size: u32, store: bool) -> Res<()> {
        let kind = if store { "store" } else { "fetch" };
        if !a.is_multiple_of(size) {
            let unit = ["halfword", "word", "doubleword"][(size / 4) as usize];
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
            if let Some(j) = &mut self.journal {
                j.push((a + k, self.mem.get(a + k)));
            }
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
            2 => write!(out, "{}", java_float(f32::from_bits(self.f[12]) as f64, true)).map_err(io)?,
            3 => write!(out, "{}", java_float(f64::from_bits(self.dget(12)?), false)).map_err(io)?,
            6 | 7 => {
                out.flush().map_err(io)?;
                let line = read_line(inp)?;
                if self.regs[2] == 6 {
                    let v: f32 = line.trim().parse().map_err(|_| "invalid float input (syscall 6)")?;
                    self.f[0] = v.to_bits();
                } else {
                    let v: f64 = line.trim().parse().map_err(|_| "invalid double input (syscall 7)")?;
                    self.dset(0, v.to_bits())?;
                }
            }
            43 => self.f[0] = (self.rng(a0).next(24) as f32 / (1 << 24) as f32).to_bits(),
            44 => {
                let rng = self.rng(a0);
                let v = ((rng.next(26) as i64) << 27) + rng.next(27) as i64;
                self.dset(0, (v as f64 / (1u64 << 53) as f64).to_bits())?;
            }
            41 | 42 => {
                let service = self.regs[2];
                let rng = self.rng(a0);
                self.regs[4] = if service == 41 {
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

fn even(r: usize) -> Res<()> {
    if r.is_multiple_of(2) { Ok(()) } else { Err(format!("$f{r} is odd; doubles need an even register")) }
}

/// Java's Float.toString / Double.toString: shortest round-trip digits, plain notation
/// for 1e-3 <= |x| < 1e7 and `1.0E10` style otherwise.
fn java_float(x: f64, single: bool) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let sci = |p: Option<usize>| match (single, p) {
        (true, None) => format!("{:e}", x as f32),
        (false, None) => format!("{x:e}"),
        (true, Some(p)) => format!("{:.p$e}", x as f32),
        (false, Some(p)) => format!("{x:.p$e}"),
    };
    let mut s = sci(None);
    if !s.contains('.') {
        // Java picks the closest two-digit decimal when one digit would do (1.4E-45, not 1.0E-45).
        s = sci(Some(1));
    }
    let (mant, exp) = s.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let digits: String = mant.chars().filter(char::is_ascii_digit).collect();
    let digits = match digits.trim_end_matches('0') {
        "" => "0".to_string(),
        d => d.to_string(),
    };
    let sign = if x.is_sign_negative() { "-" } else { "" };
    let a = x.abs();
    if a == 0.0 || (1e-3..1e7).contains(&a) {
        let (int, frac) = if exp >= 0 {
            let e = exp as usize + 1;
            let padded = format!("{digits:0<e$}");
            (padded[..e].to_string(), padded[e..].to_string())
        } else {
            ("0".to_string(), "0".repeat((-exp - 1) as usize) + &digits)
        };
        let frac = if frac.is_empty() { "0".to_string() } else { frac };
        format!("{sign}{int}.{frac}")
    } else {
        let frac = if digits.len() > 1 { &digits[1..] } else { "0" };
        format!("{sign}{}.{frac}E{exp}", &digits[..1])
    }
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

    #[test]
    fn java_float_format() {
        let cases = [
            (1.5, true, "1.5"),
            (0.1, true, "0.1"),
            (3.0, true, "3.0"),
            (-0.0, true, "-0.0"),
            (1e10, true, "1.0E10"),
            (123456789.0, true, "1.2345679E8"),
            (1e7, false, "1.0E7"),
            (9999999.0, true, "9999999.0"),
            (1.4e-45, true, "1.4E-45"),
            (f64::MAX, false, "1.7976931348623157E308"),
            (1234567.0, false, "1234567.0"),
            (0.001, false, "0.001"),
            (0.0001, false, "1.0E-4"),
            (1.0 / 3.0, false, "0.3333333333333333"),
            (100.0, false, "100.0"),
        ];
        // Expected strings come from JDK 25 (Float.toString / Double.toString).
        for (x, single, want) in cases {
            assert_eq!(super::java_float(x, single), want, "{x}");
        }
    }
}
