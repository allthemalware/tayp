//! The editor: a window inside the host's, drawn in software in the style of the VHS-Phys
//! schematic. It reads the parameters from the shared values and sends what the person changes
//! through a queue, which the plugin passes to the host as gestures and values (so the host can
//! record automation) from `process` or `flush`.

pub mod measure;
pub mod paint;
pub mod view;

use crate::engine::Shared;
use baseview::dpi::LogicalSize;
use baseview::host::{Host, HostCallbacks, HostMainThreadCaller};
use baseview::{Event, EventStatus, HandlerError, MouseButton, MouseEvent, ScrollDelta, Window, WindowContext, WindowHandler, WindowSettings, WindowSize};
use clap_sys::ext::params::clap_host_params;
use clap_sys::host::clap_host;
use measure::Measurer;
use paint::Canvas;
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};
use std::cell::RefCell;
use std::num::NonZeroU32;
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use view::{Edit, View, H, W};

/// Frame interval while the editor is open.
const FRAME: Duration = Duration::from_millis(33);
/// Edits that can wait for the plugin's next `process` or `flush`.
const QUEUE: usize = 1024;

/// The editor's edits on their way to the plugin.
pub struct EditQueue {
    tx: SyncSender<Edit>,
    rx: Mutex<Receiver<Edit>>,
}

impl EditQueue {
    pub fn new() -> Arc<Self> {
        let (tx, rx) = sync_channel(QUEUE);
        Arc::new(Self { tx, rx: Mutex::new(rx) })
    }

    pub fn push(&self, e: Edit) {
        let _ = self.tx.try_send(e);
    }

    /// Hand every waiting edit to `f`. Called from `process` or `flush`, never both at once, so
    /// the lock is free (if it is not, the edits wait for the next call).
    pub fn drain(&self, mut f: impl FnMut(Edit)) {
        if let Ok(rx) = self.rx.try_lock() {
            while let Ok(e) = rx.try_recv() {
                f(e);
            }
        }
    }
}

/// The host, for the calls CLAP allows from any thread.
#[derive(Clone, Copy)]
pub struct HostRef {
    host: *const clap_host,
    params: *const clap_host_params,
}
unsafe impl Send for HostRef {}
unsafe impl Sync for HostRef {}

impl HostRef {
    pub fn new(host: *const clap_host, params: *const clap_host_params) -> Self {
        Self { host, params }
    }

    /// Ask the host to call `flush` (or `process`) soon, to collect the editor's edits.
    fn request_flush(&self) {
        unsafe {
            if !self.params.is_null() {
                if let Some(f) = (*self.params).request_flush {
                    f(self.host);
                }
            }
        }
    }

    fn request_callback(&self) {
        unsafe {
            if let Some(f) = (*self.host).request_callback {
                f(self.host);
            }
        }
    }
}

struct MainCaller(HostRef);
impl HostMainThreadCaller for MainCaller {
    fn call_main_thread(&mut self) {
        self.0.request_callback();
    }
}

struct Callbacks;
impl HostCallbacks for Callbacks {
    fn request_resize(&mut self, _size: WindowSize) -> Result<(), HandlerError> {
        Ok(())
    }
    fn destroyed(&mut self) {}
}

/// The host's window, as `baseview` takes a parent.
pub struct Parent(pub RawWindowHandle);
impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        Ok(unsafe { WindowHandle::borrow_raw(self.0) })
    }
}

/// Size of the editor in the host's pixels at `scale`.
pub fn size(scale: f64) -> (u32, u32) {
    ((W as f64 * scale).round() as u32, (H as f64 * scale).round() as u32)
}

pub struct Editor {
    window: Window,
}

impl Editor {
    pub fn open(parent: &Parent, scale: f64, shared: Arc<Shared>, edits: Arc<EditQueue>, host: HostRef) -> Option<Self> {
        let settings = WindowSettings::new()
            .with_title("Tayp")
            .with_size(LogicalSize::new(W as f64, H as f64))
            .with_parent(parent)
            .with_fallback_scale_factor(scale)
            .with_resizable(false);
        let window = Window::create_with_host(settings, move |ctx| Handler::new(ctx, shared, edits, host), Host::new().with_main_thread(MainCaller(host)).with_callbacks(Callbacks)).ok()?;
        Some(Self { window })
    }

    pub fn show(&self) -> bool {
        self.window.show().is_ok()
    }

    pub fn hide(&self) -> bool {
        self.window.hide().is_ok()
    }

    /// The window thread asked for the main thread (X11).
    pub fn on_main_thread(&self) {
        self.window.host_main_thread_callback();
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        let _ = self.window.hide();
    }
}

struct Ui {
    surface: softbuffer::Surface<WindowContext, WindowContext>,
    still: Canvas,
    frame: Canvas,
    key: Option<(Vec<u64>, u64)>,
    view: View,
    measurer: Measurer,
    scale: f64,
}

