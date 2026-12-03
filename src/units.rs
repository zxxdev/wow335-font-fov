//! The units' outline, `unit_outline` in the ini, with the retail client's
//! Outline Mode choices:
//!
//!   0  off (the default)
//!   1  quest objectives: the living creatures a quest in your log still
//!      wants, the nearest 16 within 80 yards, in yellow (pick.rs)
//!   2  quest objectives and the unit under the mouse (retail's default)
//!   3  quest objectives, the unit under the mouse and the target
//!
//! The mouse's and the target's take the colour the client's own target
//! frame gives them, and start bright, then settle (pick::flash). Four times a second (from Present) it
//! looks for what to outline, and at once when the mouse or the target
//! changes. With nothing to outline (no quest in the log, none of their
//! creatures in sight, nothing under the mouse) it does nothing else: a
//! draw costs one flag read. So it can stay on in the ini on a character
//! that never quests. With something to outline, each indexed draw is
//! asked which model it belongs to (batch.rs, from the stack) and those of
//! the outlined models are stamped and composed (ring.rs).
//!
//! Nothing of the client's code is patched: DrawIndexedPrimitive and
//! EndScene are entries in the device's copied vtable (lib.rs), and the
//! vertex shader set is seen from the hook phi.rs already has; the ring
//! goes in at the interface's first draw (`interface_begins`). Nothing of
//! the client's memory is written. The stack is this thread's own and is
//! read directly; so are the batch contexts, once the system has said their
//! memory is readable (`context_fields`); the rest of the client's heap
//! through ReadProcessMemory (mem.rs). The client's own functions are
//! called, from its own thread, for what it alone knows: the player's GUID
//! (0x4d3790), an object from a GUID (0x4d4db0), a unit's colour in the
//! target frame (0x521bf0), and whether a quest wants a creature
//! (0x5e2370, the question its tooltips ask). Before any of it, the bytes this relies
//! on are compared with build 12340's: another build, or a client patched
//! there, and it stays off (one line in the log).

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use crate::batch::{self, Finder};
use crate::pick::{self, Mem};
use crate::{HRESULT, Ptr, dev_orig, log, mem, ring, settings};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadStackLimits(low: *mut usize, high: *mut usize);
}

const DEV_END_SCENE: usize = 42;
const DEV_GET_VERTEX_SHADER: usize = 93;

/// The code relied on, as build 12340 has it.
const CODE: [(u32, &[u8]); 6] = [
    // 0x8203b0's prologue (batch.rs): push ebp; mov ebp,esp; sub esp,0x10;
    // push esi; mov esi,ecx. The frame layout the context is read by.
    (
        0x0082_03b0,
        &[0x55, 0x8b, 0xec, 0x83, 0xec, 0x10, 0x56, 0x8b, 0xf1],
    ),
    // The batch loop's call to it, returning to batch::RETURN:
    // mov ecx,esi; call 0x8203b0.
    (0x0082_3a81, &[0x8b, 0xce, 0xe8, 0x28, 0xc9, 0xff, 0xff]),
    // GetObjectByGuid: push ebp; mov ebp,esp; mov ecx,fs:[0x2c];
    // mov eax,[0xd439bc] (the object manager's TLS index, read here too).
    (
        GET_OBJECT,
        &[
            0x55, 0x8b, 0xec, 0x64, 0x8b, 0x0d, 0x2c, 0x00, 0x00, 0x00, 0xa1, 0xbc, 0x39, 0xd4,
            0x00,
        ],
    ),
    // The active player's GUID: mov ecx,fs:[0x2c]; mov eax,[0xd439bc].
    (
        ACTIVE_PLAYER,
        &[
            0x64, 0x8b, 0x0d, 0x2c, 0x00, 0x00, 0x00, 0xa1, 0xbc, 0x39, 0xd4, 0x00,
        ],
    ),
    // Whether a quest wants a creature: push ebp; mov ebp,esp;
    // mov eax,0x1024; call _chkstk (4 KiB of stack, which it has here).
    (
        QUEST_WANTS,
        &[
            0x55, 0x8b, 0xec, 0xb8, 0x24, 0x10, 0x00, 0x00, 0xe8, 0xd3, 0x97, 0xe2, 0xff,
        ],
    ),
    // The colour the target frame gives a unit (behind Lua's
    // UnitSelectionColor, 0x60da00): push ebp; mov ebp,esp; push ecx;
    // mov ecx,[0xbd0cb4]; test cl,1 (its colour table made yet?).
    (
        SELECTION_COLOR,
        &[
            0x55, 0x8b, 0xec, 0x51, 0x8b, 0x0d, 0xb4, 0x0c, 0xbd, 0x00, 0xf6, 0xc1, 0x01,
        ],
    ),
];
const GET_OBJECT: u32 = 0x004d_4db0;
const ACTIVE_PLAYER: u32 = 0x004d_3790;
const QUEST_WANTS: u32 = 0x005e_2370;
const SELECTION_COLOR: u32 = 0x0052_1bf0;
/// Where the object manager's thread-local slot is found.
const TLS_INDEX: u32 = 0x00d4_39bc;
const TLS_MANAGER: u32 = 8;
/// The GUIDs of the unit under the mouse and of the target.
const MOUSEOVER_GUID: u32 = 0x00bd_07a0;
const TARGET_GUID: u32 = 0x00bd_07b0;
/// What 0x5e2370 writes the tooltip's line into: 0x1068 bytes at least.
const QUEST_BUFFER: usize = 0x1100;

