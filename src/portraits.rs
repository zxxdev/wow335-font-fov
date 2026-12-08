//! Larger unit portraits (`portrait_size` in the ini; portrait.rs decides
//! what to write, this writes it). Unlike everything else in the proxy
//! this changes the client's code: four places (five for 256 and 512),
//! once, when the device is made, and only if the setting asks for a size
//! then (so a change takes a restart). With 0 nothing is read or written.
//!
//! The device is made on the game's thread before anything is drawn, so
//! no portrait is being made while the code changes under it.

use std::ffi::c_void;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use crate::portrait::{self, Refused, Stubs, TARGET_A, TARGET_B, TARGET_MASK};
use crate::{log, mem, settings};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn VirtualProtect(addr: *mut c_void, len: usize, protect: u32, old: *mut u32) -> i32;
    fn FlushInstructionCache(process: *mut c_void, addr: *const c_void, len: usize) -> i32;
}

const PAGE_EXECUTE_READWRITE: u32 = 0x40;

/// The side the stubs pass, set before any call points at them.
static SIDE: AtomicU32 = AtomicU32::new(portrait::CLIENT_SIDE);

/// In place of `call 0x4b8c80`: its 2nd and 3rd arguments (above the
/// return address and the eax saved here: [esp+12], [esp+16]) become the
/// side, and on to the client's function, which returns to the call's
/// caller. `push`/`ret` jumps without a register, so whatever the client
/// left in one gets there.
#[unsafe(naked)]
unsafe extern "C" fn widen_a() {
    core::arch::naked_asm!(
        "push eax",
        "mov eax, dword ptr [{side}]",
        "mov dword ptr [esp + 12], eax",
        "mov dword ptr [esp + 16], eax",
        "pop eax",
        "push {to}",
        "ret",
        side = sym SIDE,
        to = const TARGET_A,
    )
}

/// In place of `call 0x4b9200`: its 1st and 2nd arguments ([esp+8],
/// [esp+12] with eax saved) become the side, and on.
#[unsafe(naked)]
unsafe extern "C" fn widen_b() {
    core::arch::naked_asm!(
        "push eax",
        "mov eax, dword ptr [{side}]",
        "mov dword ptr [esp + 8], eax",
        "mov dword ptr [esp + 12], eax",
        "pop eax",
        "push {to}",
        "ret",
        side = sym SIDE,
        to = const TARGET_B,
    )
}

/// In place of `call 0x6176a0` (side in eax, the mask's record back in
/// eax): the client's function, then `round` on what it gave, and that
/// back. ecx and edx are the callee's to lose, as for any call.
#[unsafe(naked)]
unsafe extern "C" fn mask() {
    core::arch::naked_asm!(
        "mov ecx, {to}",
        "call ecx",
        "push eax",
        "push eax",
        "call {round}",
        "add esp, 4",
        "pop eax",
        "ret",
        to = const TARGET_MASK,
        round = sym round,
    )
}

/// Whether the mask of the proxy's size is round already.
static ROUND: AtomicBool = AtomicBool::new(false);

/// The client's record for a mask (0x6176a0's): 4 bytes we leave alone,
/// the texel count, the texels (one alpha byte each). Filled once with the
/// disk: the client keeps that record for the process's life.
extern "C" fn round(record: u32) {
    if ROUND.load(Relaxed) || record == 0 {
        return;
    }
    let side = SIDE.load(Relaxed);
    let Some(b) = mem::read(record.wrapping_add(4), 8) else {
        return;
    };
    let count = u32::from_le_bytes(b[0..4].try_into().unwrap());
    let texels = u32::from_le_bytes(b[4..8].try_into().unwrap());
    // Not the record of this size: leave it as the client made it.
    if count != side * side || texels == 0 {
        return;
    }
    let disk = portrait::disk(side);
    unsafe {
        std::ptr::copy_nonoverlapping(disk.as_ptr(), texels as usize as *mut u8, disk.len());
    }
    ROUND.store(true, Relaxed);
    log(&format!("portrait_size: the {side}x{side} mask made round"));
}

/// Write `bytes` at `at` in the client's code; false if the page would not
/// open for writing.
fn put(at: u32, bytes: [u8; 4]) -> bool {
    let p = at as usize as *mut u8;
    let mut old = 0u32;
    unsafe {
        if VirtualProtect(p.cast(), 4, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, 4);
        VirtualProtect(p.cast(), 4, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), p.cast(), 4);
    }
    true
}

/// From the device's creation, after the ini was read: once a process.
pub fn install() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let setting = settings::PORTRAIT_SIZE.get();
        let Some(side) = portrait::side(setting) else {
            if setting != 0.0 && setting != portrait::CLIENT_SIDE as f32 {
                log(&format!(
                    "portrait_size: {setting} is not one of 128, 256, 512; the client's 64"
                ));
            }
            return;
        };
        let stubs = Stubs {
            widen_a: widen_a as *const () as usize as u32,
            widen_b: widen_b as *const () as usize as u32,
            mask: mask as *const () as usize as u32,
        };
        let writes = match portrait::writes(mem::read, side, &stubs) {
            Ok(w) => w,
            Err(Refused::Unreadable(at)) => {
                log(&format!("portrait_size: {at:#x} cannot be read; left off"));
                return;
            }
            Err(Refused::Differs(at)) => {
                log(&format!(
                    "portrait_size: the code at {at:#x} is not build 12340's (another build, \
                     or a Wow.exe already patched there); left off"
                ));
                return;
            }
        };
        SIDE.store(side, Relaxed);
        // What was there, to put back if a later write fails: all or none.
        let before: Vec<(u32, [u8; 4])> = writes
            .iter()
            .map(|&(at, _)| {
                let b = mem::read(at, 4).unwrap_or_default();
                (at, b.try_into().unwrap_or([0; 4]))
            })
            .collect();
        for (i, &(at, bytes)) in writes.iter().enumerate() {
            if !put(at, bytes) {
                for &(at, b) in before[..i].iter().rev() {
                    put(at, b);
                }
                log(&format!(
                    "portrait_size: {at:#x} would not open for writing; left off"
                ));
                return;
            }
        }
        log(&format!(
            "portrait_size: on, portraits at {side}x{side} ({} places of the client's code)",
            writes.len()
        ));
    });
}