struct Handler {
    ctx: WindowContext,
    shared: Arc<Shared>,
    edits: Arc<EditQueue>,
    host: HostRef,
    ui: RefCell<Ui>,
}

impl Handler {
    fn new(ctx: WindowContext, shared: Arc<Shared>, edits: Arc<EditQueue>, host: HostRef) -> Result<Self, HandlerError> {
        let context = softbuffer::Context::new(ctx.clone()).map_err(|e| HandlerError::from_boxed(Box::new(e)))?;
        let surface = softbuffer::Surface::new(&context, ctx.clone()).map_err(|e| HandlerError::from_boxed(Box::new(e)))?;
        let scale = ctx.scale_factor();
        let ui = Ui {
            surface,
            still: Canvas::new(W, H, scale as f32),
            frame: Canvas::new(W, H, scale as f32),
            key: None,
            view: View::new(),
            measurer: Measurer::new(),
            scale,
        };
        ctx.request_redraw();
        Ok(Self { ctx, shared, edits, host, ui: RefCell::new(ui) })
    }

    fn apply(&self, edits: Vec<Edit>) {
        if edits.is_empty() {
            return;
        }
        for e in edits {
            // the audio thread sees a value at once; the preset selector is applied by the
            // plugin, which also reports the values it sets
            if let Edit::Set(id, v) = e {
                if id != crate::params::PRESET {
                    self.shared.set(id, v);
                }
            }
            self.edits.push(e);
        }
        self.host.request_flush();
        self.ctx.request_redraw();
    }
}

impl WindowHandler for Handler {
    fn draw(&self) -> Result<(), HandlerError> {
        let mut ui = self.ui.borrow_mut();
        let ui = &mut *ui;
        let s = self.shared.settings();
        ui.measurer.request(&s);
        let figures = ui.measurer.latest();
        let measuring = ui.measurer.stale(&s);
        let key = ui.view.still_key(&s, figures.as_deref(), measuring);
        if ui.key.as_ref() != Some(&key) {
            ui.view.draw_still(&mut ui.still, &s, figures.as_deref(), measuring, self.shared.latency_ms());
            ui.key = Some(key);
        }
        ui.frame.pix.data_mut().copy_from_slice(ui.still.pix.data());
        let peaks = self.shared.take_peaks();
        ui.view.draw_moving(&mut ui.frame, &s, peaks);
        let (w, h) = (ui.frame.pix.width(), ui.frame.pix.height());
        if let (Some(nw), Some(nh)) = (NonZeroU32::new(w), NonZeroU32::new(h)) {
            ui.surface.resize(nw, nh).map_err(|e| HandlerError::from_boxed(Box::new(e)))?;
            let mut buffer = ui.surface.buffer_mut().map_err(|e| HandlerError::from_boxed(Box::new(e)))?;
            ui.frame.present(&mut buffer);
            buffer.present().map_err(|e| HandlerError::from_boxed(Box::new(e)))?;
        }
        self.ctx.request_redraw_after(FRAME);
        Ok(())
    }

    fn resized(&self, size: WindowSize) -> Result<(), HandlerError> {
        let mut ui = self.ui.borrow_mut();
        if (size.scale_factor - ui.scale).abs() > 1e-6 {
            ui.scale = size.scale_factor;
            ui.still = Canvas::new(W, H, size.scale_factor as f32);
            ui.frame = Canvas::new(W, H, size.scale_factor as f32);
            ui.key = None;
        }
        self.ctx.request_redraw();
        Ok(())
    }

    fn on_event(&self, event: Event) -> EventStatus {
        let s = self.shared.settings();
        let edits = {
            let mut ui = self.ui.borrow_mut();
            let scale = ui.scale as f32;
            match event {
                Event::Mouse(MouseEvent::CursorMoved { position, modifiers }) => {
                    let shift = modifiers.contains(keyboard_types::Modifiers::SHIFT);
                    ui.view.moved(&s, (position.x as f32 / scale, position.y as f32 / scale), shift)
                }
                Event::Mouse(MouseEvent::ButtonPressed { button: MouseButton::Left, .. }) => ui.view.pressed(&s),
                Event::Mouse(MouseEvent::ButtonReleased { button: MouseButton::Left, .. }) => ui.view.released(),
                Event::Mouse(MouseEvent::WheelScrolled { delta, .. }) => {
                    let lines = match delta {
                        ScrollDelta::Lines { y, .. } => y,
                        ScrollDelta::Pixels { y, .. } => y / 30.0,
                    };
                    ui.view.wheel(&s, lines)
                }
                Event::Mouse(MouseEvent::CursorLeft) => {
                    ui.view.left();
                    vec![]
                }
                Event::Mouse(_) => vec![],
                _ => return EventStatus::Ignored,
            }
        };
        self.apply(edits);
        self.ctx.request_redraw();
        EventStatus::Captured
    }
}
