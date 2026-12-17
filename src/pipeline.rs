//! Timing of the classic 5-stage pipeline (IF ID EX MEM WB) over the executed instruction
//! stream. The simulator runs each instruction to completion; this works out when each one
//! would be in each stage on a pipelined CPU:
//!
//! - data hazards: with forwarding a value is ready the cycle after the producer's EX
//!   (after MEM for loads), so a load followed by a user stalls one cycle; without
//!   forwarding the reader waits in ID until the producer's WB (the register file writes
//!   in the first half of the cycle and reads in the second);
//! - control hazards: predict not taken, no delay slot (as MARS). Jumps are resolved in
//!   ID (one instruction flushed), taken branches and jr/jalr in EX (two flushed).

use crate::flow::{Kind, Loc};
use std::collections::HashMap;

pub const STAGES: [&str; 5] = ["IF", "ID", "EX", "MEM", "WB"];

/// One executed instruction.
pub struct Instr {
    pub pc: u32,
    pub kind: Kind,
    pub reads: Vec<Loc>,
    pub writes: Vec<Loc>,
    /// The address executed after it.
    pub next: u32,
}

/// A value passed from a pipeline register straight to the EX stage of a later instruction.
#[derive(Debug, PartialEq)]
pub struct Forward {
    pub from: usize,
    pub to: usize,
    pub loc: Loc,
    /// Stage the producer is in when it forwards: 3 (from EX/MEM) or 4 (from MEM/WB).
    pub stage: usize,
}

/// An instruction fetched on the wrong path and thrown away.
#[derive(Debug, PartialEq)]
pub struct Flush {
    /// The jump or branch that caused it.
    pub after: usize,
    pub pc: u32,
    /// Cycle it entered IF, the cycle it reached ID (if it got that far), and the cycle it
    /// is gone (the one after the jump or branch was resolved).
    pub fetched: u64,
    pub id: Option<u64>,
    pub gone: u64,
}

pub struct Timing {
    /// Cycle in which each instruction enters each stage.
    pub at: Vec<[u64; 5]>,
    pub forwards: Vec<Forward>,
    pub flushes: Vec<Flush>,
    pub cycles: u64,
}

impl Timing {
    /// Cycles instruction `i` spent stalled (waiting in IF or ID).
    pub fn stalls(&self, i: usize) -> u64 {
        let t = self.at[i];
        t[1] - t[0] - 1 + t[2] - t[1] - 1
    }

    /// The instruction in stage `s` during cycle `c`, and whether it is stalled there.
    pub fn in_stage(&self, s: usize, c: u64) -> Option<(usize, bool)> {
        // ponytail: linear scan, fine for the 5000 kept steps; binary search on at[i][0] if it shows
        let i = self.at.iter().position(|t| t[s] <= c && (s == 4 && c == t[4] || s < 4 && c < t[s + 1]))?;
        Some((i, c > self.at[i][s]))
    }
}