/// How often what to outline is looked for, and how often the log hears.
const SCAN_EVERY: Duration = Duration::from_millis(250);
const LOG_EVERY: Duration = Duration::from_secs(30);
/// This thread's stack, from the probe up, at most (16 KiB).
const STACK_WORDS: usize = 4096;

/// Whether the client is the one these addresses are for; asked once.
fn known_client() -> bool {
    static K: OnceLock<bool> = OnceLock::new();
    *K.get_or_init(|| {
        let ok = CODE
            .iter()
            .all(|&(at, code)| mem::read(at, code.len()).is_some_and(|b| b == code));
        log(&format!(
            "unit_outline: {}",
            if ok {
                "the client is build 12340 where the outline needs it"
            } else {
                "this client is not build 12340 where the outline needs it; unit_outline stays off"
            }
        ));
        ok
    })
}

/// Something to outline: set from Present, read at each draw.
static ON: AtomicBool = AtomicBool::new(false);
/// The interface's vertex shader: the last one set when a frame ends.
static UI_VS: AtomicUsize = AtomicUsize::new(0);
/// The vertex shader set now (from phi's hook).
static VS: AtomicUsize = AtomicUsize::new(0);
/// Whether this frame's draws are timed: one frame in TIME_EVERY, so that
/// the clock is not read twice a draw on every frame.
static TIMED: AtomicBool = AtomicBool::new(false);
const TIME_EVERY: u32 = 8;

struct Pick {
    /// The models to outline, their colours and flashes.
    targets: Vec<pick::Outline>,
    /// The unit under the mouse and the target, by GUID, and since when:
    /// watched every frame, so that a new one is outlined at once.
    mouseover: (u64, Instant),
    target: (u64, Instant),
    /// A model seen in a draw: which of the targets it is or hangs from.
    owners: HashMap<u32, Option<usize>>,
    /// A creature's entry: whether a quest in the log wants it.
    wanted: HashMap<u32, bool>,
    log_signature: u64,
    last_scan: Option<Instant>,
    /// Memory found committed and readable, as [start, end): where the
    /// batch contexts are read directly (see `context_fields`).
    readable: Vec<(u32, u32)>,
    stats: Stats,
}

#[derive(Default)]
struct Stats {
    since: Option<Instant>,
    frames: u32,
    /// Time in composing, and in looking for what to outline (the longest
    /// look too: one frame pays for it).
    compose: Duration,
    scan: Duration,
    longest_scan: Duration,
}

/// The draws' counts, kept by the game's thread that makes them (and that
/// reads them, from Present): no lock at each draw.
#[derive(Clone, Copy, Default)]
struct DrawStats {
    probed: u64,
    stamped: u64,
    /// Over the timed frames only.
    timed_frames: u32,
    timed: Duration,
}

thread_local! {
    static DRAWS: std::cell::Cell<DrawStats> = const {
        std::cell::Cell::new(DrawStats {
            probed: 0,
            stamped: 0,
            timed_frames: 0,
            timed: Duration::ZERO,
        })
    };
    static FINDER: std::cell::RefCell<Finder> = const { std::cell::RefCell::new(Finder::new()) };
}

