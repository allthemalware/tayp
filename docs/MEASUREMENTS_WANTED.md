# Measurements wanted

Every value in Tayp's machine models that has no measurement behind it is listed here, and marked
`[est]` in the code. A measurement of any of them, with its source, is the most useful
contribution. The VHS and audio-path values are listed in vhs-phys's
[register](https://github.com/allthemalware/vhs-phys/blob/main/docs/MEASUREMENTS_WANTED.md).

## Machines and the telephone line

| Quantity | Value used | Where | Measurement that would settle it | What it changes |
| --- | --- | --- | --- | --- |
| Formulations' remanent coercivity, remanence and switching-field distribution | Type I 28 kA/m, 0.15 T, 0.35; Type II 52 kA/m, 0.16 T, 0.30; Type IV 88 kA/m, 0.30 T, 0.30 | `FORMULATIONS` in `src/machines/format.rs` (`docs/TAYP.md`) | Vibrating-sample magnetometer loops of named cassette tapes (TDK D, SA, MA or equivalents): Hr, Mr, SFD | Headroom (3 % distortion level), bias behaviour, the effect of the wrong tape-type switch |
| Coating thickness per format and formulation | cassette 5.0 / 4.0 / 3.5 um, microcassette 4 um, reel 12 / 10 / 8 um | `coating_um` in `src/machines/format.rs` | Cross-sections or data-sheet coating thicknesses of the same tapes | Thickness loss, headroom, particulate noise |
| Heads: gaps, spacing, wear and clog | cassette 1.2 / 1.2 / 0.2 um, microcassette 1.5 / 1.5 / 0.3 um, reel 5.0 / 2.0 / 0.1 um; wear +0.3 um and +40 % gap, clog +0.7 um | `FormatSpec` in `src/machines/format.rs`; `WEAR_SPACING_UM`, `WEAR_GAP`, `CLOG_SPACING_UM` in `src/machines/deck.rs` | Gap lengths of named heads (microscope), playback response of a new and a worn head against a calibration tape | High-frequency response, the effect of wear and dirt |
| Track layout | cassette L-R pitch 900 um; reel quarter-track 1.0 mm tracks, 3.4 mm pitch, half-track mono 2 mm; microcassette 1.0 mm | `FormatSpec` in `src/machines/format.rs` | The IEC track drawings (cassette, quarter-inch) and a microcassette's | Inter-channel delay from an azimuth error, dropouts per track, noise |
| Microcassette equalisation and reference flux | 3180 / 120 us, 200 nWb/m | `Format::Microcassette` in `src/machines/format.rs` | Service data of a dictation or answering machine (playback equalisation, record level) | The microcassette's tone and level |
| Alignment: overbias, record-equaliser and head-loss boost limits, playback amplifier bandwidth | 1.25 x the full-depth bias, 15 dB, 6 dB, 40 kHz | `OVERBIAS`, `REC_EQ_MAX_DB`, `HEAD_COMP_MAX_DB`, `PB_AMP_HZ` in `src/machines/deck.rs` | Alignment notes and record/playback response of a cassette and a reel deck (bias set point, record and playback equaliser schematics) | Bandwidth, the bias trim's effect |
| Long-wavelength sensitivity against bias | falls as 1 / bias past full depth (ideal recording-zone theory) | `drive` in `src/machines/deck.rs` | 1 kHz output against bias current around the optimum on a cassette deck | The bias trim's effect at low frequencies |
| Tape and head-amplifier noise | `TAPE_NOISE = 7.0e-7`, `AMP_NOISE = 6.0e-7` (per sqrt(Hz), set to about 48 dB unweighted below Dolby level for Type I), modulation noise 2.0e-3 | `src/machines/deck.rs` | Unweighted and A-weighted noise of a cassette deck on Type I, II and IV tape with no signal and with a tone (modulation noise) | Hiss of every format |
| Tape ageing | remanence -15 %, noise +50 % at the full ageing figure | `AGE_REMANENCE_LOSS`, `AGE_NOISE` in `src/machines/deck.rs` | Output and noise of the same cassettes when new and after decades | Old tapes |
| Transport | capstan 2.4 / 1.5 / 10 mm, roller 12 / 8 / 30 mm; rms speed error new / worn: cassette 0.06 / 0.4 %, microcassette 0.2 / 0.8 %, reel 0.04 / 0.2 % and 0.08 / 0.3 %; variance shares, motor 0.7 Hz, drift 0.2-0.5 Hz, scrape 20-200 Hz, slip 0.5 % | `FormatSpec` in `src/machines/format.rs`; `src/machines/transport.rs` | Wow and flutter (DIN, weighted and unweighted) and its spectrum on named decks, new and worn | Wow and flutter |
| Dolby B side chain | corner 4 kHz, threshold 6e-3, slope 3, attack 1 ms, release 60 ms | `src/machines/dolby.rs` | Encode response of a Dolby B chip (e.g. NE645) at -40 to 0 dB re Dolby level, and its time constants | Noise reduction, mistracking |
| Automatic record level | threshold 0.178, 8:1, 5 ms / 1.5 s | `ALC` in `src/machines/deck.rs` | Level control of a dictation or answering machine: static curve and time constants | Pumping of portables and answering machines |
| Telephone handset, line transformer, loading coil resistance, line noise and hum | P.48-like 300-3400 Hz with a rising slope, 150 Hz, 9 ohm, -65 and -55 dBm0 | `src/machines/phone.rs` | IRS send response, an answering machine's line input response, noise and hum at a subscriber's line | The telephone sound |

## Index by file

- `src/machines/format.rs`: formulations (coercivity, remanence, SFD, noise), coating thicknesses, heads, track layout, microcassette standards, transport diameters and wow figures.
- `src/machines/deck.rs`: alignment (overbias, equaliser limits, amplifier bandwidth), head wear and clog, tape and amplifier noise, modulation noise, ageing, level control.
- `src/machines/transport.rs`: transport variance shares, motor, drift and scrape frequencies, slip.
- `src/machines/dolby.rs`: Dolby B side-chain corner, threshold, slope and time constants.
- `src/machines/phone.rs`: telephone handset response, line transformer, loading coil resistance, line noise and hum.
