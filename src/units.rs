//! The units' outline, `unit_outline` in the ini (0, the default, off).
//!
//! For now a probe and nothing drawn: for each indexed draw it finds the
//! model the draw belongs to (batch.rs, from the stack), and every few
//! seconds says in the log how many draws a frame were inside a model's
//! batch and how many were the target's. That is the way the outline will
//! know what to draw around, seen to work in the client first.
//!
//! Nothing of the client's code is patched: DrawIndexedPrimitive is one
//! more entry in the device's copied vtable (lib.rs). The stack is this
//! thread's own and is read directly, between where the probe runs and the
//! stack's base; the client's heap only through ReadProcessMemory
//! (mem.rs). Once every few seconds, and only with a target, the client's
//! own lookup from a GUID to its object is called (0x4d4db0), as the
//! client calls it from its own thread.
//!
//! Before any of it, the bytes this relies on are compared with build
//! 12340's: another build, or a client patched there, and the probe stays
//! off (one line in the log).

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::batch::{self, Seen};
use crate::{HRESULT, Ptr, dev_orig, log, mem, settings};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadStackLimits(low: *mut usize, high: *mut usize);
}

const DEV_DRAW_INDEXED_PRIMITIVE: usize = 82;

/// 0x8203b0's prologue (batch.rs): the frame layout the context is read by.
const BATCH_FN: u32 = 0x0082_03b0;
const BATCH_FN_CODE: [u8; 9] = [
    0x55, // push ebp
    0x8b, 0xec, // mov ebp,esp
    0x83, 0xec, 0x10, // sub esp,0x10
    0x56, // push esi
    0x8b, 0xf1, // mov esi,ecx
];
/// The loop's call to it, which returns to batch::RETURN.
const BATCH_CALL: u32 = 0x0082_3a81;
const BATCH_CALL_CODE: [u8; 7] = [
    0x8b, 0xce, // mov ecx,esi
    0xe8, 0x28, 0xc9, 0xff, 0xff, // call 0x8203b0
];
/// The client's object from a GUID: __cdecl (guid, type mask, tag, 0).
const GET_OBJECT: u32 = 0x004d_4db0;
const GET_OBJECT_CODE: [u8; 12] = [
    0x55, // push ebp
    0x8b, 0xec, // mov ebp,esp
    0x64, 0x8b, 0x0d, 0x2c, 0x00, 0x00, 0x00, // mov ecx,fs:[0x2c]
    0xa1, 0xbc, // mov eax,[0xd439bc]
];
const TYPE_UNIT: u32 = 0x08;
const TYPE_PLAYER: u32 = 0x10;
/// The target's GUID, and a unit object's model.
const TARGET_GUID: u32 = 0x00bd_07b0;
const UNIT_MODEL: u32 = 0xb4;

/// How far up the stack the return address is looked for: 16 KiB.
const STACK_WORDS: usize = 4096;
/// How often the log hears from the probe.
const EVERY: Duration = Duration::from_secs(5);

/// Whether the client is the one these addresses are for; asked once.
fn known_client() -> bool {
    static K: OnceLock<bool> = OnceLock::new();
    *K.get_or_init(|| {
        let same = |at: u32, code: &[u8]| mem::read(at, code.len()).is_some_and(|b| b == code);
        let ok = same(BATCH_FN, &BATCH_FN_CODE)
            && same(BATCH_CALL, &BATCH_CALL_CODE)
            && same(GET_OBJECT, &GET_OBJECT_CODE);
        log(&format!(
            "unit_outline: {}",
            if ok {
                "the client draws models where build 12340 does"
            } else {
                "this client does not draw models where build 12340 does; unit_outline stays off"
            }
        ));
        ok
    })
}

/// Set once a frame (Present), read at each draw.
static ON: AtomicBool = AtomicBool::new(false);

struct State {
    seen: Seen,
    since: Option<Instant>,
    probe: Duration,
    said_first: bool,
}

fn state() -> &'static Mutex<State> {
    static S: Mutex<State> = Mutex::new(State {
        seen: Seen {
            frames: 0,
            draws: 0,
            in_batch: 0,
            mismatched: 0,
            models: Vec::new(),
        },
        since: None,
        probe: Duration::ZERO,
        said_first: false,
    });
    &S
}

pub fn hooks() -> [(usize, usize); 1] {
    [(
        DEV_DRAW_INDEXED_PRIMITIVE,
        draw_indexed_primitive as *const () as usize,
    )]
}

unsafe extern "system" fn draw_indexed_primitive(
    dev: Ptr,
    ty: u32,
    base_vertex: i32,
    min_index: u32,
    vertices: u32,
    start_index: u32,
    primitives: u32,
) -> HRESULT {
    let f: unsafe extern "system" fn(Ptr, u32, i32, u32, u32, u32, u32) -> HRESULT =
        unsafe { std::mem::transmute(dev_orig(DEV_DRAW_INDEXED_PRIMITIVE)) };
    if ON.load(Relaxed) {
        probe();
    }
    unsafe {
        f(
            dev,
            ty,
            base_vertex,
            min_index,
            vertices,
            start_index,
            primitives,
        )
    }
}