fn pick() -> MutexGuard<'static, Pick> {
    static P: OnceLock<Mutex<Pick>> = OnceLock::new();
    P.get_or_init(|| {
        Mutex::new(Pick {
            targets: Vec::new(),
            mouseover: (0, Instant::now()),
            target: (0, Instant::now()),
            owners: HashMap::new(),
            wanted: HashMap::new(),
            log_signature: 0,
            last_scan: None,
            readable: Vec::new(),
            stats: Stats::default(),
        })
    })
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}

/// Whether the outline's hooks went into the device's vtable.
static INSTALLED: AtomicBool = AtomicBool::new(false);

/// The outline's hooks, asked when the device is made (the ini read by
/// then). With `unit_outline` at 0 none: DrawIndexedPrimitive and EndScene
/// stay the device's own, and no code of the outline runs at all. Turning
/// it on then takes a restart of the game (the log says so).
pub fn hooks() -> Vec<(usize, usize)> {
    let on = mode() != 0;
    INSTALLED.store(on, Relaxed);
    if !on {
        log("unit_outline: 0 when the game started, so not installed at all");
        return Vec::new();
    }
    vec![
        (
            ring::DRAW_INDEXED_PRIMITIVE,
            draw_indexed_primitive as *const () as usize,
        ),
        (DEV_END_SCENE, end_scene as *const () as usize),
    ]
}

/// `unit_outline` as a whole mode, 0 for anything not a positive number.
fn mode() -> u32 {
    let m = settings::UNIT_OUTLINE.get();
    if m.is_finite() && m > 0.0 {
        m as u32
    } else {
        0
    }
}

// ---- the client's memory and functions ---------------------------------

struct Rpm;

impl Mem for Rpm {
    fn u32(&self, addr: u32) -> Option<u32> {
        mem::u32_at(addr)
    }
    fn bytes(&self, addr: u32, len: usize) -> Option<Vec<u8>> {
        mem::read(addr, len)
    }
}

fn active_player() -> u64 {
    let f: unsafe extern "C" fn() -> u64 = unsafe { std::mem::transmute(ACTIVE_PLAYER as usize) };
    unsafe { f() }
}

fn object(guid: u64, mask: u32) -> Option<u32> {
    if guid == 0 {
        return None;
    }
    let f: unsafe extern "C" fn(u64, u32, *const u8, i32) -> *mut c_void =
        unsafe { std::mem::transmute(GET_OBJECT as usize) };
    let p = unsafe { f(guid, mask, c"unit_outline".as_ptr() as *const u8, 0) };
    (!p.is_null()).then_some(p as u32)
}

/// A unit or a player from its GUID.
fn unit(guid: u64) -> Option<u32> {
    object(guid, pick::TYPE_UNIT).or_else(|| object(guid, pick::TYPE_PLAYER))
}

/// The colour the client's target frame would give the unit `guid`,
/// 0xAARRGGBB: __cdecl (const GUID*, colour out, 0), as Lua's
/// UnitSelectionColor calls it. It weighs what the frame weighs (the unit's
/// reaction to the player, not the player's to it, a tapped unit, a player
/// not flagged for PvP), so the outline agrees with the frame.
fn selection_color(guid: u64) -> Option<u32> {
    if guid == 0 {
        return None;
    }
    let f: unsafe extern "C" fn(*const u64, *mut u32, u32) -> u32 =
        unsafe { std::mem::transmute(SELECTION_COLOR as usize) };
    let mut argb = 0u32;
    unsafe { f(&guid, &mut argb, 0) };
    (argb != 0).then_some(argb)
}

fn quest_wants(quest: u32, entry: u32) -> bool {
    let f: unsafe extern "C" fn(u32, u32, *mut u8) -> u32 =
        unsafe { std::mem::transmute(QUEST_WANTS as usize) };
    let mut buf = vec![0u8; QUEST_BUFFER];
    unsafe { f(quest, entry, buf.as_mut_ptr()) != 0 }
}

/// The object manager, from the game thread's own TLS slot.
fn object_manager() -> Option<u32> {
    let tls: u32;
    unsafe {
        std::arch::asm!(
            "mov {}, dword ptr fs:[0x2c]",
            out(reg) tls,
            options(nostack, readonly, preserves_flags)
        );
    }
    let index = mem::u32_at(TLS_INDEX)?;
    let slot = mem::u32_at(tls.wrapping_add(index.wrapping_mul(4)))?;
    mem::u32_at(slot.wrapping_add(TLS_MANAGER)).filter(|&m| m != 0)
}

