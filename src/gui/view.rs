//! The editor's pages, drawn as the VHS-Phys schematic draws the deck: the signal chain as
//! blocks joined by wires, each block with a drawing of its machine and its settings as dotted
//! lines with a bar under the value. Hover a line, drag to set, wheel to step, double click for
//! the preset's value. A value that differs from the preset is shown amber, with a tick at the
//! preset's value.

use super::measure::Figures;
use super::paint::{Align, Canvas, Tier, Width, FONT_SIZE};
use crate::params::{self, Kind, Settings, SPECS, *};
use crate::presets::PRESETS;
use std::f32::consts::PI;
use std::time::Instant;
use tiny_skia::PathBuilder;
use crate::machines::{Format, REF_DBFS};

/// Size of the editor, logical px.
pub const W: f32 = 1180.0;
pub const H: f32 = 680.0;
/// Height of a setting's line, logical px.
const ROW: f32 = 22.0;
/// Double clicks within this many seconds.
const DOUBLE_CLICK_S: f64 = 0.35;
/// Mouse travel over a line's width that sweeps its whole range.
const DRAG_SPAN: f32 = 1.0;
/// Steps of the wheel across a continuous range (ten times finer with shift).
const WHEEL_STEPS: f64 = 100.0;
/// Meter range, dBFS, and the decay of its peak per second, dB.
const METER_FLOOR: f32 = -60.0;
const METER_DECAY_DB_S: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Chain,
    Room,
    Presets,
}

/// What a drawing in a block shows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Art {
    LineIn,
    Phone,
    Machine(usize),
    Copy(Option<usize>),
    LineOut,
    Tape,
    RecordAmp,
    Heads,
    Transport,
    PlaybackAmp,
    Power,
    VhsCassette,
    Drum,
    VhsTransport,
    RecordDeck,
    PhoneRoom,
    Radio,
    Mains,
    Magnet,
    Shielding,
    None,
}

struct Row {
    id: usize,
    label: &'static str,
    x: f32,
    y: f32,
    w: f32,
    enabled: bool,
}

struct Block {
    title: String,
    caption: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    art: Art,
    rows: Vec<Row>,
    enabled: bool,
}

struct Wire {
    points: Vec<(f32, f32)>,
    live: bool,
}

/// A parameter edit from the editor: the start and end of a gesture, and values within it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edit {
    Begin(usize),
    Set(usize, f64),
    End(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Row(usize),
    Tab(Page),
    Category(usize),
    Preset(usize),
}

struct Drag {
    id: usize,
    x0: f32,
    frac0: f64,
}

/// The pointer and what it is doing.
pub struct View {
    pub page: Page,
    mouse: (f32, f32),
    hover: Option<Hit>,
    drag: Option<Drag>,
    last_click: Option<(Instant, Hit)>,
    shift: bool,
    category: usize,
    start: Instant,
    meters: [f32; 2],
    last_frame: Instant,
}

const CATEGORIES: [(&str, &str); 13] = [
    ("Reference", "VHS: REFERENCE"),
    ("Tape speed", "VHS: TAPE SPEED"),
    ("Hi-Fi", "VHS: HI-FI"),
    ("Dubs", "VHS: DUBS"),
    ("Storage", "VHS: STORAGE"),
    ("Deck faults", "VHS: DECK FAULTS"),
    ("Room", "VHS: ROOM"),
    ("PAL and mains", "VHS: PAL AND MAINS"),
    ("Stories", "VHS: STORIES"),
    ("Cassette", "CASSETTE"),
    ("Microcassette and answering machines", "MICROCASSETTE AND PHONE"),
    ("Open reel", "OPEN REEL"),
    ("Between formats", "BETWEEN FORMATS"),
];

/// Short labels of the machines.
const MACHINES: [&str; 6] = ["VHS", "CASSETTE", "MICROCASSETTE", "REEL 19", "REEL 9.5", "NO TAPE"];

fn row(id: usize, label: &'static str) -> Row {
    Row { id, label, x: 0.0, y: 0.0, w: 0.0, enabled: true }
}

/// A block with its lines laid out under a drawing `art_h` high.
fn block(title: &str, caption: String, x: f32, y: f32, w: f32, h: f32, art: Art, art_h: f32, mut rows: Vec<Row>, enabled: bool) -> Block {
    for (i, r) in rows.iter_mut().enumerate() {
        r.x = x + 10.0;
        r.w = w - 20.0;
        r.y = y + 24.0 + art_h + i as f32 * ROW;
        r.enabled = r.enabled && enabled;
    }
    Block { title: title.to_uppercase(), caption, x, y, w, h, art, rows, enabled }
}

fn is_tape(format: usize) -> bool {
    (1..=4).contains(&format)
}

/// The tape format of a machine choice.
fn tape_format(m: usize) -> Format {
    Format::ALL[(m.max(1) - 1).min(3)]
}

