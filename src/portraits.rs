//! Portraits at 128x128 (`hd_portraits` in the ini; portrait.rs decides
//! what to write, this writes it). Unlike everything else in the proxy
//! this changes the client's code: four places, once, when the device is
//! made, and only if the setting is not 0 then (so from 0 to on takes a
//! restart, and back to 0 too). With 0 nothing is read or written.
//!
//! The device is made on the game's thread before anything is drawn, so
//! no portrait is being made while the code changes under it.

use std::ffi::c_void;
use std::sync::Once;

use crate::portrait::{self, Refused, SIDE, TARGET_A, TARGET_B};
use crate::{log, mem, settings};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn VirtualProtect(addr: *mut c_void, len: usize, protect: u32, old: *mut u32) -> i32;
    fn FlushInstructionCache(process: *mut c_void, addr: *const c_void, len: usize) -> i32;
}

const PAGE_EXECUTE_READWRITE: u32 = 0x40;

/// In place of `call 0x4b8c80`: its 2nd and 3rd arguments (above the
/// return address: [esp+8], [esp+12]) become 0x80, and on to the client's
/// function, which returns to the call's caller. `push`/`ret` jumps
/// without a register, so whatever the client left in one gets there.
#[unsafe(naked)]
unsafe extern "C" fn widen_a() {
    core::arch::naked_asm!(
        "mov dword ptr [esp + 8], {side}",
        "mov dword ptr [esp + 12], {side}",
        "push {to}",
        "ret",
        side = const SIDE,
        to = const TARGET_A,
    )
}

/// In place of `call 0x4b9200`: its 1st and 2nd arguments ([esp+4],
/// [esp+8]) become 0x80, and on.
#[unsafe(naked)]
unsafe extern "C" fn widen_b() {
    core::arch::naked_asm!(
        "mov dword ptr [esp + 4], {side}",
        "mov dword ptr [esp + 8], {side}",
        "push {to}",
        "ret",
        side = const SIDE,
        to = const TARGET_B,
    )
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
        if settings::HD_PORTRAITS.get() == 0.0 {
            return;
        }
        let writes = match portrait::writes(
            mem::read,
            widen_a as *const () as usize as u32,
            widen_b as *const () as usize as u32,
        ) {
            Ok(w) => w,
            Err(Refused::Unreadable(at)) => {
                log(&format!("hd_portraits: {at:#x} cannot be read; left off"));
                return;
            }
            Err(Refused::Differs(at)) => {
                log(&format!(
                    "hd_portraits: the code at {at:#x} is not build 12340's (another build, \
                     or a Wow.exe already patched there); left off"
                ));
                return;
            }
        };
        // What was there, to put back if a later write fails: all four or
        // none.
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
                    "hd_portraits: {at:#x} would not open for writing; left off"
                ));
                return;
            }
        }
        log("hd_portraits: on, portraits at 128x128 (4 places of the client's code)");
    });
}
