//! The plugin's parameters: what a person sets on the deck, the tape and the room, in the same
//! units as `Condition`. A parameter's CLAP id is its index in `SPECS`, so the table only ever
//! grows at the end: saved projects and automation lanes refer to these ids. The same goes for the
//! choices of a parameter, saved by their place, and a range may grow but not shrink
//! (`tests/compatibility.rs`).

use crate::presets;
use std::sync::OnceLock;

/// How a parameter's value is shown and stepped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A continuous value with a unit and this many decimals.
    Float { unit: &'static str, digits: usize },
    /// A whole number.
    Int,
    /// Off (0) or on (1).
    Bool,
    /// One of these choices, by index.
    Enum(&'static [&'static str]),
    /// The preset list (index 0 = none), whose labels come from `presets::PRESETS`.
    Preset,
}

#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// Stable name used in saved state.
    pub key: &'static str,
    pub name: &'static str,
    /// Group shown by the host, `/`-separated.
    pub module: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub kind: Kind,
    /// False for settings whose change needs the host to restart the plugin (they change the latency).
    pub automatable: bool,
}

pub const STANDARDS: &[&str] = &["NTSC (525/60)", "PAL (625/50)"];
pub const TRACKS: &[&str] = &["Linear mono", "Linear stereo", "Hi-Fi stereo"];
pub const SPEEDS: &[&str] = &["SP", "LP", "EP"];
pub const MAINS: &[&str] = &["Same as the standard", "50 Hz", "60 Hz"];
pub const PHONES: &[&str] = &["Off", "GSM call", "GPRS data", "LTE"];
pub const MAGNETS: &[&str] = &["None", "Fridge magnet", "Neodymium disc", "Speaker magnet"];
pub const FORMATS: &[&str] = &["VHS", "Compact cassette", "Microcassette", "Reel 19 cm/s", "Reel 9.5 cm/s", "No tape"];
pub const FORMULATIONS: &[&str] = &["Type I ferric", "Type II chrome", "Type IV metal"];
pub const RECORDED_AS: &[&str] = &["The tape's own type", "Type I", "Type II", "Type IV"];
pub const PLAYBACK_EQS: &[&str] = &["As recorded", "120 us", "70 us"];
pub const LINES: &[&str] = &["None", "Analog exchange", "Digital exchange"];
pub const COPIES: &[&str] = &["Nothing", "VHS", "Compact cassette", "Microcassette", "Reel 19 cm/s", "Reel 9.5 cm/s"];

/// Format choices (and, shifted by one, the copy choices).
pub const FORMAT_VHS: usize = 0;
pub const FORMAT_NONE: usize = 5;

/// Track choices.
pub const TRACK_MONO: usize = 0;
pub const TRACK_STEREO: usize = 1;
pub const TRACK_HIFI: usize = 2;
/// Standard choices.
pub const STANDARD_NTSC: usize = 0;
pub const STANDARD_PAL: usize = 1;
/// Tape speed choices.
pub const SPEED_LP: usize = 1;
pub const SPEED_EP: usize = 2;
/// Largest number of generations (the master and four dubs).
pub const MAX_GENERATIONS: usize = 5;

