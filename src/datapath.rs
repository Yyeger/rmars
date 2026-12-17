//! The single-cycle datapath, drawn with the route of the last executed instruction lit
//! up stage by stage (fetch, decode, execute, memory, write back).

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};
use rmars::asm::REG_NAMES;
use rmars::flow::{Flow, Kind, Loc, SIGNALS, signals};

/// What the last step did, with the values that travelled on the wires.
pub struct View {
    pub pc: u32,
    pub w: u32,
    pub flow: Flow,
    /// Register file outputs: the values of rs and rt before the step.
    pub a: u32,
    pub b: u32,
    pub alu: Option<u32>,
    /// Data memory: the word loaded, or the word stored.
    pub mem: Option<u32>,
    /// Register written and its new value.
    pub wb: Option<(u8, u32)>,
    pub next: u32,
    pub hi: u32,
    pub lo: u32,
}

pub const STAGES: [&str; 5] = ["IF  fetch", "ID  decode", "EX  execute", "MEM  memory", "WB  write back"];
const ACCENT: Color32 = Color32::from_rgb(222, 96, 58);
const W: f32 = 1000.0;
const H: f32 = 565.0;
/// Where each stage sits on the diagram (x ranges), for the background bands.
const BANDS: [(f32, f32); 5] = [(0., 240.), (240., 492.), (492., 676.), (676., 826.), (826., 1000.)];

enum Form {
    Box,
    Alu,
    Mux,
    Oval,
}

struct Unit {
    label: &'static str,
    form: Form,
    r: [f32; 4],
    tip: &'static str,
    /// Lit when any of these wires is.
    wires: &'static [&'static str],
}

const UNITS: &[Unit] = &[
    Unit { label: "PC", form: Form::Box, r: [30., 250., 40., 80.], tip: "Program counter: address of the instruction being run", wires: &["pc_im"] },
    Unit { label: "Instruction\nmemory", form: Form::Box, r: [100., 230., 120., 120.], tip: "Holds the program; outputs the 32-bit instruction at PC", wires: &["pc_im"] },
    Unit { label: "+4", form: Form::Alu, r: [160., 40., 50., 70.], tip: "PC + 4: address of the next instruction", wires: &["pc_add"] },
    Unit { label: "Control", form: Form::Oval, r: [292., 134., 76., 72.], tip: "Reads the opcode and sets the control signals (the small badges)", wires: &["op"] },
    Unit { label: "", form: Form::Mux, r: [290., 325., 16., 50.], tip: "RegDst mux: write to rt or rd", wires: &["regdst_wr"] },
    Unit { label: "Registers", form: Form::Box, r: [330., 230., 130., 160.], tip: "32 registers: reads two (rs, rt), writes one", wires: &["rs", "rt", "d1", "d2", "wb", "rf_cop", "rf_os", "os_wb"] },
    Unit { label: "Sign\nextend", form: Form::Oval, r: [364., 418., 72., 44.], tip: "Makes the 16-bit immediate 32 bits: sign-extended, or zero-extended for andi/ori/xori", wires: &["imm"] },
    Unit { label: "", form: Form::Mux, r: [500., 320., 16., 50.], tip: "ALUSrc mux: second operand is a register or the immediate", wires: &["alusrc_alu"] },
    Unit { label: "ALU", form: Form::Alu, r: [550., 240., 60., 120.], tip: "Does the arithmetic or logic operation chosen by ALUOp", wires: &["alusrc_alu", "d1", "shamt"] },
    Unit { label: "<<2", form: Form::Oval, r: [502., 136., 36., 28.], tip: "Offset × 4: branch offsets count instructions, not bytes", wires: &["sh_badd"] },
    Unit { label: "Add", form: Form::Alu, r: [580., 55., 50., 80.], tip: "Branch target: PC + 4 + offset × 4", wires: &["badd"] },
    Unit { label: "&", form: Form::Box, r: [685., 130., 30., 30.], tip: "Take the branch? Branch signal and the ALU comparison", wires: &["zero"] },
    Unit { label: "", form: Form::Mux, r: [790., 20., 18., 90.], tip: "Next PC: PC+4, branch target, jump target or a register", wires: &["next"] },
    Unit { label: "Data\nmemory", form: Form::Box, r: [680., 250., 120., 130.], tip: "Read by loads, written by stores", wires: &["alu_dm"] },
    Unit { label: "", form: Form::Mux, r: [850., 280., 16., 70.], tip: "MemtoReg mux: write back the ALU result, memory, PC+4 or HI/LO", wires: &["wb"] },
    Unit { label: "HI / LO", form: Form::Box, r: [640., 420., 80., 40.], tip: "Results of mult and div", wires: &["hilo", "hilo_wb"] },
    Unit { label: "Coproc 1", form: Form::Box, r: [740., 480., 90., 36.], tip: "Floating-point registers $f0-$f31 and condition flags", wires: &["rf_cop", "dm_cop", "cop_dm", "cop"] },
    Unit { label: "Syscall", form: Form::Box, r: [870., 440., 100., 36.], tip: "The operating system service chosen by $v0", wires: &["rf_os", "os_wb"] },
];