fn model_of(obj: u32) -> Option<u32> {
    mem::u32_at(obj.wrapping_add(pick::OBJ_MODEL)).filter(|&m| m != 0)
}

fn position(obj: u32) -> Option<[f32; 3]> {
    let b = mem::read(obj.wrapping_add(pick::OBJ_POSITION), 12)?;
    let f = |i: usize| f32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap());
    Some([f(0), f(1), f(2)])
}

/// A line in the log the first time only.
fn once(said: &AtomicBool, msg: impl FnOnce() -> String) {
    if !said.swap(true, Relaxed) {
        log(&msg());
    }
}

// ---- what to outline ----------------------------------------------------

/// The models to outline now, their colours and flashes.
fn scan(mode: u32, p: &mut Pick) -> Vec<pick::Outline> {
    static SAID_POSITION: AtomicBool = AtomicBool::new(false);
    static SAID_NEAR: AtomicBool = AtomicBool::new(false);
    let mut found = Vec::new();
    let guid = active_player();
    let Some(me) = object(guid, pick::TYPE_PLAYER) else {
        return pick::outlined(found);
    };
    // The camera's near plane, for the ring's depth (ring.rs).
    let near = crate::camera::near_plane();
    ring::set_near(near.unwrap_or(0.0));
    once(&SAID_NEAR, || match near {
        Some(n) => format!("unit_outline: the camera's near plane is {n} yards"),
        None => "unit_outline: the camera's near plane does not read; taking 0.2".into(),
    });
    // Distances only where the player's own position reads as one.
    let here = position(me).filter(|&h| pick::plausible(h));
    once(&SAID_POSITION, || match here {
        Some(h) => format!(
            "unit_outline: the player is at {:.1} {:.1} {:.1}; the nearest are outlined",
            h[0], h[1], h[2]
        ),
        None => "unit_outline: the player's position does not read; not sorted by distance".into(),
    });
    let distance = |obj: u32| {
        let there = position(obj).filter(|&t| pick::plausible(t))?;
        Some(pick::distance(here?, there))
    };
    let Some(my_desc) = mem::u32_at(me.wrapping_add(pick::OBJ_DESC)) else {
        return pick::outlined(found);
    };
    let words = pick::QUEST_SLOTS * pick::QUEST_SLOT_WORDS;
    let log: Vec<u32> = mem::read(my_desc.wrapping_add(pick::DESC_QUEST_LOG), 4 * words)
        .map(|b| {
            b.chunks(4)
                .map(|w| u32::from_le_bytes(w.try_into().unwrap()))
                .collect()
        })
        .unwrap_or_default();
    let signature = pick::log_signature(&log);
    if signature != p.log_signature {
        p.log_signature = signature;
        p.wanted.clear();
    }
    let quests = pick::open_quests(&log);

    let mgr = if quests.is_empty() {
        None
    } else {
        object_manager()
    };
    if let Some(mgr) = mgr {
        let objs = pick::objects(&Rpm, mgr);
        // The dead are no longer wanted, whatever the quest says of their
        // kind: their corpses would be outlined until they despawn.
        for c in pick::creatures(&Rpm, &objs).into_iter().filter(|c| c.alive) {
            let wanted = *p
                .wanted
                .entry(c.entry)
                .or_insert_with(|| quests.iter().any(|&q| quest_wants(q, c.entry)));
            if let (true, Some(model)) = (wanted, model_of(c.obj)) {
                found.push(pick::Candidate {
                    model,
                    color: pick::QUEST,
                    distance: distance(c.obj),
                    always: false,
                    quest: true,
                    flash: None,
                });
            }
        }
    }

    // As retail: 2 the unit under the mouse, 3 the target as well, in the
    // colour of the client's own target frame (a quest objective's stays
    // yellow: pick::outlined) and starting bright. The mouse's first: of the
    // same unit, its flash wins.
    let watched = [
        (mode >= 2, p.mouseover, pick::MOUSEOVER_FADE),
        (mode >= 3, p.target, pick::TARGET_FADE),
    ];
    for (on, (guid, since), fade) in watched {
        let Some(obj) = on.then(|| unit(guid)).flatten() else {
            continue;
        };
        let Some(model) = model_of(obj) else {
            continue;
        };
        // Neutral yellow if the client gives no colour.
        let color = selection_color(guid).map_or([1.0, 1.0, 0.0, pick::SETTLED], pick::selection);
        found.push(pick::Candidate {
            model,
            color,
            distance: None,
            always: true,
            quest: false,
            flash: Some((since, fade)),
        });
    }
    pick::outlined(found)
}

