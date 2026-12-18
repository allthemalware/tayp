//! Tayp, a CLAP audio plugin: tape machines as physical models.
//!
//! The sound path of the VHS model with the picture left out (the linear track, mono or stereo,
//! or the Hi-Fi tracks, and what reaches the sound from outside the deck), and the longitudinal
//! machines of `machines`: compact cassette, microcassette and open reel, dubs between
//! them, and the telephone line before an answering machine. See `docs/TAYP.md`.
//!
//! The host-facing part is this file: the entry point, the plugin and preset-discovery
//! factories, and the extensions (params, state, latency, audio ports, render, preset load).
//! The processing is in `engine`.

pub mod chain;
pub mod engine;
pub mod gui;
pub mod machines;
pub mod params;
pub mod presets;

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::*;
use clap_sys::ext::audio_ports::*;
use clap_sys::ext::gui::*;
use clap_sys::ext::latency::*;
use clap_sys::ext::params::*;
use clap_sys::ext::preset_load::*;
use clap_sys::ext::render::*;
use clap_sys::ext::state::*;
use clap_sys::factory::plugin_factory::*;
use clap_sys::factory::preset_discovery::*;
use clap_sys::fixedpoint::CLAP_SECTIME_FACTOR;
use clap_sys::host::clap_host;
use clap_sys::id::clap_id;
use clap_sys::plugin::*;
use clap_sys::plugin_features::*;
use clap_sys::process::*;
use clap_sys::stream::*;
use clap_sys::universal_plugin_id::clap_universal_plugin_id;
use clap_sys::version::CLAP_VERSION;
use engine::{Engine, Shared, Transport};
use params::{Settings, COUNT, PRESET, SPECS};
use std::cell::UnsafeCell;
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

/// How projects find the plugin: it never changes.
pub const PLUGIN_ID: &CStr = c"link.allthemalware.tayp";
const PROVIDER_ID: &CStr = c"link.allthemalware.tayp.presets";
const VENDOR: &CStr = c"allthemalware";
/// Saved-state format, written with the values. It goes up only when an older version would read
/// a newer state wrongly; a new parameter does not need it (see `state_from_bytes`).
const STATE_FORMAT: u64 = 1;

/// A static holding raw pointers to other statics, which never change.
#[repr(transparent)]
struct Static<T>(T);
unsafe impl<T> Sync for Static<T> {}

static FEATURES: Static<[*const c_char; 5]> = Static([
    CLAP_PLUGIN_FEATURE_AUDIO_EFFECT.as_ptr(),
    CLAP_PLUGIN_FEATURE_DISTORTION.as_ptr(),
    CLAP_PLUGIN_FEATURE_RESTORATION.as_ptr(),
    CLAP_PLUGIN_FEATURE_STEREO.as_ptr(),
    null(),
]);

static DESCRIPTOR: Static<clap_plugin_descriptor> = Static(clap_plugin_descriptor {
    clap_version: CLAP_VERSION,
    id: PLUGIN_ID.as_ptr(),
    name: c"Tayp".as_ptr(),
    vendor: VENDOR.as_ptr(),
    url: c"https://github.com/allthemalware/tayp".as_ptr(),
    manual_url: c"https://github.com/allthemalware/tayp/blob/main/docs/TAYP.md".as_ptr(),
    support_url: c"https://github.com/allthemalware/tayp/issues".as_ptr(),
    version: concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr() as *const c_char,
    description: c"Tape machines as physical models: VHS linear and Hi-Fi, compact cassette, microcassette and open reel, dubs between them, and the telephone line before an answering machine.".as_ptr(),
    features: FEATURES.0.as_ptr(),
});

// ------------------------------------------------------------------------------- entry point

#[no_mangle]
#[allow(non_upper_case_globals)]
pub static clap_entry: clap_plugin_entry = clap_plugin_entry {
    clap_version: CLAP_VERSION,
    init: Some(entry_init),
    deinit: Some(entry_deinit),
    get_factory: Some(entry_get_factory),
};

unsafe extern "C" fn entry_init(_path: *const c_char) -> bool {
    true
}

unsafe extern "C" fn entry_deinit() {}

unsafe extern "C" fn entry_get_factory(id: *const c_char) -> *const c_void {
    if id.is_null() {
        return null();
    }
    let id = unsafe { CStr::from_ptr(id) };
    if id == CLAP_PLUGIN_FACTORY_ID {
        &PLUGIN_FACTORY as *const _ as *const c_void
    } else if id == CLAP_PRESET_DISCOVERY_FACTORY_ID || id == CLAP_PRESET_DISCOVERY_FACTORY_ID_COMPAT {
        &PRESET_FACTORY.0 as *const _ as *const c_void
    } else {
        null()
    }
}

// --------------------------------------------------------------------------- plugin factory

static PLUGIN_FACTORY: clap_plugin_factory = clap_plugin_factory {
    get_plugin_count: Some(factory_count),
    get_plugin_descriptor: Some(factory_descriptor),
    create_plugin: Some(factory_create),
};

unsafe extern "C" fn factory_count(_f: *const clap_plugin_factory) -> u32 {
    1
}

