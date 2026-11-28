//! Draws the editor off screen, with the calls the window makes, and writes the frames as PNG
//! files: `cargo run --release --example screenshots [directory]` (default `docs/img`).
//!
//! The figures (response, 3 % level, hiss) are measured by the plugin's own measurer. The meters
//! are set by hand to a programme peaking near -12 dBFS, since there is no host to play one.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use tayp::chain::Chain;
use tayp::gui::measure::Measurer;
use tayp::gui::paint::Canvas;
use tayp::gui::view::{Page, View, H, W};
use tayp::params::{Settings, PRESET};
use tayp::presets::PRESETS;
use tiny_skia::Pixmap;

/// Pixels per logical pixel; 2 is what a high-density screen gives the editor.
const SCALE: f32 = 2.0;
/// Rate the plugin's figures are measured at.
const RATE: f64 = 48_000.0;
/// Peak of the input and of the output, linear (about -12 and -14 dBFS).
const PEAKS: [f32; 2] = [0.25, 0.2];
/// How long to wait for the measurer before giving up.
const MEASURE_TIMEOUT: Duration = Duration::from_secs(300);

struct Shot {
    file: &'static str,
    preset: &'static str,
    page: Page,
    /// Index of the category the preset browser shows.
    category: Option<usize>,
}

const SHOTS: [Shot; 4] = [
    Shot { file: "chain-cassette.png", preset: "Cassette: Mixtape, 1991", page: Page::Chain, category: None },
    Shot { file: "chain-answering-machine.png", preset: "Answering Machine: Long Rural Line", page: Page::Chain, category: None },
    Shot { file: "room-vhs.png", preset: "Busy Living Room", page: Page::Room, category: None },
    Shot { file: "presets.png", preset: "Cassette: Mixtape, 1991", page: Page::Presets, category: Some(9) },
];

fn main() {
    let dir: PathBuf = std::env::args_os().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/img"));
    std::fs::create_dir_all(&dir).expect("the directory can be made");
    let measurer = Measurer::new();
    for shot in &SHOTS {
        let k = PRESETS.iter().position(|p| p.name == shot.preset).unwrap_or_else(|| panic!("no preset {}", shot.preset));
        let mut s = Settings::default();
        PRESETS[k].apply(&mut s);
        s.set(PRESET, (k + 1) as f64);

        // the figures for these settings
        measurer.request(&s);
        let start = Instant::now();
        while measurer.stale(&s) {
            assert!(start.elapsed() < MEASURE_TIMEOUT, "the measurement of {} did not finish", shot.preset);
            std::thread::sleep(Duration::from_millis(100));
        }
        let figures = measurer.latest();
        let latency_ms = Chain::new(&s, RATE, 1).expect("the chain builds").latency() as f64 / RATE * 1e3;

        let mut view = View::new();
        view.page = shot.page;
        if let Some(c) = shot.category {
            // choose the category as a click on its line does
            view.moved(&s, (100.0, 58.0 + 22.0 * c as f32 + 11.0), false);
            view.pressed(&s);
            view.released();
            view.left();
        }
        let mut still = Canvas::new(W, H, SCALE);
        view.draw_still(&mut still, &s, figures.as_deref(), false, latency_ms);
        let mut frame = Canvas::new(W, H, SCALE);
        frame.pix.data_mut().copy_from_slice(still.pix.data());
        view.draw_moving(&mut frame, &s, PEAKS);

        // what the window shows: the frame with the scanlines and the vignette
        let (w, h) = (frame.pix.width(), frame.pix.height());
        let mut words = vec![0u32; (w * h) as usize];
        frame.present(&mut words);
        let mut out = Pixmap::new(w, h).expect("a non-empty image");
        for (px, word) in out.data_mut().chunks_exact_mut(4).zip(&words) {
            px.copy_from_slice(&[(word >> 16) as u8, (word >> 8) as u8, *word as u8, 255]);
        }
        let path = dir.join(shot.file);
        out.save_png(&path).expect("the image is written");
        println!("{}  ({})", path.display(), shot.preset);
    }
}
