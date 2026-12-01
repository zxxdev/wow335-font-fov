//! The camera's field of view, from `fov` in the ini (fov.rs decides what
//! to write; this reads and writes). Called once a frame, from Present.
//!
//! Where the camera is, in build 12340, as its own code has it:
//!
//!   GetActiveCamera (0x4f5960):  mov eax,[0xb7436c]; test eax,eax; je +7;
//!                                mov eax,[eax+0x7e20]; ret; xor eax,eax; ret
//!   CSimpleCamera, 0x5fee70:     fld dword [ecx+0x40]; ret
//!   CSimpleCamera, 0x5ff500:     [ecx+0x138] + [ecx+0x40], kept within
//!                                (0, 3.124]: the field of view drawn with
//!
//! So the world frame's pointer at 0xb7436c, its camera at +0x7e20, the
//! field of view in radians at +0x40. That function's bytes are compared
//! with these before anything is read or written: another build, or a
//! client patched there, and the setting does nothing (one line in the
//! log). Nothing of the client's runs: two pointers are read and one
//! float is written, through ReadProcessMemory and WriteProcessMemory on
//! this process, so an unmapped address is an error, not a crash. What
//! keeps a wrong but mapped one from being written is the check of those
//! bytes and that the value read is one the client could draw with.
//!
//! With `fov` at 0 (the default) nothing is read or written at all.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use crate::fov::{self, Fov};
use crate::{log, mem, settings};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn WriteProcessMemory(
        process: *mut c_void,
        addr: *mut c_void,
        buf: *const c_void,
        len: usize,
        written: *mut usize,
    ) -> i32;
}

const GET_ACTIVE_CAMERA: u32 = 0x004f_5960;
/// GetActiveCamera's bytes in 12340 (the disassembly above).
const GET_ACTIVE_CAMERA_CODE: [u8; 19] = [
    0xa1, 0x6c, 0x43, 0xb7, 0x00, // mov eax,[0xb7436c]
    0x85, 0xc0, // test eax,eax
    0x74, 0x07, // je +7
    0x8b, 0x80, 0x20, 0x7e, 0x00, 0x00, // mov eax,[eax+0x7e20]
    0xc3, // ret
    0x33, 0xc0, // xor eax,eax
    0xc3, // ret
];
const WORLD_FRAME: u32 = 0x00b7_436c;
const CAMERA: u32 = 0x7e20;
const FIELD_OF_VIEW: u32 = 0x40;
/// The client's own limit on what it draws with (0x5ff500).
const CLIENT_MAX: f32 = 3.124_139_3;

/// Whether the client is the one these addresses are for; asked once.
fn known_client() -> bool {
    static K: OnceLock<bool> = OnceLock::new();
    *K.get_or_init(|| {
        let ok = mem::read(GET_ACTIVE_CAMERA, GET_ACTIVE_CAMERA_CODE.len())
            .is_some_and(|b| b == GET_ACTIVE_CAMERA_CODE);
        log(&format!(
            "fov: {}",
            if ok {
                "camera found where build 12340 has it"
            } else {
                "this client's camera is not where build 12340 has it; fov stays off"
            }
        ));
        ok
    })
}

/// The camera's near plane, just before its field of view (+0x38), if the
/// client is the one these addresses are for and it reads as one. Read,
/// never written: the units' outline (ring.rs) needs it to turn yards into
/// depth.
pub fn near_plane() -> Option<f32> {
    if !known_client() {
        return None;
    }
    let frame = mem::u32_at(WORLD_FRAME).filter(|&p| p != 0)?;
    let camera = mem::u32_at(frame.wrapping_add(CAMERA)).filter(|&p| p != 0)?;
    let near = f32::from_bits(mem::u32_at(camera.wrapping_add(NEAR_PLANE))?);
    (near.is_finite() && near > 0.01 && near < 10.0).then_some(near)
}
const NEAR_PLANE: u32 = 0x38;

/// The camera now and the field of view it holds, if both read.
fn camera_now() -> Option<(u32, f32)> {
    let frame = mem::u32_at(WORLD_FRAME).filter(|&p| p != 0)?;
    let camera = mem::u32_at(frame.wrapping_add(CAMERA)).filter(|&p| p != 0)?;
    let held = f32::from_bits(mem::u32_at(camera.wrapping_add(FIELD_OF_VIEW))?);
    Some((camera, held))
}

fn write(camera: u32, radians: f32) -> bool {
    let mut put = 0usize;
    let ok = unsafe {
        WriteProcessMemory(
            GetCurrentProcess(),
            camera.wrapping_add(FIELD_OF_VIEW) as usize as *mut c_void,
            &radians as *const f32 as *const c_void,
            4,
            &mut put,
        )
    };
    ok != 0 && put == 4
}

static WRITES: AtomicU64 = AtomicU64::new(0);
static NOT_A_FOV: AtomicBool = AtomicBool::new(false);
static WRITE_FAILED: AtomicBool = AtomicBool::new(false);

/// A line in the log the first time only: these could come every frame.
fn once(said: &AtomicBool, msg: &str) {
    if !said.swap(true, Relaxed) {
        log(msg);
    }
}

fn state() -> &'static Mutex<Fov> {
    static S: Mutex<Fov> = Mutex::new(Fov::new());
    &S
}

/// Once a frame (Present). The game's thread, so the camera is not being
/// drawn with meanwhile; the write shows from the next frame.
pub fn tick() {
    let setting = settings::FOV.get();
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    // Off and nothing of ours in the camera: not even a read.
    if !s.needs_read(setting) {
        return;
    }
    if !known_client() {
        return;
    }
    let Some((camera, held)) = camera_now() else {
        s.step(0, 0.0, setting);
        return;
    };
    // A value the client would not draw with is not a field of view: the
    // address is not a camera after all. Leave it and say so, once.
    if held.is_nan() || held <= 0.0 || held > CLIENT_MAX {
        once(
            &NOT_A_FOV,
            &format!("fov: camera holds {held}, not a field of view; left alone"),
        );
        return;
    }
    // Said in the log: the first write, the first on a new camera (after a
    // loading screen) and giving the client's back.
    let first = !s.holds_ours() || camera != s.camera();
    let before = s.clone();
    if let Some(r) = s.step(camera, held, setting) {
        if !write(camera, r) {
            // As if this frame had not happened: the next one asks again,
            // a value of ours to give back included.
            *s = before;
            once(
                &WRITE_FAILED,
                &format!("fov: write to camera {camera:#x} failed"),
            );
        } else {
            let n = WRITES.fetch_add(1, Relaxed) + 1;
            if first || fov::target(setting).is_none() {
                log(&format!(
                    "fov: camera {camera:#x}, {:.1} degrees (the client's {:.1})",
                    r.to_degrees(),
                    s.original().to_degrees()
                ));
            } else if n.is_power_of_two() {
                // A client that put its own back every frame would show
                // here as a run of doublings.
                log(&format!("fov: {n} writes so far"));
            }
        }
    }
}
