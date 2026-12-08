//! Larger unit portraits (src/portrait.rs): what is written into the
//! client's code, when nothing is, and the round mask.

use std::collections::HashMap;

use crate::portrait::{
    CALL_A, CALL_B, CALL_MASK, PLACES, Place, Refused, SIZE_EAX, SIZE_EDI, Stubs, TARGET_A,
    TARGET_B, TARGET_MASK, client_has_mask, disk, rel32, side, writes,
};

/// Where the proxy's functions might be: above the client's code, as a
/// DLL is.
const STUBS: Stubs = Stubs {
    widen_a: 0x6d40_1230,
    widen_b: 0x6d40_1250,
    mask: 0x6d40_1270,
};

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

/// The address a call lands on once `w`, its rel32, is written.
fn lands(p: &Place, w: [u8; 4]) -> u32 {
    (p.at + p.field + 4).wrapping_add(word(w))
}

#[test]
fn the_settings_that_ask_for_a_size() {
    assert_eq!(side(128.0), Some(128));
    assert_eq!(side(256.0), Some(256));
    assert_eq!(side(512.0), Some(512));
    // The client's own, and what is not a size the proxy draws at.
    for s in [0.0, 64.0, 1.0, 100.0, 200.0, 1024.0, -128.0, f32::NAN] {
        assert_eq!(side(s), None, "{s}");
    }
}

#[test]
fn the_client_s_calls_land_where_its_disassembly_says() {
    // The rel32 in build 12340's bytes, read back with the same arithmetic
    // the writes use: a mistake in one would show in the other.
    for (p, to) in [
        (&CALL_A, TARGET_A),
        (&CALL_B, TARGET_B),
        (&CALL_MASK, TARGET_MASK),
    ] {
        let f = p.field as usize;
        let rel = u32::from_le_bytes(p.code[f..f + 4].try_into().unwrap());
        assert_eq!(rel, rel32(p.at + p.field - 1, to));
        // And each is a call: e8 just before its rel32.
        assert_eq!(p.code[f - 1], 0xe8);
    }
}

#[test]
fn at_128_four_places_and_the_client_s_own_mask() {
    let mem = client();
    let w = writes(reader(&mem), 128, &STUBS).unwrap();
    assert_eq!(w.len(), 4);
    // The two sizes: the 0x40 of `mov eax/edi, 0x40`, in place.
    assert_eq!(w[0], (0x0061_6e0a, [0x80, 0, 0, 0]));
    assert_eq!(w[1], (0x0061_9faf, [0x80, 0, 0, 0]));
    // The two calls now land on the proxy's functions.
    assert_eq!(w[2].0, 0x0061_80e9);
    assert_eq!(lands(&CALL_A, w[2].1), STUBS.widen_a);
    assert_eq!(w[3].0, 0x0061_9b73);
    assert_eq!(lands(&CALL_B, w[3].1), STUBS.widen_b);
    assert!(client_has_mask(128));
}

#[test]
fn at_256_and_512_the_mask_s_call_too() {
    let mem = client();
    for s in [256u32, 512] {
        let w = writes(reader(&mem), s, &STUBS).unwrap();
        assert_eq!(w.len(), 5);
        assert_eq!(w[0], (0x0061_6e0a, s.to_le_bytes()));
        assert_eq!(w[1], (0x0061_9faf, s.to_le_bytes()));
        assert_eq!(w[4].0, 0x0061_9fcc);
        assert_eq!(lands(&CALL_MASK, w[4].1), STUBS.mask);
        assert!(!client_has_mask(s));
    }
}

#[test]
fn each_write_is_the_field_its_place_names() {
    // The bytes replaced are what the place says they are: a size of 0x40,
    // or a call's rel32 (after e8).
    let mem = client();
    let w = writes(reader(&mem), 256, &STUBS).unwrap();
    for (p, (at, _)) in [&SIZE_EAX, &SIZE_EDI, &CALL_A, &CALL_B, &CALL_MASK]
        .iter()
        .zip(&w)
    {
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
        writes(reader(&mem), 128, &STUBS),
        Err(Refused::Differs(CALL_B.at))
    );
    // And one with only a size changed.
    let mut mem = client();
    mem.get_mut(&SIZE_EDI.at).unwrap()[6] = 0x80;
    assert_eq!(
        writes(reader(&mem), 128, &STUBS),
        Err(Refused::Differs(SIZE_EDI.at))
    );
}

#[test]
fn nothing_is_written_when_any_place_is_missing_or_different() {
    // Every place checked before the first write, the mask's too at 128:
    // the last one differing still means none.
    for p in PLACES {
        let mut mem = client();
        mem.get_mut(&p.at).unwrap()[0] ^= 0xff;
        assert_eq!(
            writes(reader(&mem), 128, &STUBS),
            Err(Refused::Differs(p.at))
        );
        let mut mem = client();
        mem.remove(&p.at);
        assert_eq!(
            writes(reader(&mem), 128, &STUBS),
            Err(Refused::Unreadable(p.at))
        );
    }
}

#[test]
fn the_disk_is_round_opaque_inside_clear_outside() {
    for s in [256u32, 512] {
        let m = disk(s);
        assert_eq!(m.len(), (s * s) as usize);
        let at = |x: u32, y: u32| m[(y * s + x) as usize];
        // The centre opaque, the corners clear.
        assert_eq!(at(s / 2, s / 2), 255);
        for (x, y) in [(0, 0), (s - 1, 0), (0, s - 1), (s - 1, s - 1)] {
            assert_eq!(at(x, y), 0);
        }
        // It reaches the square's sides in their middle.
        assert_eq!(at(0, s / 2), 255);
        assert_eq!(at(s / 2, 0), 255);
        // The same turned any way: a mirror in x, in y and the diagonal.
        for y in 0..s {
            for x in 0..s {
                assert_eq!(at(x, y), at(s - 1 - x, y));
                assert_eq!(at(x, y), at(x, s - 1 - y));
                assert_eq!(at(x, y), at(y, x));
            }
        }
    }
}

#[test]
fn the_disk_s_edge_is_a_texel_wide_all_round() {
    // The texels the edge crosses, partly covered, are a band a texel wide
    // along the circle: about its length, 2 pi r. A stepped edge would have
    // few, a blurred one several times as many.
    for s in [256u32, 512] {
        let m = disk(s);
        let partly = m.iter().filter(|&&a| a > 0 && a < 255).count() as f32;
        let length = std::f32::consts::PI * s as f32;
        assert!(
            partly > 0.75 * length && partly < 1.5 * length,
            "{s}: {partly} for {length}"
        );
        // And the area: the circle's, pi r^2, within a texel of its edge.
        let area = m.iter().map(|&a| a as f32 / 255.0).sum::<f32>();
        let r = s as f32 / 2.0;
        let want = std::f32::consts::PI * r * r;
        assert!(
            (area - want).abs() < 2.0 * std::f32::consts::PI * r,
            "{area} {want}"
        );
    }
}