fn layout(page: Page, s: &Settings) -> (Vec<Block>, Vec<Wire>) {
    let mut blocks = Vec::new();
    let mut wires = Vec::new();
    let format = s.format();
    let line = s.phone_line();
    let copy = s.copy_onto();
    if page == Page::Chain {
        let (y, h) = (40.0, 236.0);
        blocks.push(block("Line in", "REFERENCE AT -18 DBFS".into(), 20.0, y, 170.0, h, Art::LineIn, 132.0, vec![row(RECORD_LEVEL, "REC LEVEL")], true));
        let mut phone = vec![row(PHONE_LINE, "EXCHANGE"), row(LINE_KM, "LOOPS"), row(LINE_LOADED, "LOADING")];
        phone[1].enabled = line > 0;
        phone[2].enabled = line > 0;
        let cap = match line {
            0 => "NOT IN THE PATH".to_string(),
            1 => "TWO LOOPS, ANALOG".to_string(),
            _ => "8 KHZ MU-LAW CODEC".to_string(),
        };
        blocks.push(block("Telephone line", cap, 210.0, y, 210.0, h, Art::Phone, 88.0, phone, true));
        let spec = machine_caption(s);
        let mut m = vec![row(FORMAT, "MACHINE"), row(GENERATIONS, "GENERATIONS"), row(TRACK, "TRACK"), row(TAPE_SEED, "TAPE")];
        if format == FORMAT_NONE {
            m[1].enabled = false;
            m[2].enabled = false;
            m[3].enabled = false;
        }
        // a microcassette records one track
        if format == 2 {
            m[2].enabled = false;
        }
        blocks.push(block("Machine", spec, 440.0, y, 300.0, h, Art::Machine(format), 110.0, m, true));
        blocks.push(block("Final copy", copy.map_or("NO COPY".to_string(), |c| format!("ONTO A NEW {}", MACHINES[c])), 760.0, y, 190.0, h, Art::Copy(copy), 132.0, vec![row(COPY_ONTO, "COPY ONTO")], true));
        blocks.push(block("Line out", "TAPE ON THE HOST'S TIMELINE".into(), 970.0, y, 190.0, h, Art::LineOut, 110.0, vec![row(OUTPUT_LEVEL, "OUT LEVEL"), row(TIMELINE, "TIMELINE")], true));
        let mid = y + 70.0;
        for (a, b, live) in [(190.0, 210.0, true), (420.0, 440.0, true), (740.0, 760.0, true), (950.0, 970.0, true)] {
            wires.push(Wire { points: vec![(a, mid), (b, mid)], live });
        }
        let (y2, h2) = (290.0, 250.0);
        if is_tape(format) {
            let w = (1140.0 - 5.0 * 12.0) / 6.0;
            let x = |i: f32| 20.0 + i * (w + 12.0);
            let f = tape_format(format);
            let micro = f == Format::Microcassette;
            let mut tape = vec![row(FORMULATION, "TYPE"), row(TAPE_AGE, "AGE"), row(TAPE_STORAGE, "STORAGE"), row(TAPE_QUALITY, "QUALITY"), row(TAPE_PASSES, "PLAYS"), row(TAPE_STRETCH, "STRETCH"), row(TAPE_POSITION, "POSITION")];
            tape[0].enabled = !micro;
            let spec = f.spec();
            let fi = s.index(FORMULATION).min(2);
            blocks.push(block("Tape", format!("{:.1} UM COATING", spec.coating_um[fi]), x(0.0), y2, w, h2, Art::Tape, 40.0, tape, true));
            blocks.push(block("Record amp", "BIAS AND EQ AT THE SWITCH".into(), x(1.0), y2, w, h2, Art::RecordAmp, 66.0, vec![row(RECORDED_AS_TYPE, "SWITCH"), row(BIAS_TRIM, "BIAS"), row(DOLBY_RECORD, "DOLBY B"), row(AUTO_LEVEL, "AUTO LEVEL")], true));
            blocks.push(block("Heads", format!("GAP {:.1} UM", spec.gap_pb_um), x(2.0), y2, w, h2, Art::Heads, 66.0, vec![row(HEAD_WEAR, "WEAR"), row(HEAD_CLOG, "CLOG"), row(AZIMUTH, "AZIMUTH")], true));
            let wear = (s.get(TRANSPORT_WEAR) + 0.4 * s.get(TAPE_STRETCH)).clamp(0.0, 1.0);
            let wow = (spec.wow_new + (spec.wow_worn - spec.wow_new) * wear) * 100.0;
            blocks.push(block("Transport", format!("WOW {wow:.2} % RMS"), x(3.0), y2, w, h2, Art::Transport, 66.0, vec![row(TRANSPORT_WEAR, "WEAR")], true));
            let tau = spec.tau_hf_us[s.index(RECORDED_AS_TYPE).checked_sub(1).unwrap_or(fi).min(2)];
            blocks.push(block("Playback amp", format!("RECORDED AT {tau:.0} US"), x(4.0), y2, w, h2, Art::PlaybackAmp, 66.0, vec![row(PLAYBACK_EQ, "EQ"), row(DOLBY_PLAYBACK, "DOLBY B")], true));
            blocks.push(block("Power", "RIPPLE AND HUM".into(), x(5.0), y2, w, h2, Art::Power, 40.0, vec![row(DECK_AGE, "AGE"), row(DECK_TEMP, "TEMP"), row(MAINS_FREQ, "MAINS"), row(MAINS_DEVIATION, "OFF NOMINAL"), row(MAINS_SAG, "SAG"), row(PSU_SMPS, "SMPS")], true));
        } else if format == FORMAT_VHS {
            let w = (1140.0 - 4.0 * 12.0) / 5.0;
            let x = |i: f32| 20.0 + i * (w + 12.0);
            blocks.push(block("Cassette", "SHEDS OXIDE, LOSES TREBLE".into(), x(0.0), y2, w, h2, Art::VhsCassette, 40.0, vec![row(TAPE_SPEED, "SPEED"), row(TAPE_AGE, "AGE"), row(TAPE_STORAGE, "STORAGE"), row(TAPE_QUALITY, "QUALITY"), row(TAPE_PASSES, "PLAYS"), row(TAPE_STRETCH, "STRETCH"), row(TAPE_POSITION, "POSITION")], true));
            let hifi = s.track() == TRACK_HIFI;
            let mut drum = vec![row(HEAD_WEAR, "HEAD WEAR"), row(HEAD_CLOG, "HEAD CLOG"), row(DRUM_WEAR, "DRUM WEAR"), row(TRACKING_ERROR, "TRACK ERROR"), row(TRACKING_SLOPE, "TRACK SLOPE")];
            for r in drum.iter_mut().skip(2) {
                r.enabled = hifi;
            }
            blocks.push(block("Head drum", if hifi { "STEERS THE HI-FI HEADS".into() } else { "TRACKING ACTS ON HI-FI".into() }, x(1.0), y2, w, h2, Art::Drum, 40.0, drum, true));
            blocks.push(block("Transport", "CAPSTAN WOW AND FLUTTER".into(), x(2.0), y2, w, h2, Art::VhsTransport, 66.0, vec![row(TENSION, "TENSION")], true));
            blocks.push(block("Record deck", "BIAS DRIFT, STANDARD".into(), x(3.0), y2, w, h2, Art::RecordDeck, 66.0, vec![row(REC_DECK_AGE, "REC AGE"), row(REC_DECK_TEMP, "REC TEMP"), row(STANDARD, "STANDARD")], true));
            blocks.push(block("Power", "FEEDS RIPPLE AND HUM".into(), x(4.0), y2, w, h2, Art::Power, 40.0, vec![row(DECK_AGE, "DECK AGE"), row(DECK_TEMP, "CAP TEMP"), row(DECK_HUMIDITY, "HUMIDITY"), row(PSU_SMPS, "SMPS PSU"), row(MAINS_FREQ, "MAINS"), row(MAINS_DEVIATION, "OFF NOMINAL"), row(MAINS_SAG, "SAG")], true));
        } else {
            blocks.push(block("No tape", "THE TELEPHONE LINE ALONE".into(), 20.0, y2, 1140.0, h2, Art::None, 0.0, vec![], false));
        }
    } else if page == Page::Room {
        let vhs = format == FORMAT_VHS;
        let cap = |c: &str| if vhs { c.to_string() } else { "ACTS ON THE VHS DECK ONLY".to_string() };
        let (w, y1, y2, h) = ((1140.0 - 2.0 * 12.0) / 3.0, 40.0, 304.0, 236.0);
        let x = |i: f32| 20.0 + i * (w + 12.0);
        blocks.push(block("Phone", cap("RECTIFIES 217 HZ GSM BURSTS"), x(0.0), y1, w, h, Art::PhoneRoom, 100.0, vec![row(PHONE_MODE, "MODE"), row(PHONE_DISTANCE, "DISTANCE")], vhs));
        blocks.push(block("Radio", cap("AN AM STATION RECTIFIED AT THE HEAD"), x(1.0), y1, w, h, Art::Radio, 100.0, vec![row(AM_STATION, "AM STATION"), row(RADIO_FREQ, "FREQUENCY"), row(RADIO_FIELD, "FIELD")], vhs));
        blocks.push(block("Mains and ground", cap("HUM AND DIMMER CLICKS"), x(2.0), y1, w, h, Art::Mains, 100.0, vec![row(GROUND_LOOP, "GROUND LOOP"), row(STRAY_FIELD, "STRAY FIELD"), row(DIMMER, "DIMMER")], vhs));
        blocks.push(block("Magnet at the head", cap("SATURATES THE CORE, ERASES TAPE"), x(0.0), y2, w, h, Art::Magnet, 100.0, vec![row(HEAD_MAGNET, "MAGNET"), row(HEAD_MAGNET_CM, "DISTANCE")], vhs));
        blocks.push(block("Shielding", cap("ATTENUATES FIELDS, TIMES APPROACH"), x(1.0), y2, w, h, Art::Shielding, 100.0, vec![row(SHIELDING, "SHIELDING"), row(APPROACH, "APPROACH")], vhs));
    }
    (blocks, wires)
}

/// One line about the machine in use.
fn machine_caption(s: &Settings) -> String {
    let f = s.format();
    match f {
        FORMAT_VHS => {
            let speed = ["SP 33.35", "LP 16.67", "EP 11.12"][s.tape_speed()];
            let track = ["LINEAR MONO", "LINEAR STEREO", "HI-FI"][s.track()];
            format!("{speed} MM/S // {track}")
        }
        FORMAT_NONE => "NOTHING RECORDED".into(),
        m => {
            let spec = tape_format(m).spec();
            let width = if s.channels() == 2 && spec.stereo { spec.track_stereo_um } else { spec.track_mono_um };
            format!("{:.2} CM/S // {:.1} MM TRACK", spec.speed_m_s * 100.0, width / 1000.0)
        }
    }
}

/// Whether a parameter's range is better swept on a log scale (or a square-root one from zero).
fn curve(id: usize) -> u8 {
    match id {
        TAPE_PASSES | PHONE_DISTANCE | LINE_KM | RADIO_FREQ => 1,
        GROUND_LOOP | STRAY_FIELD | RADIO_FIELD => 2,
        _ => 0,
    }
}

