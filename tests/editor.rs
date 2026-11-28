//! The editor as the host sees it: its window system and size, and what the person changes in it
//! reaching the host as gestures and values, so the host can show and record them.

mod common;

use clap_sys::events::*;
use clap_sys::ext::gui::*;
use clap_sys::ext::params::*;
use common::*;
use std::ffi::c_void;
use std::ptr::null_mut;
use tayp::gui::view::{Edit, View, H, W};
use tayp::params::*;
use tayp::presets::PRESETS;

#[test]
fn the_editor_offers_its_window_system_and_a_fixed_size() {
    let inst = Instance::new();
    let g: &clap_plugin_gui = inst.ext(CLAP_EXT_GUI);
    unsafe {
        let api = if cfg!(target_os = "linux") { CLAP_WINDOW_API_X11 } else if cfg!(target_os = "windows") { CLAP_WINDOW_API_WIN32 } else { CLAP_WINDOW_API_COCOA };
        assert!(g.is_api_supported.unwrap()(inst.plugin, api.as_ptr(), false));
        assert!(!g.is_api_supported.unwrap()(inst.plugin, api.as_ptr(), true), "no floating window");
        assert!(!g.is_api_supported.unwrap()(inst.plugin, c"wayland".as_ptr(), false) || cfg!(not(target_os = "linux")));
        assert!(g.create.unwrap()(inst.plugin, api.as_ptr(), false));
        if cfg!(not(target_os = "macos")) {
            assert!(g.set_scale.unwrap()(inst.plugin, 2.0));
        }
        let (mut w, mut h) = (0u32, 0u32);
        assert!(g.get_size.unwrap()(inst.plugin, &mut w, &mut h));
        let scale = if cfg!(target_os = "macos") { 1.0 } else { 2.0 };
        assert_eq!((w, h), ((W as f64 * scale) as u32, (H as f64 * scale) as u32));
        assert!(!g.can_resize.unwrap()(inst.plugin));
        assert!(!g.set_size.unwrap()(inst.plugin, w + 10, h));
        // a parent of another window system is refused
        let bad = clap_window { api: c"none".as_ptr(), specific: clap_window_handle { ptr: null_mut::<c_void>() } };
        assert!(!g.set_parent.unwrap()(inst.plugin, &bad));
        g.destroy.unwrap()(inst.plugin);
    }
}

/// The edits a click on the line of `id` makes in a fresh view.
fn click(s: &Settings, id: usize) -> Vec<Edit> {
    let mut v = View::new();
    // find the line on the chain page by scanning the window
    for y in (40..560).step_by(4) {
        for x in (20..1160).step_by(20) {
            v.moved(s, (x as f32, y as f32), false);
            let e = v.pressed(s);
            v.released();
            if e.first() == Some(&Edit::Begin(id)) {
                return e;
            }
            if !e.is_empty() {
                v = View::new();
            }
        }
    }
    panic!("no line for {}", SPECS[id].key);
}

#[test]
fn what_is_changed_in_the_editor_reaches_the_host_as_a_gesture() {
    let inst = Instance::new();
    // the cassette's record amplifier has the Dolby B switch
    let mut s = Settings::default();
    s.set(FORMAT, 1.0);
    let edits = click(&s, DOLBY_RECORD);
    assert_eq!(edits, vec![Edit::Begin(DOLBY_RECORD), Edit::Set(DOLBY_RECORD, 1.0), Edit::End(DOLBY_RECORD)]);
    let (gestures, values) = send(&inst, &edits);
    assert_eq!(gestures, vec![(DOLBY_RECORD as u32, true), (DOLBY_RECORD as u32, false)]);
    assert_eq!(values, vec![(DOLBY_RECORD as u32, 1.0)]);
    assert_eq!(inst.value(DOLBY_RECORD), 1.0);
}

#[test]
fn a_preset_chosen_in_the_editor_sets_and_reports_its_values() {
    let inst = Instance::new();
    let k = PRESETS.iter().position(|p| p.name == "Reel 19: Studio Copy").unwrap();
    let edits = vec![Edit::Begin(PRESET), Edit::Set(PRESET, (k + 1) as f64), Edit::End(PRESET)];
    let (_, values) = send(&inst, &edits);
    assert!(values.contains(&(FORMAT as u32, 3.0)), "the machine changes to the reel");
    assert!(values.contains(&(PRESET as u32, (k + 1) as f64)));
    assert_eq!(inst.value(FORMAT), 3.0);
}

/// Hand `edits` to the plugin as its editor would, let the host flush, and collect what the
/// plugin reports: gestures (id, begin) and values.
fn send(inst: &Instance, edits: &[Edit]) -> (Vec<(u32, bool)>, Vec<(u32, f64)>) {
    unsafe { tayp::editor_edits(inst.plugin, edits) };
    let p: &clap_plugin_params = inst.ext(CLAP_EXT_PARAMS);
    let mut out = Collected::default();
    let list = clap_output_events { ctx: &mut out as *mut Collected as *mut c_void, try_push: Some(collect) };
    let input = InEvents::new(&[]);
    unsafe { p.flush.unwrap()(inst.plugin, &input.list(), &list) };
    (out.gestures, out.values)
}

#[derive(Default)]
struct Collected {
    gestures: Vec<(u32, bool)>,
    values: Vec<(u32, f64)>,
}

unsafe extern "C" fn collect(l: *const clap_output_events, ev: *const clap_event_header) -> bool {
    let c = unsafe { &mut *((*l).ctx as *mut Collected) };
    let t = unsafe { (*ev).type_ };
    if t == CLAP_EVENT_PARAM_GESTURE_BEGIN || t == CLAP_EVENT_PARAM_GESTURE_END {
        let g = unsafe { &*(ev as *const clap_event_param_gesture) };
        c.gestures.push((g.param_id, t == CLAP_EVENT_PARAM_GESTURE_BEGIN));
    } else if t == CLAP_EVENT_PARAM_VALUE {
        let v = unsafe { &*(ev as *const clap_event_param_value) };
        c.values.push((v.param_id, v.value));
    }
    true
}