#[allow(clippy::too_many_arguments)]
const fn float(key: &'static str, name: &'static str, module: &'static str, min: f64, max: f64, default: f64, unit: &'static str, digits: usize) -> Spec {
    Spec { key, name, module, min, max, default, kind: Kind::Float { unit, digits }, automatable: true }
}
const fn choice(key: &'static str, name: &'static str, module: &'static str, labels: &'static [&'static str], default: usize) -> Spec {
    Spec { key, name, module, min: 0.0, max: (labels.len() - 1) as f64, default: default as f64, kind: Kind::Enum(labels), automatable: true }
}
const fn switch(key: &'static str, name: &'static str, module: &'static str, default: bool) -> Spec {
    Spec { key, name, module, min: 0.0, max: 1.0, default: if default { 1.0 } else { 0.0 }, kind: Kind::Bool, automatable: true }
}

// Indices into `SPECS` (and CLAP parameter ids). Append only.
pub const PRESET: usize = 0;
pub const STANDARD: usize = 1;
pub const TRACK: usize = 2;
pub const GENERATIONS: usize = 3;
pub const TAPE_SEED: usize = 4;
pub const TIMELINE: usize = 5;
pub const RECORD_LEVEL: usize = 6;
pub const OUTPUT_LEVEL: usize = 7;
pub const TAPE_SPEED: usize = 8;
pub const TAPE_AGE: usize = 9;
pub const TAPE_STORAGE: usize = 10;
pub const TAPE_QUALITY: usize = 11;
pub const TAPE_PASSES: usize = 12;
pub const TAPE_STRETCH: usize = 13;
pub const TAPE_POSITION: usize = 14;
pub const HEAD_WEAR: usize = 15;
pub const HEAD_CLOG: usize = 16;
pub const DRUM_WEAR: usize = 17;
pub const DECK_AGE: usize = 18;
pub const DECK_TEMP: usize = 19;
pub const DECK_HUMIDITY: usize = 20;
pub const PSU_SMPS: usize = 21;
pub const MAINS_FREQ: usize = 22;
pub const MAINS_DEVIATION: usize = 23;
pub const MAINS_SAG: usize = 24;
pub const TRACKING_ERROR: usize = 25;
pub const TRACKING_SLOPE: usize = 26;
pub const TENSION: usize = 27;
pub const REC_DECK_AGE: usize = 28;
pub const REC_DECK_TEMP: usize = 29;
pub const PHONE_MODE: usize = 30;
pub const PHONE_DISTANCE: usize = 31;
pub const AM_STATION: usize = 32;
pub const RADIO_FREQ: usize = 33;
pub const RADIO_FIELD: usize = 34;
pub const GROUND_LOOP: usize = 35;
pub const STRAY_FIELD: usize = 36;
pub const DIMMER: usize = 37;
pub const HEAD_MAGNET: usize = 38;
pub const HEAD_MAGNET_CM: usize = 39;
pub const SHIELDING: usize = 40;
pub const APPROACH: usize = 41;
pub const FORMAT: usize = 42;
pub const FORMULATION: usize = 43;
pub const RECORDED_AS_TYPE: usize = 44;
pub const PLAYBACK_EQ: usize = 45;
pub const BIAS_TRIM: usize = 46;
pub const AZIMUTH: usize = 47;
pub const DOLBY_RECORD: usize = 48;
pub const DOLBY_PLAYBACK: usize = 49;
pub const AUTO_LEVEL: usize = 50;
pub const TRANSPORT_WEAR: usize = 51;
pub const PHONE_LINE: usize = 52;
pub const LINE_KM: usize = 53;
pub const LINE_LOADED: usize = 54;
pub const COPY_ONTO: usize = 55;

pub const COUNT: usize = 56;

pub static SPECS: [Spec; COUNT] = [
    Spec { key: "preset", name: "Preset", module: "Preset", min: 0.0, max: presets::COUNT as f64, default: 0.0, kind: Kind::Preset, automatable: true },
    choice("standard", "Standard", "Deck", STANDARDS, STANDARD_NTSC),
    choice("track", "Audio track", "Deck", TRACKS, TRACK_MONO),
    Spec { key: "generations", name: "Generations", module: "Deck", min: 1.0, max: MAX_GENERATIONS as f64, default: 1.0, kind: Kind::Int, automatable: false },
    Spec { key: "tape_seed", name: "Tape", module: "Tape", min: 1.0, max: 9999.0, default: 1.0, kind: Kind::Int, automatable: true },
    switch("timeline", "Tape follows the timeline", "Deck", true),
    float("record_level", "Record level", "Levels", -24.0, 12.0, 0.0, "dB", 1),
    float("output_level", "Output level", "Levels", -24.0, 12.0, 0.0, "dB", 1),
    choice("tape_speed", "Tape speed", "Tape", SPEEDS, 0),
    float("tape_age", "Tape age", "Tape", 0.0, 50.0, 0.0, "years", 1),
    float("tape_storage", "Tape storage (dry shelf .. hot attic)", "Tape", 0.0, 1.0, 0.0, "", 2),
    float("tape_quality", "Tape quality (cheap .. premium)", "Tape", 0.0, 1.0, 0.8, "", 2),
    float("tape_passes", "Times played", "Tape", 1.0, 500.0, 1.0, "", 0),
    float("tape_stretch", "Tape stretch and damage", "Tape", 0.0, 1.0, 0.0, "", 2),
    float("tape_position", "Position on the tape", "Tape", 0.0, 240.0, 60.0, "m", 1),
    float("head_wear", "Head wear", "Playback deck", 0.0, 1.0, 0.0, "", 2),
    float("head_clog", "Head clog", "Playback deck", 0.0, 1.0, 0.0, "", 2),
    float("drum_wear", "Drum wear (Hi-Fi tracking wander)", "Playback deck", 0.0, 1.0, 0.0, "", 2),
    float("deck_age", "Deck age", "Playback deck", 0.0, 50.0, 2.0, "years", 1),
    float("deck_temp", "Temperature inside the deck", "Playback deck", 20.0, 85.0, 55.0, "C", 0),
    float("deck_humidity", "Deck storage humidity", "Playback deck", 0.0, 1.0, 0.3, "", 2),
    switch("psu_smps", "Switch-mode supply", "Playback deck", false),
    choice("mains", "Mains frequency", "Room", MAINS, 0),
    float("mains_deviation", "Mains off nominal", "Room", -1.0, 1.0, 0.0, "Hz", 2),
    float("mains_sag", "Mains sag", "Room", 0.0, 0.2, 0.0, "", 3),
    float("tracking_error", "Tracking error (Hi-Fi heads)", "Playback deck", 0.0, 40.0, 0.0, "um", 1),
    float("tracking_slope", "Tracking slope across a track (Hi-Fi heads)", "Playback deck", -60.0, 60.0, 0.0, "um", 1),
    float("tension", "Back tension (low .. tight)", "Playback deck", -1.0, 1.0, 0.0, "", 2),
    float("rec_deck_age", "Recording deck age", "Recording deck", 0.0, 50.0, 2.0, "years", 1),
    float("rec_deck_temp", "Recording deck temperature", "Recording deck", 20.0, 85.0, 55.0, "C", 0),
    choice("phone", "Phone near the deck", "Room", PHONES, 0),
    float("phone_distance", "Phone distance", "Room", 2.0, 200.0, 30.0, "cm", 0),
    switch("am_station", "AM station", "Room", false),
    float("radio_freq", "AM station frequency", "Room", 0.5, 19.0, 3.9, "MHz", 2),
    float("radio_field", "AM station field strength", "Room", 0.0, 50.0, 2.0, "V/m", 1),
    float("ground_loop", "Ground loop to the TV", "Room", 0.0, 1000.0, 0.0, "mV", 0),
    float("stray_field", "Stray mains field at the head", "Room", 0.0, 50.0, 0.0, "uT", 1),
    float("dimmer", "Light dimmer firing angle", "Room", 0.0, 170.0, 0.0, "deg", 0),
    choice("head_magnet", "Magnet near the heads", "Room", MAGNETS, 0),
    float("head_magnet_cm", "Magnet distance", "Room", 1.0, 30.0, 5.0, "cm", 1),
    float("shielding", "Case and cable shielding", "Room", 0.0, 40.0, 10.0, "dB", 0),
    float("approach", "Phone and magnet approach time", "Room", 0.0, 60.0, 0.0, "s", 1),
    Spec { key: "format", name: "Machine", module: "Machine", min: 0.0, max: (FORMATS.len() - 1) as f64, default: 0.0, kind: Kind::Enum(FORMATS), automatable: false },
    choice("formulation", "Tape type", "Cassette and reel", FORMULATIONS, 0),
    choice("recorded_as", "Recorded at the tape-type switch", "Cassette and reel", RECORDED_AS, 0),
    choice("playback_eq", "Playback equalisation", "Cassette and reel", PLAYBACK_EQS, 0),
    float("bias_trim", "Bias trim", "Cassette and reel", -6.0, 6.0, 0.0, "dB", 1),
    float("azimuth", "Head azimuth error", "Cassette and reel", -30.0, 30.0, 0.0, "arcmin", 1),
    switch("dolby_record", "Dolby B on recording", "Cassette and reel", false),
    switch("dolby_playback", "Dolby B on playback", "Cassette and reel", false),
    switch("auto_level", "Automatic record level", "Cassette and reel", false),
    float("transport_wear", "Transport wear (wow and flutter)", "Cassette and reel", 0.0, 1.0, 0.0, "", 2),
    Spec { key: "phone_line", name: "Telephone line before the machine", module: "Telephone line", min: 0.0, max: (LINES.len() - 1) as f64, default: 0.0, kind: Kind::Enum(LINES), automatable: false },
    float("line_km", "Length of each subscriber loop", "Telephone line", 0.1, 8.0, 2.0, "km", 1),
    switch("line_loaded", "Loading coils on the loops", "Telephone line", false),
    Spec { key: "copy_onto", name: "Finally copied onto", module: "Machine", min: 0.0, max: (COPIES.len() - 1) as f64, default: 0.0, kind: Kind::Enum(COPIES), automatable: false },
];

/// Every parameter value, in `SPECS` order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub v: [f64; COUNT],
}