unsafe extern "C" fn factory_descriptor(_f: *const clap_plugin_factory, index: u32) -> *const clap_plugin_descriptor {
    if index == 0 { &DESCRIPTOR.0 } else { null() }
}

unsafe extern "C" fn factory_create(_f: *const clap_plugin_factory, host: *const clap_host, id: *const c_char) -> *const clap_plugin {
    if host.is_null() || id.is_null() || unsafe { CStr::from_ptr(id) } != PLUGIN_ID {
        return null();
    }
    let plugin = Box::new(Plugin {
        clap: clap_plugin {
            desc: &DESCRIPTOR.0,
            plugin_data: null_mut(),
            init: Some(plugin_init),
            destroy: Some(plugin_destroy),
            activate: Some(plugin_activate),
            deactivate: Some(plugin_deactivate),
            start_processing: Some(plugin_start_processing),
            stop_processing: Some(plugin_stop_processing),
            reset: Some(plugin_reset),
            process: Some(plugin_process),
            get_extension: Some(plugin_get_extension),
            on_main_thread: Some(plugin_on_main_thread),
        },
        host,
        host_params: null(),
        host_latency: null(),
        host_state: null(),
        host_preset_load: null(),
        shared: Arc::new(Shared::new(&Settings::default())),
        audio: UnsafeCell::new(None),
        restart_requested: AtomicBool::new(false),
        reported_latency: AtomicU32::new(0),
        editor: UnsafeCell::new(None),
        edits: gui::EditQueue::new(),
        gui_scale: UnsafeCell::new(1.0),
        gui_api: UnsafeCell::new(None),
    });
    let raw = Box::into_raw(plugin);
    unsafe {
        (*raw).clap.plugin_data = raw as *mut c_void;
        &(*raw).clap
    }
}

// ------------------------------------------------------------------------------------ plugin

/// What the audio thread owns while the plugin is active.
struct Audio {
    engine: Engine,
    /// The host may process in place: the input is copied here first.
    in_l: Vec<f32>,
    in_r: Vec<f32>,
    /// Where the right channel goes when the host's output has only one.
    spare_r: Vec<f32>,
    max_frames: usize,
}

struct Plugin {
    clap: clap_plugin,
    host: *const clap_host,
    host_params: *const clap_host_params,
    host_latency: *const clap_host_latency,
    host_state: *const clap_host_state,
    host_preset_load: *const clap_host_preset_load,
    shared: Arc<Shared>,
    /// Built by `activate` and dropped by `deactivate` on the main thread, used by `process` and
    /// `reset` on the audio thread; CLAP never runs those at the same time.
    audio: UnsafeCell<Option<Audio>>,
    restart_requested: AtomicBool,
    reported_latency: AtomicU32,
    /// The editor, its scale and window system: main thread only.
    editor: UnsafeCell<Option<gui::Editor>>,
    gui_scale: UnsafeCell<f64>,
    gui_api: UnsafeCell<Option<&'static CStr>>,
    /// What the editor changed, for `process` or `flush` to report to the host.
    edits: Arc<gui::EditQueue>,
}

unsafe fn this<'a>(p: *const clap_plugin) -> &'a Plugin {
    unsafe { &*((*p).plugin_data as *const Plugin) }
}

#[allow(clippy::mut_from_ref)]
unsafe fn audio(pl: &Plugin) -> &mut Option<Audio> {
    unsafe { &mut *pl.audio.get() }
}

unsafe fn host_ext<T>(host: *const clap_host, id: &CStr) -> *const T {
    unsafe {
        match (*host).get_extension {
            Some(f) => f(host, id.as_ptr()) as *const T,
            None => null(),
        }
    }
}

unsafe extern "C" fn plugin_init(p: *const clap_plugin) -> bool {
    unsafe {
        let pl = &mut *((*p).plugin_data as *mut Plugin);
        pl.host_params = host_ext(pl.host, CLAP_EXT_PARAMS);
        pl.host_latency = host_ext(pl.host, CLAP_EXT_LATENCY);
        pl.host_state = host_ext(pl.host, CLAP_EXT_STATE);
        pl.host_preset_load = host_ext(pl.host, CLAP_EXT_PRESET_LOAD);
        if pl.host_preset_load.is_null() {
            pl.host_preset_load = host_ext(pl.host, CLAP_EXT_PRESET_LOAD_COMPAT);
        }
    }
    true
}

unsafe extern "C" fn plugin_destroy(p: *const clap_plugin) {
    unsafe {
        let raw = (*p).plugin_data as *mut Plugin;
        // the editor's window goes before the plugin it reads
        *(*raw).editor.get() = None;
        drop(Box::from_raw(raw));
    }
}

unsafe extern "C" fn plugin_activate(p: *const clap_plugin, rate: f64, _min: u32, max: u32) -> bool {
    let pl = unsafe { this(p) };
    let max_frames = (max as usize).max(1);
    let engine = match Engine::new(pl.shared.clone(), rate, max_frames) {
        Ok(e) => e,
        Err(_) => return false,
    };
    let latency = engine.latency() as u32;
    unsafe {
        *audio(pl) = Some(Audio { engine, in_l: vec![0.0; max_frames], in_r: vec![0.0; max_frames], spare_r: vec![0.0; max_frames], max_frames });
    }
    pl.restart_requested.store(false, Ordering::Release);
    if pl.reported_latency.swap(latency, Ordering::AcqRel) != latency && !pl.host_latency.is_null() {
        unsafe {
            if let Some(changed) = (*pl.host_latency).changed {
                changed(pl.host);
            }
        }
    }
    true
}

