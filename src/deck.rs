// Compiled once per engine: the including module names the engine `eng`
// (`vhsphys_core::ntsc` or `vhsphys_core::pal`).

use crate::params::*;
use eng::format::TapeSpeed;
use vhsphys_core::interference_params::{MagnetKind, PhoneMode, RadioMod};

/// Highest corner of the playback equaliser's low-pass, as a fraction of the sample rate: nearer
/// the Nyquist frequency and past it the digital filter is unstable. It is above the deck's own
/// corner (10.5 kHz at SP) at every rate from 24 kHz up.
const MAX_CORNER: f64 = 0.45;

pub type Processor = eng::audio::AudioProcessor;
pub type Fields = eng::audio::HifiFields;
pub type Field = eng::audio::HifiField;

/// The engine's `Condition` for these settings.
pub fn condition(s: &Settings) -> eng::condition::Condition {
    let mains = match s.index(MAINS_FREQ) {
        1 => 50.0,
        2 => 60.0,
        _ => eng::consts::MAINS_HZ_DEFAULT,
    };
    eng::condition::Condition {
        tape_age_years: s.get(TAPE_AGE),
        tape_storage: s.get(TAPE_STORAGE),
        tape_quality: s.get(TAPE_QUALITY),
        tape_passes: s.get(TAPE_PASSES),
        tape_stretch: s.get(TAPE_STRETCH),
        tape_position_m: s.get(TAPE_POSITION),
        tape_speed: TapeSpeed::ALL[s.tape_speed()],
        head_wear: s.get(HEAD_WEAR),
        head_clog: s.get(HEAD_CLOG),
        drum_wear: s.get(DRUM_WEAR),
        deck_age_years: s.get(DECK_AGE),
        deck_temp_c: s.get(DECK_TEMP),
        deck_humidity: s.get(DECK_HUMIDITY),
        psu_smps: s.on(PSU_SMPS),
        mains_hz: mains + s.get(MAINS_DEVIATION),
        mains_sag: s.get(MAINS_SAG),
        tracking_error_um: s.get(TRACKING_ERROR),
        tracking_slope_um: s.get(TRACKING_SLOPE),
        tension_error: s.get(TENSION),
        rec_deck_age_years: s.get(REC_DECK_AGE),
        rec_deck_temp_c: s.get(REC_DECK_TEMP),
        phone_mode: [PhoneMode::Off, PhoneMode::Gsm, PhoneMode::Gprs, PhoneMode::Lte][s.index(PHONE_MODE).min(3)],
        phone_distance_cm: s.get(PHONE_DISTANCE),
        radio_mod: if s.on(AM_STATION) { RadioMod::Am } else { RadioMod::Off },
        radio_freq_mhz: s.get(RADIO_FREQ),
        radio_field_vpm: s.get(RADIO_FIELD),
        ground_loop_mv: s.get(GROUND_LOOP),
        stray_field_ut: s.get(STRAY_FIELD),
        dimmer_angle_deg: s.get(DIMMER),
        head_magnet: [MagnetKind::Absent, MagnetKind::Fridge, MagnetKind::Neodymium, MagnetKind::Speaker][s.index(HEAD_MAGNET).min(3)],
        head_magnet_cm: s.get(HEAD_MAGNET_CM),
        shielding_db: s.get(SHIELDING),
        approach_s: s.get(APPROACH),
        ..Default::default()
    }
}

/// The settings as the configuration text the command line reads (`[condition]` and
/// `[audio]`), so the plugin and the command line build the same decks from the same words.
pub fn config_text(s: &Settings) -> Result<String, String> {
    let mut table = toml::Table::new();
    table.insert("condition".into(), toml::Value::try_from(condition(s)).map_err(|e| e.to_string())?);
    let mut audio = toml::Table::new();
    audio.insert("hifi".into(), toml::Value::Boolean(s.track() == TRACK_HIFI));
    table.insert("audio".into(), toml::Value::Table(audio));
    toml::to_string(&table).map_err(|e| e.to_string())
}

/// One deck and tape per generation, as `vhsphys --generations` builds them.
pub fn build(s: &Settings, rate: f64) -> Result<Vec<Processor>, String> {
    let mut params = eng::config::generation_params(None, &config_text(s)?, s.seed(), s.generations())?;
    for p in params.iter_mut() {
        p.audio.corner_sp_hz = p.audio.corner_sp_hz.min(MAX_CORNER * rate / p.speed.ratio());
    }
    Ok(params.iter().map(|p| Processor::new(p, rate, s.channels())).collect())
}