impl Default for Settings {
    fn default() -> Self {
        let mut v = [0.0; COUNT];
        for (i, s) in SPECS.iter().enumerate() {
            v[i] = s.default;
        }
        Self { v }
    }
}

impl Settings {
    pub fn get(&self, i: usize) -> f64 {
        self.v[i]
    }
    /// A stepped value as an index.
    pub fn index(&self, i: usize) -> usize {
        self.v[i].round().max(0.0) as usize
    }
    pub fn on(&self, i: usize) -> bool {
        self.v[i] >= 0.5
    }
    pub fn set(&mut self, i: usize, x: f64) {
        self.v[i] = clamp(i, x);
    }
    pub fn generations(&self) -> usize {
        self.index(GENERATIONS).clamp(1, MAX_GENERATIONS)
    }
    pub fn track(&self) -> usize {
        self.index(TRACK).min(TRACK_HIFI)
    }
    /// Channels the decks process: one for the mono linear track, two otherwise.
    pub fn channels(&self) -> usize {
        if self.track() == TRACK_MONO { 1 } else { 2 }
    }
    /// The VHS speed the deck runs at. A PAL deck has no EP, so one set to it runs at LP; the
    /// setting stays as it is, for a return to NTSC.
    pub fn tape_speed(&self) -> usize {
        let speed = self.index(TAPE_SPEED).min(SPEED_EP);
        if self.index(STANDARD) == STANDARD_PAL { speed.min(SPEED_LP) } else { speed }
    }
    pub fn format(&self) -> usize {
        self.index(FORMAT).min(FORMAT_NONE)
    }
    pub fn phone_line(&self) -> usize {
        self.index(PHONE_LINE).min(LINES.len() - 1)
    }
    /// The machine of the final copy (a format index), if any.
    pub fn copy_onto(&self) -> Option<usize> {
        let c = self.index(COPY_ONTO).min(COPIES.len() - 1);
        (c > 0).then(|| c - 1)
    }
    /// What sets the latency: the number of generations, the machine, the line and the copy. A
    /// change needs the host to restart the plugin.
    pub fn layout(&self) -> [usize; 4] {
        [self.generations(), self.format(), self.phone_line(), self.index(COPY_ONTO)]
    }
    pub fn seed(&self) -> u64 {
        self.index(TAPE_SEED).max(1) as u64
    }
    /// True when `i` shapes the tape or the decks, so a change needs new decks. The levels,
    /// the timeline switch and the preset selector act without rebuilding anything.
    pub fn shapes_the_decks(i: usize) -> bool {
        !matches!(i, PRESET | TIMELINE | RECORD_LEVEL | OUTPUT_LEVEL)
    }
    /// Parameters a preset sets: all but the preset selector, the levels, the timeline switch
    /// and the choice of tape, which stay as the person left them.
    pub fn set_by_preset(i: usize) -> bool {
        !matches!(i, PRESET | TIMELINE | RECORD_LEVEL | OUTPUT_LEVEL | TAPE_SEED)
    }
}

