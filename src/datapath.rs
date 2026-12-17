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
    pub mem: Option<u32>,
    /// Register written and its new value.
    pub wb: Option<(u8, u32)>,
    pub next: u32,
}

pub const STAGES: [&str; 5] = ["Fetch", "Decode", "Execute", "Memory", "Write back"];
const ACCENT: Color32 = Color32::from_rgb(222, 96, 58);
const W: f32 = 1000.0;
const H: f32 = 545.0;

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
    Unit { label: "Control", form: Form::Oval, r: [292., 134., 76., 72.], tip: "Reads the opcode and sets the control signals", wires: &["op"] },
    Unit { label: "", form: Form::Mux, r: [290., 325., 16., 50.], tip: "RegDst: write to rt or rd", wires: &["regdst_wr"] },
    Unit { label: "Registers", form: Form::Box, r: [330., 230., 130., 160.], tip: "32 registers: reads two, writes one", wires: &["rs", "rt", "d1", "d2", "wb", "rf_cop", "rf_os"] },
    Unit { label: "Sign\nextend", form: Form::Oval, r: [364., 418., 72., 44.], tip: "Extends the 16-bit immediate to 32 bits, keeping the sign", wires: &["imm"] },
    Unit { label: "", form: Form::Mux, r: [500., 320., 16., 50.], tip: "ALUSrc: second operand is a register or the immediate", wires: &["alusrc_alu"] },
    Unit { label: "ALU", form: Form::Alu, r: [550., 240., 60., 120.], tip: "Does the arithmetic or logic operation", wires: &["alusrc_alu", "d1", "shamt"] },
    Unit { label: "<<2", form: Form::Oval, r: [502., 136., 36., 28.], tip: "Offset × 4: branch offsets count instructions", wires: &["sh_badd"] },
    Unit { label: "Add", form: Form::Alu, r: [580., 55., 50., 80.], tip: "Branch target: PC + 4 + offset × 4", wires: &["badd"] },
    Unit { label: "&", form: Form::Box, r: [685., 130., 30., 30.], tip: "Branch taken? (Branch and the ALU comparison)", wires: &["zero"] },
    Unit { label: "", form: Form::Mux, r: [790., 20., 18., 90.], tip: "Next PC: PC+4, branch target, jump target or register", wires: &["next"] },
    Unit { label: "Data\nmemory", form: Form::Box, r: [680., 250., 120., 130.], tip: "Read by loads, written by stores", wires: &["alu_dm"] },
    Unit { label: "", form: Form::Mux, r: [850., 280., 16., 70.], tip: "MemtoReg: value to write is the ALU result, memory, PC+4 or HI/LO", wires: &["wb"] },
    Unit { label: "HI / LO", form: Form::Box, r: [640., 420., 80., 40.], tip: "Results of mult and div", wires: &["hilo", "hilo_wb"] },
    Unit { label: "Coproc 1", form: Form::Box, r: [740., 480., 90., 36.], tip: "Floating-point registers and flags", wires: &["rf_cop", "dm_cop", "cop"] },
    Unit { label: "Syscall", form: Form::Box, r: [870., 440., 100., 36.], tip: "The operating system service chosen by $v0", wires: &["rf_os"] },
];

struct Wire {
    id: &'static str,
    stage: usize,
    pts: &'static [(f32, f32)],
}

