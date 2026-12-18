//! A small CLAP host for the tests: it loads the plugin through `clap_entry` and drives it as a
//! DAW would, through the factory and the extensions.
#![allow(dead_code)]

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::events::*;
use clap_sys::ext::params::*;
use clap_sys::ext::preset_load::*;
use clap_sys::ext::render::*;
use clap_sys::ext::state::*;
use clap_sys::ext::latency::*;
use clap_sys::factory::plugin_factory::*;
use clap_sys::factory::preset_discovery::*;
use clap_sys::fixedpoint::CLAP_SECTIME_FACTOR;
use clap_sys::host::clap_host;
use clap_sys::plugin::clap_plugin;
use clap_sys::process::*;
use clap_sys::stream::*;
use clap_sys::version::CLAP_VERSION;
use std::ffi::{c_char, c_void, CStr};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};

pub static RESTARTS: AtomicUsize = AtomicUsize::new(0);
pub static RESCANS: AtomicUsize = AtomicUsize::new(0);

static HOST_PARAMS: clap_host_params = clap_host_params { rescan: Some(host_rescan), clear: None, request_flush: None };

unsafe extern "C" fn host_rescan(_h: *const clap_host, _flags: u32) {
    RESCANS.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "C" fn host_get_extension(_h: *const clap_host, id: *const c_char) -> *const c_void {
    if unsafe { CStr::from_ptr(id) } == CLAP_EXT_PARAMS {
        &HOST_PARAMS as *const _ as *const c_void
    } else {
        null()
    }
}

unsafe extern "C" fn host_request_restart(_h: *const clap_host) {
    RESTARTS.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "C" fn host_noop(_h: *const clap_host) {}

pub struct Host(Box<clap_host>);
unsafe impl Send for Host {}

pub fn host() -> Host {
    Host(Box::new(clap_host {
        clap_version: CLAP_VERSION,
        host_data: null_mut(),
        name: c"test host".as_ptr(),
        vendor: c"tests".as_ptr(),
        url: c"".as_ptr(),
        version: c"1".as_ptr(),
        get_extension: Some(host_get_extension),
        request_restart: Some(host_request_restart),
        request_process: Some(host_noop),
        request_callback: Some(host_noop),
    }))
}

/// One plugin instance and the host it lives in.
pub struct Instance {
    pub host: Host,
    pub plugin: *const clap_plugin,
    pub rate: f64,
    pub max_frames: usize,
}
unsafe impl Send for Instance {}

pub fn entry() -> &'static clap_sys::entry::clap_plugin_entry {
    &tayp::clap_entry
}

impl Instance {
    pub fn new() -> Self {
        let e = entry();
        unsafe {
            assert!(e.init.unwrap()(c"".as_ptr()));
            let f = e.get_factory.unwrap()(CLAP_PLUGIN_FACTORY_ID.as_ptr()) as *const clap_plugin_factory;
            assert!(!f.is_null());
            assert_eq!((*f).get_plugin_count.unwrap()(f), 1);
            let host = host();
            let plugin = (*f).create_plugin.unwrap()(f, &*host.0, tayp::PLUGIN_ID.as_ptr());
            assert!(!plugin.is_null());
            assert!((*plugin).init.unwrap()(plugin));
            Self { host, plugin, rate: 0.0, max_frames: 0 }
        }
    }

    pub fn ext<T>(&self, id: &CStr) -> &'static T {
        unsafe {
            let p = (*self.plugin).get_extension.unwrap()(self.plugin, id.as_ptr()) as *const T;
            assert!(!p.is_null(), "extension {id:?}");
            &*p
        }
    }

    pub fn activate(&mut self, rate: f64, max_frames: usize) {
        unsafe {
            assert!((*self.plugin).activate.unwrap()(self.plugin, rate, 1, max_frames as u32));
            assert!((*self.plugin).start_processing.unwrap()(self.plugin));
        }
        self.rate = rate;
        self.max_frames = max_frames;
    }

    pub fn deactivate(&mut self) {
        unsafe {
            (*self.plugin).stop_processing.unwrap()(self.plugin);
            (*self.plugin).deactivate.unwrap()(self.plugin);
        }
    }

    pub fn latency(&self) -> usize {
        let l: &clap_plugin_latency = self.ext(CLAP_EXT_LATENCY);
        unsafe { l.get.unwrap()(self.plugin) as usize }
    }

    pub fn value(&self, id: usize) -> f64 {
        let p: &clap_plugin_params = self.ext(CLAP_EXT_PARAMS);
        let mut v = f64::NAN;
        unsafe { assert!(p.get_value.unwrap()(self.plugin, id as u32, &mut v)) };
        v
    }

    /// Set parameters outside processing (`params.flush`); returns what the plugin reported back.
    pub fn flush(&self, changes: &[(usize, f64)]) -> Vec<(u32, f64)> {
        let p: &clap_plugin_params = self.ext(CLAP_EXT_PARAMS);
        let input = InEvents::new(changes);
        let mut out = OutEvents::default();
        let out_list = out.list();
        unsafe { p.flush.unwrap()(self.plugin, &input.list(), &out_list) };
        out.events
    }

    pub fn set_offline(&self, offline: bool) {
        let r: &clap_plugin_render = self.ext(CLAP_EXT_RENDER);
        unsafe { assert!(r.set.unwrap()(self.plugin, if offline { CLAP_RENDER_OFFLINE } else { CLAP_RENDER_REALTIME })) };
    }

    /// Process one block of stereo input at song position `k` (samples), playing; parameter
    /// changes are given to the block as events.
    pub fn process(&self, left: &[f32], right: &[f32], k: Option<i64>, loop_start: Option<i64>, changes: &[(usize, f64)]) -> (Vec<f32>, Vec<f32>) {
        let n = left.len();
        let (mut il, mut ir) = (left.to_vec(), right.to_vec());
        let (mut ol, mut or) = (vec![0.0f32; n], vec![0.0f32; n]);
        let mut in_ptrs = [il.as_mut_ptr(), ir.as_mut_ptr()];
        let mut out_ptrs = [ol.as_mut_ptr(), or.as_mut_ptr()];
        let inb = clap_audio_buffer { data32: in_ptrs.as_mut_ptr(), data64: null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
        let mut outb = clap_audio_buffer { data32: out_ptrs.as_mut_ptr(), data64: null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
        let tr = k.map(|k| transport(k, loop_start, self.rate));
        let input = InEvents::new(changes);
        let mut out = OutEvents::default();
        let out_list = out.list();
        let in_list = input.list();
        let pr = clap_process {
            steady_time: -1,
            frames_count: n as u32,
            transport: tr.as_ref().map_or(null(), |t| t as *const _),
            audio_inputs: &inb,
            audio_outputs: &mut outb,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: &in_list,
            out_events: &out_list,
        };
        let status = unsafe { (*self.plugin).process.unwrap()(self.plugin, &pr) };
        assert_eq!(status, CLAP_PROCESS_CONTINUE);
        (ol, or)
    }

    pub fn save(&self) -> Vec<u8> {
        let s: &clap_plugin_state = self.ext(CLAP_EXT_STATE);
        let mut buf: Vec<u8> = Vec::new();
        let stream = clap_ostream { ctx: &mut buf as *mut Vec<u8> as *mut c_void, write: Some(ostream_write) };
        unsafe { assert!(s.save.unwrap()(self.plugin, &stream)) };
        buf
    }

    pub fn load(&self, bytes: &[u8]) -> bool {
        let s: &clap_plugin_state = self.ext(CLAP_EXT_STATE);
        let mut cursor = (bytes.to_vec(), 0usize);
        let stream = clap_istream { ctx: &mut cursor as *mut (Vec<u8>, usize) as *mut c_void, read: Some(istream_read) };
        unsafe { s.load.unwrap()(self.plugin, &stream) }
    }

    pub fn load_preset(&self, key: &str) -> bool {
        let pl: &clap_plugin_preset_load = self.ext(CLAP_EXT_PRESET_LOAD);
        let key = std::ffi::CString::new(key).unwrap();
        unsafe { pl.from_location.unwrap()(self.plugin, CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN, null(), key.as_ptr()) }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe { (*self.plugin).destroy.unwrap()(self.plugin) };
    }
}

/// The loop end the test host reports with a loop start (`i64::MIN`: none, as some hosts).
pub static LOOP_END: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(i64::MIN);

pub fn transport(k: i64, loop_start: Option<i64>, rate: f64) -> clap_event_transport {
    let loop_end = LOOP_END.load(Ordering::Relaxed);
    let secs = |k: i64| (k as f64 / rate * CLAP_SECTIME_FACTOR as f64).round() as i64;
    let mut flags = CLAP_TRANSPORT_IS_PLAYING | CLAP_TRANSPORT_HAS_SECONDS_TIMELINE;
    if loop_start.is_some() {
        flags |= CLAP_TRANSPORT_IS_LOOP_ACTIVE;
    }
    clap_event_transport {
        header: clap_event_header { size: std::mem::size_of::<clap_event_transport>() as u32, time: 0, space_id: CLAP_CORE_EVENT_SPACE_ID, type_: CLAP_EVENT_TRANSPORT, flags: 0 },
        flags,
        song_pos_beats: 0,
        song_pos_seconds: secs(k),
        tempo: 120.0,
        tempo_inc: 0.0,
        loop_start_beats: 0,
        loop_end_beats: 0,
        loop_start_seconds: loop_start.map_or(0, secs),
        loop_end_seconds: if loop_start.is_some() && loop_end != i64::MIN { secs(loop_end) } else { 0 },
        bar_start: 0,
        bar_number: 0,
        tsig_num: 4,
        tsig_denom: 4,
    }
}

unsafe extern "C" fn ostream_write(s: *const clap_ostream, buf: *const c_void, size: u64) -> i64 {
    let v = unsafe { &mut *((*s).ctx as *mut Vec<u8>) };
    // write in small pieces, as a host may
    let n = (size as usize).min(100);
    v.extend_from_slice(unsafe { std::slice::from_raw_parts(buf as *const u8, n) });
    n as i64
}

unsafe extern "C" fn istream_read(s: *const clap_istream, buf: *mut c_void, size: u64) -> i64 {
    let (v, at) = unsafe { &mut *((*s).ctx as *mut (Vec<u8>, usize)) };
    let n = (size as usize).min(v.len() - *at).min(77);
    unsafe { std::ptr::copy_nonoverlapping(v[*at..].as_ptr(), buf as *mut u8, n) };
    *at += n;
    n as i64
}

pub struct InEvents {
    events: Vec<clap_event_param_value>,
}

impl InEvents {
    pub fn new(changes: &[(usize, f64)]) -> Self {
        let events = changes
            .iter()
            .map(|&(id, value)| clap_event_param_value {
                header: clap_event_header { size: std::mem::size_of::<clap_event_param_value>() as u32, time: 0, space_id: CLAP_CORE_EVENT_SPACE_ID, type_: CLAP_EVENT_PARAM_VALUE, flags: 0 },
                param_id: id as u32,
                cookie: null_mut(),
                note_id: -1,
                port_index: -1,
                channel: -1,
                key: -1,
                value,
            })
            .collect();
        Self { events }
    }

    pub fn list(&self) -> clap_input_events {
        clap_input_events { ctx: self as *const Self as *mut c_void, size: Some(in_size), get: Some(in_get) }
    }
}

unsafe extern "C" fn in_size(l: *const clap_input_events) -> u32 {
    unsafe { (*((*l).ctx as *const InEvents)).events.len() as u32 }
}

unsafe extern "C" fn in_get(l: *const clap_input_events, i: u32) -> *const clap_event_header {
    let list = unsafe { &*((*l).ctx as *const InEvents) };
    &list.events[i as usize].header
}

#[derive(Default)]
pub struct OutEvents {
    pub events: Vec<(u32, f64)>,
}

impl OutEvents {
    pub fn list(&mut self) -> clap_output_events {
        clap_output_events { ctx: self as *mut Self as *mut c_void, try_push: Some(out_push) }
    }
}

unsafe extern "C" fn out_push(l: *const clap_output_events, ev: *const clap_event_header) -> bool {
    let o = unsafe { &mut *((*l).ctx as *mut OutEvents) };
    if unsafe { (*ev).type_ } == CLAP_EVENT_PARAM_VALUE {
        let pv = unsafe { &*(ev as *const clap_event_param_value) };
        o.events.push((pv.param_id, pv.value));
    }
    true
}

/// A loud sweep and a quiet tone per channel, from programme sample `k0`.
pub fn programme(k0: i64, n: usize, rate: f64) -> (Vec<f32>, Vec<f32>) {
    let at = |k: i64, c: f64| {
        let t = k as f64 / rate;
        (0.6 * (2.0 * std::f64::consts::PI * (150.0 * t + 200.0 * t * t)).sin() * (0.5 + 0.5 * (0.9 * t).sin())
            + 0.05 * (2.0 * std::f64::consts::PI * (900.0 + 300.0 * c) * t).sin()) as f32
    };
    ((0..n).map(|i| at(k0 + i as i64, 0.0)).collect(), (0..n).map(|i| at(k0 + i as i64, 1.0)).collect())
}