struct Wire {
    id: &'static str,
    name: &'static str,
    stage: usize,
    pts: &'static [(f32, f32)],
}

const WIRES: &[Wire] = &[
    Wire { id: "pc_im", name: "PC: instruction address", stage: 0, pts: &[(70., 290.), (100., 290.)] },
    Wire { id: "pc_add", name: "PC into the +4 adder", stage: 0, pts: &[(85., 290.), (85., 55.), (160., 55.)] },
    Wire { id: "instr", name: "Instruction word", stage: 0, pts: &[(220., 290.), (250., 290.)] },
    Wire { id: "bus", name: "Instruction fields", stage: 0, pts: &[(250., 170.), (250., 440.)] },
    Wire { id: "pc4", name: "PC + 4", stage: 0, pts: &[(210., 75.), (540., 75.), (540., 35.), (790., 35.)] },
    Wire { id: "op", name: "Opcode, bits 31-26", stage: 1, pts: &[(250., 170.), (292., 170.)] },
    Wire { id: "target", name: "Jump target: bits 25-0 × 4", stage: 1, pts: &[(250., 170.), (250., 15.), (770., 15.), (770., 75.), (790., 75.)] },
    Wire { id: "rs", name: "rs, bits 25-21", stage: 1, pts: &[(250., 255.), (330., 255.)] },
    Wire { id: "rt", name: "rt, bits 20-16", stage: 1, pts: &[(250., 290.), (330., 290.)] },
    Wire { id: "rt_dst", name: "rt as the register to write", stage: 1, pts: &[(250., 290.), (270., 290.), (270., 335.), (290., 335.)] },
    Wire { id: "rd", name: "rd, bits 15-11", stage: 1, pts: &[(250., 365.), (290., 365.)] },
    Wire { id: "imm", name: "Immediate, bits 15-0", stage: 1, pts: &[(250., 440.), (364., 440.)] },
    Wire { id: "shamt", name: "Shift amount, bits 10-6", stage: 1, pts: &[(250., 412.), (535., 412.), (535., 265.), (550., 265.)] },
    Wire { id: "d1", name: "Read data 1 (rs)", stage: 1, pts: &[(460., 265.), (550., 265.)] },
    Wire { id: "d2", name: "Read data 2 (rt)", stage: 1, pts: &[(460., 320.), (480., 320.), (480., 335.), (500., 335.)] },
    Wire { id: "ext_mux", name: "Extended immediate", stage: 1, pts: &[(436., 440.), (490., 440.), (490., 355.), (500., 355.)] },
    Wire { id: "ext_sh", name: "Branch offset", stage: 1, pts: &[(436., 440.), (490., 440.), (490., 150.), (502., 150.)] },
    Wire { id: "rf_cop", name: "Register ↔ coprocessor 1 (mtc1 / mfc1)", stage: 1, pts: &[(455., 390.), (455., 470.), (785., 470.), (785., 480.)] },
    Wire { id: "rf_os", name: "Syscall number and arguments", stage: 1, pts: &[(440., 390.), (440., 530.), (920., 530.), (920., 476.)] },
    Wire { id: "cop", name: "Coprocessor 1", stage: 1, pts: &[] },
    Wire { id: "alusrc_alu", name: "Second ALU operand", stage: 2, pts: &[(516., 345.), (550., 345.)] },
    Wire { id: "sh_badd", name: "Offset × 4", stage: 2, pts: &[(538., 150.), (560., 150.), (560., 115.), (580., 115.)] },
    Wire { id: "pc4_badd", name: "PC + 4", stage: 2, pts: &[(540., 75.), (580., 75.)] },
    Wire { id: "badd", name: "Branch target", stage: 2, pts: &[(630., 95.), (750., 95.), (750., 55.), (790., 55.)] },
    Wire { id: "zero", name: "ALU comparison", stage: 2, pts: &[(610., 270.), (660., 270.), (660., 140.), (685., 140.)] },
    Wire { id: "taken", name: "Take the branch", stage: 2, pts: &[(715., 145.), (799., 145.), (799., 110.)] },
    Wire { id: "jr", name: "Jump address from a register", stage: 2, pts: &[(520., 265.), (520., 200.), (775., 200.), (775., 95.), (790., 95.)] },
    Wire { id: "hilo", name: "Product or quotient into HI/LO", stage: 2, pts: &[(610., 330.), (625., 330.), (625., 440.), (640., 440.)] },
    Wire { id: "alu_dm", name: "Memory address", stage: 3, pts: &[(610., 300.), (645., 300.), (645., 280.), (680., 280.)] },
    Wire { id: "d2_dm", name: "Data to store", stage: 3, pts: &[(480., 320.), (480., 385.), (660., 385.), (660., 345.), (680., 345.)] },
    Wire { id: "cop_dm", name: "Data to store, from $f", stage: 3, pts: &[(752., 480.), (752., 392.), (668., 392.), (668., 355.), (680., 355.)] },
    Wire { id: "dm_wb", name: "Data loaded", stage: 3, pts: &[(800., 305.), (850., 305.)] },
    Wire { id: "dm_cop", name: "Data loaded into $f", stage: 3, pts: &[(800., 340.), (815., 340.), (815., 480.)] },
    Wire { id: "alu_wb", name: "ALU result", stage: 4, pts: &[(610., 300.), (645., 300.), (645., 235.), (830., 235.), (830., 290.), (850., 290.)] },
    Wire { id: "pc4_wb", name: "Return address (PC + 4)", stage: 4, pts: &[(735., 35.), (735., 225.), (838., 225.), (838., 320.), (850., 320.)] },
    Wire { id: "hilo_wb", name: "HI or LO", stage: 4, pts: &[(720., 435.), (846., 435.), (846., 335.), (850., 335.)] },
    Wire { id: "os_wb", name: "Syscall result", stage: 4, pts: &[(900., 440.), (900., 400.), (320., 400.), (320., 375.), (330., 375.)] },
    Wire { id: "wb", name: "Write data", stage: 4, pts: &[(866., 315.), (890., 315.), (890., 400.), (320., 400.), (320., 375.), (330., 375.)] },
    Wire { id: "regdst_wr", name: "Register to write", stage: 4, pts: &[(306., 350.), (330., 350.)] },
    Wire { id: "next", name: "Next PC", stage: 4, pts: &[(808., 65.), (845., 65.), (845., 4.), (12., 4.), (12., 290.), (30., 290.)] },
];