const WIRES: &[Wire] = &[
    Wire { id: "pc_im", stage: 0, pts: &[(70., 290.), (100., 290.)] },
    Wire { id: "pc_add", stage: 0, pts: &[(85., 290.), (85., 55.), (160., 55.)] },
    Wire { id: "instr", stage: 0, pts: &[(220., 290.), (250., 290.)] },
    Wire { id: "bus", stage: 0, pts: &[(250., 170.), (250., 440.)] },
    Wire { id: "pc4", stage: 0, pts: &[(210., 75.), (540., 75.), (540., 35.), (790., 35.)] },
    Wire { id: "op", stage: 1, pts: &[(250., 170.), (292., 170.)] },
    Wire { id: "target", stage: 1, pts: &[(250., 170.), (250., 15.), (770., 15.), (770., 75.), (790., 75.)] },
    Wire { id: "rs", stage: 1, pts: &[(250., 255.), (330., 255.)] },
    Wire { id: "rt", stage: 1, pts: &[(250., 290.), (330., 290.)] },
    Wire { id: "rt_dst", stage: 1, pts: &[(250., 290.), (270., 290.), (270., 335.), (290., 335.)] },
    Wire { id: "rd", stage: 1, pts: &[(250., 365.), (290., 365.)] },
    Wire { id: "imm", stage: 1, pts: &[(250., 440.), (364., 440.)] },
    Wire { id: "shamt", stage: 1, pts: &[(250., 412.), (535., 412.), (535., 265.), (550., 265.)] },
    Wire { id: "d1", stage: 1, pts: &[(460., 265.), (550., 265.)] },
    Wire { id: "d2", stage: 1, pts: &[(460., 320.), (480., 320.), (480., 335.), (500., 335.)] },
    Wire { id: "ext_mux", stage: 1, pts: &[(436., 440.), (490., 440.), (490., 355.), (500., 355.)] },
    Wire { id: "ext_sh", stage: 1, pts: &[(436., 440.), (490., 440.), (490., 150.), (502., 150.)] },
    Wire { id: "rf_cop", stage: 1, pts: &[(455., 390.), (455., 470.), (785., 470.), (785., 480.)] },
    Wire { id: "rf_os", stage: 1, pts: &[(440., 390.), (440., 530.), (920., 530.), (920., 476.)] },
    Wire { id: "alusrc_alu", stage: 2, pts: &[(516., 345.), (550., 345.)] },
    Wire { id: "sh_badd", stage: 2, pts: &[(538., 150.), (560., 150.), (560., 115.), (580., 115.)] },
    Wire { id: "pc4_badd", stage: 2, pts: &[(540., 75.), (580., 75.)] },
    Wire { id: "badd", stage: 2, pts: &[(630., 95.), (750., 95.), (750., 55.), (790., 55.)] },
    Wire { id: "zero", stage: 2, pts: &[(610., 270.), (660., 270.), (660., 140.), (685., 140.)] },
    Wire { id: "taken", stage: 2, pts: &[(715., 145.), (799., 145.), (799., 110.)] },
    Wire { id: "jr", stage: 2, pts: &[(520., 265.), (520., 200.), (775., 200.), (775., 95.), (790., 95.)] },
    Wire { id: "hilo", stage: 2, pts: &[(610., 330.), (625., 330.), (625., 440.), (640., 440.)] },
    Wire { id: "alu_dm", stage: 3, pts: &[(610., 300.), (645., 300.), (645., 280.), (680., 280.)] },
    Wire { id: "d2_dm", stage: 3, pts: &[(480., 320.), (480., 385.), (660., 385.), (660., 345.), (680., 345.)] },
    Wire { id: "dm_wb", stage: 3, pts: &[(800., 305.), (850., 305.)] },
    Wire { id: "dm_cop", stage: 3, pts: &[(800., 340.), (815., 340.), (815., 480.)] },
    Wire { id: "alu_wb", stage: 4, pts: &[(610., 300.), (645., 300.), (645., 235.), (830., 235.), (830., 290.), (850., 290.)] },
    Wire { id: "pc4_wb", stage: 4, pts: &[(735., 35.), (735., 225.), (838., 225.), (838., 320.), (850., 320.)] },
    Wire { id: "hilo_wb", stage: 4, pts: &[(720., 435.), (846., 435.), (846., 335.), (850., 335.)] },
    Wire { id: "wb", stage: 4, pts: &[(866., 315.), (890., 315.), (890., 400.), (320., 400.), (320., 375.), (330., 375.)] },
    Wire { id: "regdst_wr", stage: 4, pts: &[(306., 350.), (330., 350.)] },
    Wire { id: "next", stage: 4, pts: &[(808., 65.), (845., 65.), (845., 4.), (12., 4.), (12., 290.), (30., 290.)] },
    Wire { id: "cop", stage: 1, pts: &[] },
];