unsafe extern "C" fn plugin_deactivate(p: *const clap_plugin) {
    let pl = unsafe { this(p) };
    unsafe {
        *audio(pl) = None;
    }
}

unsafe extern "C" fn plugin_start_processing(_p: *const clap_plugin) -> bool {
    true
}

unsafe extern "C" fn plugin_stop_processing(_p: *const clap_plugin) {}

unsafe extern "C" fn plugin_reset(p: *const clap_plugin) {
    let pl = unsafe { this(p) };
    if let Some(a) = unsafe { audio(pl) }.as_mut() {
        a.engine.reset();
    }
}

unsafe extern "C" fn plugin_on_main_thread(p: *const clap_plugin) {
    let pl = unsafe { this(p) };
    if let Some(e) = unsafe { &*pl.editor.get() } {
        e.on_main_thread();
    }
}

/// Pointer to channel `c` of a host buffer, or null.
unsafe fn channel_ptr(buf: &clap_audio_buffer, c: usize) -> *mut f32 {
    if buf.data32.is_null() || c >= buf.channel_count as usize {
        return null_mut();
    }
    unsafe { *buf.data32.add(c) }
}

/// Copy `n` samples from `src` (null: silence) at offset `at` into `dst`.
unsafe fn copy_in(src: *const f32, at: usize, dst: &mut [f32]) {
    if src.is_null() {
        dst.iter_mut().for_each(|v| *v = 0.0);
    } else {
        unsafe { std::ptr::copy_nonoverlapping(src.add(at), dst.as_mut_ptr(), dst.len()) };
    }
}

unsafe extern "C" fn plugin_process(p: *const clap_plugin, process: *const clap_process) -> clap_process_status {
    let pl = unsafe { this(p) };
    let pr = unsafe { &*process };
    unsafe { pl.handle_events(pr.in_events, pr.out_events) };
    let Some(a) = (unsafe { audio(pl) }).as_mut() else { return CLAP_PROCESS_ERROR };
    let frames = pr.frames_count as usize;
    if frames == 0 || pr.audio_outputs_count == 0 || pr.audio_outputs.is_null() {
        return CLAP_PROCESS_CONTINUE;
    }
    let out = unsafe { &*pr.audio_outputs };
    let out_l = unsafe { channel_ptr(out, 0) };
    if out_l.is_null() {
        return CLAP_PROCESS_CONTINUE;
    }
    // a mono output (or one whose two channels share a buffer) gets the left channel
    let out_r = match unsafe { channel_ptr(out, 1) } {
        r if r.is_null() || r == out_l => null_mut(),
        r => r,
    };
    let (in_l, in_r) = if pr.audio_inputs_count > 0 && !pr.audio_inputs.is_null() {
        let inp = unsafe { &*pr.audio_inputs };
        let l = unsafe { channel_ptr(inp, 0) };
        let r = unsafe { channel_ptr(inp, 1) };
        (l, if r.is_null() { l } else { r })
    } else {
        (null_mut(), null_mut())
    };
    let transport = unsafe { transport(pr.transport) };
    let rate = a.engine.rate();
    let mut done = 0;
    while done < frames {
        let n = (frames - done).min(a.max_frames);
        // copy the input first: the host may hand the same buffers for input and output
        unsafe {
            copy_in(in_l, done, &mut a.in_l[..n]);
            copy_in(in_r, done, &mut a.in_r[..n]);
        }
        let t = Transport { seconds: transport.seconds.map(|s| s + done as f64 / rate), ..transport };
        let ol = unsafe { std::slice::from_raw_parts_mut(out_l.add(done), n) };
        let or = if out_r.is_null() { &mut a.spare_r[..n] } else { unsafe { std::slice::from_raw_parts_mut(out_r.add(done), n) } };
        a.engine.process(&a.in_l[..n], &a.in_r[..n], ol, or, t);
        done += n;
    }
    CLAP_PROCESS_CONTINUE
}

/// The host's transport, in seconds.
unsafe fn transport(t: *const clap_event_transport) -> Transport {
    if t.is_null() {
        return Transport::default();
    }
    let t = unsafe { &*t };
    let secs = |x: i64| x as f64 / CLAP_SECTIME_FACTOR as f64;
    Transport {
        playing: t.flags & CLAP_TRANSPORT_IS_PLAYING != 0,
        seconds: (t.flags & CLAP_TRANSPORT_HAS_SECONDS_TIMELINE != 0).then(|| secs(t.song_pos_seconds)),
        loop_start: (t.flags & CLAP_TRANSPORT_IS_LOOP_ACTIVE != 0 && t.flags & CLAP_TRANSPORT_HAS_SECONDS_TIMELINE != 0).then(|| secs(t.loop_start_seconds)),
        loop_end: (t.flags & CLAP_TRANSPORT_IS_LOOP_ACTIVE != 0 && t.flags & CLAP_TRANSPORT_HAS_SECONDS_TIMELINE != 0 && t.loop_end_seconds > t.loop_start_seconds).then(|| secs(t.loop_end_seconds)),
    }
}