/// Where each control signal (in `SIGNALS` order) is drawn: the unit it controls.
const BADGES: [(f32, f32); 9] = [(298., 318.), (508., 313.), (858., 272.), (395., 222.), (740., 216.), (740., 241.), (700., 122.), (822., 104.), (580., 372.)];
const BADGE_TIPS: [&str; 9] = [
    "RegDst: write to rt (0), rd (1) or $ra (jal)",
    "ALUSrc: second ALU operand is a register (0) or the immediate (1)",
    "MemtoReg: write back the ALU result (0), memory (1), PC+4 or HI/LO",
    "RegWrite: a register is written",
    "MemRead: data memory is read",
    "MemWrite: data memory is written",
    "Branch: a conditional branch",
    "Jump: an unconditional jump",
    "ALUOp: 00 add · 01 subtract · 10 use funct · 11 use opcode",
];

/// The wires the instruction uses.
pub fn route(v: &View) -> Vec<&'static str> {
    let f = &v.flow;
    let fp = |l: &Loc| matches!(l, Loc::F(_) | Loc::Fcc);
    let two = matches!(v.w >> 26, 4 | 5) || f.reads.iter().filter(|l| matches!(l, Loc::Reg(_))).count() >= 2;
    let writes = v.wb.is_some();
    let mut r = vec!["pc_im", "pc_add", "instr", "bus", "pc4", "next", "op"];
    let mut add = |ids: &[&'static str]| r.extend_from_slice(ids);
    match f.kind {
        Kind::Alu => {
            add(&["rs", "rt", "d1", "d2", "alusrc_alu", "rd"]);
            if writes {
                add(&["alu_wb", "wb", "regdst_wr"]);
            }
            if f.reads.contains(&Loc::Fcc) {
                add(&["cop"]);
            }
        }
        Kind::Shift => {
            add(&["rt", "d2", "alusrc_alu", "rd"]);
            add(if f.mnemonic.ends_with('v') { &["rs", "d1"] } else { &["shamt"] });
            if writes {
                add(&["alu_wb", "wb", "regdst_wr"]);
            }
        }
        Kind::Imm | Kind::Lui => {
            add(&["imm", "ext_mux", "alusrc_alu", "rt_dst"]);
            if f.kind == Kind::Imm {
                add(&["rs", "d1"]);
            }
            if writes {
                add(&["alu_wb", "wb", "regdst_wr"]);
            }
        }
        Kind::Load => {
            add(&["rs", "d1", "imm", "ext_mux", "alusrc_alu", "alu_dm"]);
            add(if f.writes.iter().any(fp) { &["dm_cop", "cop"] } else { &["rt_dst", "dm_wb", "wb", "regdst_wr"] });
        }
        Kind::Store => {
            add(&["rs", "d1", "imm", "ext_mux", "alusrc_alu", "alu_dm"]);
            add(if f.reads.iter().any(fp) { &["cop_dm", "cop"] } else { &["rt", "d2", "d2_dm"] });
        }
        Kind::Branch => {
            add(&["imm", "ext_sh", "sh_badd", "pc4_badd", "badd"]);
            if f.reads.contains(&Loc::Fcc) {
                add(&["cop"]);
            } else {
                add(&["rs", "d1", "zero"]);
                if two {
                    add(&["rt", "d2", "alusrc_alu"]);
                }
            }
            if v.next != v.pc.wrapping_add(4) {
                add(&["taken"]);
            }
            if writes {
                add(&["pc4_wb", "wb", "regdst_wr"]);
            }
        }
        Kind::Jump => {
            add(&["target"]);
            if writes {
                add(&["pc4_wb", "wb", "regdst_wr"]);
            }
        }
        Kind::JumpReg => {
            add(&["rs", "d1", "jr"]);
            if writes {
                add(&["rd", "pc4_wb", "wb", "regdst_wr"]);
            }
        }
        Kind::MulDiv => {
            add(&["rs", "d1", "hilo"]);
            if two {
                add(&["rt", "d2", "alusrc_alu"]);
            }
        }
        Kind::FromHiLo => add(&["rd", "hilo_wb", "wb", "regdst_wr"]),
        Kind::Syscall => {
            add(&["rf_os"]);
            if writes {
                add(&["os_wb"]);
            }
            if f.reads.iter().chain(&f.writes).any(fp) {
                add(&["cop"]);
            }
        }
        // mtc1 / mfc1 move between the two register files; the rest stays inside coprocessor 1.
        Kind::Fp if f.reads.iter().chain(&f.writes).any(|l| matches!(l, Loc::Reg(_))) => add(&["rf_cop", "cop"]),
        Kind::Fp => add(&["cop"]),
        Kind::Other => {}
    }
    r
}