/// The GUIDs under the mouse and targeted, in one read (they are 16 bytes
/// apart).
fn watched_guids() -> (u64, u64) {
    let span = (TARGET_GUID - MOUSEOVER_GUID) as usize + 8;
    mem::read(MOUSEOVER_GUID, span)
        .map(|b| {
            let at = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
            (at(0), at(span - 8))
        })
        .unwrap_or((0, 0))
}

/// Once a frame (Present): look again every SCAN_EVERY, and the log.
pub fn tick() {
    let mode = mode();
    if !INSTALLED.load(Relaxed) {
        // Off at the start: nothing of it is hooked, so nothing to do even
        // if the ini says otherwise now.
        static SAID: AtomicBool = AtomicBool::new(false);
        if mode != 0 {
            once(&SAID, || {
                "unit_outline: was 0 when the game started; restart the game to turn it on".into()
            });
        }
        return;
    }
    if mode == 0 || !known_client() {
        if ON.swap(false, Relaxed) {
            let mut p = pick();
            p.targets.clear();
            p.owners.clear();
        }
        return;
    }
    let mut p = pick();
    if ON.load(Relaxed) {
        p.stats.frames += 1;
        // The frame that ends here was timed or not; the next one is if
        // its number comes round.
        if TIMED.load(Relaxed) {
            DRAWS.with(|d| {
                let mut s = d.get();
                s.timed_frames += 1;
                d.set(s);
            });
        }
        TIMED.store(p.stats.frames.is_multiple_of(TIME_EVERY), Relaxed);
    }
    // The mouse and the target are looked at every frame (one read): a new
    // one is outlined at once, not up to a quarter of a second later.
    let mut changed = false;
    if mode >= 2 {
        let (mouseover, target) = watched_guids();
        let now = Instant::now();
        if mouseover != p.mouseover.0 {
            p.mouseover = (mouseover, now);
            changed = true;
        }
        if mode >= 3 && target != p.target.0 {
            p.target = (target, now);
            changed = true;
        }
    }
    let scan_now = changed || p.last_scan.is_none_or(|t| t.elapsed() >= SCAN_EVERY);
    // The frame after a look searches the stack wider (batch::Finder).
    FINDER.with(|f| f.borrow_mut().widen(scan_now));
    if !scan_now {
        return;
    }
    p.last_scan = Some(Instant::now());
    // Asked again from time to time: memory can be given back.
    p.readable.clear();
    let t = Instant::now();
    let targets = scan(mode, &mut p);
    let took = t.elapsed();
    p.stats.scan += took;
    p.stats.longest_scan = p.stats.longest_scan.max(took);
    let was = p.targets.len();
    p.targets = targets;
    // Asked again at every look: a model freed and another made at its
    // address (a weapon changed, a creature gone and one come) must not
    // keep the old one's answer.
    p.owners.clear();
    let now = p.targets.len();
    if (was == 0) != (now == 0) {
        log(&format!(
            "unit_outline: {}",
            if now == 0 {
                "nothing to outline; idle".to_string()
            } else {
                format!("{now} to outline")
            }
        ));
    }
    ON.store(now != 0, Relaxed);
    if now != 0 {
        let s = &mut p.stats;
        let since = *s.since.get_or_insert_with(Instant::now);
        if since.elapsed() >= LOG_EVERY {
            let frames = s.frames.max(1) as f64;
            let us = |d: Duration| d.as_secs_f64() * 1e6 / frames;
            let d = DRAWS.with(|d| d.replace(DrawStats::default()));
            let draws_us = d.timed.as_secs_f64() * 1e6 / d.timed_frames.max(1) as f64;
            let c = ring::take_diag();
            log(&format!(
                "unit_outline: {now} outlined; a frame: {:.0} draws asked, {:.1} stamped; \
                 us a frame: {draws_us:.0} in the draws, {:.0} composing, {:.0} looking \
                 (the longest look {:.1} ms); stack searched to {} words",
                d.probed as f64 / frames,
                d.stamped as f64 / frames,
                us(s.compose),
                us(s.scan),
                s.longest_scan.as_secs_f64() * 1e3,
                FINDER.with(|f| f.borrow().limit()),
            ));
            log(&format!(
                "unit_outline: composed {} times when the interface began, {} at the frame's \
                 end; {} stamps came after it; {} times asked while drawing elsewhere; {} \
                 without a depth buffer; last viewport {}x{} z {}..{}, the world's max z {}",
                c.at_interface,
                c.at_end,
                c.late_stamps,
                c.elsewhere,
                c.without_depth,
                c.viewport.0,
                c.viewport.1,
                c.viewport.2,
                c.viewport.3,
                c.world_max_z,
            ));
            *s = Stats::default();
        }
    } else {
        p.stats = Stats::default();
    }
}