/// This thread's stack from here up to its base, at most STACK_WORDS.
#[inline(never)]
fn stack_above() -> Option<(&'static [u32], u32)> {
    let here = 0u32;
    let sp = std::hint::black_box(&here as *const u32) as usize;
    let (mut low, mut high) = (0usize, 0usize);
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
    if sp < low || sp >= high {
        return None;
    }
    let n = ((high - sp) / 4).min(STACK_WORDS);
    // Between a live frame and the stack's base: committed, this thread's.
    let words = unsafe { std::slice::from_raw_parts(sp as *const u32, n) };
    Some((words, sp as u32))
}

fn probe() {
    let t = Instant::now();
    let ctx = stack_above().and_then(|(words, sp)| batch::context(words, sp));
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    match ctx {
        None => s.seen.draw(),
        Some(ctx) => {
            // [ctx+0x50] the draw list's entry, [ctx+0x60] the model: one read.
            let span = (batch::CONTEXT_MODEL - batch::CONTEXT_ENTRY) as usize;
            let fields = mem::read(ctx.wrapping_add(batch::CONTEXT_ENTRY), span + 4);
            let (entry, model) = match fields {
                Some(b) => (word(&b, 0), word(&b, span / 4)),
                None => (0, 0),
            };
            let listed = mem::u32_at(entry.wrapping_add(batch::ENTRY_MODEL));
            if model != 0 && listed == Some(model) {
                s.seen.model_draw(model);
                if !s.said_first {
                    s.said_first = true;
                    log(&format!(
                        "unit_outline: first draw inside a model's batch: context {ctx:#x}, model {model:#x}"
                    ));
                }
            } else {
                s.seen.mismatch();
            }
        }
    }
    s.probe += t.elapsed();
}

fn word(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap())
}

/// The target's GUID and model, if there is a target and both read.
fn target() -> Option<(u64, u32)> {
    let b = mem::read(TARGET_GUID, 8)?;
    let guid = u64::from_le_bytes(b.try_into().ok()?);
    if guid == 0 {
        return None;
    }
    let get: unsafe extern "C" fn(u64, u32, *const u8, i32) -> *mut c_void =
        unsafe { std::mem::transmute(GET_OBJECT as usize) };
    let tag = c"unit_outline".as_ptr() as *const u8;
    let mut obj = unsafe { get(guid, TYPE_UNIT, tag, 0) };
    if obj.is_null() {
        obj = unsafe { get(guid, TYPE_PLAYER, tag, 0) };
    }
    if obj.is_null() {
        return None;
    }
    let model = mem::u32_at((obj as u32).wrapping_add(UNIT_MODEL)).filter(|&m| m != 0)?;
    Some((guid, model))
}

/// Once a frame (Present): whether to probe, and the log every EVERY.
pub fn tick() {
    let on = settings::UNIT_OUTLINE.get() != 0.0 && known_client();
    let was = ON.swap(on, Relaxed);
    if !on {
        if was {
            *state().lock().unwrap_or_else(|e| e.into_inner()) = fresh();
        }
        return;
    }
    let due = {
        let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
        s.seen.frames += 1;
        s.since.get_or_insert_with(Instant::now).elapsed() >= EVERY
    };
    if !due {
        return;
    }
    // The client's lookup outside the lock: nothing it does draws, but it
    // need not be known.
    let target = target();
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    let frames = s.seen.frames.max(1) as f64;
    let secs = s.since.map_or(0.0, |t| t.elapsed().as_secs_f64());
    let per = |n: u64| n as f64 / frames;
    let parent = |m: u32| mem::u32_at(m.wrapping_add(batch::MODEL_PARENT));
    let of_target = match target {
        Some((guid, model)) => format!(
            "target {guid:#018x}, model {model:#x}: {:.1} draws a frame",
            per(s.seen.draws_of(model, parent))
        ),
        None => "no target".into(),
    };
    log(&format!(
        "unit_outline: {} frames in {secs:.1} s; a frame: {:.0} draws, {:.0} in a model's batch \
         ({} models in all), {:.1} mismatched; {of_target}; probe {:.0} us a frame",
        s.seen.frames,
        per(s.seen.draws),
        per(s.seen.in_batch),
        s.seen.models.len(),
        per(s.seen.mismatched),
        s.probe.as_secs_f64() * 1e6 / frames,
    ));
    let said_first = s.said_first;
    *s = fresh();
    s.said_first = said_first;
}

fn fresh() -> State {
    State {
        seen: Seen::default(),
        since: None,
        probe: Duration::ZERO,
        said_first: false,
    }
}