fn num(v: u32) -> String {
    if (v as i32).unsigned_abs() < 100_000 { (v as i32).to_string() } else { format!("0x{v:08x}") }
}

/// The value shown on a lit wire.
pub fn value(id: &str, v: &View) -> Option<String> {
    let reg = |n: u32| format!("${}", REG_NAMES[(n & 31) as usize]);
    let simm = v.w as u16 as i16 as i32;
    // andi, ori, xori and lui take the immediate as 16 unsigned bits.
    let imm = if matches!(v.w >> 26, 12..=15) { format!("0x{:04x}", v.w & 0xffff) } else { simm.to_string() };
    let pc4 = v.pc.wrapping_add(4);
    Some(match id {
        "pc_im" => format!("0x{:08x}", v.pc),
        "pc4" | "pc4_wb" | "pc4_badd" => format!("0x{pc4:08x}"),
        "instr" => format!("0x{:08x}", v.w),
        "op" => v.flow.mnemonic.to_string(),
        "rs" => reg(v.w >> 21),
        "rt" | "rt_dst" => reg(v.w >> 16),
        "rd" => reg(v.w >> 11),
        "imm" | "ext_mux" => imm,
        "ext_sh" => simm.to_string(),
        "sh_badd" => (simm << 2).to_string(),
        "shamt" => ((v.w >> 6) & 31).to_string(),
        "target" => format!("0x{:08x}", (pc4 & 0xf000_0000) | (v.w & 0x3ff_ffff) << 2),
        "d1" | "jr" => num(v.a),
        "d2" => num(v.b),
        "alusrc_alu" if matches!(v.flow.kind, Kind::Imm | Kind::Lui | Kind::Load | Kind::Store) => imm,
        "alusrc_alu" => num(v.b),
        "alu_dm" | "alu_wb" => num(v.alu?),
        "dm_wb" | "dm_cop" | "d2_dm" | "cop_dm" => num(v.mem?),
        "wb" | "hilo_wb" | "os_wb" => num(v.wb?.1),
        "regdst_wr" => format!("${}", REG_NAMES[v.wb?.0 as usize]),
        "hilo" => format!("hi {} · lo {}", num(v.hi), num(v.lo)),
        "badd" => format!("0x{:08x}", pc4.wrapping_add((simm << 2) as u32)),
        "zero" | "taken" => if v.next != pc4 { "taken" } else { "not taken" }.to_string(),
        "next" => format!("0x{:08x}", v.next),
        _ => return None,
    })
}