// ---- the draws ----------------------------------------------------------

thread_local! {
    /// This thread's stack, as [low, high): it does not move.
    static STACK: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

/// This thread's stack from here up to its base, at most STACK_WORDS.
#[inline(never)]
fn stack_above() -> Option<(&'static [u32], u32)> {
    let here = 0u32;
    let sp = std::hint::black_box(&here as *const u32) as usize;
    let (mut low, mut high) = STACK.with(|s| s.get());
    if high == 0 {
        unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
        STACK.with(|s| s.set((low, high)));
    }
    if sp < low || sp >= high {
        return None;
    }
    let n = ((high - sp) / 4).min(STACK_WORDS);
    // Between a live frame and the stack's base: committed, this thread's.
    let words = unsafe { std::slice::from_raw_parts(sp as *const u32, n) };
    Some((words, sp as u32))
}

/// MEMORY_BASIC_INFORMATION, 32-bit.
#[repr(C)]
#[derive(Default)]
struct RegionInfo {
    base: usize,
    allocation_base: usize,
    allocation_protect: u32,
    size: usize,
    state: u32,
    protect: u32,
    kind: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn VirtualQuery(addr: *const c_void, info: *mut RegionInfo, len: usize) -> usize;
}

/// The committed, readable region `addr` lies in, as [start, end).
fn readable_region(addr: u32) -> Option<(u32, u32)> {
    const MEM_COMMIT: u32 = 0x1000;
    const READABLE: u32 = 0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80;
    const GUARD_OR_NONE: u32 = 0x100 | 0x01;
    let mut info = RegionInfo::default();
    let got = unsafe {
        VirtualQuery(
            addr as usize as *const c_void,
            &mut info,
            std::mem::size_of::<RegionInfo>(),
        )
    };
    let ok = got != 0
        && info.state == MEM_COMMIT
        && info.protect & READABLE != 0
        && info.protect & GUARD_OR_NONE == 0;
    ok.then(|| {
        let start = info.base as u32;
        (start, start.saturating_add(info.size as u32))
    })
}

/// A batch context's draw-list entry and model, [ctx+0x50] and [ctx+0x60].
///
/// These are read at every draw inside a model's batch, a few hundred
/// times a frame, so not through ReadProcessMemory (a trip into the kernel
/// each): directly, once the region they lie in has been asked of the
/// system (VirtualQuery) and found committed and readable. The answer is
/// kept until the next look for what to outline (a quarter of a second),
/// and the contexts are the client's long-lived scenes.
fn context_fields(p: &mut Pick, ctx: u32) -> Option<(u32, u32)> {
    let start = ctx.checked_add(batch::CONTEXT_ENTRY)?;
    let end = ctx.checked_add(batch::CONTEXT_MODEL + 4)?;
    let inside = |&(a, b): &(u32, u32)| start >= a && end <= b;
    if !p.readable.iter().any(inside) {
        let r = readable_region(start).filter(inside)?;
        if p.readable.len() >= 8 {
            p.readable.remove(0);
        }
        p.readable.push(r);
    }
    let read = |a: u32| unsafe { std::ptr::read_volatile(a as usize as *const u32) };
    Some((
        read(ctx + batch::CONTEXT_ENTRY),
        read(ctx + batch::CONTEXT_MODEL),
    ))
}

/// The colour to stamp this draw in, if it is an outlined model's.
fn draw_color() -> Option<[f32; 4]> {
    let (words, sp) = stack_above()?;
    let ctx = FINDER.with(|f| f.borrow_mut().find(words, sp))?;
    let mut p = pick();
    let (entry, model) = context_fields(&mut p, ctx)?;
    if model == 0 {
        return None;
    }
    let owner = match p.owners.get(&model) {
        Some(&o) => o,
        None => {
            // First time this model is seen since the targets changed: is
            // the context what it seems (its draw list names the same
            // model), and whose is the model?
            if mem::u32_at(entry.wrapping_add(batch::ENTRY_MODEL)) != Some(model) {
                return None;
            }
            let models: Vec<u32> = p.targets.iter().map(|t| t.model).collect();
            let o = batch::owner(model, &models, |m| {
                mem::u32_at(m.wrapping_add(batch::MODEL_PARENT))
            });
            p.owners.insert(model, o);
            o
        }
    };
    // Its strength now: settled, or still easing from a flash.
    owner.map(|i| {
        let t = &p.targets[i];
        let mut c = t.color;
        if let Some((since, fade)) = t.flash {
            c[3] = pick::flash(c[3], since.elapsed().as_secs_f32(), fade);
        }
        c
    })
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
        unsafe { std::mem::transmute(dev_orig(ring::DRAW_INDEXED_PRIMITIVE)) };
    if ON.load(Relaxed) {
        let t = TIMED.load(Relaxed).then(Instant::now);
        if ring::pending() && interface_begins(dev) {
            let c = Instant::now();
            unsafe { ring::compose(dev, false) };
            pick().stats.compose += c.elapsed();
        }
        let stamped = draw_color().is_some_and(|c| unsafe {
            ring::stamp(
                dev,
                ty,
                base_vertex,
                min_index,
                vertices,
                start_index,
                primitives,
                &c,
            )
        });
        DRAWS.with(|d| {
            let mut s = d.get();
            s.probed += 1;
            s.stamped += stamped as u64;
            if let Some(t) = t {
                s.timed += t.elapsed();
            }
            d.set(s);
        });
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

unsafe extern "system" fn end_scene(dev: Ptr) -> HRESULT {
    let f: unsafe extern "system" fn(Ptr) -> HRESULT =
        unsafe { std::mem::transmute(dev_orig(DEV_END_SCENE)) };
    if ON.load(Relaxed) {
        let t = Instant::now();
        // The interface draws last, so the vertex shader set now is its.
        let get: unsafe extern "system" fn(Ptr, *mut usize) -> HRESULT =
            unsafe { std::mem::transmute(dev_orig(DEV_GET_VERTEX_SHADER)) };
        let mut vs = 0usize;
        if unsafe { get(dev, &mut vs) } >= 0 && vs != 0 {
            if UI_VS.swap(vs, Relaxed) != vs {
                log(&format!(
                    "unit_outline: the interface's vertex shader is {vs:#x}"
                ));
            }
            // GetVertexShader added a reference.
            let release: unsafe extern "system" fn(usize) -> u32 =
                unsafe { std::mem::transmute(*(*(vs as *const *const usize)).add(2)) };
            unsafe { release(vs) };
        }
        unsafe { ring::end_frame(dev) };
        pick().stats.compose += t.elapsed();
    } else {
        // Turned off with something stamped: the next frame starts clean.
        unsafe { ring::end_frame(dev) };
    }
    unsafe { f(dev) }
}

/// From phi's SetVertexShader hook: the shader set now.
pub fn vertex_shader_set(vs: Ptr) {
    if INSTALLED.load(Relaxed) {
        VS.store(vs as usize, Relaxed);
    }
}

/// Whether this draw is the interface's first: the interface's vertex
/// shader, and no depth test. The shader alone is not enough: the client
/// draws its target's selection circle on the ground with it too, in the
/// middle of the world, and where that falls among the units depends on
/// where the camera looks (seen in the game: with a target, the outline
/// went away looking one way only). The circle is tested against the
/// depth buffer; the interface is not.
fn interface_begins(dev: Ptr) -> bool {
    let vs = VS.load(Relaxed);
    vs != 0 && vs == UI_VS.load(Relaxed) && unsafe { ring::depth_test_off(dev) }
}

/// From phi's Reset hook, before the reset.
pub fn reset() {
    if INSTALLED.load(Relaxed) {
        ring::reset();
    }
}
