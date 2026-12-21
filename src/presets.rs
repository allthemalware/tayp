//! Factory presets: tapes, decks and rooms, each described by the same physical settings as
//! the parameters. A preset is a list of layers applied in order over the defaults; the base
//! layers `PRISTINE` .. `RUINED` are the command line's presets of the same names.
//!
//! A preset sets every parameter except the levels, the timeline switch and the choice of tape
//! (`Settings::set_by_preset`), which stay as the person left them.
//!
//! Projects save a preset by its place in the list and hosts load it by its name, so the list only
//! grows at the end and a name does not change (`tests/compatibility.rs`).

use crate::params::*;

pub struct Preset {
    pub name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    layers: &'static [&'static [(usize, f64)]],
}

type Layer = &'static [(usize, f64)];

// ---- base conditions (as `Condition::preset`) ----
const PRISTINE: Layer = &[(TAPE_QUALITY, 1.0), (TAPE_PASSES, 3.0)];
const GOOD: Layer = &[(TAPE_AGE, 8.0), (TAPE_QUALITY, 0.7), (TAPE_PASSES, 4.0), (DECK_AGE, 10.0), (HEAD_WEAR, 0.15), (REC_DECK_AGE, 8.0)];
const WORN: Layer = &[
    (TAPE_AGE, 25.0), (TAPE_STORAGE, 0.5), (TAPE_QUALITY, 0.5), (TAPE_PASSES, 6.0), (TAPE_STRETCH, 0.2), (HEAD_WEAR, 0.4), (HEAD_CLOG, 0.15),
    (DRUM_WEAR, 0.3), (DECK_AGE, 28.0), (DECK_TEMP, 60.0), (DECK_HUMIDITY, 0.5), (TRACKING_ERROR, 6.0), (REC_DECK_AGE, 25.0),
];
const BAD: Layer = &[
    (TAPE_AGE, 32.0), (TAPE_STORAGE, 0.75), (TAPE_QUALITY, 0.35), (TAPE_PASSES, 3.0), (TAPE_STRETCH, 0.4), (HEAD_WEAR, 0.5), (HEAD_CLOG, 0.3),
    (DRUM_WEAR, 0.5), (DECK_AGE, 34.0), (DECK_TEMP, 66.0), (DECK_HUMIDITY, 0.7), (MAINS_SAG, 0.05), (TRACKING_ERROR, 7.0), (TENSION, -0.4), (REC_DECK_AGE, 32.0),
    (REC_DECK_TEMP, 62.0),
];
const RUINED: Layer = &[
    (TAPE_AGE, 40.0), (TAPE_STORAGE, 1.0), (TAPE_QUALITY, 0.2), (TAPE_PASSES, 1.0), (TAPE_STRETCH, 0.8), (HEAD_WEAR, 0.9), (HEAD_CLOG, 0.7),
    (DRUM_WEAR, 0.8), (DECK_AGE, 40.0), (DECK_TEMP, 72.0), (DECK_HUMIDITY, 0.9), (MAINS_SAG, 0.1), (TRACKING_ERROR, 22.0), (TENSION, -0.7), (REC_DECK_AGE, 40.0),
    (REC_DECK_TEMP, 68.0),
];

// ---- switches ----
const LP: Layer = &[(TAPE_SPEED, 1.0)];
const EP: Layer = &[(TAPE_SPEED, 2.0)];
const STEREO: Layer = &[(TRACK, TRACK_STEREO as f64)];
const HIFI: Layer = &[(TRACK, TRACK_HIFI as f64)];
const PAL: Layer = &[(STANDARD, STANDARD_PAL as f64)];
const GEN2: Layer = &[(GENERATIONS, 2.0)];
const GEN3: Layer = &[(GENERATIONS, 3.0)];
const GEN4: Layer = &[(GENERATIONS, 4.0)];
const GEN5: Layer = &[(GENERATIONS, 5.0)];

// ---- Tayp machines ----
const CASS: Layer = &[(FORMAT, 1.0), (TRACK, TRACK_STEREO as f64)];
const CASS_MONO: Layer = &[(FORMAT, 1.0), (TRACK, TRACK_MONO as f64)];
const MICRO: Layer = &[(FORMAT, 2.0)];
const REEL19: Layer = &[(FORMAT, 3.0), (TRACK, TRACK_STEREO as f64)];
const REEL95: Layer = &[(FORMAT, 4.0), (TRACK, TRACK_STEREO as f64)];
const NO_TAPE: Layer = &[(FORMAT, FORMAT_NONE as f64)];
const CHROME: Layer = &[(FORMULATION, 1.0)];
const METAL: Layer = &[(FORMULATION, 2.0)];
const DOLBY: Layer = &[(DOLBY_RECORD, 1.0), (DOLBY_PLAYBACK, 1.0)];
const AUTO: Layer = &[(AUTO_LEVEL, 1.0)];
const ANALOG_LINE: Layer = &[(PHONE_LINE, 1.0)];
const DIGITAL_LINE: Layer = &[(PHONE_LINE, 2.0)];