/// How a wire is drawn: lit in a colour, with the value it carries and how much of it is
/// drawn so far (it grows while its stage plays).
struct Lit {
    color: Color32,
    value: Option<String>,
    part: f32,
}

/// Everything that varies between the single-cycle and the pipelined drawing.
struct Scene<'a> {
    wire: &'a dyn Fn(&Wire) -> Option<Lit>,
    /// Per stage: background tint, label, label colour.
    bands: [(Option<Color32>, String, Color32); 5],
    badges: Option<[&'static str; 9]>,
}

/// Draws the datapath. `progress` runs from 0 to 5 through the stages; 5 shows everything.
/// `current` is the stage to highlight.
pub fn draw(ui: &mut Ui, view: Option<&View>, progress: f32, current: Option<usize>) {
    let lit: Vec<&str> = view.map(route).unwrap_or_default();
    let wire = |w: &Wire| {
        let on = lit.contains(&w.id) && (w.stage as f32) < progress;
        on.then(|| Lit {
            color: ACCENT,
            value: view.and_then(|v| value(w.id, v)),
            part: if w.stage as f32 >= progress.floor() { progress.fract() } else { 1.0 },
        })
    };
    let text = ui.visuals().text_color();
    let current = current.filter(|_| view.is_some());
    let bands = std::array::from_fn(|k| {
        let label = STAGES[k].split_whitespace().next().unwrap().to_string();
        match current == Some(k) {
            true => (Some(ACCENT.gamma_multiply(0.07)), label, ACCENT),
            false => ((k % 2 == 1).then(|| text.gamma_multiply(0.025)), label, text.gamma_multiply(0.35)),
        }
    });
    let badges = view.filter(|_| progress > 1.0).map(|v| signals(&v.flow));
    render(ui, &Scene { wire: &wire, bands, badges });
}

/// What a pipeline stage holds in a given cycle.
pub enum Slot<'a> {
    Bubble,
    Flushed(String),
    /// An instruction, its colour, a short label, and whether it is stalled there.
    Busy(&'a View, Color32, String, bool),
}

/// Draws the pipelined datapath: each stage lit by the instruction it holds, in its colour.
pub fn draw_pipeline(ui: &mut Ui, slots: &[Slot; 5]) {
    let routes: Vec<Vec<&str>> = slots.iter().map(|s| if let Slot::Busy(v, ..) = s { route(v) } else { Vec::new() }).collect();
    let wire = |w: &Wire| {
        // In a pipeline the next PC is chosen while fetching.
        let stage = if w.id == "next" { 0 } else { w.stage };
        let Slot::Busy(v, color, _, stalled) = &slots[stage] else { return None };
        routes[stage].contains(&w.id).then(|| Lit {
            color: if *stalled { color.gamma_multiply(0.55) } else { *color },
            value: if *stalled { None } else { value(w.id, v) },
            part: 1.0,
        })
    };
    // The stage cards above the drawing say what each band holds.
    let bands = std::array::from_fn(|k| match &slots[k] {
        Slot::Busy(_, c, ..) => (Some(c.gamma_multiply(0.07)), String::new(), *c),
        _ => (None, String::new(), Color32::TRANSPARENT),
    });
    render(ui, &Scene { wire: &wire, bands, badges: None });
}