fn to_frac(id: usize, v: f64) -> f64 {
    let s = &SPECS[id];
    let lin = ((v - s.min) / (s.max - s.min)).clamp(0.0, 1.0);
    match curve(id) {
        1 => ((v.max(s.min) / s.min).ln() / (s.max / s.min).ln()).clamp(0.0, 1.0),
        2 => lin.sqrt(),
        _ => lin,
    }
}

fn from_frac(id: usize, f: f64) -> f64 {
    let s = &SPECS[id];
    let f = f.clamp(0.0, 1.0);
    let v = match curve(id) {
        1 => s.min * (s.max / s.min).powf(f),
        2 => s.min + (s.max - s.min) * f * f,
        _ => s.min + (s.max - s.min) * f,
    };
    params::clamp(id, v)
}

/// Short forms of the choices whose labels are long, for the schematic's lines.
fn short_choice(id: usize, i: usize) -> Option<&'static str> {
    let list: &[&str] = match id {
        PHONE_LINE => &["NONE", "ANALOG", "DIGITAL"],
        RECORDED_AS_TYPE => &["AS THE TAPE", "TYPE I", "TYPE II", "TYPE IV"],
        MAINS_FREQ => &["BY STANDARD", "50 Hz", "60 Hz"],
        FORMULATION => &["TYPE I", "TYPE II", "TYPE IV"],
        STANDARD => &["NTSC", "PAL"],
        COPY_ONTO => &["NOTHING", "VHS", "CASSETTE", "MICROCASS.", "REEL 19", "REEL 9.5"],
        FORMAT => &["VHS", "CASSETTE", "MICROCASSETTE", "REEL 19 CM/S", "REEL 9.5 CM/S", "NO TAPE"],
        _ => return None,
    };
    list.get(i).copied()
}

/// The value on a setting's line: as set, but for a speed the deck does not have, where it is the
/// speed it plays at.
fn row_text(s: &Settings, id: usize) -> String {
    if id == TAPE_SPEED && s.tape_speed() != s.index(TAPE_SPEED) {
        return format!("{} (PAL HAS NO EP)", params::SPEEDS[s.tape_speed()]);
    }
    value_text(id, s.get(id))
}

/// A setting's value as the schematic shows it.
fn value_text(id: usize, v: f64) -> String {
    if let Some(t) = short_choice(id, v.round().max(0.0) as usize) {
        return t.into();
    }
    let s = &SPECS[id];
    match s.kind {
        Kind::Float { unit, digits } => {
            let u = match unit {
                "um" => "\u{3bc}m",
                "us" => "\u{3bc}s",
                "C" => "\u{b0}C",
                "deg" => "\u{b0}",
                "arcmin" => "'",
                u => u,
            };
            if u.is_empty() {
                format!("{v:.digits$}")
            } else {
                format!("{v:.digits$} {u}")
            }
        }
        Kind::Int => format!("{}", v as i64),
        Kind::Bool => (if v >= 0.5 { "ON" } else { "OFF" }).into(),
        _ => params::to_text(id, v).to_uppercase(),
    }
}

/// The values of the preset in use (or the defaults), for showing what was changed.
pub fn baseline(s: &Settings) -> Settings {
    let mut b = Settings::default();
    let k = s.index(PRESET);
    if k > 0 && k <= PRESETS.len() {
        PRESETS[k - 1].apply(&mut b);
    }
    for i in 0..params::COUNT {
        if !Settings::set_by_preset(i) {
            b.v[i] = s.v[i];
        }
    }
    b
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let cur = lines.last_mut().unwrap();
        if !cur.is_empty() && cur.len() + 1 + word.len() > width {
            lines.push(word.to_string());
        } else {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(word);
        }
    }
    lines
}

fn in_rect(p: (f32, f32), x: f32, y: f32, w: f32, h: f32) -> bool {
    p.0 >= x && p.0 < x + w && p.1 >= y && p.1 < y + h
}

impl Default for View {
    fn default() -> Self {
        Self::new()
    }
}

impl View {
    pub fn new() -> Self {
        let now = Instant::now();
        Self { page: Page::Chain, mouse: (-1.0, -1.0), hover: None, drag: None, last_click: None, shift: false, category: 9, start: now, meters: [METER_FLOOR; 2], last_frame: now }
    }

    fn hit(&self, s: &Settings, p: (f32, f32)) -> Option<Hit> {
        for (i, page) in [Page::Chain, Page::Room, Page::Presets].iter().enumerate() {
            if in_rect(p, 820.0 + i as f32 * 112.0, 6.0, 104.0, 24.0) {
                return Some(Hit::Tab(*page));
            }
        }
        if self.page == Page::Presets {
            for (i, _) in CATEGORIES.iter().enumerate() {
                if in_rect(p, 20.0, 58.0 + i as f32 * ROW, 300.0, ROW) {
                    return Some(Hit::Category(i));
                }
            }
            for (j, k) in self.category_presets().iter().enumerate() {
                if in_rect(p, 340.0, 58.0 + j as f32 * ROW, 820.0, ROW) {
                    return Some(Hit::Preset(*k));
                }
            }
            return None;
        }
        let (blocks, _) = layout(self.page, s);
        for b in &blocks {
            for r in &b.rows {
                if r.enabled && in_rect(p, r.x - 2.0, r.y - 2.0, r.w + 4.0, ROW) {
                    return Some(Hit::Row(r.id));
                }
            }
        }
        None
    }

    fn category_presets(&self) -> Vec<usize> {
        let name = CATEGORIES[self.category].0;
        PRESETS.iter().enumerate().filter(|(_, p)| p.category == name).map(|(i, _)| i).collect()
    }

    /// The pointer moved to `p` (logical px); returns edits while dragging.
    pub fn moved(&mut self, s: &Settings, p: (f32, f32), shift: bool) -> Vec<Edit> {
        self.mouse = p;
        self.shift = shift;
        if let Some(d) = &self.drag {
            let rows = layout(self.page, s).0;
            let w = rows.iter().flat_map(|b| b.rows.iter()).find(|r| r.id == d.id).map_or(200.0, |r| r.w);
            let fine = if shift { 0.1 } else { 1.0 };
            let f = d.frac0 + ((p.0 - d.x0) / (w * DRAG_SPAN)) as f64 * fine;
            let id = d.id;
            let v = match SPECS[id].kind {
                Kind::Float { .. } | Kind::Int => from_frac(id, f),
                _ => return vec![],
            };
            if v != s.get(id) {
                return vec![Edit::Set(id, v)];
            }
            return vec![];
        }
        self.hover = self.hit(s, p);
        vec![]
    }

    pub fn left(&mut self) {
        self.hover = None;
        self.mouse = (-1.0, -1.0);
    }

    /// The left button went down.
    pub fn pressed(&mut self, s: &Settings) -> Vec<Edit> {
        let Some(hit) = self.hit(s, self.mouse) else { return vec![] };
        let now = Instant::now();
        let double = self.last_click.is_some_and(|(t, h)| h == hit && now.duration_since(t).as_secs_f64() < DOUBLE_CLICK_S);
        self.last_click = Some((now, hit));
        match hit {
            Hit::Tab(p) => {
                self.page = p;
                vec![]
            }
            Hit::Category(c) => {
                self.category = c;
                vec![]
            }
            Hit::Preset(k) => vec![Edit::Begin(PRESET), Edit::Set(PRESET, (k + 1) as f64), Edit::End(PRESET)],
            Hit::Row(id) => {
                if double {
                    self.drag = None;
                    let b = baseline(s).get(id);
                    return vec![Edit::Begin(id), Edit::Set(id, b), Edit::End(id)];
                }
                match SPECS[id].kind {
                    Kind::Bool => vec![Edit::Begin(id), Edit::Set(id, if s.on(id) { 0.0 } else { 1.0 }), Edit::End(id)],
                    Kind::Enum(_) | Kind::Preset => {
                        let max = SPECS[id].max;
                        let v = s.get(id) + 1.0;
                        vec![Edit::Begin(id), Edit::Set(id, if v > max { 0.0 } else { v }), Edit::End(id)]
                    }
                    _ => {
                        self.drag = Some(Drag { id, x0: self.mouse.0, frac0: to_frac(id, s.get(id)) });
                        vec![Edit::Begin(id)]
                    }
                }
            }
        }
    }