impl Plugin {
    /// Apply the parameter changes in `in_events`; report the ones a preset makes on `out_events`.
    unsafe fn handle_events(&self, in_events: *const clap_input_events, out_events: *const clap_output_events) {
        // what the editor changed: report it to the host as gestures, as a control surface would
        self.edits.drain(|e| match e {
            gui::view::Edit::Begin(id) => unsafe { push_gesture(out_events, id as clap_id, true) },
            gui::view::Edit::End(id) => unsafe { push_gesture(out_events, id as clap_id, false) },
            gui::view::Edit::Set(id, v) => {
                if id == PRESET {
                    self.shared.set(PRESET, v);
                    self.apply_preset(params::clamp(PRESET, v) as usize, out_events);
                }
                self.shared.set(id, v);
                unsafe { push_param(out_events, id as clap_id, self.shared.get(id)) };
            }
        });
        if in_events.is_null() {
            self.check_layout();
            return;
        }
        let ev = unsafe { &*in_events };
        let (Some(size), Some(get)) = (ev.size, ev.get) else { return };
        for i in 0..unsafe { size(in_events) } {
            let hdr = unsafe { get(in_events, i) };
            if hdr.is_null() {
                continue;
            }
            let h = unsafe { &*hdr };
            if h.space_id != CLAP_CORE_EVENT_SPACE_ID || h.type_ != CLAP_EVENT_PARAM_VALUE {
                continue;
            }
            let pv = unsafe { &*(hdr as *const clap_event_param_value) };
            self.set_param(pv.param_id, pv.value, out_events);
        }
        self.check_layout();
    }

    /// Set one parameter. Choosing a preset sets the parameters it covers and tells the host.
    fn set_param(&self, id: clap_id, value: f64, out_events: *const clap_output_events) {
        let i = id as usize;
        if i >= COUNT {
            return;
        }
        let changed = self.shared.set(i, value);
        if i != PRESET || !changed {
            return;
        }
        self.apply_preset(params::clamp(PRESET, value) as usize, out_events);
    }

    /// Set the parameters preset `k` (1-based; 0 is none) covers, and tell the host of each change.
    fn apply_preset(&self, k: usize, out_events: *const clap_output_events) {
        if k == 0 || k > presets::PRESETS.len() {
            return;
        }
        let mut s = self.shared.settings();
        presets::PRESETS[k - 1].apply(&mut s);
        for (j, x) in s.v.iter().enumerate() {
            if Settings::set_by_preset(j) && self.shared.set(j, *x) {
                unsafe { push_param(out_events, j as clap_id, *x) };
            }
        }
    }

    /// A different number of generations, machine, line or copy changes the latency, which only a
    /// restart can do.
    fn check_layout(&self) {
        let Some(a) = (unsafe { audio(self) }).as_ref() else { return };
        let wanted = self.shared.settings().layout();
        if wanted != a.engine.layout() && !self.restart_requested.swap(true, Ordering::AcqRel) {
            unsafe {
                if let Some(f) = (*self.host).request_restart {
                    f(self.host);
                }
            }
        }
    }

    /// After the settings changed on the main thread: tell the host the new values.
    fn rescan(&self) {
        if self.host_params.is_null() {
            return;
        }
        unsafe {
            if let Some(f) = (*self.host_params).rescan {
                f(self.host, CLAP_PARAM_RESCAN_VALUES | CLAP_PARAM_RESCAN_TEXT);
            }
        }
    }

    fn mark_dirty(&self) {
        if self.host_state.is_null() {
            return;
        }
        unsafe {
            if let Some(f) = (*self.host_state).mark_dirty {
                f(self.host);
            }
        }
    }
}

unsafe fn push_gesture(out: *const clap_output_events, id: clap_id, begin: bool) {
    if out.is_null() {
        return;
    }
    let ev = clap_event_param_gesture {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_param_gesture>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: if begin { CLAP_EVENT_PARAM_GESTURE_BEGIN } else { CLAP_EVENT_PARAM_GESTURE_END },
            flags: 0,
        },
        param_id: id,
    };
    unsafe {
        if let Some(push) = (*out).try_push {
            push(out, &ev.header);
        }
    }
}

unsafe fn push_param(out: *const clap_output_events, id: clap_id, value: f64) {
    if out.is_null() {
        return;
    }
    let ev = clap_event_param_value {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_param_value>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_PARAM_VALUE,
            flags: 0,
        },
        param_id: id,
        cookie: null_mut(),
        note_id: -1,
        port_index: -1,
        channel: -1,
        key: -1,
        value,
    };
    unsafe {
        if let Some(push) = (*out).try_push {
            push(out, &ev.header);
        }
    }
}