/// The wires the instruction uses.
fn route(v: &View) -> Vec<&'static str> {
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
            add(if f.writes.iter().any(fp) { &["dm_cop"] } else { &["rt_dst", "dm_wb", "wb", "regdst_wr"] });
        }
        Kind::Store => {
            add(&["rs", "d1", "imm", "ext_mux", "alusrc_alu", "alu_dm", "d2_dm"]);
            add(if f.reads.iter().any(fp) { &["rf_cop"] } else { &["rt", "d2"] });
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
        Kind::Syscall => add(&["rf_os"]),
        Kind::Fp => add(&["rf_cop", "cop"]),
        Kind::Other => {}
    }
    r
}

fn num(v: u32) -> String {
    if (v as i32).unsigned_abs() < 100_000 { (v as i32).to_string() } else { format!("0x{v:08x}") }
}

/// The value shown on a lit wire.
fn value(id: &str, v: &View) -> Option<String> {
    let reg = |n: u32| format!("${}", REG_NAMES[(n & 31) as usize]);
    let simm = v.w as u16 as i16 as i32;
    let pc4 = v.pc.wrapping_add(4);
    Some(match id {
        "pc_im" => format!("0x{:08x}", v.pc),
        "pc4" | "pc4_wb" => format!("0x{pc4:08x}"),
        "instr" => format!("0x{:08x}", v.w),
        "rs" => reg(v.w >> 21),
        "rt" | "rt_dst" => reg(v.w >> 16),
        "rd" => reg(v.w >> 11),
        "imm" | "ext_mux" | "ext_sh" => simm.to_string(),
        "shamt" => ((v.w >> 6) & 31).to_string(),
        "target" => format!("0x{:08x}", (pc4 & 0xf000_0000) | (v.w & 0x3ff_ffff) << 2),
        "d1" | "jr" => num(v.a),
        "d2" | "d2_dm" => num(v.b),
        "alusrc_alu" => num(if matches!(v.flow.kind, Kind::Alu | Kind::Shift | Kind::Branch | Kind::MulDiv) { v.b } else { simm as u32 }),
        "alu_dm" | "alu_wb" => num(v.alu?),
        "dm_wb" | "dm_cop" => num(v.mem?),
        "wb" | "hilo_wb" => num(v.wb?.1),
        "regdst_wr" => format!("${}", REG_NAMES[v.wb?.0 as usize]),
        "badd" => format!("0x{:08x}", pc4.wrapping_add((simm << 2) as u32)),
        "zero" | "taken" => if v.next != pc4 { "taken" } else { "not taken" }.to_string(),
        "next" => format!("0x{:08x}", v.next),
        _ => return None,
    })
}