    pub fn released(&mut self) -> Vec<Edit> {
        match self.drag.take() {
            Some(d) => vec![Edit::End(d.id)],
            None => vec![],
        }
    }

    /// The wheel turned by `lines` (up is positive).
    pub fn wheel(&mut self, s: &Settings, lines: f32) -> Vec<Edit> {
        if self.page == Page::Presets {
            return vec![];
        }
        let Some(Hit::Row(id)) = self.hover else { return vec![] };
        let dir = lines.signum() as f64;
        if dir == 0.0 {
            return vec![];
        }
        let spec = &SPECS[id];
        let v = match spec.kind {
            Kind::Float { .. } => from_frac(id, to_frac(id, s.get(id)) + dir / WHEEL_STEPS * if self.shift { 0.1 } else { 1.0 }),
            Kind::Bool => if s.on(id) { 0.0 } else { 1.0 },
            _ => params::clamp(id, s.get(id) + dir),
        };
        if v == s.get(id) {
            return vec![];
        }
        vec![Edit::Begin(id), Edit::Set(id, v), Edit::End(id)]
    }

    /// A key for what the still part of the picture depends on.
    pub fn still_key(&self, s: &Settings, figures: Option<&Figures>, measuring: bool) -> (Vec<u64>, u64) {
        let mut k: Vec<u64> = s.v.iter().map(|v| v.to_bits()).collect();
        k.push(self.page as u64);
        k.push(self.category as u64);
        k.push(match self.hover {
            None => 0,
            Some(Hit::Row(i)) => 1000 + i as u64,
            Some(Hit::Tab(p)) => 2000 + p as u64,
            Some(Hit::Category(c)) => 3000 + c as u64,
            Some(Hit::Preset(p)) => 4000 + p as u64,
        });
        k.push(self.drag.as_ref().map_or(0, |d| 1 + d.id as u64));
        k.push(measuring as u64);
        (k, figures.map_or(0, |f| f as *const Figures as u64))
    }

    /// The parts that do not move: frames, drawings, settings, the measured figures.
    pub fn draw_still(&self, c: &mut Canvas, s: &Settings, figures: Option<&Figures>, measuring: bool, latency_ms: f64) {
        c.clear();
        let base = baseline(s);
        c.text("TAYP // TAPE SIGNAL CHAIN", 20.0, 22.0, 14.0, Tier::Hot, Align::Left);
        let status = format!("{} // {}", machine_status(s), if latency_ms > 0.0 { format!("LATENCY {latency_ms:.1} MS") } else { "NOT RUNNING".into() });
        c.text(&status, 800.0, 22.0, FONT_SIZE - 1.0, Tier::Dim, Align::Right);
        for (i, (page, name)) in [(Page::Chain, "CHAIN"), (Page::Room, "ROOM"), (Page::Presets, "PRESETS")].iter().enumerate() {
            let x = 820.0 + i as f32 * 112.0;
            let on = self.page == *page;
            let hover = self.hover == Some(Hit::Tab(*page));
            corners(c, x, 6.0, 104.0, 24.0, if on { Tier::Norm } else { Tier::Faint });
            c.text(name, x + 52.0, 22.0, FONT_SIZE, if on || hover { Tier::Hot } else { Tier::Dim }, Align::Centre);
        }
        if self.page == Page::Presets {
            self.draw_presets(c, s);
        } else {
            let (blocks, wires) = layout(self.page, s);
            for w in &wires {
                let mut pb = PathBuilder::new();
                pb.move_to(w.points[0].0, w.points[0].1);
                for p in &w.points[1..] {
                    pb.line_to(p.0, p.1);
                }
                if let Some(p) = pb.finish() {
                    c.stroke(&p, if w.live { Tier::Norm } else { Tier::Faint }, Width::Thin, true, if w.live { None } else { Some((4.0, 4.0)) });
                }
                let (end, before) = (w.points[w.points.len() - 1], w.points[w.points.len() - 2]);
                let a = (end.1 - before.1).atan2(end.0 - before.0);
                for da in [-0.5f32, 0.5] {
                    c.line(end.0, end.1, end.0 - 7.0 * (a + da).cos(), end.1 - 7.0 * (a + da).sin(), Tier::Hot, Width::Thin, false);
                }
            }
            for b in &blocks {
                draw_block(c, b);
                draw_art(c, b, s);
                for r in &b.rows {
                    let active = self.hover == Some(Hit::Row(r.id)) || self.drag.as_ref().is_some_and(|d| d.id == r.id);
                    draw_row(c, r, s.get(r.id), base.get(r.id), &row_text(s, r.id), active);
                }
            }
        }
        draw_figures(c, s, figures, measuring);
        // the hint: what the pointer is over, or how to use the lines
        let hint = match self.hover {
            Some(Hit::Row(id)) => {
                let spec = &SPECS[id];
                format!("{}: {}  //  PRESET {}", spec.name.to_uppercase(), row_text(s, id), value_text(id, base.get(id)))
            }
            Some(Hit::Preset(k)) => format!("{} // CLICK TO LOAD", PRESETS[k].name.to_uppercase()),
            _ => "HOVER A LINE. DRAG TO SET (SHIFT: FINE). WHEEL TO STEP. DOUBLE CLICK FOR THE PRESET'S VALUE.".into(),
        };
        c.text(&hint, 20.0, H - 10.0, FONT_SIZE - 1.0, Tier::Dim, Align::Left);
        let k = s.index(PRESET);
        let edited = (0..params::COUNT).any(|i| Settings::set_by_preset(i) && s.v[i] != base.v[i]);
        let name = if k > 0 { PRESETS[(k - 1).min(PRESETS.len() - 1)].name.to_uppercase() } else { "NO PRESET".into() };
        c.text(&format!("{}{}", name, if edited { " *" } else { "" }), W - 20.0, H - 10.0, FONT_SIZE - 1.0, if edited { Tier::Warn } else { Tier::Dim }, Align::Right);
    }

    fn draw_presets(&self, c: &mut Canvas, s: &Settings) {
        corners(c, 12.0, 40.0, 316.0, 500.0, Tier::Faint);
        c.text("CATEGORIES", 20.0, 54.0, FONT_SIZE, Tier::Norm, Align::Left);
        for (i, (_, label)) in CATEGORIES.iter().enumerate() {
            let y = 58.0 + i as f32 * ROW;
            let on = i == self.category;
            let hover = self.hover == Some(Hit::Category(i));
            c.text(&format!("{} {}", if on { ">" } else { " " }, label), 20.0, y + 15.0, FONT_SIZE, if on { Tier::Hot } else if hover { Tier::Norm } else { Tier::Dim }, Align::Left);
        }
        corners(c, 336.0, 40.0, 832.0, 500.0, Tier::Faint);
        c.text("PRESETS", 344.0, 54.0, FONT_SIZE, Tier::Norm, Align::Left);
        let current = s.index(PRESET);
        let list = self.category_presets();
        for (j, k) in list.iter().enumerate() {
            let y = 58.0 + j as f32 * ROW;
            let on = current == k + 1;
            let hover = self.hover == Some(Hit::Preset(*k));
            let tier = if on { Tier::Hot } else if hover { Tier::Norm } else { Tier::Dim };
            c.text(&format!("{} {}", if on { ">" } else { " " }, PRESETS[*k].name.to_uppercase()), 344.0, y + 15.0, FONT_SIZE, tier, Align::Left);
        }
        let shown = match self.hover {
            Some(Hit::Preset(k)) => Some(k),
            _ => list.iter().copied().find(|k| current == k + 1).or(list.first().copied()),
        };
        if let Some(k) = shown {
            let y = 58.0 + 18.5 * ROW;
            c.line(344.0, y - 14.0, 1160.0, y - 14.0, Tier::Faint, Width::Hair, false);
            for (i, l) in wrap(&PRESETS[k].description.to_uppercase(), 110).iter().enumerate() {
                c.text(l, 344.0, y + i as f32 * 16.0, FONT_SIZE - 1.0, Tier::Norm, Align::Left);
            }
        }
    }