unsafe extern "C" fn plugin_get_extension(_p: *const clap_plugin, id: *const c_char) -> *const c_void {
    if id.is_null() {
        return null();
    }
    let id = unsafe { CStr::from_ptr(id) };
    if id == CLAP_EXT_PARAMS {
        &EXT_PARAMS as *const _ as *const c_void
    } else if id == CLAP_EXT_STATE {
        &EXT_STATE as *const _ as *const c_void
    } else if id == CLAP_EXT_LATENCY {
        &EXT_LATENCY as *const _ as *const c_void
    } else if id == CLAP_EXT_AUDIO_PORTS {
        &EXT_AUDIO_PORTS as *const _ as *const c_void
    } else if id == CLAP_EXT_RENDER {
        &EXT_RENDER as *const _ as *const c_void
    } else if id == CLAP_EXT_GUI {
        &EXT_GUI as *const _ as *const c_void
    } else if id == CLAP_EXT_PRESET_LOAD || id == CLAP_EXT_PRESET_LOAD_COMPAT {
        &EXT_PRESET_LOAD as *const _ as *const c_void
    } else {
        null()
    }
}

/// Copy `s` into a C string buffer of `cap` bytes, cut short if needed.
unsafe fn write_cstr(dst: *mut c_char, cap: usize, s: &str) {
    if dst.is_null() || cap == 0 {
        return;
    }
    let bytes = s.as_bytes();
    let mut n = bytes.len().min(cap - 1);
    // do not cut a character in half
    while n > 0 && !s.is_char_boundary(n) {
        n -= 1;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr() as *const c_char, dst, n);
        *dst.add(n) = 0;
    }
}

// ------------------------------------------------------------------------------ params

static EXT_PARAMS: clap_plugin_params = clap_plugin_params {
    count: Some(params_count),
    get_info: Some(params_get_info),
    get_value: Some(params_get_value),
    value_to_text: Some(params_value_to_text),
    text_to_value: Some(params_text_to_value),
    flush: Some(params_flush),
};

unsafe extern "C" fn params_count(_p: *const clap_plugin) -> u32 {
    COUNT as u32
}

unsafe extern "C" fn params_get_info(_p: *const clap_plugin, index: u32, info: *mut clap_param_info) -> bool {
    let i = index as usize;
    if i >= COUNT || info.is_null() {
        return false;
    }
    let s = &SPECS[i];
    let mut flags = 0;
    if s.automatable {
        flags |= CLAP_PARAM_IS_AUTOMATABLE;
    }
    match s.kind {
        params::Kind::Float { .. } => {}
        params::Kind::Int => flags |= CLAP_PARAM_IS_STEPPED,
        params::Kind::Bool | params::Kind::Enum(_) | params::Kind::Preset => flags |= CLAP_PARAM_IS_STEPPED | CLAP_PARAM_IS_ENUM,
    }
    unsafe {
        let info = &mut *info;
        info.id = i as clap_id;
        info.flags = flags;
        info.cookie = null_mut();
        write_cstr(info.name.as_mut_ptr(), info.name.len(), s.name);
        write_cstr(info.module.as_mut_ptr(), info.module.len(), s.module);
        info.min_value = s.min;
        info.max_value = s.max;
        info.default_value = s.default;
    }
    true
}

unsafe extern "C" fn params_get_value(p: *const clap_plugin, id: clap_id, out: *mut f64) -> bool {
    let i = id as usize;
    if i >= COUNT || out.is_null() {
        return false;
    }
    unsafe { *out = this(p).shared.get(i) };
    true
}

unsafe extern "C" fn params_value_to_text(_p: *const clap_plugin, id: clap_id, value: f64, buf: *mut c_char, cap: u32) -> bool {
    let i = id as usize;
    if i >= COUNT {
        return false;
    }
    unsafe { write_cstr(buf, cap as usize, &params::to_text(i, value)) };
    true
}

unsafe extern "C" fn params_text_to_value(_p: *const clap_plugin, id: clap_id, text: *const c_char, out: *mut f64) -> bool {
    let i = id as usize;
    if i >= COUNT || text.is_null() || out.is_null() {
        return false;
    }
    let Ok(t) = (unsafe { CStr::from_ptr(text) }).to_str() else { return false };
    match params::from_text(i, t) {
        Some(v) => {
            unsafe { *out = v };
            true
        }
        None => false,
    }
}

unsafe extern "C" fn params_flush(p: *const clap_plugin, in_events: *const clap_input_events, out_events: *const clap_output_events) {
    unsafe { this(p).handle_events(in_events, out_events) };
}

// ------------------------------------------------------------------------------- state

static EXT_STATE: clap_plugin_state = clap_plugin_state { save: Some(state_save), load: Some(state_load) };

/// The settings as saved state: every value by its key.
pub fn state_to_bytes(s: &Settings) -> Vec<u8> {
    let values: serde_json::Map<String, serde_json::Value> = SPECS.iter().zip(s.v.iter()).map(|(spec, v)| (spec.key.to_string(), serde_json::json!(v))).collect();
    serde_json::to_vec(&serde_json::json!({ "format": STATE_FORMAT, "values": values })).unwrap_or_default()
}