const fn p(name: &'static str, category: &'static str, description: &'static str, layers: &'static [Layer]) -> Preset {
    Preset { name, category, description, layers }
}

const REFERENCE: &str = "Reference";
const SPEED: &str = "Tape speed";
const HIFI_C: &str = "Hi-Fi";
const DUBS: &str = "Dubs";
const STORAGE: &str = "Storage";
const FAULTS: &str = "Deck faults";
const ROOM: &str = "Room";
const REGION: &str = "PAL and mains";
const STORIES: &str = "Stories";
const CASSETTE: &str = "Cassette";
const ANSWERING: &str = "Microcassette and answering machines";
const REEL: &str = "Open reel";
const CROSS: &str = "Between formats";

pub const COUNT: usize = 128;

pub static PRESETS: [Preset; COUNT] = [
    // ---------------------------------------------------------------- reference
    p("Studio Master SP", REFERENCE, "New premium tape played three times on a new deck in a quiet room: the cleanest the linear track gets, about 8 kHz wide with 43 dB of signal to noise.", &[PRISTINE]),
    p("Studio Master SP Stereo", REFERENCE, "The same on a stereo linear deck: two 350 um tracks at the tape edge instead of one 1 mm track, so the channels meet different dropouts.", &[PRISTINE, STEREO]),
    p("Hi-Fi Master", REFERENCE, "New premium tape on the rotating Hi-Fi heads: full bandwidth, the capstan's wow mostly removed by the drum servo, and the faint head-switch buzz at the field rate.", &[PRISTINE, HIFI]),
    p("New Tape, Ten-Year-Old Deck", REFERENCE, "An ordinary new tape recorded and played on decks with ten years of service: a little more hiss and wow than new ones.", &[&[(DECK_AGE, 10.0), (REC_DECK_AGE, 10.0)]]),
    p("Good Home Recording", REFERENCE, "Eight years old, a mid-grade tape played a few times on a ten-year-old deck.", &[GOOD]),
    p("Worn Family Tape", REFERENCE, "Twenty-five years in a cupboard, a cheap tape on a deck as old: wow, dull highs, hiss and the odd dropout.", &[WORN]),
    p("Thrift Store Find", REFERENCE, "Thirty-two years, poor storage, a stretched tape and a tired deck with low back tension and drying capacitors.", &[BAD]),
    p("Ruined", REFERENCE, "Forty years in a hot attic, played on a worn-out deck with clogged heads: little treble left, heavy wow and hum.", &[RUINED]),
    // ---------------------------------------------------------------- tape speed
    p("LP Fresh", SPEED, "Half speed, 16.7 mm/s: the playback corner falls to about 5 kHz and the head's lower output lets the hiss up.", &[LP]),
    p("EP Fresh", SPEED, "A third of the speed, 11.1 mm/s: about 3.5 kHz of bandwidth and nearly twice the hiss of SP.", &[EP]),
    p("LP Good", SPEED, "A home recording at LP on a mid-grade tape.", &[GOOD, LP]),
    p("EP Good", SPEED, "Six hours on one tape: a home recording at EP.", &[GOOD, EP]),
    p("LP Worn", SPEED, "The worn family tape, recorded at LP.", &[WORN, LP]),
    p("EP Worn", SPEED, "The worn family tape at EP: dropouts reach further into the band at the slow speed.", &[WORN, EP]),
    p("EP Bad", SPEED, "A neglected EP tape on a tired deck.", &[BAD, EP]),
    p("EP Cheap Tape", SPEED, "A budget tape recorded at EP five years ago and played twice: loose debris and the first signs of age.", &[EP, &[(TAPE_QUALITY, 0.1), (TAPE_PASSES, 2.0), (TAPE_AGE, 5.0), (TAPE_STORAGE, 0.3)]]),
    p("LP Stereo", SPEED, "A stereo linear deck at LP: two narrow tracks at half speed.", &[GOOD, LP, STEREO]),
    p("SP Worn Stereo", SPEED, "The worn family tape on a stereo linear deck.", &[WORN, STEREO]),
    // ---------------------------------------------------------------- hi-fi
    p("Hi-Fi Good", HIFI_C, "A Hi-Fi home recording, eight years old.", &[GOOD, HIFI]),
    p("Hi-Fi Worn", HIFI_C, "The worn family tape on a Hi-Fi deck: the head stays on its track and the carrier holds.", &[WORN, HIFI]),
    p("Hi-Fi Dropping Out", HIFI_C, "A stretched tape on a worn drum: the heads are off their tracks most of the time, so the deck plays the linear track and gets back to Hi-Fi only for moments.", &[BAD, HIFI]),
    p("Hi-Fi Lost To Linear", HIFI_C, "So far off track that the carrier is lost on most fields and the deck plays the linear track.", &[RUINED, HIFI]),
    p("Hi-Fi Tracking Off", HIFI_C, "The tracking control 15 um off, at the edge of the carrier's limit: every few seconds the deck drops to the linear track and comes back half a second later.", &[PRISTINE, HIFI, &[(TRACKING_ERROR, 15.0)]]),
    p("Hi-Fi Mistracked", HIFI_C, "A small offset and a slope across each track: the head leaves its track near the end of the field, and the deck switches between Hi-Fi and the linear track about once a second.", &[PRISTINE, HIFI, &[(TRACKING_ERROR, 4.0), (TRACKING_SLOPE, 32.0)]]),
    p("Hi-Fi Stretched Tape", HIFI_C, "A stretched tape at low back tension bows the tracks away from the heads: long stretches on the linear track with brief returns to Hi-Fi.", &[HIFI, &[(TAPE_STRETCH, 0.8), (TENSION, -0.5)]]),
    p("Hi-Fi LP", HIFI_C, "Hi-Fi at LP: the tracks are half as wide, so the same offset in micrometres is twice the share of a track.", &[GOOD, HIFI, LP]),
    p("Hi-Fi EP Worn", HIFI_C, "A worn EP tape on a Hi-Fi deck: the narrow tracks leave no room for the worn drum's wander, so the deck plays the linear track.", &[WORN, HIFI, EP]),
    p("Hi-Fi Rental Copy", HIFI_C, "A Hi-Fi rental played sixty times: debris washed off, the tape stretched and the heads worn.", &[HIFI, &[(TAPE_AGE, 15.0), (TAPE_QUALITY, 0.5), (TAPE_PASSES, 60.0), (TAPE_STRETCH, 0.3), (HEAD_WEAR, 0.3), (DECK_AGE, 12.0)]]),
    p("Hi-Fi Tired Deck", HIFI_C, "A Hi-Fi deck at thirty years, hot inside, with worn heads and a worn drum that lets the heads wander.", &[HIFI, &[(DECK_AGE, 30.0), (DECK_TEMP, 65.0), (HEAD_WEAR, 0.5), (DRUM_WEAR, 0.5), (TAPE_AGE, 10.0)]]),
    p("Hi-Fi Tight Tension", HIFI_C, "Back tension too high: the tape scrapes past the heads.", &[GOOD, HIFI, &[(TENSION, 0.7)]]),
    // ---------------------------------------------------------------- dubs
    p("Second Generation", DUBS, "A copy of a home recording, made on a second deck onto a second tape.", &[GOOD, GEN2]),
    p("Third Generation", DUBS, "A copy of a copy: the losses of three decks and three tapes in series.", &[GOOD, GEN3]),
    p("Fourth Generation Bootleg", DUBS, "A traded bootleg at LP, four tapes down.", &[GOOD, LP, GEN4, &[(TAPE_QUALITY, 0.5)]]),
    p("Fifth Generation Tape Trade", DUBS, "Five generations at LP: little treble and a stack of hiss and wow.", &[GOOD, LP, GEN5]),
    p("Clean Copy Chain", DUBS, "Three generations on new premium tape and new decks: the least that dubbing costs.", &[PRISTINE, GEN3]),
    p("EP Dub Of A Dub", DUBS, "Three generations at EP on cheap tape.", &[EP, GEN3, &[(TAPE_QUALITY, 0.4)]]),
    p("Hi-Fi Dub", DUBS, "A Hi-Fi copy of a Hi-Fi recording.", &[GOOD, HIFI, GEN2]),
    p("Hi-Fi Third Generation", DUBS, "Three Hi-Fi generations: each adds its own buzz and noise.", &[GOOD, HIFI, GEN3]),
    p("Worn Copy", DUBS, "A copy of the worn family tape, onto a tape and deck as worn.", &[WORN, GEN2]),
    p("Stereo Dub", DUBS, "A copy between two stereo linear decks.", &[GOOD, STEREO, GEN2]),
    // ---------------------------------------------------------------- storage
    p("Humid Attic", STORAGE, "Thirty years in a hot, humid attic, played on a deck stored there too.", &[&[(TAPE_AGE, 30.0), (TAPE_STORAGE, 1.0), (DECK_HUMIDITY, 0.9)]]),
    p("Hot Garage", STORAGE, "Twenty summers in a garage, and a garage deck that runs hot.", &[&[(TAPE_AGE, 20.0), (TAPE_STORAGE, 0.9), (DECK_AGE, 25.0), (DECK_TEMP, 70.0)]]),
    p("Damp Basement", STORAGE, "A mid-grade tape and its deck, twenty-five years in a damp basement.", &[&[(TAPE_AGE, 25.0), (TAPE_STORAGE, 0.7), (TAPE_QUALITY, 0.5), (DECK_AGE, 25.0), (DECK_HUMIDITY, 1.0)]]),
    p("Climate-Controlled Archive", STORAGE, "Thirty-five years in an archive: a good tape on a cool dry shelf, played twice.", &[&[(TAPE_AGE, 35.0), (TAPE_STORAGE, 0.0), (TAPE_QUALITY, 0.9), (TAPE_PASSES, 2.0)]]),
    p("Shoebox Under The Bed", STORAGE, "Thirty years in a shoebox, played at every family visit.", &[&[(TAPE_AGE, 30.0), (TAPE_STORAGE, 0.3), (TAPE_QUALITY, 0.6), (TAPE_PASSES, 8.0)]]),
    p("Forgotten Since The Eighties", STORAGE, "Forty years untouched: the loose debris never played off.", &[&[(TAPE_AGE, 40.0), (TAPE_STORAGE, 0.5), (TAPE_QUALITY, 0.5), (TAPE_PASSES, 1.0)]]),
    p("Library Loan Tape", STORAGE, "Lent out eighty times: clean of debris, but stretched.", &[&[(TAPE_AGE, 25.0), (TAPE_QUALITY, 0.6), (TAPE_PASSES, 80.0), (TAPE_STRETCH, 0.35), (TENSION, -0.2)]]),
    p("Left In A Hot Car", STORAGE, "Three years old but baked on a dashboard: stretched and slack.", &[&[(TAPE_AGE, 3.0), (TAPE_STORAGE, 1.0), (TAPE_STRETCH, 0.5), (TENSION, -0.3)]]),
    // ---------------------------------------------------------------- deck faults
    p("Dry Capacitors", FAULTS, "A deck of thirty-eight years, hot inside, its filter capacitors dried out: the supply ripple reaches the sound as hum.", &[&[(DECK_AGE, 38.0), (DECK_TEMP, 68.0), (MAINS_SAG, 0.06)]]),
    p("Dry Caps, Hot Deck", FAULTS, "Forty-five years and 80 C inside: the regulator runs out of headroom on every ripple trough.", &[&[(DECK_AGE, 45.0), (DECK_TEMP, 80.0), (MAINS_SAG, 0.08)]]),
    p("Dirty Heads", FAULTS, "A film on the heads lifts the tape off them: the treble goes first.", &[&[(HEAD_WEAR, 0.3), (HEAD_CLOG, 0.8)]]),
    p("Clogged Head", FAULTS, "A heavy clog that holds the tape away from the head.", &[&[(HEAD_WEAR, 0.2), (HEAD_CLOG, 1.0)]]),
    p("Worn Heads", FAULTS, "Heads worn nearly through: more spacing and less output, so duller and noisier.", &[&[(HEAD_WEAR, 0.95)]]),
    p("Wow And Flutter", FAULTS, "An old transport in a damp room: a slow capstan drift and the scrape of a sticky tape path.", &[&[(DECK_AGE, 35.0), (DECK_HUMIDITY, 0.9), (TENSION, 0.6), (TAPE_STRETCH, 0.3)]]),
    p("Stretched", FAULTS, "A stretched tape at low back tension: the speed drifts as it passes.", &[&[(TAPE_STRETCH, 0.8), (TENSION, -0.5)]]),
    p("Heavy Wow", FAULTS, "A capstan motor at the end of its life and a badly stretched tape: the pitch drifts slowly, like a warped record.", &[&[(DECK_AGE, 50.0), (TAPE_STRETCH, 0.9)]]),
    p("Sticky Tape Path", FAULTS, "Damp guides and a dry capstan bearing: stick-slip flutter.", &[&[(DECK_AGE, 25.0), (DECK_HUMIDITY, 1.0)]]),
    p("Brownout", FAULTS, "The mains 15 % low on a twenty-year-old deck: the regulator drops out at each ripple trough.", &[&[(DECK_AGE, 20.0), (MAINS_SAG, 0.15)]]),
    p("Switch-Mode Supply", FAULTS, "A deck with a switch-mode supply: its ripple is far above the audio band, so even an old one adds no hum.", &[&[(PSU_SMPS, 1.0), (DECK_AGE, 30.0), (DECK_TEMP, 65.0)]]),
    p("Tired Recording Deck", FAULTS, "Recorded on a deck whose bias had drifted: even harmonics in everything on the tape.", &[&[(REC_DECK_AGE, 38.0), (REC_DECK_TEMP, 70.0)]]),
    p("Neglected Rental Deck", FAULTS, "Fifteen years behind a video shop counter: worn, dirty heads and a hot case.", &[&[(DECK_AGE, 15.0), (DECK_TEMP, 60.0), (HEAD_WEAR, 0.6), (HEAD_CLOG, 0.4), (DRUM_WEAR, 0.6)]]),
    p("Old Deck, New Tape", FAULTS, "A new premium tape on a deck forty years old.", &[PRISTINE, &[(DECK_AGE, 40.0), (DECK_TEMP, 62.0), (HEAD_WEAR, 0.6), (DRUM_WEAR, 0.6), (DECK_HUMIDITY, 0.5)]]),
    // ---------------------------------------------------------------- room
    p("Phone On The Deck", ROOM, "A GSM phone in a call, lying on the deck: the 217 Hz burst buzz.", &[PRISTINE, &[(PHONE_MODE, 1.0), (PHONE_DISTANCE, 8.0)]]),
    p("Phone Across The Room", ROOM, "The same call sixty centimetres away.", &[PRISTINE, &[(PHONE_MODE, 1.0), (PHONE_DISTANCE, 60.0)]]),
    p("GPRS Data Buzz", ROOM, "A phone sending data on two slots per frame: a heavier buzz.", &[PRISTINE, &[(PHONE_MODE, 2.0), (PHONE_DISTANCE, 15.0)]]),
    p("LTE Phone", ROOM, "An LTE phone uploading next to the deck: irregular 1 ms bursts.", &[PRISTINE, &[(PHONE_MODE, 3.0), (PHONE_DISTANCE, 10.0)]]),
    p("Phone Brought Closer", ROOM, "A phone in a call carried in over twenty seconds and put down on the deck.", &[PRISTINE, &[(PHONE_MODE, 1.0), (PHONE_DISTANCE, 8.0), (APPROACH, 20.0)]]),
    p("AM Station Nearby", ROOM, "A medium-wave station's field rectified in the audio stages: its programme faintly underneath.", &[PRISTINE, &[(AM_STATION, 1.0), (RADIO_FREQ, 0.9), (RADIO_FIELD, 6.0)]]),
    p("AM Tower Up The Road", ROOM, "A strong AM transmitter close by, and a poorly shielded case.", &[PRISTINE, &[(AM_STATION, 1.0), (RADIO_FREQ, 0.7), (RADIO_FIELD, 25.0), (SHIELDING, 5.0)]]),
    p("Ground Loop To The TV", ROOM, "300 mV between the grounds of the deck and the TV, on a loaded mains running a little slow.", &[PRISTINE, &[(GROUND_LOOP, 300.0), (MAINS_DEVIATION, -0.6)]]),
    p("Heavy Ground Loop", ROOM, "Almost a volt between the grounds: a loud hum.", &[PRISTINE, &[(GROUND_LOOP, 900.0)]]),
    p("Stray Field", ROOM, "A mains transformer near the audio head: its field induces a hum rich in mains harmonics in the head.", &[PRISTINE, &[(STRAY_FIELD, 0.6)]]),
    p("Deck On Top Of The TV", ROOM, "The deck sitting on the set: its transformer's field at the head and a ground loop through the cables.", &[GOOD, &[(STRAY_FIELD, 1.2), (GROUND_LOOP, 120.0)]]),
    p("Neodymium Near The Heads", ROOM, "A neodymium disc 4.5 cm from the heads: it saturates the head cores and partly erases the tape as it passes.", &[PRISTINE, &[(HEAD_MAGNET, 2.0), (HEAD_MAGNET_CM, 4.5)]]),
    p("Fridge Magnet On The Lid", ROOM, "A fridge magnet on the lid, 3 cm above the heads: weak, but close enough to pull the level down a few dB.", &[PRISTINE, &[(HEAD_MAGNET, 1.0), (HEAD_MAGNET_CM, 3.0)]]),
    p("Speaker Next To The Deck", ROOM, "A loudspeaker's ring magnet 15 cm from the heads.", &[PRISTINE, &[(HEAD_MAGNET, 3.0), (HEAD_MAGNET_CM, 15.0)]]),
    p("Magnet Slowly Brought In", ROOM, "A neodymium disc brought in from 20 cm to 5 cm from the heads over the first thirty seconds of the programme.", &[PRISTINE, &[(HEAD_MAGNET, 2.0), (HEAD_MAGNET_CM, 5.0), (APPROACH, 30.0)]]),
    p("Light Dimmer", ROOM, "A phase-cut dimmer on the same circuit: a buzz rich in harmonics.", &[PRISTINE, &[(DIMMER, 100.0)]]),
    p("Unshielded Cables", ROOM, "Cheap cables and an open case: an AM station and a ground loop both get in.", &[GOOD, &[(SHIELDING, 0.0), (AM_STATION, 1.0), (RADIO_FREQ, 0.9), (RADIO_FIELD, 4.0), (GROUND_LOOP, 120.0)]]),
    p("Busy Living Room", ROOM, "A phone on the sofa, the deck wired to the TV, a dimmer on the lights.", &[GOOD, &[(PHONE_MODE, 1.0), (PHONE_DISTANCE, 50.0), (GROUND_LOOP, 150.0), (DIMMER, 120.0), (STRAY_FIELD, 0.2)]]),
    // ---------------------------------------------------------------- PAL and mains
    p("PAL Home Recording", REGION, "A 625-line deck on 50 Hz mains: Hi-Fi carriers at 1.4 and 1.8 MHz, a 50 Hz head switch, and 100 Hz ripple.", &[GOOD, PAL]),
    p("PAL LP Worn", REGION, "A worn PAL tape at LP.", &[WORN, PAL, LP]),
    p("PAL Hi-Fi Worn", REGION, "A worn PAL Hi-Fi tape: the head-switch buzz at 50 Hz.", &[WORN, PAL, HIFI]),
    p("PAL Ground Loop", REGION, "A ground loop to the TV on 50 Hz mains.", &[PRISTINE, PAL, &[(GROUND_LOOP, 300.0)]]),
    p("NTSC Deck On 50 Hz Mains", REGION, "A 525-line deck run on 50 Hz mains: its old supply's ripple at 100 Hz.", &[&[(MAINS_FREQ, 1.0), (DECK_AGE, 36.0), (DECK_TEMP, 66.0)]]),
    // ---------------------------------------------------------------- stories
    p("Taped Off TV, 1988", STORIES, "A late film recorded at EP on a cheap tape, played a few times, then thirty-eight years in a cupboard.", &[EP, &[(TAPE_AGE, 38.0), (TAPE_QUALITY, 0.4), (TAPE_PASSES, 5.0), (TAPE_STORAGE, 0.4), (DECK_AGE, 35.0), (HEAD_WEAR, 0.4)]]),
    p("Aerobics Tape, Played To Death", STORIES, "Four hundred mornings: a stretched, slack tape on a worn deck.", &[&[(TAPE_AGE, 35.0), (TAPE_PASSES, 400.0), (TAPE_STRETCH, 0.7), (TENSION, -0.5), (HEAD_WEAR, 0.5), (DECK_AGE, 30.0)]]),
    p("Lost Media Find", STORIES, "A dub of a neglected EP tape, bought at an estate sale.", &[BAD, EP, GEN2]),
    // ---------------------------------------------------------------- cassette
    p("Cassette: Ferric", CASSETTE, "A ferric (Type I) cassette on a good deck: flat within a dB or two to 12 kHz, 3 % distortion about 3.5 dB above Dolby level, hiss about 48 dB below it.", &[CASS]),
    p("Cassette: Ferric With Dolby B", CASSETTE, "The same with Dolby B: about 10 dB less hiss in the top octaves.", &[CASS, DOLBY]),
    p("Cassette: Chrome With Dolby B", CASSETTE, "Type II at 70 us: about 5 dB less hiss than ferric before Dolby B takes off another 10.", &[CASS, CHROME, DOLBY]),
    p("Cassette: Metal", CASSETTE, "Type IV with Dolby B: twice the remanence of ferric, so about 3.5 dB more headroom before it saturates.", &[CASS, METAL, DOLBY]),
    p("Cassette: Dolby Tape Played Without Dolby", CASSETTE, "Recorded with Dolby B and played without it: the encoder's lift of the quiet high frequencies stays in.", &[CASS, &[(DOLBY_RECORD, 1.0)]]),
    p("Cassette: Dolby Mistracking", CASSETTE, "A Dolby B tape on a deck with worn heads and its azimuth off: the decoder sees duller treble than was recorded and pulls the quiet high frequencies down too far.", &[CASS, DOLBY, &[(AZIMUTH, 8.0), (HEAD_WEAR, 0.5)]]),
    p("Cassette: Chrome On The Ferric Setting", CASSETTE, "A chrome tape recorded with ferric bias and equalisation: under-biased for its coercivity, so less output, more treble and more distortion.", &[CASS, CHROME, &[(RECORDED_AS_TYPE, 1.0)]]),
    p("Cassette: Chrome Played At 120 us", CASSETTE, "A chrome tape played on the ferric setting: the playback equaliser lifts 10 kHz by 4.5 dB, and the hiss with it.", &[CASS, CHROME, &[(PLAYBACK_EQ, 1.0)]]),
    p("Cassette: Under-Biased", CASSETTE, "Bias 4 dB low: the bias reaches less of the coating and records nearer the gap, so brighter and louder, and more distorted.", &[CASS, &[(BIAS_TRIM, -4.0)]]),
    p("Cassette: Over-Biased", CASSETTE, "Bias 4 dB high: recorded further from the gap and more smeared, so duller and quieter.", &[CASS, &[(BIAS_TRIM, 4.0)]]),
    p("Cassette: Azimuth Off", CASSETTE, "The playback head tilted 12 arcmin: the treble falls and the two tracks arrive about 65 us apart, so the mono sum combs.", &[CASS, &[(AZIMUTH, 12.0)]]),
    p("Cassette: Car Stereo", CASSETTE, "A Dolby tape in a car player without Dolby: heads out of alignment and worn, a tired transport, a hot dashboard.", &[CASS, CHROME, &[(DOLBY_RECORD, 1.0), (AZIMUTH, 15.0), (TRANSPORT_WEAR, 0.6), (HEAD_WEAR, 0.5), (DECK_TEMP, 65.0), (DECK_AGE, 15.0)]]),
    p("Cassette: Walkman", CASSETTE, "A personal player ten years on: a wobbly transport and a head a little off.", &[CASS, &[(TRANSPORT_WEAR, 0.7), (AZIMUTH, 8.0), (HEAD_WEAR, 0.3), (DECK_AGE, 10.0)]]),
    p("Cassette: Boombox Recording", CASSETTE, "Recorded on a portable with automatic level on a budget tape: quiet passages pulled up, loud ones held down.", &[CASS, AUTO, &[(TRANSPORT_WEAR, 0.5), (TAPE_QUALITY, 0.4), (DECK_AGE, 12.0)]]),
    p("Cassette: Mixtape, 1991", CASSETTE, "Recorded with Dolby B in 1991, played thirty times, kept in a drawer.", &[CASS, DOLBY, &[(TAPE_AGE, 35.0), (TAPE_STORAGE, 0.4), (TAPE_PASSES, 30.0), (HEAD_WEAR, 0.3), (TRANSPORT_WEAR, 0.3)]]),
    p("Cassette: Chewed Tape", CASSETTE, "A tape the player once ate: stretched and creased, with debris on the head.", &[CASS, &[(TAPE_STRETCH, 0.9), (TAPE_QUALITY, 0.2), (HEAD_CLOG, 0.3), (TRANSPORT_WEAR, 0.4)]]),
    p("Cassette: Hot Car Glovebox", CASSETTE, "Twenty-five summers in a glovebox: an aged, stretched tape.", &[CASS, &[(TAPE_AGE, 25.0), (TAPE_STORAGE, 1.0), (TAPE_STRETCH, 0.6)]]),
    // ---------------------------------------------------------------- microcassette and answering machines
    p("Microcassette: Dictation", ANSWERING, "A dictation machine at 2.4 cm/s with automatic level: the slow tape leaves about 7 kHz.", &[MICRO, AUTO]),
    p("Microcassette: Worn Dictaphone", ANSWERING, "Years of dictation: a worn head and transport, a tape played fifty times.", &[MICRO, AUTO, &[(TRANSPORT_WEAR, 0.8), (HEAD_WEAR, 0.5), (TAPE_PASSES, 50.0), (DECK_AGE, 20.0)]]),
    p("Answering Machine: Analog Line", ANSWERING, "A caller through an analog exchange, two 2 km loops, onto a microcassette answering machine.", &[MICRO, AUTO, ANALOG_LINE]),
    p("Answering Machine: Long Rural Line", ANSWERING, "Two 6 km loaded loops: the loading coils hold the band to about 3.4 kHz and cut sharply above it.", &[MICRO, AUTO, ANALOG_LINE, &[(LINE_KM, 6.0), (LINE_LOADED, 1.0)]]),
    p("Answering Machine: Digital Exchange", ANSWERING, "The call coded at 8 kHz with the mu-law of G.711 between the loops.", &[MICRO, AUTO, DIGITAL_LINE]),
    p("Answering Machine: Old Message Tape", ANSWERING, "A message tape recorded over two hundred times, on a worn machine.", &[MICRO, AUTO, ANALOG_LINE, &[(TAPE_AGE, 30.0), (TAPE_PASSES, 200.0), (TRANSPORT_WEAR, 0.6), (HEAD_WEAR, 0.4)]]),
    p("Answering Machine: Cassette Model", ANSWERING, "An answering machine that took ordinary cassettes: mono, with automatic level.", &[CASS_MONO, AUTO, ANALOG_LINE, &[(TRANSPORT_WEAR, 0.4)]]),
    p("Phone Line: Analog", ANSWERING, "The line alone: the caller's handset, two 2 km loops through an analog exchange, a line transformer.", &[NO_TAPE, ANALOG_LINE]),
    p("Phone Line: Digital", ANSWERING, "The line alone through a digital exchange: 8 kHz, mu-law.", &[NO_TAPE, DIGITAL_LINE]),
    p("Phone Line: Long Loaded Loop", ANSWERING, "The line alone over two 7 km loaded loops.", &[NO_TAPE, ANALOG_LINE, &[(LINE_KM, 7.0), (LINE_LOADED, 1.0)]]),
    // ---------------------------------------------------------------- open reel
    p("Reel 19: Studio Copy", REEL, "Quarter-track stereo at 19 cm/s: flat to 20 kHz and about 10 dB more headroom than the cassette (a thick coating).", &[REEL19]),
    p("Reel 9.5: Home Recording", REEL, "Quarter-track stereo at 9.5 cm/s on a home deck.", &[REEL95, &[(DECK_AGE, 8.0), (TAPE_AGE, 5.0)]]),
    p("Reel 19: Worn Deck", REEL, "A 19 cm/s deck thirty-five years on: worn heads and transport.", &[REEL19, &[(TRANSPORT_WEAR, 0.6), (HEAD_WEAR, 0.5), (DECK_AGE, 35.0)]]),
    p("Reel 9.5: Attic Find", REEL, "Fifty years in an attic, played on a deck as old.", &[REEL95, &[(TAPE_AGE, 50.0), (TAPE_STORAGE, 0.8), (TAPE_PASSES, 3.0), (DECK_AGE, 45.0)]]),
    p("Reel 19: Azimuth Off", REEL, "The head tilted 10 arcmin: the tracks are 3.4 mm apart, so the channels arrive about 50 us apart.", &[REEL19, &[(AZIMUTH, 10.0)]]),
    p("Reel 19: Over-Biased", REEL, "Bias 3 dB high on the open reel: a little duller, a little cleaner.", &[REEL19, &[(BIAS_TRIM, 3.0)]]),
    p("Reel 9.5: Third Generation", REEL, "A copy of a copy at 9.5 cm/s.", &[REEL95, GEN3]),
    p("Reel 19: Mono", REEL, "Half-track mono at 19 cm/s: a 2 mm track.", &[&[(FORMAT, 3.0), (TRACK, TRACK_MONO as f64)]]),
    // ---------------------------------------------------------------- between formats
    p("VHS Hi-Fi To Cassette", CROSS, "A Hi-Fi video tape copied onto a ferric cassette.", &[GOOD, HIFI, &[(COPY_ONTO, 2.0)]]),
    p("Cassette Dub To Microcassette", CROSS, "A cassette copied onto a microcassette.", &[CASS, &[(COPY_ONTO, 3.0)]]),
    p("Reel Master To Cassette", CROSS, "A 19 cm/s master copied onto a cassette.", &[REEL19, &[(COPY_ONTO, 2.0)]]),
    p("Answering Machine Message Copied To VHS", CROSS, "A message off an answering machine, copied onto the linear track of a video tape.", &[MICRO, AUTO, ANALOG_LINE, &[(COPY_ONTO, 1.0)]]),
    p("Cassette: Third Generation", CROSS, "A cassette copied twice, cassette to cassette.", &[CASS, GEN3]),
];

impl Preset {
    /// Apply this preset to `s`: the parameters a preset sets return to their defaults, then
    /// the layers are applied in order.
    pub fn apply(&self, s: &mut Settings) {
        for (i, spec) in SPECS.iter().enumerate() {
            if Settings::set_by_preset(i) {
                s.v[i] = spec.default;
            }
        }
        for layer in self.layers {
            for &(i, x) in layer.iter() {
                s.set(i, x);
            }
        }
    }

    /// The key a host uses to load this preset.
    pub fn load_key(&self) -> &'static str {
        self.name
    }
}

/// The preset a host asks for by its load key.
pub fn by_key(key: &str) -> Option<(usize, &'static Preset)> {
    PRESETS.iter().enumerate().find(|(_, p)| p.load_key() == key)
}
