//! Formats and tape formulations: the geometry, speeds and standard equalisations of each
//! format, and the magnetic properties of each kind of tape. Standardised figures (speeds,
//! equalisation time constants, reference fluxes, the cassette's track layout) are named as
//! such; head and transport figures and the formulations' properties are typical magnitudes
//! from data sheets and service literature, marked `[est]` and listed in
//! `docs/MEASUREMENTS_WANTED.md`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Format {
    /// Compact cassette, 4.76 cm/s.
    #[default]
    Cassette,
    /// Microcassette at 2.4 cm/s (dictation machines, answering machines).
    Microcassette,
    /// Quarter-inch open reel, quarter-track stereo, 19 cm/s (7.5 in/s).
    Reel19,
    /// The same at 9.5 cm/s (3.75 in/s).
    Reel95,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Formulation {
    /// Gamma ferric oxide (IEC Type I).
    #[default]
    Ferric,
    /// Chromium dioxide or cobalt-doped ferric (IEC Type II).
    Chrome,
    /// Metal particle (IEC Type IV).
    Metal,
}

impl Formulation {
    pub const ALL: [Formulation; 3] = [Formulation::Ferric, Formulation::Chrome, Formulation::Metal];

    pub fn index(self) -> usize {
        match self {
            Formulation::Ferric => 0,
            Formulation::Chrome => 1,
            Formulation::Metal => 2,
        }
    }

    pub fn spec(self) -> FormulationSpec {
        FORMULATIONS[self.index()]
    }
}

/// Magnetic properties of a formulation.
#[derive(Clone, Copy, Debug)]
pub struct FormulationSpec {
    /// Remanent coercivity, kA/m. [est]
    pub hc_ka_m: f64,
    /// Remanence `mu0 Mr`, T. [est]
    pub br_t: f64,
    /// Switching field distribution, as a fraction of the coercivity. [est]
    pub sfd: f64,
    /// Particulate noise relative to ferric oxide of the same coating (finer particles are quieter). [est]
    pub noise: f64,
}

/// Ferric 350 Oe, chrome 650 Oe, metal 1100 Oe; remanences and noise from typical cassette tape
/// data sheets. [est]
const FORMULATIONS: [FormulationSpec; 3] = [
    FormulationSpec { hc_ka_m: 28.0, br_t: 0.15, sfd: 0.35, noise: 1.0 },
    FormulationSpec { hc_ka_m: 52.0, br_t: 0.16, sfd: 0.30, noise: 0.8 },
    FormulationSpec { hc_ka_m: 88.0, br_t: 0.30, sfd: 0.30, noise: 0.75 },
];

/// Geometry, standards and transport of a format.
#[derive(Clone, Copy, Debug)]
pub struct FormatSpec {
    /// Tape speed, m/s.
    pub speed_m_s: f64,
    /// Whether the format records two channels side by side.
    pub stereo: bool,
    /// Width of each track of a stereo recording and of the single track of a mono one, um.
    pub track_stereo_um: f64,
    pub track_mono_um: f64,
    /// Distance between the centres of the left and right tracks, um: what an azimuth error
    /// turns into a delay between the channels.
    pub track_pitch_um: f64,
    /// Tape width, um (dropouts are drawn over it).
    pub tape_width_um: f64,
    /// Playback equalisation: the low-frequency time constant (None: none) and the
    /// high-frequency one for each formulation, us.
    pub tau_lf_us: Option<f64>,
    pub tau_hf_us: [f64; 3],
    /// Reference flux (rms) the levels are aligned to, nWb/m.
    pub ref_flux_nwb_m: f64,
    /// Record and playback gap lengths and the head-to-tape spacing of a new head, um. [est]
    pub gap_rec_um: f64,
    pub gap_pb_um: f64,
    pub spacing_um: f64,
    /// Coating thickness of this format's tape for each formulation, um. [est]
    pub coating_um: [f64; 3],
    /// Capstan and pinch roller diameters, mm. [est]
    pub capstan_mm: f64,
    pub roller_mm: f64,
    /// Rms speed deviation (record and playback together) of a new and of a worn-out transport. [est]
    pub wow_new: f64,
    pub wow_worn: f64,
}

impl Format {
    pub const ALL: [Format; 4] = [Format::Cassette, Format::Microcassette, Format::Reel19, Format::Reel95];

    pub fn spec(self) -> FormatSpec {
        match self {
            // IEC 60094-7: 4.76 cm/s, 0.6 mm stereo tracks (1.5 mm mono), 3180 us and 120 / 70 us,
            // Dolby level 200 nWb/m. The pitch between the left and right tracks of a side [est].
            Format::Cassette => FormatSpec {
                speed_m_s: 0.047625,
                stereo: true,
                track_stereo_um: 600.0,
                track_mono_um: 1500.0,
                track_pitch_um: 900.0,
                tape_width_um: 3810.0,
                tau_lf_us: Some(3180.0),
                tau_hf_us: [120.0, 70.0, 70.0],
                ref_flux_nwb_m: 200.0,
                gap_rec_um: 1.2,
                gap_pb_um: 1.2,
                spacing_um: 0.2,
                coating_um: [5.0, 4.0, 3.5],
                capstan_mm: 2.4,
                roller_mm: 12.0,
                wow_new: 0.0006,
                wow_worn: 0.004,
            },
            // Microcassette at its standard 2.4 cm/s: one mono track per side. Its equalisation
            // and level are the makers' own; these are assumptions. [est]
            Format::Microcassette => FormatSpec {
                speed_m_s: 0.024,
                stereo: false,
                track_stereo_um: 0.0,
                track_mono_um: 1000.0,
                track_pitch_um: 0.0,
                tape_width_um: 3810.0,
                tau_lf_us: Some(3180.0),
                tau_hf_us: [120.0, 120.0, 120.0],
                ref_flux_nwb_m: 200.0,
                gap_rec_um: 1.5,
                gap_pb_um: 1.5,
                spacing_um: 0.3,
                coating_um: [4.0, 4.0, 4.0],
                capstan_mm: 1.5,
                roller_mm: 8.0,
                wow_new: 0.002,
                wow_worn: 0.008,
            },
            // NAB 3180 / 50 us at 19 cm/s and 3180 / 90 us at 9.5 cm/s, 250 nWb/m; quarter-track
            // stereo uses tracks 1 and 3 of four. Track width, pitch and the heads [est].
            Format::Reel19 | Format::Reel95 => {
                let fast = self == Format::Reel19;
                FormatSpec {
                    speed_m_s: if fast { 0.1905 } else { 0.09525 },
                    stereo: true,
                    track_stereo_um: 1000.0,
                    track_mono_um: 2000.0,
                    track_pitch_um: 3400.0,
                    tape_width_um: 6300.0,
                    tau_lf_us: Some(3180.0),
                    tau_hf_us: if fast { [50.0; 3] } else { [90.0; 3] },
                    ref_flux_nwb_m: 250.0,
                    gap_rec_um: 5.0,
                    gap_pb_um: 2.0,
                    spacing_um: 0.1,
                    coating_um: [12.0, 10.0, 8.0],
                    capstan_mm: 10.0,
                    roller_mm: 30.0,
                    wow_new: if fast { 0.0004 } else { 0.0008 },
                    wow_worn: if fast { 0.002 } else { 0.003 },
                }
            }
        }
    }
}