/// Settings from saved state. Keys it does not know are ignored and missing ones keep their
/// defaults, so states of other versions load; a state of a later format is refused, so the host
/// can say so.
pub fn state_from_bytes(bytes: &[u8]) -> Option<Settings> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    if v.get("format")?.as_u64()? > STATE_FORMAT {
        return None;
    }
    let values = v.get("values")?.as_object()?;
    let mut s = Settings::default();
    for (k, x) in values {
        if let (Some(i), Some(x)) = (params::by_key(k), x.as_f64()) {
            s.set(i, x);
        }
    }
    Some(s)
}

unsafe extern "C" fn state_save(p: *const clap_plugin, stream: *const clap_ostream) -> bool {
    let pl = unsafe { this(p) };
    let bytes = state_to_bytes(&pl.shared.settings());
    let Some(write) = (unsafe { &*stream }).write else { return false };
    let mut done = 0;
    while done < bytes.len() {
        let n = unsafe { write(stream, bytes[done..].as_ptr() as *const c_void, (bytes.len() - done) as u64) };
        if n <= 0 {
            return false;
        }
        done += n as usize;
    }
    true
}

unsafe extern "C" fn state_load(p: *const clap_plugin, stream: *const clap_istream) -> bool {
    let pl = unsafe { this(p) };
    let Some(read) = (unsafe { &*stream }).read else { return false };
    let mut bytes = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = unsafe { read(stream, buf.as_mut_ptr() as *mut c_void, buf.len() as u64) };
        if n < 0 {
            return false;
        }
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buf[..n as usize]);
    }
    let Some(s) = state_from_bytes(&bytes) else { return false };
    for (i, x) in s.v.iter().enumerate() {
        pl.shared.set(i, *x);
    }
    pl.check_layout();
    pl.rescan();
    true
}

// ------------------------------------------------------------------- latency, ports, render

static EXT_LATENCY: clap_plugin_latency = clap_plugin_latency { get: Some(latency_get) };

unsafe extern "C" fn latency_get(p: *const clap_plugin) -> u32 {
    // not from the engine: the audio thread may be replacing its decks as the host asks. The
    // latency only changes in `activate`, which stores it.
    unsafe { this(p) }.reported_latency.load(Ordering::Acquire)
}

static EXT_AUDIO_PORTS: clap_plugin_audio_ports = clap_plugin_audio_ports { count: Some(ports_count), get: Some(ports_get) };

unsafe extern "C" fn ports_count(_p: *const clap_plugin, _is_input: bool) -> u32 {
    1
}

unsafe extern "C" fn ports_get(_p: *const clap_plugin, index: u32, is_input: bool, info: *mut clap_audio_port_info) -> bool {
    if index != 0 || info.is_null() {
        return false;
    }
    unsafe {
        let info = &mut *info;
        info.id = 0;
        write_cstr(info.name.as_mut_ptr(), info.name.len(), if is_input { "Line in" } else { "Line out" });
        info.flags = CLAP_AUDIO_PORT_IS_MAIN;
        info.channel_count = 2;
        info.port_type = CLAP_PORT_STEREO.as_ptr();
        info.in_place_pair = 0;
    }
    true
}

static EXT_RENDER: clap_plugin_render = clap_plugin_render { has_hard_realtime_requirement: Some(render_hard), set: Some(render_set) };

unsafe extern "C" fn render_hard(_p: *const clap_plugin) -> bool {
    false
}

unsafe extern "C" fn render_set(p: *const clap_plugin, mode: clap_plugin_render_mode) -> bool {
    unsafe { this(p) }.shared.set_offline(mode == CLAP_RENDER_OFFLINE);
    true
}

// --------------------------------------------------------------------------- preset load

static EXT_PRESET_LOAD: clap_plugin_preset_load = clap_plugin_preset_load { from_location: Some(preset_from_location) };

unsafe extern "C" fn preset_from_location(p: *const clap_plugin, kind: clap_preset_discovery_location_kind, location: *const c_char, key: *const c_char) -> bool {
    let pl = unsafe { this(p) };
    if kind != CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN || key.is_null() {
        return false;
    }
    let Ok(k) = (unsafe { CStr::from_ptr(key) }).to_str() else { return false };
    let Some((index, preset)) = presets::by_key(k) else { return false };
    let mut s = pl.shared.settings();
    preset.apply(&mut s);
    s.set(PRESET, (index + 1) as f64);
    for (i, x) in s.v.iter().enumerate() {
        pl.shared.set(i, *x);
    }
    pl.check_layout();
    pl.rescan();
    pl.mark_dirty();
    if !pl.host_preset_load.is_null() {
        unsafe {
            if let Some(loaded) = (*pl.host_preset_load).loaded {
                loaded(pl.host, kind, location, key);
            }
        }
    }
    true
}

// ------------------------------------------------------------------ preset discovery

static PROVIDER_DESCRIPTOR: Static<clap_preset_discovery_provider_descriptor> = Static(clap_preset_discovery_provider_descriptor {
    clap_version: CLAP_VERSION,
    id: PROVIDER_ID.as_ptr(),
    name: c"Tayp presets".as_ptr(),
    vendor: VENDOR.as_ptr(),
});

static PRESET_FACTORY: Static<clap_preset_discovery_factory> = Static(clap_preset_discovery_factory {
    count: Some(discovery_count),
    get_descriptor: Some(discovery_descriptor),
    create: Some(discovery_create),
});