/// Draws the datapath. `progress` runs from 0 to 5 through the stages; 5 shows everything.
pub fn draw(ui: &mut Ui, view: Option<&View>, progress: f32) {
    let avail = ui.available_rect_before_wrap();
    let scale = (avail.width() / W).min(avail.height() / H);
    let origin = avail.center() - vec2(W, H) * scale / 2.0;
    let p = |(x, y): (f32, f32)| origin + vec2(x, y) * scale;
    let (_, painter) = ui.allocate_painter(avail.size(), egui::Sense::hover());
    let lit: Vec<&str> = view.map(route).unwrap_or_default();
    let dim = ui.visuals().weak_text_color().gamma_multiply(0.45);
    let text = ui.visuals().text_color();
    let fill = ui.visuals().extreme_bg_color;
    let small = FontId::monospace((10.5 * scale).clamp(8.0, 13.0));
    let font = FontId::proportional((12.5 * scale).clamp(9.0, 15.0));
    let reached = |w: &Wire| lit.contains(&w.id) && (w.stage as f32) < progress;

    // Wires: unlit first, so lit ones draw on top.
    let mut labels = Vec::new();
    for pass in [false, true] {
        for w in WIRES.iter().filter(|w| w.pts.len() >= 2 && reached(w) == pass) {
            let pts: Vec<Pos2> = w.pts.iter().map(|&q| p(q)).collect();
            let (color, width) = if pass { (ACCENT, 2.6) } else { (dim, 1.3) };
            // The wire of the current stage grows along its length.
            let part = if pass && w.stage as f32 >= progress.floor() { progress.fract() } else { 1.0 };
            let pts = if part < 1.0 { cut(&pts, part) } else { pts };
            painter.add(Shape::line(pts.clone(), Stroke::new(width, color)));
            if part >= 1.0 {
                arrow(&painter, pts[pts.len() - 2], pts[pts.len() - 1], color, 4.0 * scale.max(0.8));
                if pass && let Some(s) = view.and_then(|v| value(w.id, v)) {
                    labels.push((longest_mid(&pts), s));
                }
            }
        }
    }

    // Units.
    for u in UNITS {
        let on = u.wires.iter().any(|id| WIRES.iter().any(|w| w.id == *id && reached(w)) || (*id == "cop" && lit.contains(&"cop") && progress > 1.0));
        let r = Rect::from_min_size(p((u.r[0], u.r[1])), vec2(u.r[2], u.r[3]) * scale);
        let stroke = if on { Stroke::new(2.2, ACCENT) } else { Stroke::new(1.2, dim.gamma_multiply(1.6)) };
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
                let pts = vec![
                    pos2(x, y),
                    pos2(x + w, y + h * 0.25),
                    pos2(x + w, y + h * 0.75),
                    pos2(x, y + h),
                    pos2(x, y + h * 0.6),
                    pos2(x + w * 0.22, y + h * 0.5),
                    pos2(x, y + h * 0.4),
                ];
                painter.add(Shape::convex_polygon(vec![pos2(x, y), pos2(x + w, y + h * 0.25), pos2(x + w, y + h * 0.75), pos2(x, y + h)], fill, Stroke::NONE));
                painter.add(Shape::closed_line(pts, stroke));
            }
        }
        if !u.label.is_empty() {
            let c = if matches!(u.form, Form::Alu) { r.center() + vec2(r.width() * 0.12, 0.0) } else { r.center() };
            painter.text(c, Align2::CENTER_CENTER, u.label, font.clone(), if on { text } else { text.gamma_multiply(0.7) });
        }
        ui.interact(r, ui.scope_id().with(u.r[0] as i32).with(u.r[1] as i32), egui::Sense::hover()).on_hover_text(u.tip);
    }

    // Values on top of everything, on a small backdrop.
    for (at, s) in labels {
        let g = painter.layout_no_wrap(s, small.clone(), text);
        let r = Rect::from_center_size(at - vec2(0.0, 9.0 * scale.max(0.8)), g.size() + vec2(6.0, 2.0));
        painter.rect_filled(r, 3.0, fill.gamma_multiply(0.92));
        painter.rect_stroke(r, 3.0, Stroke::new(1.0, ACCENT.gamma_multiply(0.6)), egui::StrokeKind::Inside);
        painter.galley(r.min + vec2(3.0, 1.0), g, text);
    }
}

/// The control signals row under the diagram.
pub fn signals_row(ui: &mut Ui, view: Option<&View>) {
    const TIPS: [&str; 9] = [
        "Which register is written: rt (0) or rd (1)",
        "Second ALU operand: register (0) or immediate (1)",
        "Value written back: ALU result (0) or memory (1)",
        "A register is written",
        "Data memory is read",
        "Data memory is written",
        "A conditional branch",
        "A jump",
        "00 add · 01 subtract · 10 use funct · 11 use opcode",
    ];
    let values = view.map(|v| signals(&v.flow));
    ui.horizontal_wrapped(|ui| {
        for (k, name) in SIGNALS.iter().enumerate() {
            let val = values.map_or("–", |s| s[k]);
            let on = !matches!(val, "0" | "X" | "XX" | "–" | "00");
            let color = if on { ACCENT } else { ui.visuals().weak_text_color() };
            egui::Frame::new()
                .stroke(Stroke::new(1.0, color.gamma_multiply(0.5)))
                .corner_radius(4)
                .inner_margin(egui::Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(*name).small().weak());
                        ui.label(egui::RichText::new(val).monospace().strong().color(color));
                    });
                })
                .response
                .on_hover_text(TIPS[k]);
        }
    });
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