pub fn schedule(code: &[Instr], forwarding: bool) -> Timing {
    let mut at: Vec<[u64; 5]> = Vec::with_capacity(code.len());
    let mut writer: HashMap<Loc, usize> = HashMap::new();
    let mut forwards = Vec::new();
    let mut flushes = Vec::new();
    let mut redirect = 0; // earliest fetch for the next instruction, after a jump or taken branch
    for (i, ins) in code.iter().enumerate() {
        let prev = at.last().copied();
        let after = |s: usize| prev.map_or(0, |p: [u64; 5]| p[s]);
        let sources: Vec<(Loc, usize)> =
            ins.reads.iter().filter(|l| !matches!(l, Loc::Mem(_))).filter_map(|&l| Some((l, *writer.get(&l)?))).collect();
        let mut t = [0u64; 5];
        // A stage is free once the instruction ahead has moved on to the next one.
        t[0] = after(1).max(redirect);
        t[1] = (t[0] + 1).max(after(2));
        if !forwarding {
            for &(_, p) in &sources {
                t[1] = t[1].max(at[p][4]);
            }
        }
        t[2] = (t[1] + 1).max(after(3));
        if forwarding {
            for &(_, p) in &sources {
                let ready = if code[p].kind == Kind::Load { at[p][3] + 1 } else { at[p][2] + 1 };
                t[2] = t[2].max(ready);
            }
        }
        t[3] = (t[2] + 1).max(after(4));
        t[4] = (t[3] + 1).max(after(4) + 1);
        if forwarding {
            for &(loc, p) in &sources {
                let stage = (3..=4).find(|&s| at[p][s] == t[2]);
                if let Some(stage) = stage.filter(|_| at[p][4] > t[1]) {
                    forwards.push(Forward { from: p, to: i, loc, stage });
                }
            }
        }
        let taken = ins.next != ins.pc.wrapping_add(4);
        let resolved = match ins.kind {
            Kind::Jump => Some((t[1], 1)),
            Kind::JumpReg => Some((t[2], 2)),
            Kind::Branch if taken => Some((t[2], 2)),
            _ => None,
        };
        redirect = 0;
        if let Some((cycle, wrong)) = resolved {
            // PC+4 is fetched as the jump enters ID; with resolution in EX it moves to ID
            // as the branch enters EX, and PC+8 is fetched behind it.
            redirect = cycle + 1;
            let pc4 = |k: u32| ins.pc.wrapping_add(4 * k);
            flushes.push(Flush { after: i, pc: pc4(1), fetched: t[1], id: (wrong == 2).then_some(t[2]), gone: redirect });
            if wrong == 2 {
                flushes.push(Flush { after: i, pc: pc4(2), fetched: t[2], id: None, gone: redirect });
            }
        }
        for &l in ins.writes.iter().filter(|l| !matches!(l, Loc::Mem(_))) {
            writer.insert(l, i);
        }
        at.push(t);
    }
    let cycles = at.last().map_or(0, |t| t[4] + 1);
    Timing { at, forwards, flushes, cycles }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Loc::Reg;

    fn ins(pc: u32, kind: Kind, reads: &[u8], writes: &[u8], next: u32) -> Instr {
        Instr { pc, kind, reads: reads.iter().map(|&r| Reg(r)).collect(), writes: writes.iter().map(|&r| Reg(r)).collect(), next }
    }

    #[test]
    fn hazards_forwarding_and_flushes() {
        // Independent instructions: one per cycle, 5 + 2 cycles.
        let code = [ins(0, Kind::Alu, &[9], &[8], 4), ins(4, Kind::Alu, &[9], &[10], 8), ins(8, Kind::Alu, &[9], &[11], 12)];
        let t = schedule(&code, true);
        assert_eq!(t.cycles, 7);
        assert_eq!(t.at[2], [2, 3, 4, 5, 6]);

        // add $t0 then sub using $t0: forwarded from EX/MEM, no stall; without forwarding 2 stalls.
        let code = [ins(0, Kind::Alu, &[9], &[8], 4), ins(4, Kind::Alu, &[8], &[10], 8)];
        let t = schedule(&code, true);
        assert_eq!((t.stalls(1), t.cycles), (0, 6));
        assert_eq!(t.forwards, vec![Forward { from: 0, to: 1, loc: Reg(8), stage: 3 }]);
        let t = schedule(&code, false);
        assert_eq!((t.stalls(1), t.at[1]), (2, [1, 4, 5, 6, 7]));
        assert!(t.forwards.is_empty());

        // lw $t0 then add using it: one stall even with forwarding, value from MEM/WB.
        let code = [ins(0, Kind::Load, &[29], &[8], 4), ins(4, Kind::Alu, &[8], &[10], 8), ins(8, Kind::Alu, &[9], &[11], 12)];
        let t = schedule(&code, true);
        assert_eq!(t.at[1], [1, 2, 4, 5, 6]);
        assert_eq!(t.stalls(1), 1);
        assert_eq!(t.forwards, vec![Forward { from: 0, to: 1, loc: Reg(8), stage: 4 }]);
        assert_eq!(t.at[2][0], 2, "the next instruction waits in IF while ID is busy");
        assert_eq!(t.in_stage(1, 3), Some((1, true)), "cycle 3: the add is stalled in ID");
        assert_eq!(t.in_stage(2, 3), None, "cycle 3: a bubble in EX");

        // Taken beq: two wrong-path fetches flushed, target fetched after EX.
        let code = [ins(0, Kind::Branch, &[8, 9], &[], 40), ins(40, Kind::Alu, &[], &[10], 44)];
        let t = schedule(&code, true);
        assert_eq!(t.flushes.len(), 2);
        assert_eq!(t.flushes[0], Flush { after: 0, pc: 4, fetched: 1, id: Some(2), gone: 3 });
        assert_eq!(t.flushes[1], Flush { after: 0, pc: 8, fetched: 2, id: None, gone: 3 });
        assert_eq!(t.at[1][0], 3);
        // A branch stalled in IF fetches its wrong path only once it moves on.
        let code = [ins(0, Kind::Load, &[29], &[8], 4), ins(4, Kind::Alu, &[8], &[9], 8), ins(8, Kind::Branch, &[9], &[], 40)];
        let t = schedule(&code, true);
        assert_eq!(t.at[2][..3], [2, 4, 5], "the branch waits in IF while the add is stalled in ID");
        assert_eq!((t.flushes[0].fetched, t.flushes[0].id, t.flushes[0].gone), (4, Some(5), 6));
        // j: one flushed, target fetched after ID. Not-taken branch: no penalty.
        let code = [ins(0, Kind::Jump, &[], &[], 40), ins(40, Kind::Alu, &[], &[10], 44)];
        let t = schedule(&code, true);
        assert_eq!((t.flushes.len(), t.at[1][0]), (1, 2));
        let code = [ins(0, Kind::Branch, &[8, 9], &[], 4), ins(4, Kind::Alu, &[], &[10], 8)];
        assert!(schedule(&code, true).flushes.is_empty());
    }
}