unsafe extern "C" fn discovery_count(_f: *const clap_preset_discovery_factory) -> u32 {
    1
}

unsafe extern "C" fn discovery_descriptor(_f: *const clap_preset_discovery_factory, index: u32) -> *const clap_preset_discovery_provider_descriptor {
    if index == 0 { &PROVIDER_DESCRIPTOR.0 } else { null() }
}

struct Provider {
    clap: clap_preset_discovery_provider,
    indexer: *const clap_preset_discovery_indexer,
}

unsafe extern "C" fn discovery_create(
    _f: *const clap_preset_discovery_factory,
    indexer: *const clap_preset_discovery_indexer,
    id: *const c_char,
) -> *const clap_preset_discovery_provider {
    if indexer.is_null() || id.is_null() || unsafe { CStr::from_ptr(id) } != PROVIDER_ID {
        return null();
    }
    let raw = Box::into_raw(Box::new(Provider {
        clap: clap_preset_discovery_provider {
            desc: &PROVIDER_DESCRIPTOR.0,
            provider_data: null_mut(),
            init: Some(provider_init),
            destroy: Some(provider_destroy),
            get_metadata: Some(provider_get_metadata),
            get_extension: Some(provider_get_extension),
        },
        indexer,
    }));
    unsafe {
        (*raw).clap.provider_data = raw as *mut c_void;
        &(*raw).clap
    }
}

unsafe extern "C" fn provider_init(p: *const clap_preset_discovery_provider) -> bool {
    let pr = unsafe { &*((*p).provider_data as *const Provider) };
    let location = clap_preset_discovery_location {
        flags: CLAP_PRESET_DISCOVERY_IS_FACTORY_CONTENT,
        name: c"Factory presets".as_ptr(),
        kind: CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN,
        location: null(),
    };
    unsafe {
        match (*pr.indexer).declare_location {
            Some(declare) => declare(pr.indexer, &location),
            None => false,
        }
    }
}

unsafe extern "C" fn provider_destroy(p: *const clap_preset_discovery_provider) {
    unsafe { drop(Box::from_raw((*p).provider_data as *mut Provider)) };
}

unsafe extern "C" fn provider_get_metadata(
    _p: *const clap_preset_discovery_provider,
    kind: clap_preset_discovery_location_kind,
    _location: *const c_char,
    receiver: *const clap_preset_discovery_metadata_receiver,
) -> bool {
    if kind != CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN || receiver.is_null() {
        return false;
    }
    let r = unsafe { &*receiver };
    let Some(begin) = r.begin_preset else { return false };
    let plugin_id = clap_universal_plugin_id { abi: c"clap".as_ptr(), id: PLUGIN_ID.as_ptr() };
    for preset in presets::PRESETS.iter() {
        let (Ok(name), Ok(key)) = (CString::new(preset.name), CString::new(preset.load_key())) else { continue };
        let (Ok(description), Ok(category)) = (CString::new(preset.description), CString::new(preset.category)) else { continue };
        unsafe {
            if !begin(receiver, name.as_ptr(), key.as_ptr()) {
                break;
            }
            if let Some(f) = r.add_plugin_id {
                f(receiver, &plugin_id);
            }
            if let Some(f) = r.set_flags {
                f(receiver, CLAP_PRESET_DISCOVERY_IS_FACTORY_CONTENT);
            }
            if let Some(f) = r.set_description {
                f(receiver, description.as_ptr());
            }
            if let Some(f) = r.add_feature {
                f(receiver, category.as_ptr());
            }
            if let Some(f) = r.add_creator {
                f(receiver, VENDOR.as_ptr());
            }
        }
    }
    true
}

unsafe extern "C" fn provider_get_extension(_p: *const clap_preset_discovery_provider, _id: *const c_char) -> *const c_void {
    null()
}

// --------------------------------------------------------------------------------- editor

/// Queue `edits` as the plugin's editor would (for hosts' and the editor's tests).
///
/// # Safety
/// `p` must be a plugin made by this library's factory.
#[doc(hidden)]
pub unsafe fn editor_edits(p: *const clap_plugin, edits: &[gui::view::Edit]) {
    let pl = unsafe { this(p) };
    for e in edits {
        if let gui::view::Edit::Set(id, v) = *e {
            if id != PRESET {
                pl.shared.set(id, v);
            }
        }
        pl.edits.push(*e);
    }
}

static EXT_GUI: clap_plugin_gui = clap_plugin_gui {
    is_api_supported: Some(gui_is_api_supported),
    get_preferred_api: Some(gui_get_preferred_api),
    create: Some(gui_create),
    destroy: Some(gui_destroy),
    set_scale: Some(gui_set_scale),
    get_size: Some(gui_get_size),
    can_resize: Some(gui_can_resize),
    get_resize_hints: Some(gui_get_resize_hints),
    adjust_size: Some(gui_adjust_size),
    set_size: Some(gui_set_size),
    set_parent: Some(gui_set_parent),
    set_transient: Some(gui_set_transient),
    suggest_title: Some(gui_suggest_title),
    show: Some(gui_show),
    hide: Some(gui_hide),
};