fn render(ui: &mut Ui, scene: &Scene) {
    let avail = ui.available_rect_before_wrap();
    let scale = (avail.width() / W).min(avail.height() / H);
    let origin = avail.center() - vec2(W, H) * scale / 2.0;
    let p = |(x, y): (f32, f32)| origin + vec2(x, y) * scale;
    let (resp, painter) = ui.allocate_painter(avail.size(), egui::Sense::hover());
    let dim = ui.visuals().weak_text_color().gamma_multiply(0.45);
    let text = ui.visuals().text_color();
    let fill = ui.visuals().extreme_bg_color;
    let small = FontId::monospace((10.5 * scale).clamp(8.0, 13.0));
    let font = FontId::proportional((12.5 * scale).clamp(9.0, 15.0));
    let lit: Vec<Option<Lit>> = WIRES.iter().map(|w| (scene.wire)(w)).collect();
    let pointer = resp.hover_pos();
    let mut tip: Option<String> = None;

    // Stage bands behind everything.
    for (k, &(x0, x1)) in BANDS.iter().enumerate() {
        let r = Rect::from_min_max(p((x0, 0.)), p((x1, H)));
        let (tint, label, color) = &scene.bands[k];
        if let Some(t) = tint {
            painter.rect_filled(r, 0.0, *t);
        }
        if !label.is_empty() {
            let g = painter.layout_no_wrap(label.clone(), small.clone(), *color);
            let at = p(((x0 + x1) / 2.0, H - 8.0)) - g.size() / 2.0;
            painter.with_clip_rect(r).galley(at, g, *color);
        }
    }

    // The wire under the pointer, if any.
    let hovered = pointer.and_then(|at| {
        WIRES.iter().position(|w| w.pts.len() >= 2 && w.pts.windows(2).any(|s| dist_to_segment(at, p(s[0]), p(s[1])) < 5.0))
    });

    // Wires: unlit first, so lit ones draw on top.
    let mut labels = Vec::new();
    for pass in [false, true] {
        for (k, w) in WIRES.iter().enumerate().filter(|(k, w)| w.pts.len() >= 2 && lit[*k].is_some() == pass) {
            let pts: Vec<Pos2> = w.pts.iter().map(|&q| p(q)).collect();
            let is_hovered = hovered == Some(k);
            let (color, width) = match (&lit[k], is_hovered) {
                (Some(l), true) => (l.color, 4.0),
                (Some(l), false) => (l.color, 2.6),
                (None, true) => (text.gamma_multiply(0.7), 2.4),
                (None, false) => (dim, 1.3),
            };
            let part = lit[k].as_ref().map_or(1.0, |l| l.part);
            let pts = if part < 1.0 { cut(&pts, part) } else { pts };
            painter.add(Shape::line(pts.clone(), Stroke::new(width, color)));
            if part >= 1.0 {
                arrow(&painter, pts[pts.len() - 2], pts[pts.len() - 1], color, 4.0 * scale.max(0.8));
                if let Some(Lit { value: Some(v), color, .. }) = &lit[k] {
                    labels.push((longest_mid(&pts), v.clone(), *color));
                }
            }
        }
    }
    if let Some(k) = hovered {
        let w = &WIRES[k];
        tip = Some(match &lit[k] {
            Some(Lit { value: Some(v), .. }) => format!("{}: {v}", w.name),
            Some(_) => w.name.to_string(),
            None => format!("{} (not used now)", w.name),
        });
    }

    // Units, outlined in the colour of a lit wire that reaches them.
    for u in UNITS {
        let on = u.wires.iter().find_map(|id| WIRES.iter().position(|w| w.id == *id).and_then(|k| lit[k].as_ref())).map(|l| l.color);
        let r = Rect::from_min_size(p((u.r[0], u.r[1])), vec2(u.r[2], u.r[3]) * scale);
        let stroke = match on {
            Some(c) => Stroke::new(2.2, c),
            None => Stroke::new(1.2, dim.gamma_multiply(1.6)),
        };
        match u.form {
            Form::Box => {
                painter.rect(r, 6.0 * scale, fill, stroke, egui::StrokeKind::Inside);
            }
            Form::Mux => {
                painter.rect(r, r.width() / 2.0, fill, stroke, egui::StrokeKind::Inside);
            }
            Form::Oval => {
                painter.add(Shape::ellipse_filled(r.center(), r.size() / 2.0, fill));
                painter.add(Shape::ellipse_stroke(r.center(), r.size() / 2.0, stroke));
            }
            Form::Alu => {
                let (x, y, w, h) = (r.min.x, r.min.y, r.width(), r.height());
                let outline = vec![
                    pos2(x, y),
                    pos2(x + w, y + h * 0.25),
                    pos2(x + w, y + h * 0.75),
                    pos2(x, y + h),
                    pos2(x, y + h * 0.6),
                    pos2(x + w * 0.22, y + h * 0.5),
                    pos2(x, y + h * 0.4),
                ];
                painter.add(Shape::convex_polygon(vec![outline[0], outline[1], outline[2], outline[3]], fill, Stroke::NONE));
                painter.add(Shape::closed_line(outline, stroke));
            }
        }
        if !u.label.is_empty() {
            let c = if matches!(u.form, Form::Alu) { r.center() + vec2(r.width() * 0.12, 0.0) } else { r.center() };
            painter.text(c, Align2::CENTER_CENTER, u.label, font.clone(), if on.is_some() { text } else { text.gamma_multiply(0.7) });
        }
        if pointer.is_some_and(|at| r.contains(at)) {
            tip = Some(u.tip.to_string());
        }
    }

    // Values on top of everything, on a small backdrop in the wire's colour.
    for (at, s, color) in labels {
        let g = painter.layout_no_wrap(s, small.clone(), text);
        let r = Rect::from_center_size(at - vec2(0.0, 9.0 * scale.max(0.8)), g.size() + vec2(6.0, 2.0));
        painter.rect_filled(r, 3.0, fill.gamma_multiply(0.92));
        painter.rect_stroke(r, 3.0, Stroke::new(1.0, color.gamma_multiply(0.6)), egui::StrokeKind::Inside);
        painter.galley(r.min + vec2(3.0, 1.0), g, text);
    }

    // Control signals on the units they drive.
    if let Some(values) = scene.badges {
        for (k, &at) in BADGES.iter().enumerate() {
            let val = values[k];
            let on = !matches!(val, "0" | "X" | "XX" | "00");
            let color = if on { ACCENT } else { text.gamma_multiply(0.45) };
            let g = painter.layout_no_wrap(format!("{} {val}", SIGNALS[k]), small.clone(), color);
            let r = Rect::from_center_size(p(at), g.size() + vec2(6.0, 2.0));
            painter.rect_filled(r, 3.0, fill);
            painter.rect_stroke(r, 3.0, Stroke::new(1.0, color.gamma_multiply(0.7)), egui::StrokeKind::Inside);
            painter.galley(r.min + vec2(3.0, 1.0), g, color);
            if pointer.is_some_and(|at| r.contains(at)) {
                tip = Some(BADGE_TIPS[k].to_string());
            }
        }
    }

    if let Some(t) = tip {
        resp.on_hover_text_at_pointer(t);
    }
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-3)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// The first `part` (0..1) of a polyline, by length.
fn cut(pts: &[Pos2], part: f32) -> Vec<Pos2> {
    let total: f32 = pts.windows(2).map(|s| s[0].distance(s[1])).sum();
    let mut left = total * part;
    let mut out = vec![pts[0]];
    for s in pts.windows(2) {
        let d = s[0].distance(s[1]);
        if d >= left {
            out.push(s[0] + (s[1] - s[0]) * (left / d.max(1e-3)));
            break;
        }
        left -= d;
        out.push(s[1]);
    }
    if out.len() < 2 {
        out.push(pts[0]);
    }
    out
}

fn longest_mid(pts: &[Pos2]) -> Pos2 {
    let s = pts.windows(2).max_by(|a, b| a[0].distance(a[1]).total_cmp(&b[0].distance(b[1]))).unwrap();
    s[0] + (s[1] - s[0]) / 2.0
}

fn arrow(painter: &egui::Painter, from: Pos2, to: Pos2, color: Color32, size: f32) {
    let dir = (to - from).normalized();
    let side = vec2(-dir.y, dir.x) * size * 0.6;
    let back = to - dir * size * 1.4;
    painter.add(Shape::convex_polygon(vec![to, back + side, back - side], color, Stroke::NONE));
}