/// `x` brought into the range of parameter `i` (and onto a step for stepped ones).
pub fn clamp(i: usize, x: f64) -> f64 {
    let s = &SPECS[i];
    let x = if x.is_finite() { x.clamp(s.min, s.max) } else { s.default };
    match s.kind {
        Kind::Float { .. } => x,
        _ => x.round(),
    }
}

/// Labels of the preset selector: "(none)" then every preset.
pub fn preset_labels() -> &'static [&'static str] {
    static LABELS: OnceLock<Vec<&'static str>> = OnceLock::new();
    LABELS.get_or_init(|| std::iter::once("(none)").chain(presets::PRESETS.iter().map(|p| p.name)).collect())
}

/// The value of parameter `i` as a person reads it.
pub fn to_text(i: usize, x: f64) -> String {
    let s = &SPECS[i];
    let x = clamp(i, x);
    match s.kind {
        Kind::Float { unit, digits } => {
            if unit.is_empty() {
                format!("{x:.digits$}")
            } else {
                format!("{x:.digits$} {unit}")
            }
        }
        Kind::Int => format!("{}", x as i64),
        Kind::Bool => (if x >= 0.5 { "On" } else { "Off" }).to_string(),
        Kind::Enum(labels) => labels[x as usize].to_string(),
        Kind::Preset => preset_labels()[x as usize].to_string(),
    }
}

/// Parse what a person typed for parameter `i`: a number (with or without its unit), a
/// choice's label, or on/off.
pub fn from_text(i: usize, text: &str) -> Option<f64> {
    let s = &SPECS[i];
    let t = text.trim();
    let by_label = |labels: &[&str]| labels.iter().position(|l| l.eq_ignore_ascii_case(t)).map(|k| k as f64);
    let number = || t.split_whitespace().next().and_then(|n| n.parse::<f64>().ok());
    let v = match s.kind {
        Kind::Float { .. } | Kind::Int => number(),
        Kind::Bool => match t.to_ascii_lowercase().as_str() {
            "on" | "true" | "yes" => Some(1.0),
            "off" | "false" | "no" => Some(0.0),
            _ => number(),
        },
        Kind::Enum(labels) => by_label(labels).or_else(number),
        Kind::Preset => by_label(preset_labels()).or_else(number),
    }?;
    Some(clamp(i, v))
}

/// Index of the parameter saved under `key`.
pub fn by_key(key: &str) -> Option<usize> {
    SPECS.iter().position(|s| s.key == key)
}

/// The decibel `db` as a linear gain.
pub fn gain(db: f64) -> f32 {
    10f64.powf(db / 20.0) as f32
}
