//! Portraits at 128x128 (src/portrait.rs): what is written into the
//! client's code, and when nothing is.

use std::collections::HashMap;

use crate::portrait::{
    CALL_A, CALL_B, PLACES, Refused, SIZE_EAX, SIZE_EDI, TARGET_A, TARGET_B, rel32, writes,
};

/// Where the proxy's two functions might be: above the client's code, as a
/// DLL is.
const WIDEN_A: u32 = 0x6d40_1230;
const WIDEN_B: u32 = 0x6d40_1250;

/// A client's memory: the bytes at each place, as build 12340 has them.
fn client() -> HashMap<u32, Vec<u8>> {
    PLACES.iter().map(|p| (p.at, p.code.to_vec())).collect()
}

fn reader(mem: &HashMap<u32, Vec<u8>>) -> impl Fn(u32, usize) -> Option<Vec<u8>> + '_ {
    move |at, len| mem.get(&at).filter(|b| b.len() == len).cloned()
}

fn word(b: [u8; 4]) -> u32 {
    u32::from_le_bytes(b)
}

#[test]
fn the_client_s_calls_land_where_its_disassembly_says() {
    // The rel32 in build 12340's bytes, read back with the same arithmetic
    // the writes use: a mistake in one would show in the other.
    let rel = |p: &crate::portrait::Place| {
        let f = p.field as usize;
        u32::from_le_bytes(p.code[f..f + 4].try_into().unwrap())
    };
    assert_eq!(rel(&CALL_A), rel32(CALL_A.at + CALL_A.field - 1, TARGET_A));
    assert_eq!(rel(&CALL_B), rel32(CALL_B.at + CALL_B.field - 1, TARGET_B));
    // And each is a call: e8 just before its rel32.
    assert_eq!(CALL_A.code[CALL_A.field as usize - 1], 0xe8);
    assert_eq!(CALL_B.code[CALL_B.field as usize - 1], 0xe8);
}

#[test]
fn on_build_12340_the_four_places_get_128() {
    let mem = client();
    let w = writes(reader(&mem), WIDEN_A, WIDEN_B).unwrap();
    assert_eq!(w.len(), 4);
    // The two sizes: the 0x40 of `mov eax/edi, 0x40`, in place.
    assert_eq!(w[0], (0x0061_6e0a, [0x80, 0, 0, 0]));
    assert_eq!(w[1], (0x0061_9faf, [0x80, 0, 0, 0]));
    // The two calls now land on the proxy's functions.
    assert_eq!(w[2].0, 0x0061_80e9);
    assert_eq!(0x0061_80ed_u32.wrapping_add(word(w[2].1)), WIDEN_A);
    assert_eq!(w[3].0, 0x0061_9b73);
    assert_eq!(0x0061_9b77_u32.wrapping_add(word(w[3].1)), WIDEN_B);
}

#[test]
fn each_write_is_the_field_its_place_names() {
    // The bytes replaced are what the place says they are: a size of 0x40,
    // or a call's rel32 (after e8).
    let mem = client();
    let w = writes(reader(&mem), WIDEN_A, WIDEN_B).unwrap();
    for (p, (at, _)) in [&SIZE_EAX, &SIZE_EDI, &CALL_A, &CALL_B].iter().zip(&w) {
        assert_eq!(*at, p.at + p.field);
        assert!(p.field as usize + 4 <= p.code.len());
    }
    assert_eq!(&SIZE_EAX.code[4..8], &[0x40, 0, 0, 0]);
    assert_eq!(&SIZE_EDI.code[6..10], &[0x40, 0, 0, 0]);
}

#[test]
fn a_target_below_the_call_wraps() {
    // A function below the call: the rel32 is negative, as the client's
    // own are.
    assert_eq!(rel32(0x0061_80e8, 0x004b_8c80), 0xffea_0b93);
    assert_eq!(rel32(0x1000, 0x1005), 0);
}

#[test]
fn a_wow_exe_already_patched_is_left_alone() {
    // An "HD128" Wow.exe: the call already goes to its own code past the
    // end of .text, at 0x9de3c8.
    let mut mem = client();
    let b = mem.get_mut(&CALL_B.at).unwrap();
    b[9..13].copy_from_slice(&rel32(0x0061_9b72, 0x009d_e3c8).to_le_bytes());
    assert_eq!(
        writes(reader(&mem), WIDEN_A, WIDEN_B),
        Err(Refused::Differs(CALL_B.at))
    );
    // And one with only a size changed.
    let mut mem = client();
    mem.get_mut(&SIZE_EDI.at).unwrap()[6] = 0x80;
    assert_eq!(
        writes(reader(&mem), WIDEN_A, WIDEN_B),
        Err(Refused::Differs(SIZE_EDI.at))
    );
}

#[test]
fn nothing_is_written_when_any_place_is_missing_or_different() {
    // Every place checked before the first write: the last one differing
    // still means none.
    for p in PLACES {
        let mut mem = client();
        mem.get_mut(&p.at).unwrap()[0] ^= 0xff;
        assert_eq!(
            writes(reader(&mem), WIDEN_A, WIDEN_B),
            Err(Refused::Differs(p.at))
        );
        let mut mem = client();
        mem.remove(&p.at);
        assert_eq!(
            writes(reader(&mem), WIDEN_A, WIDEN_B),
            Err(Refused::Unreadable(p.at))
        );
    }
}