    /// The moving parts: signal on the wires, turning reels, the meters.
    pub fn draw_moving(&mut self, c: &mut Canvas, s: &Settings, peaks: [f32; 2]) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.2);
        self.last_frame = now;
        for (m, p) in self.meters.iter_mut().zip(peaks) {
            let db = if p > 0.0 { 20.0 * p.log10() } else { METER_FLOOR };
            *m = (*m - METER_DECAY_DB_S * dt).max(db).max(METER_FLOOR);
        }
        if self.page != Page::Chain {
            return;
        }
        let t = now.duration_since(self.start).as_secs_f32();
        let (blocks, wires) = layout(self.page, s);
        for w in &wires {
            let (a, b) = (w.points[0], w.points[w.points.len() - 1]);
            let len = (b.0 - a.0).abs().max(1.0);
            let x = a.0 + ((t * 40.0) % len);
            c.circle(x, a.1, 2.1, Tier::Hot, Width::Hair, false);
        }
        for b in &blocks {
            match b.art {
                Art::Machine(f) if f != FORMAT_NONE => reels(c, b, f, t),
                Art::Copy(Some(f)) => reels(c, b, f, t),
                Art::LineIn => meter(c, b, self.meters[0]),
                Art::LineOut => meter(c, b, self.meters[1]),
                _ => {}
            }
        }
    }
}

/// "CASSETTE // TYPE II // 70 US" and the like.
fn machine_status(s: &Settings) -> String {
    let f = s.format();
    let mut parts = vec![MACHINES[f].to_string()];
    if is_tape(f) {
        parts.push(["TYPE I", "TYPE II", "TYPE IV"][s.index(FORMULATION).min(2)].into());
        if s.on(DOLBY_RECORD) || s.on(DOLBY_PLAYBACK) {
            parts.push("DOLBY B".into());
        }
    } else if f == FORMAT_VHS {
        parts.push(["NTSC", "PAL"][s.index(STANDARD).min(1)].into());
    }
    if s.generations() > 1 {
        parts.push(format!("{} GENERATIONS", s.generations()));
    }
    if s.phone_line() > 0 {
        parts.push("PHONE LINE".into());
    }
    parts.join(" // ")
}

/// A frame of corner brackets.
fn corners(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, tier: Tier) {
    let k = 8.0;
    let mut pb = PathBuilder::new();
    for (cx, cy, dx, dy) in [(x, y, 1.0, 1.0), (x + w, y, -1.0, 1.0), (x, y + h, 1.0, -1.0), (x + w, y + h, -1.0, -1.0)] {
        pb.move_to(cx + dx * k, cy);
        pb.line_to(cx, cy);
        pb.line_to(cx, cy + dy * k);
    }
    if let Some(p) = pb.finish() {
        c.stroke(&p, tier, Width::Thin, false, None);
    }
}

fn draw_block(c: &mut Canvas, b: &Block) {
    c.rect(b.x, b.y, b.w, b.h, Tier::Faint, Width::Hair, false);
    corners(c, b.x, b.y, b.w, b.h, if b.enabled { Tier::Dim } else { Tier::Faint });
    c.text(&b.title, b.x + 8.0, b.y + 15.0, FONT_SIZE, if b.enabled { Tier::Norm } else { Tier::Dim }, Align::Left);
    if !b.caption.is_empty() {
        // a caption longer than its block is set smaller, and cut if it still does not fit
        let room = b.w - 14.0;
        let mut size = FONT_SIZE - 1.0;
        if c.text_width(&b.caption, size) > room {
            size = FONT_SIZE - 2.5;
        }
        let mut cap = b.caption.clone();
        while c.text_width(&cap, size) > room && cap.len() > 3 {
            cap.pop();
        }
        c.text(&cap, b.x + 8.0, b.y + b.h - 7.0, size, Tier::Dim, Align::Left);
    }
}

fn draw_row(c: &mut Canvas, r: &Row, v: f64, base: f64, vt: &str, active: bool) {
    let edited = v != base;
    let tier = if !r.enabled { Tier::Faint } else if active { Tier::Hot } else { Tier::Norm };
    let lw = c.text(r.label, r.x, r.y + 12.0, FONT_SIZE, tier, Align::Left);
    let value_tier = if edited && r.enabled { Tier::Warn } else { tier };
    // a value too long for its line is set smaller
    let size = if lw + c.text_width(vt, FONT_SIZE) + 10.0 > r.w { FONT_SIZE - 2.0 } else { FONT_SIZE };
    let vw = c.text(vt, r.x + r.w, r.y + 12.0, size, value_tier, Align::Right);
    let (d0, d1) = (r.x + lw + 6.0, r.x + r.w - vw - 7.0);
    if d1 > d0 {
        let dot = c.text_width(".", FONT_SIZE) + 0.6;
        let n = ((d1 - d0) / dot.max(1.0)) as usize;
        c.text(&".".repeat(n.max(1)), d0, r.y + 12.0, FONT_SIZE, if active { Tier::Norm } else { Tier::Dim }, Align::Left);
    }
    let ty = r.y + 16.5;
    c.line(r.x, ty, r.x + r.w, ty, if active { Tier::Dim } else { Tier::Faint }, Width::Hair, false);
    let f = match SPECS[r.id].kind {
        Kind::Float { .. } | Kind::Int => to_frac(r.id, v) as f32,
        Kind::Bool => if v >= 0.5 { 1.0 } else { 0.0 },
        _ => (v / SPECS[r.id].max.max(1.0)) as f32,
    };
    if f > 0.0 {
        c.line(r.x, ty, r.x + r.w * f, ty, tier, Width::Thin, r.enabled);
    }
    if active {
        c.line(r.x, r.y + 13.0, r.x, r.y + 18.0, Tier::Hot, Width::Hair, false);
        c.line(r.x + r.w, r.y + 13.0, r.x + r.w, r.y + 18.0, Tier::Hot, Width::Hair, false);
    }
    if edited && r.enabled {
        let fb = match SPECS[r.id].kind {
            Kind::Float { .. } | Kind::Int => to_frac(r.id, base) as f32,
            Kind::Bool => if base >= 0.5 { 1.0 } else { 0.0 },
            _ => (base / SPECS[r.id].max.max(1.0)) as f32,
        };
        let x = r.x + r.w * fb;
        c.line(x, ty - 4.0, x, ty + 3.0, Tier::Warn, Width::Thin, false);
    }
}