/// The window system of this platform.
#[cfg(target_os = "linux")]
const GUI_API: &CStr = CLAP_WINDOW_API_X11;
#[cfg(target_os = "windows")]
const GUI_API: &CStr = CLAP_WINDOW_API_WIN32;
#[cfg(target_os = "macos")]
const GUI_API: &CStr = CLAP_WINDOW_API_COCOA;

unsafe extern "C" fn gui_is_api_supported(_p: *const clap_plugin, api: *const c_char, floating: bool) -> bool {
    !floating && !api.is_null() && unsafe { CStr::from_ptr(api) } == GUI_API
}

unsafe extern "C" fn gui_get_preferred_api(_p: *const clap_plugin, api: *mut *const c_char, floating: *mut bool) -> bool {
    unsafe {
        *api = GUI_API.as_ptr();
        *floating = false;
    }
    true
}

unsafe extern "C" fn gui_create(p: *const clap_plugin, api: *const c_char, floating: bool) -> bool {
    if !unsafe { gui_is_api_supported(p, api, floating) } {
        return false;
    }
    unsafe { *this(p).gui_api.get() = Some(GUI_API) };
    true
}

unsafe extern "C" fn gui_destroy(p: *const clap_plugin) {
    let pl = unsafe { this(p) };
    unsafe {
        *pl.editor.get() = None;
        *pl.gui_api.get() = None;
    }
}

unsafe extern "C" fn gui_set_scale(p: *const clap_plugin, scale: f64) -> bool {
    // macOS works in points and scales by itself
    if cfg!(target_os = "macos") || !(scale > 0.0) {
        return false;
    }
    unsafe { *this(p).gui_scale.get() = scale };
    true
}

fn gui_pixels(pl: &Plugin) -> (u32, u32) {
    let scale = if cfg!(target_os = "macos") { 1.0 } else { unsafe { *pl.gui_scale.get() } };
    gui::size(scale)
}

unsafe extern "C" fn gui_get_size(p: *const clap_plugin, width: *mut u32, height: *mut u32) -> bool {
    let (w, h) = gui_pixels(unsafe { this(p) });
    unsafe {
        *width = w;
        *height = h;
    }
    true
}

unsafe extern "C" fn gui_can_resize(_p: *const clap_plugin) -> bool {
    false
}

unsafe extern "C" fn gui_get_resize_hints(_p: *const clap_plugin, _hints: *mut clap_gui_resize_hints) -> bool {
    false
}

unsafe extern "C" fn gui_adjust_size(p: *const clap_plugin, width: *mut u32, height: *mut u32) -> bool {
    unsafe { gui_get_size(p, width, height) }
}

unsafe extern "C" fn gui_set_size(p: *const clap_plugin, width: u32, height: u32) -> bool {
    gui_pixels(unsafe { this(p) }) == (width, height)
}

unsafe extern "C" fn gui_set_parent(p: *const clap_plugin, window: *const clap_window) -> bool {
    let pl = unsafe { this(p) };
    if window.is_null() {
        return false;
    }
    let w = unsafe { &*window };
    let raw = unsafe { parent_handle(w) };
    let Some(raw) = raw else { return false };
    let scale = unsafe { *pl.gui_scale.get() };
    let host = gui::HostRef::new(pl.host, pl.host_params);
    let editor = gui::Editor::open(&gui::Parent(raw), scale, pl.shared.clone(), pl.edits.clone(), host);
    let ok = editor.is_some();
    unsafe { *pl.editor.get() = editor };
    ok
}

/// The host's window as a raw handle of this platform.
unsafe fn parent_handle(w: &clap_window) -> Option<raw_window_handle::RawWindowHandle> {
    if w.api.is_null() || unsafe { CStr::from_ptr(w.api) } != GUI_API {
        return None;
    }
    #[cfg(target_os = "linux")]
    {
        let id = unsafe { w.specific.x11 };
        (id != 0).then(|| raw_window_handle::RawWindowHandle::Xlib(raw_window_handle::XlibWindowHandle::new(id)))
    }
    #[cfg(target_os = "windows")]
    {
        let hwnd = unsafe { w.specific.win32 } as isize;
        std::num::NonZeroIsize::new(hwnd).map(|h| raw_window_handle::RawWindowHandle::Win32(raw_window_handle::Win32WindowHandle::new(h)))
    }
    #[cfg(target_os = "macos")]
    {
        let view = unsafe { w.specific.cocoa };
        std::ptr::NonNull::new(view).map(|v| raw_window_handle::RawWindowHandle::AppKit(raw_window_handle::AppKitWindowHandle::new(v)))
    }
}

unsafe extern "C" fn gui_set_transient(_p: *const clap_plugin, _window: *const clap_window) -> bool {
    false
}

unsafe extern "C" fn gui_suggest_title(_p: *const clap_plugin, _title: *const c_char) {}

unsafe extern "C" fn gui_show(p: *const clap_plugin) -> bool {
    unsafe { &*this(p).editor.get() }.as_ref().is_some_and(|e| e.show())
}

unsafe extern "C" fn gui_hide(p: *const clap_plugin) -> bool {
    unsafe { &*this(p).editor.get() }.as_ref().is_some_and(|e| e.hide())
}
