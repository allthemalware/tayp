# Tayp: how it works

Tayp is a CLAP audio effect of tape machines as physical models. It plays the host's audio
through:

* the sound path of the VHS model with the picture left out: the linear track (mono or stereo) or
  the Hi-Fi tracks, and what reaches the sound from outside the deck (phones, an AM station,
  ground loops, stray fields, magnets, dimmers), from vhs-phys's `audio::AudioProcessor` exactly as on the
  command line ([`docs/AUDIO.md`](https://github.com/allthemalware/vhs-phys/blob/main/docs/AUDIO.md));
* longitudinal recorders, `machines`: compact cassette (Type I, II and IV tape, Dolby B),
  microcassette, and quarter-inch open reel at 19 and 9.5 cm/s;
* the telephone line in front of an answering machine, through an analog or a digital exchange;
* dubs: up to five generations of a machine, and a final copy onto another machine.

Nothing is painted on: every effect comes from the physics of the machine, where it happens in
the signal path. The models of the machines are described below; `src/` is the plugin.

## The editor

A window in the style of the VHS-Phys schematic (`src/gui`): the signal chain as blocks
(line in, telephone line, machine, final copy, line out) with a drawing of each machine, the
machine's own blocks below (tape, record amplifier, heads, transport, playback amplifier, power; or
the VHS deck's), a page for the room around the VHS deck and a preset browser. Settings are dotted
lines with a bar: hover a line, drag to set (shift: fine), wheel to step, double click for the
preset's value; a value that differs from the preset is amber with a tick at the preset's value.
The meters show the input and output peaks against the reference level. The response curve and
the figures (gain at 1 kHz, upper -3 dB point, 3 % third-harmonic level, noise) are measured on a
copy of the machine on a thread of their own whenever a setting changes. What is changed in the
editor reaches the host as gestures and values, so it can be automated. The window is drawn in
software (`baseview`, `tiny-skia`, `fontdue` with DejaVu Sans Mono, `softbuffer`), X11 on Linux,
Win32 and Cocoa elsewhere; it has a fixed size.

## The signal path

`[telephone line] -> machine x generations -> [final copy]`. Stereo runs between the stages; a
mono stage (the mono linear track, a microcassette, the telephone line) records the sum of the two
channels at half level, as a mono machine's line input takes a stereo source, and plays it on
both. Each stage plays the programme behind the latency of the stages before it, as
the vhs-phys command line's `--generations` does, so every stage meets its tape at the same programme time.

## Parameters

A parameter's CLAP id is its place in `params::SPECS`; the list only grows at the end, so saved
projects and automation keep their meaning. Everything can be automated except what sets the
latency (the machine, the number of generations, the telephone line and the final copy): changing
one of those asks the host to restart the plugin.

| Group | Parameters |
| --- | --- |
| Preset | the preset selector (choosing one sets the parameters it covers and reports them to the host) |
| Machine | the machine (VHS, compact cassette, microcassette, reel 19 cm/s, reel 9.5 cm/s, no tape), the final copy (nothing or one of the machines) |
| Deck | standard (NTSC 525/60 or PAL 625/50), audio track (linear mono, linear stereo, Hi-Fi stereo; a cassette or reel plays mono or stereo), generations (1 to 5), tape follows the timeline |
| Levels | record level, output level (-24 to +12 dB); the reference flux is recorded by a -18 dBFS input |
| Tape | tape (which tape: the seed of its defects, wear and transport), VHS speed (SP, LP, EP; PAL has no EP, so a PAL deck set to it runs at LP), age, storage, quality, times played, stretch, position on the tape |
| Cassette and reel | tape type (I, II, IV), the tape-type switch it was recorded at, playback equalisation (as recorded, 120 us, 70 us), bias trim, head azimuth error, Dolby B on recording and on playback, automatic record level, transport wear |
| Playback deck | head wear, head clog, drum wear (the Hi-Fi heads' wander), deck age, temperature, storage humidity, switch-mode supply, tracking error and slope (the Hi-Fi heads), back tension |
| Recording deck | age, temperature (the VHS recorder's bias drift) |
| Telephone line | none, analog or digital exchange; length of each subscriber loop; loading coils |
| Room | mains (the standard's, 50 or 60 Hz) and how far off nominal, mains sag; for the VHS deck also a phone, an AM station, a ground loop to the TV, a stray field at the audio head, a dimmer, a magnet near the heads, shielding, approach time |

## Presets

128 factory presets (`src/presets.rs`), offered through CLAP preset discovery for hosts that browse
presets and through the preset selector parameter for those that do not. A preset sets every
parameter except the levels, the timeline switch and the choice of tape. The VHS presets named
after the command line's (`Studio Master SP`, `Worn Family Tape`, `Ruined`, ...) build exactly its
`pristine`, `good`, `worn`, `bad`, `ruined`, `dry-caps`, `dirty-heads`, `stretched`, `humid-attic`,
`ground-loop`, `magnet-head`, `dimmer` and `am-station` (a test compares every field of `Params`).
What a Hi-Fi preset does with the tracking depends on the tape (the `Tape` parameter draws its
wander).

## The longitudinal machines

One deck model (`machines/deck.rs`) plays every format; the format sets the speed, the track widths and
their layout, the standard equalisation and reference flux, the heads and the transport
(`machines/format.rs`). The chain, per channel:

1. **Record amplifier.** An optional automatic level control (portables, dictation and answering
   machines), the Dolby B encoder, and the record equaliser: the standard's flux characteristic
   (falling 6 dB per octave above `1 / (2 pi tau)`, with the 3180 us bass turnover where the format
   has one) and the boost that brings the aligned tape's losses to it, limited to 15 dB.
2. **Recording.** The head's field follows Karlqvist's expression. With AC bias a particle is
   recorded where the decaying bias field falls through its coercivity, so the signal field there
   is the coercivity times the signal-to-bias ratio at every depth: the remanence is one memoryless
   function of the record current, the anhysteretic curve of aligned uniaxial particles
   (`Br tanh`), for every layer of the coating. The coating is divided into eight layers; for each
   the bias field decides whether it is recorded (the switching-field distribution spreads the
   edge), where (a delay) and how sharply (the field gradient against the switching-field spread
   smears it) (`machines/physics.rs`).
3. **Transport.** A variable delay of the record pass and of the playback pass: the capstan and the
   pinch roller each once per turn, the motor's speed control, a slow drift and the scrape flutter,
   with the tape slipping slightly against the capstan so the two passes beat rather than keep a
   fixed phase. An azimuth error delays one track against the other by `pitch tan(a) / v`.
4. **Playback.** Each layer read through its distance from the head (`exp(-k d)`, Wallace), the
   gap loss `sin(k g / 2) / (k g / 2)` and the azimuth loss across the track width; the playback
   amplifier's head-loss compensation (up to 6 dB) and its equaliser `(1 + s tau)`, the 3180 us
   bass turnover, and the Dolby B decoder.
5. **Noise, dropouts and hum.** Particulate noise of the whole coating read through the playback
   losses (its density falls with track width and speed), the head amplifier's noise (its share
   grows as the head's output falls with speed and width), modulation noise, dropouts from debris
   and voids on the track's band (drawn as the VHS tape draws them), and supply hum from the same
   supply model as the VHS deck.

The deck is aligned as a technician would align it: for one tape type (the tape-type switch) on new
heads, with the bias 25 % above the one that just reaches the back of the coating, a record level
that puts the reference flux on tape for a -18 dBFS input, and a record equaliser that makes the
response flat up to the limit of its boost. Another tape type, worn or dirty heads, an azimuth
error, a bias trim or the playback equaliser set for another tape then change the sound through
the physics, not through a rule.

**Dolby B** (`machines/dolby.rs`) is the circuit's principle: a side chain, a first-order high-pass
whose corner slides up as its own rectified level rises, added on recording and subtracted in a
feedback loop on playback. It undoes itself only when the decoder sees the levels the encoder saw.

**The telephone line** (`machines/phone.rs`): the caller's handset (a band-pass of the telephone band,
approximating the ITU-T P.48 send response), two subscriber loops of 0.4 mm pair as transmission
lines (274 ohm, 0.6 mH and 50 nF per km), optionally loaded with 88 mH coils every 1.83 km,
600 ohm terminations, and the answering machine's line transformer. A digital exchange samples the
first loop's signal at 8 kHz through the codec's band-limiting filter and codes it with 8-bit
mu-law; the sampling instants are `n / 8000` s of programme time, so the result is a pure function
of the absolute sample index.

### Measured (48 kHz, `tests/machines.rs`)

| Quantity | Value |
| --- | --- |
| Response at -20 dB re reference flux, re 1 kHz | cassette Type I: -1.6 dB at 31.5 Hz, -1.4 at 10 kHz, -3.1 at 16 kHz; reel 19 cm/s within 1.5 dB to 20 kHz; reel 9.5 cm/s -2.7 dB at 20 kHz; microcassette -3 dB near 7 kHz |
| 3 % third harmonic at 315 Hz, above the reference flux | cassette Type I +3.5 dB, Type II +3.0, Type IV +7.0; microcassette +1.5; reel +9.5 to +10 (its thick coating) |
| Hiss below the reference flux, unweighted 20 Hz to 20 kHz | cassette Type I 48 dB, Type II and IV 53; with Dolby B about 10 dB more; microcassette 35; reel 9.5 cm/s 59, 19 cm/s 67 |
| Type II tape played at 120 us | +4.5 dB at 10 kHz (the ratio of the two networks) |
| Bias 3 dB low / high (cassette Type I) | 1 kHz +1.7 / -3.0 dB, 10 kHz +4.2 / -4.9 dB; more / less distortion |
| Azimuth error of 10 arcmin | stereo cassette track (0.6 mm): the `sin z / z` loss at 10 kHz within 1 dB, channels 55 us apart; full-width mono track: -20 dB at 10 kHz |
| Dolby B encoder, lift at 1 / 4 / 10 kHz | -40 dB: 1.8 / 7.4 / 9.5 dB; -20 dB: 1.3 / 3.6 / 4.9 dB; at the reference: 0.1 / 0.1 / 0.5 dB; encoder and decoder together within 0.5 dB |
| Speed error | the format's rms figure within -30 / +20 % (from a 3 kHz tone's phase, averaged over tapes) |
| Telephone line | two 2 km loops: -6.7 dB at 1 kHz; loaded: flat to the coils' cutoff (3.55 kHz) and more than 25 dB down at 4.5 kHz; digital: more than 50 dB down above 4 kHz; mu-law signal to noise about 35 dB at -20 dBm0 |
| Speed of a stereo cassette deck | about 100 times real time on one thread |

Every random or time-dependent quantity is a function of the absolute sample index, so any split of
the stream gives the same output bit for bit, and nothing is allocated while the machines run
(`tests/machines_no_alloc.rs`).

## The tape on the timeline

With "Tape follows the timeline" on (the default) and the host playing, programme sample `k` is
the host's song position in samples, so a given bar always meets the same stretch of the same tape:
playback, a bounce and the command line give the same sound (live, bar the dropout described under
"Realtime"). Tests play VHS presets (mono, stereo, Hi-Fi, three generations) through the plugin as
an offline render, in blocks of 1 to 256 frames, and compare them with the command line's
processors bit for bit, and a telephone line, microcassette and cassette copy with
the machines run on their own. Positions within 3 samples of where the tape would be are taken as
the same place (timelines converted from beats can be a sample off).

When the host jumps (a seek, a loop), the machines are primed with the input that came just before,
at the new place, for as long as the path's latency and 5 ms more (at least 15 ms): the delay lines
are full and the filters running where the output starts, so the sound carries on without a gap.
When the transport is stopped or the switch is off, the tape runs on from where it was.

## Changing settings while playing

A change to anything but the levels, the timeline switch or the preset selector needs new machines.
A worker thread builds them 25 ms after the last change (at least every 120 ms while automation
keeps moving), fills their Hi-Fi fields, primes them with the last stretch of input the audio thread
left for it (a ring of the recent input, times the record level, with its programme positions), and
hands them over. The audio thread runs them through the few blocks played since and crossfades over
30 ms; where the programme jumped in the meantime it primes them itself, as on a jump. The levels
ramp over one block. The worker keeps the Hi-Fi fields of the newest machines only, so where the old
ones miss theirs before the crossfade is over (a jump in the middle of a change) the new ones take
over at once. With the host's render mode set to offline, the machines are built and primed
on the audio thread at the block where the setting changes, so a bounce with automation is the same
every time.

## Loops

When the host reports where its loop ends, a spare copy of the machines is fed, during the last
stretch of each pass (the prime's length), the input the jump back would prime the machines with,
at the place before the loop start. At the jump the spare takes over and the old machines become
the next spare, so the block of the jump costs what any other block does. Any split of the stream
gives the same output, so this is bit for bit what priming at the jump gives (a test compares both
on a cassette, a digital answering machine and two generations of Hi-Fi), as long as the record
level is not automated across the loop end. The worker keeps the spare's Hi-Fi fields around the
loop start, after the playing machines'. A loop shorter than the prime, new machines fading in,
missing fields or a jump that does not leave from the loop end fall back to priming at the jump.

## Realtime

The audio thread allocates and frees nothing: buffers are sized when the plugin is activated, old
machines and spent Hi-Fi fields go back to the worker to be dropped there (`tests/no_alloc.rs`
counts the audio thread's allocations on a Hi-Fi path with two generations, a digital answering
machine and a reel copied to cassette, over loop wraps taken by the spare and a change of setting).

The Hi-Fi carrier level of a field needs the tape's roughness walk along the whole track, about
1 ms of work, once per field per generation. The worker computes the fields half a second ahead of
the playhead, of the loop start and of the place the stopped transport is parked at. A jump during
playback to a place the worker has not prepared, or a machine too busy to run the worker in time,
would mean computing the switching window on the audio thread (about 35 ms per Hi-Fi generation).
The plugin does not: the blocks are a dropout, silence, until the worker has the fields (tens of
milliseconds), and the decks are primed again then. An offline render computes them on the audio
thread, so a bounce is exact. `tests/no_alloc.rs` covers the jump.

`cargo run --release --example bench` plays each path through the engine at real pace on one
thread at 48 kHz, round a 3 s loop whose end the host reports, with one change of setting, and
times the audio thread's CPU time per block as a share of the block's duration. On a laptop
processor of 2017 (Core i5-7440HQ), before the spare and the worker's priming (and the other
savings: an AVX dot product for the FIRs, the Dolby side chain without `powf` and `tan`, hum from
phasors, dropout filters only where debris is) and after; the last two columns are a jump the
plugin could not foresee (a click on the timeline, or the loop of a host that does not report its
end), which primes the machines in its block:

| Path | Latency | 64 frames: mean | 64: loop wrap | 64: change | 256: loop wrap | 256: change | 256: other jump | 512: other jump |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| VHS linear, 1 generation | 2.0 ms | 7 % / 8 % | 79 % / 9 % | 83 % / 20 % | 23 % / 6 % | 30 % / 13 % | 25 % | 14 % |
| VHS Hi-Fi, 1 generation | 2.0 ms | 11 % / 12 % | 78 % / 11 % | 35 % / 35 % | 21 % / 12 % | 12 % / 12 % | 11 % | 11 % |
| VHS linear, 5 generations | 10 ms | 32 % / 33 % | 372 % / 37 % | 317 % / 143 % | 113 % / 31 % | 83 % / 39 % | 88 % | 76 % |
| Cassette ("Mixtape, 1991") | 7 ms | 13 % / 9 % | 164 % / 11 % | 180 % / 22 % | 50 % / 9 % | 65 % / 21 % | 31 % | 21 % |
| Microcassette dictation | 12 ms | 5 % / 4 % | 22 % / 2 % | 69 % / 14 % | 18 % / 3 % | 23 % / 7 % | 13 % | 7 % |
| VHS Hi-Fi copied to cassette | 9 ms | 17 % / 15 % | 234 % / 21 % | 103 % / 32 % | 33 % / 8 % | 28 % / 10 % | 29 % | 35 % |
| Reel copied to cassette | 12 ms | 14 % / 9 % | 212 % / 11 % | 237 % / 24 % | 65 % / 10 % | 79 % / 13 % | 12 % | 7 % |
| Digital answering machine | 25 ms | 16 % / 13 % | 396 % / 13 % | 153 % / 23 % | 158 % / 17 % | 50 % / 13 % | 120 % | 50 % |
| Cassette, 3 generations, Dolby B | 21 ms | 28 % / 20 % | 541 % / 19 % | 564 % / 52 % | 118 % / 14 % | 78 % / 21 % | 156 % | 69 % |

A change still runs both sets of machines for the 30 ms of the crossfade. Loops and changes of
setting stay within the block with 64-frame buffers on such a machine, but for a change on five
generations of VHS; with 256 frames everything does, except a jump elsewhere on three generations of
cassette or the digital answering machine, which needs 512.

The output follows the host's sample rate: the VHS hiss keeps its spectral density and its
spacing-loss filters their range and length in time at any rate (vhs-phys's `tests/audio_stream.rs` compares
44.1, 48, 96 and 192 kHz); the longitudinal machines' filters are designed for the rate they run at.

## Limits

* The editor has been used in Bitwig on Linux. Its pages are also drawn off screen for the tests
  and for the pictures in the README; nothing has been tried on macOS or Windows.
* The VHS Hi-Fi tracks are the carrier level model of vhs-phys's `docs/AUDIO.md`: the FM carriers, the 2:1
  compander and the deck's 20 kHz output filter are not modelled.
* The recording-zone model makes the long-wavelength sensitivity fall as one over the bias once the
  whole coating is recorded (-3 dB at 1 kHz for 3 dB more bias); real tapes fall more slowly there.
* Dolby B is the sliding-band principle with fitted constants, not the published circuit values;
  Dolby C, dbx and the cassette's high-speed dubbing are not modelled.
* The telephone handset and line transformer are band-pass approximations; the codec's mu-law is
  the continuous curve with 8-bit steps, not G.711's segments; echo, sidetone and line crosstalk
  are not modelled.
* Print-through, the erase head's residue and reel-driven transports are not modelled; a final copy
  is made onto a new tape of the format's ordinary type on a machine as worn as the main one.
* The outside-world sources (phone, radio, ground loop, stray field, dimmer, magnet) act on the VHS
  deck only.
* The VHS stray-field coupling (`head_emf_v_per_ut_hz`, `audio_head_ref_v`) has no shield around the
  audio head: 15 uT reads about -5 dBFS. The presets use 0.2 to 1.2 uT.
* Constants without a measurement behind them are marked `[est]` in the code and listed in
  `docs/MEASUREMENTS_WANTED.md`.