/// The response curve and the figures of the machine as measured.
fn draw_figures(c: &mut Canvas, s: &Settings, f: Option<&Figures>, measuring: bool) {
    let (x, y, w, h) = (20.0, 554.0, 760.0, 100.0);
    c.rect(x, y, w, h, Tier::Faint, Width::Hair, false);
    corners(c, x, y, w, h, Tier::Dim);
    c.text("RESPONSE // MEASURED ON THE MACHINE, 20 DB BELOW THE REFERENCE", x + 8.0, y + 15.0, FONT_SIZE, Tier::Norm, Align::Left);
    let (gx, gy, gw, gh) = (x + 50.0, y + 24.0, w - 64.0, h - 34.0);
    let (lo, hi) = (-30.0f32, 6.0f32);
    let fx = |f: f64| gx + gw * ((f / 20.0).ln() / (1000.0f64).ln()) as f32;
    let fy = |db: f32| gy + gh * (hi - db.clamp(lo, hi)) / (hi - lo);
    for db in [0.0f32, -10.0, -20.0] {
        c.line(gx, fy(db), gx + gw, fy(db), Tier::Faint, Width::Hair, false);
        c.text(&format!("{db:+.0}"), gx - 6.0, fy(db) + 4.0, FONT_SIZE - 2.0, Tier::Dim, Align::Right);
    }
    for (fr, l) in [(100.0, "100"), (1000.0, "1K"), (10_000.0, "10K")] {
        c.line(fx(fr), gy, fx(fr), gy + gh, Tier::Faint, Width::Hair, false);
        c.text(l, fx(fr), gy + gh + 9.0, FONT_SIZE - 2.0, Tier::Dim, Align::Centre);
    }
    let (fx2, fy2) = (792.0, y);
    c.rect(fx2, fy2, 368.0, h, Tier::Faint, Width::Hair, false);
    corners(c, fx2, fy2, 368.0, h, Tier::Dim);
    c.text(if measuring { "FIGURES // MEASURING..." } else { "FIGURES" }, fx2 + 8.0, fy2 + 15.0, FONT_SIZE, Tier::Norm, Align::Left);
    let Some(f) = f else { return };
    let tier = if measuring { Tier::Dim } else { Tier::Hot };
    let g1k = f.response.iter().find(|(fr, _)| *fr >= 1000.0).map_or(0.0, |p| p.1) as f32;
    let mut pb = PathBuilder::new();
    for (i, (fr, db)) in f.response.iter().enumerate() {
        let (px, py) = (fx(*fr), fy(*db as f32 - g1k));
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    if let Some(p) = pb.finish() {
        c.stroke(&p, tier, Width::Thin, true, None);
    }
    let lines = [
        ("GAIN AT 1 KHZ", format!("{:+.1} dB", g1k)),
        ("UPPER -3 dB", f.bandwidth_hz.map_or("ABOVE 20 kHz".into(), |b| format!("{:.1} kHz", b / 1000.0))),
        ("3 % THIRD HARMONIC", f.mol_db.map_or("ABOVE +16 dB".into(), |m| format!("{m:+.0} dB RE REF"))),
        ("NOISE, 20 Hz-20 kHz", format!("{:.1} dB BELOW REF", f.hiss_db)),
    ];
    for (i, (l, v)) in lines.iter().enumerate() {
        let ry = fy2 + 34.0 + i as f32 * 16.0;
        c.text(l, fx2 + 10.0, ry, FONT_SIZE - 1.0, Tier::Dim, Align::Left);
        c.text(v, fx2 + 358.0, ry, FONT_SIZE - 1.0, tier, Align::Right);
    }
    let _ = s;
}

/// The meter of a line block: peak level, the reference level and full scale.
fn meter(c: &mut Canvas, b: &Block, db: f32) {
    let (x, y, w, h) = (b.x + 14.0, b.y + 96.0, b.w - 28.0, 10.0);
    let fx = |d: f32| x + w * ((d - METER_FLOOR) / -METER_FLOOR).clamp(0.0, 1.0);
    let segments = 30;
    for i in 0..segments {
        let d = METER_FLOOR + (i as f32 + 0.5) * (-METER_FLOOR / segments as f32);
        let sx = fx(d) - w / segments as f32 / 2.0 + 1.0;
        let lit = d <= db;
        let tier = if d > REF_DBFS as f32 + 6.0 { Tier::Warn } else { Tier::Norm };
        c.fill_rect(sx, y, w / segments as f32 - 2.0, h, if lit { tier } else { Tier::Faint }, if lit { 0.9 } else { 0.35 });
    }
}

/// Spokes of the reels, turning.
fn reels(c: &mut Canvas, b: &Block, format: usize, t: f32) {
    for (cx, cy, r) in reel_spots(b, format) {
        let speed = if format == FORMAT_VHS { 1.2 } else { 2.0 };
        for k in 0..3 {
            let a = t * speed + k as f32 * 2.0 * PI / 3.0;
            c.line(cx + a.cos() * r * 0.3, cy + a.sin() * r * 0.3, cx + a.cos() * r * 0.85, cy + a.sin() * r * 0.85, Tier::Hot, Width::Thin, true);
        }
    }
}

/// Centres and radii of the reels drawn in a machine block.
fn reel_spots(b: &Block, format: usize) -> Vec<(f32, f32, f32)> {
    let (cx, cy) = (b.x + b.w / 2.0, b.y + 24.0 + if matches!(b.art, Art::Copy(_)) { 52.0 } else { 46.0 });
    let small = matches!(b.art, Art::Copy(_));
    let k = if small { 0.62 } else { 1.0 };
    match format {
        3 | 4 => vec![(cx - 52.0 * k, cy, 30.0 * k), (cx + 52.0 * k, cy, 30.0 * k)],
        2 => vec![(cx - 22.0 * k, cy - 2.0, 9.0 * k), (cx + 22.0 * k, cy - 2.0, 9.0 * k)],
        _ => vec![(cx - 34.0 * k, cy - 4.0, 13.0 * k), (cx + 34.0 * k, cy - 4.0, 13.0 * k)],
    }
}

fn draw_art(c: &mut Canvas, b: &Block, s: &Settings) {
    let tier = if b.enabled { Tier::Norm } else { Tier::Faint };
    let (x, y, w) = (b.x, b.y + 22.0, b.w);
    let cx = x + w / 2.0;
    match b.art {
        Art::LineIn | Art::LineOut => {
            // an RCA jack and the meter's scale
            c.circle(cx, y + 34.0, 18.0, tier, Width::Thin, true);
            c.circle(cx, y + 34.0, 6.0, tier, Width::Thin, true);
            c.text(if b.art == Art::LineIn { "IN" } else { "OUT" }, cx + 28.0, y + 38.0, FONT_SIZE, Tier::Dim, Align::Left);
            let (mx, my, mw) = (b.x + 14.0, b.y + 96.0, b.w - 28.0);
            let fx = |d: f32| mx + mw * ((d - METER_FLOOR) / -METER_FLOOR);
            c.text("-60", mx, my + 24.0, FONT_SIZE - 2.0, Tier::Dim, Align::Left);
            c.text("0", mx + mw, my + 24.0, FONT_SIZE - 2.0, Tier::Dim, Align::Right);
            c.line(fx(REF_DBFS as f32), my - 4.0, fx(REF_DBFS as f32), my + 14.0, Tier::Hot, Width::Hair, false);
            c.text("REF", fx(REF_DBFS as f32), my + 24.0, FONT_SIZE - 2.0, Tier::Norm, Align::Centre);
        }
        Art::Phone => {
            // a handset, the pair, and a loading coil
            let hx = x + 22.0;
            let mut pb = PathBuilder::new();
            pb.move_to(hx, y + 14.0);
            pb.quad_to(hx + 20.0, y - 2.0, hx + 40.0, y + 14.0);
            if let Some(p) = pb.finish() {
                c.stroke(&p, tier, Width::Thin, true, None);
            }
            c.rect(hx - 6.0, y + 12.0, 14.0, 10.0, tier, Width::Thin, true);
            c.rect(hx + 32.0, y + 12.0, 14.0, 10.0, tier, Width::Thin, true);
            let (lx, ly) = (hx + 56.0, y + 22.0);
            c.line(lx, ly, x + w - 16.0, ly, tier, Width::Thin, true);
            c.line(lx, ly + 10.0, x + w - 16.0, ly + 10.0, tier, Width::Thin, true);
            if s.on(LINE_LOADED) && s.phone_line() > 0 {
                for k in 0..3 {
                    c.circle(lx + 30.0 + k as f32 * 9.0, ly - 4.0, 4.5, Tier::Hot, Width::Hair, false);
                }
                c.text("88 mH", lx + 66.0, ly - 2.0, FONT_SIZE - 2.0, Tier::Dim, Align::Left);
            }
            let ex = ["", "ANALOG EXCHANGE", "CODEC 8 KHZ // MU-LAW"][s.phone_line()];
            c.text(ex, x + 10.0, y + 52.0, FONT_SIZE - 1.0, Tier::Dim, Align::Left);
        }
        Art::Machine(f) | Art::Copy(Some(f)) => machine_art(c, b, f, tier),
        Art::Copy(None) => {
            c.rect(cx - 50.0, y + 24.0, 100.0, 60.0, Tier::Faint, Width::Hair, false);
            c.text("NO COPY", cx, y + 58.0, FONT_SIZE, Tier::Faint, Align::Centre);
        }
        Art::Tape | Art::VhsCassette => {
            // the tape seen edge on: the coating over the base film, with debris
            let (tx, tw) = (x + 10.0, w - 20.0);
            c.fill_rect(tx, y + 6.0, tw, 6.0, tier, 0.35);
            c.line(tx, y + 6.0, tx + tw, y + 6.0, tier, Width::Thin, true);
            c.line(tx, y + 12.0, tx + tw, y + 12.0, Tier::Dim, Width::Hair, false);
            c.line(tx, y + 16.0, tx + tw, y + 16.0, Tier::Dim, Width::Hair, false);
            let dirt = ((1.5 - s.get(TAPE_QUALITY)) * (1.0 + s.get(TAPE_AGE) / 10.0) * 2.0).min(8.0) as usize;
            for k in 0..dirt {
                c.circle(tx + 10.0 + (k as f32 * 37.0) % (tw - 20.0), y + 3.0, 1.6, Tier::Warn, Width::Hair, false);
            }
        }
        Art::RecordAmp | Art::PlaybackAmp => {
            // an amplifier with its equaliser's shape beside it
            let ax = x + 16.0;
            let mut pb = PathBuilder::new();
            pb.move_to(ax, y + 10.0);
            pb.line_to(ax + 30.0, y + 26.0);
            pb.line_to(ax, y + 42.0);
            pb.close();
            if let Some(p) = pb.finish() {
                c.stroke(&p, tier, Width::Thin, true, None);
            }
            let (ex, ew) = (ax + 44.0, w - 76.0);
            let mut pb = PathBuilder::new();
            for k in 0..=20 {
                let u = k as f32 / 20.0;
                let lift = if b.art == Art::RecordAmp { -(u * u) * 14.0 } else { (u * u) * 14.0 - 14.0 };
                let (px, py) = (ex + ew * u, y + 34.0 + lift);
                if k == 0 {
                    pb.move_to(px, py);
                } else {
                    pb.line_to(px, py);
                }
            }
            if let Some(p) = pb.finish() {
                c.stroke(&p, tier, Width::Hair, true, None);
            }
            if b.art == Art::RecordAmp {
                c.text("BIAS", ex, y + 52.0, FONT_SIZE - 2.0, Tier::Dim, Align::Left);
            }
        }
        Art::Heads => {
            // the head, its gap, and the tape across it tilted by the azimuth error
            let (hx, hy) = (cx, y + 30.0);
            let mut pb = PathBuilder::new();
            pb.move_to(hx - 18.0, hy + 22.0);
            pb.line_to(hx - 18.0, hy);
            pb.quad_to(hx, hy - 16.0, hx + 18.0, hy);
            pb.line_to(hx + 18.0, hy + 22.0);
            if let Some(p) = pb.finish() {
                c.stroke(&p, tier, Width::Thin, true, None);
            }
            let tilt = (s.get(AZIMUTH) as f32 / 30.0) * 0.35;
            c.line(hx - 10.0 * tilt.sin(), hy - 8.0 + 10.0 * (1.0 - tilt.cos()), hx + 10.0 * tilt.sin(), hy + 12.0, if tilt.abs() > 0.01 { Tier::Warn } else { Tier::Hot }, Width::Thin, true);
            c.line(x + 10.0, hy - 8.0, x + w - 10.0, hy - 8.0, Tier::Dim, Width::Hair, false);
        }
        Art::Transport | Art::VhsTransport => {
            // capstan and pinch roller with the tape between them
            let (px, py) = (cx, y + 26.0);
            c.circle(px - 12.0, py, 5.0, tier, Width::Thin, true);
            c.circle(px + 12.0, py, 11.0, tier, Width::Thin, true);
            c.line(x + 10.0, py - 5.0, x + w - 10.0, py - 5.0, Tier::Dim, Width::Hair, false);
            c.text("CAPSTAN", px - 12.0, py + 26.0, FONT_SIZE - 2.0, Tier::Dim, Align::Right);
            c.text("ROLLER", px + 12.0, py + 26.0, FONT_SIZE - 2.0, Tier::Dim, Align::Left);
        }
        Art::Power => {
            // a transformer and a smoothing capacitor
            for k in 0..3 {
                c.circle(x + 20.0, y + 8.0 + k as f32 * 7.0, 3.5, tier, Width::Hair, false);
                c.circle(x + 32.0, y + 8.0 + k as f32 * 7.0, 3.5, tier, Width::Hair, false);
            }
            c.line(x + 50.0, y + 14.0, x + 66.0, y + 14.0, tier, Width::Thin, true);
            c.line(x + 50.0, y + 20.0, x + 66.0, y + 20.0, tier, Width::Thin, true);
            c.text(if s.on(PSU_SMPS) { "SMPS" } else { "LINEAR" }, x + 76.0, y + 22.0, FONT_SIZE - 1.0, Tier::Dim, Align::Left);
        }
        Art::Drum => {
            c.circle(cx, y + 20.0, 16.0, tier, Width::Thin, true);
            c.circle(cx, y + 20.0, 3.0, tier, Width::Hair, false);
            c.line(cx - 16.0, y + 20.0, cx - 22.0, y + 20.0, Tier::Hot, Width::Thin, false);
            c.line(cx + 16.0, y + 20.0, cx + 22.0, y + 20.0, Tier::Hot, Width::Thin, false);
        }
        Art::RecordDeck => {
            c.rect(x + 14.0, y + 10.0, w - 28.0, 16.0, tier, Width::Thin, true);
            c.text("REC", x + w - 22.0, y + 22.0, FONT_SIZE - 1.0, Tier::Warn, Align::Right);
        }
        Art::PhoneRoom | Art::Radio | Art::Mains | Art::Magnet | Art::Shielding => room_art(c, b, tier),
        Art::None => {}
    }
}

fn machine_art(c: &mut Canvas, b: &Block, f: usize, tier: Tier) {
    let small = matches!(b.art, Art::Copy(_));
    let k = if small { 0.62 } else { 1.0 };
    let (cx, cy) = (b.x + b.w / 2.0, b.y + 24.0 + if small { 52.0 } else { 46.0 });
    match f {
        FORMAT_NONE => {
            c.rect(cx - 70.0, cy - 30.0, 140.0, 60.0, Tier::Faint, Width::Hair, false);
            c.text("NO TAPE", cx, cy + 4.0, FONT_SIZE, Tier::Dim, Align::Centre);
            return;
        }
        3 | 4 => {
            // a reel-to-reel deck: two reels, the tape path past the heads
            c.rect(cx - 100.0 * k, cy - 38.0 * k, 200.0 * k, 84.0 * k, Tier::Faint, Width::Hair, false);
            for (rx, ry, r) in reel_spots(b, f) {
                c.circle(rx, ry, r, tier, Width::Thin, true);
                c.circle(rx, ry, r * 0.25, tier, Width::Hair, false);
            }
            c.line(cx - 52.0 * k, cy + 30.0 * k, cx + 52.0 * k, cy + 30.0 * k, tier, Width::Thin, true);
            c.rect(cx - 8.0 * k, cy + 24.0 * k, 16.0 * k, 10.0 * k, Tier::Hot, Width::Hair, false);
        }
        _ => {
            // a cassette shell (VHS, compact, micro), its window and reels
            let (sw, sh) = match f {
                FORMAT_VHS => (190.0, 92.0),
                2 => (86.0, 56.0),
                _ => (150.0, 92.0),
            };
            let (sw, sh) = (sw * k, sh * k);
            c.rect(cx - sw / 2.0, cy - sh / 2.0, sw, sh, tier, Width::Thin, true);
            c.rect(cx - sw * 0.35, cy - sh * 0.3, sw * 0.7, sh * 0.32, Tier::Dim, Width::Hair, false);
            for (rx, ry, r) in reel_spots(b, f) {
                c.circle(rx, ry, r, tier, Width::Thin, true);
            }
            if f != FORMAT_VHS {
                let mut pb = PathBuilder::new();
                pb.move_to(cx - sw * 0.3, cy + sh / 2.0);
                pb.line_to(cx - sw * 0.24, cy + sh * 0.3);
                pb.line_to(cx + sw * 0.24, cy + sh * 0.3);
                pb.line_to(cx + sw * 0.3, cy + sh / 2.0);
                if let Some(p) = pb.finish() {
                    c.stroke(&p, Tier::Dim, Width::Hair, false, None);
                }
            }
        }
    }
    let label = match f {
        FORMAT_VHS => "T-120 VHS",
        1 => "C-60",
        2 => "MC-60",
        3 => "7\" // 19 CM/S",
        _ => "7\" // 9.5 CM/S",
    };
    c.text(label, cx, cy + 32.0 * k + 12.0, FONT_SIZE - 2.0, Tier::Dim, Align::Centre);
}

fn room_art(c: &mut Canvas, b: &Block, tier: Tier) {
    let (x, y, w) = (b.x, b.y + 22.0, b.w);
    let cx = x + w / 2.0;
    match b.art {
        Art::PhoneRoom => {
            c.rect(cx - 70.0, y + 10.0, 30.0, 56.0, tier, Width::Thin, true);
            c.rect(cx - 64.0, y + 16.0, 18.0, 16.0, Tier::Dim, Width::Hair, false);
            for k in 0..3 {
                let mut pb = PathBuilder::new();
                let r = 10.0 + k as f32 * 8.0;
                pb.move_to(cx - 30.0 + r * 0.5, y + 38.0 - r * 0.8);
                pb.quad_to(cx - 30.0 + r, y + 38.0, cx - 30.0 + r * 0.5, y + 38.0 + r * 0.8);
                if let Some(p) = pb.finish() {
                    c.stroke(&p, Tier::Dim, Width::Hair, false, None);
                }
            }
            c.text("217 HZ // 577 US", cx + 40.0, y + 42.0, FONT_SIZE - 2.0, Tier::Dim, Align::Centre);
        }
        Art::Radio => {
            c.line(cx - 80.0, y + 66.0, cx - 80.0, y + 20.0, tier, Width::Thin, true);
            c.line(cx - 92.0, y + 20.0, cx - 68.0, y + 20.0, tier, Width::Thin, true);
            let mut pb = PathBuilder::new();
            for k in 0..=60 {
                let u = k as f32 / 60.0;
                let env = 1.0 + 0.6 * (u * 2.0 * PI * 2.0).sin();
                let (px, py) = (cx - 50.0 + u * 130.0, y + 42.0 + 10.0 * env * (u * 2.0 * PI * 14.0).sin());
                if k == 0 {
                    pb.move_to(px, py);
                } else {
                    pb.line_to(px, py);
                }
            }
            if let Some(p) = pb.finish() {
                c.stroke(&p, tier, Width::Hair, true, None);
            }
        }
        Art::Mains => {
            let mut pb = PathBuilder::new();
            for k in 0..=60 {
                let u = k as f32 / 60.0;
                let (px, py) = (cx - 90.0 + u * 180.0, y + 30.0 - 16.0 * (u * 2.0 * PI * 2.0).sin());
                if k == 0 {
                    pb.move_to(px, py);
                } else {
                    pb.line_to(px, py);
                }
            }
            if let Some(p) = pb.finish() {
                c.stroke(&p, tier, Width::Thin, true, None);
            }
            c.line(cx - 20.0, y + 62.0, cx + 20.0, y + 62.0, tier, Width::Thin, true);
            c.line(cx - 12.0, y + 67.0, cx + 12.0, y + 67.0, tier, Width::Thin, true);
            c.line(cx - 4.0, y + 72.0, cx + 4.0, y + 72.0, tier, Width::Thin, true);
            c.text("GND", cx + 30.0, y + 68.0, FONT_SIZE - 2.0, Tier::Dim, Align::Left);
        }
        Art::Magnet => {
            c.circle(cx - 50.0, y + 40.0, 26.0, tier, Width::Thin, true);
            c.circle(cx - 50.0, y + 40.0, 4.0, tier, Width::Hair, false);
            c.rect(cx + 20.0, y + 22.0, 50.0, 14.0, Tier::Warn, Width::Thin, true);
            c.rect(cx + 20.0, y + 44.0, 50.0, 14.0, tier, Width::Thin, true);
            c.text("N", cx + 45.0, y + 33.0, FONT_SIZE - 2.0, Tier::Warn, Align::Centre);
            c.text("S", cx + 45.0, y + 55.0, FONT_SIZE - 2.0, Tier::Dim, Align::Centre);
        }
        Art::Shielding => {
            c.rect(cx - 40.0, y + 14.0, 110.0, 54.0, tier, Width::Thin, true);
            for k in 0..10 {
                c.line(cx - 40.0 + k as f32 * 11.0, y + 14.0, cx - 40.0 + k as f32 * 11.0, y + 68.0, Tier::Faint, Width::Hair, false);
            }
            c.text("CAGE", cx + 15.0, y + 46.0, FONT_SIZE - 1.0, Tier::Dim, Align::Centre);
            c.line(cx - 90.0, y + 41.0, cx - 46.0, y + 41.0, Tier::Dim, Width::Thin, false);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_maps_to_its_range_and_back() {
        for id in 0..params::COUNT {
            if let Kind::Float { .. } | Kind::Int = SPECS[id].kind {
                for f in [0.0, 0.25, 0.5, 1.0] {
                    let v = from_frac(id, f);
                    assert!(v >= SPECS[id].min && v <= SPECS[id].max, "{}", SPECS[id].key);
                    if let Kind::Float { .. } = SPECS[id].kind {
                        assert!((to_frac(id, v) - f).abs() < 1e-9, "{} at {f}", SPECS[id].key);
                    }
                }
            }
        }
    }

    #[test]
    fn every_page_lays_out_inside_the_window_and_every_line_is_a_parameter() {
        for f in 0..=FORMAT_NONE {
            let mut s = Settings::default();
            s.set(FORMAT, f as f64);
            s.set(PHONE_LINE, 2.0);
            for page in [Page::Chain, Page::Room] {
                let (blocks, _) = layout(page, &s);
                for b in &blocks {
                    assert!(b.x >= 0.0 && b.x + b.w <= W && b.y >= 0.0 && b.y + b.h <= H, "{} on {page:?}", b.title);
                    for r in &b.rows {
                        assert!(r.id < params::COUNT);
                        assert!(r.y + ROW <= b.y + b.h - 10.0, "{} in {} overflows", r.label, b.title);
                    }
                }
            }
        }
    }

    #[test]
    fn the_speed_line_shows_what_a_pal_deck_plays() {
        let mut s = Settings::default();
        s.set(TAPE_SPEED, SPEED_EP as f64);
        assert_eq!(row_text(&s, TAPE_SPEED), "EP");
        assert!(machine_caption(&s).starts_with("EP"));
        s.set(STANDARD, STANDARD_PAL as f64);
        assert_eq!(row_text(&s, TAPE_SPEED), "LP (PAL HAS NO EP)");
        assert!(machine_caption(&s).starts_with("LP"));
    }

    #[test]
    fn clicking_a_choice_steps_it_and_a_double_click_restores_the_preset() {
        let mut v = View::new();
        let mut s = Settings::default();
        // the machine's line on the chain page
        let (blocks, _) = layout(Page::Chain, &s);
        let r = blocks.iter().flat_map(|b| b.rows.iter()).find(|r| r.id == FORMAT).unwrap();
        let p = (r.x + 5.0, r.y + 6.0);
        v.moved(&s, p, false);
        let e = v.pressed(&s);
        assert_eq!(e, vec![Edit::Begin(FORMAT), Edit::Set(FORMAT, 1.0), Edit::End(FORMAT)]);
        s.set(FORMAT, 1.0);
        let e = v.pressed(&s);
        assert_eq!(e[1], Edit::Set(FORMAT, 0.0), "the second click of a double click restores the preset's value");
    }
}
