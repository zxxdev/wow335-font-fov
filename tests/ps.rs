//! The outline's pixel shaders (src/ps.rs): bytecode written by hand, so
//! its shape is checked token by token, and the ring's depth lead is
//! checked against a depth buffer computed the long way.

use crate::ps::{CUTOUT, DEPTH_COPY, END, FLAT, GLOW, RING, RING_LEAD_YARDS, VERSION, lead_factor};

#[test]
fn the_glow_is_symmetric_and_fades_with_distance() {
    for &(dx, dy, s) in &GLOW {
        // Its mirror images are there at the same strength.
        for (mx, my) in [(-dx, dy), (dx, -dy), (dy, dx)] {
            assert!(
                GLOW.iter().any(|&(x, y, t)| (x, y) == (mx, my) && t == s),
                "({dx}, {dy}) has no ({mx}, {my})"
            );
        }
        // Stronger nearer.
        for &(x, y, t) in &GLOW {
            if x * x + y * y < dx * dx + dy * dy {
                assert!(t > s);
            }
        }
        assert!((0.0..=1.0).contains(&s) && (dx, dy) != (0, 0));
    }
    // A full-strength line next to the silhouette, nothing past 2.5 pixels.
    assert!(GLOW.iter().filter(|g| g.2 == 1.0).count() == 4);
    assert!(GLOW.iter().all(|&(x, y, _)| x * x + y * y <= 6));
}

/// Opcodes these shaders may use: mov, add, sub, mad, mul, dcl, texkill,
/// texld.
const KNOWN: [u32; 8] = [0x01, 0x02, 0x03, 0x04, 0x05, 0x1f, 0x41, 0x42];

/// The instructions of a shader, as (opcode, operand tokens), after
/// checking that it starts with the version, that each instruction's
/// length leads exactly to the next, and that it ends with the end token
/// and nothing after.
fn instructions(code: &[u32]) -> Vec<(u32, Vec<u32>)> {
    assert_eq!(code[0], VERSION, "ps_2_0");
    let mut out = Vec::new();
    let mut i = 1;
    loop {
        let t = code[i];
        if t == END {
            assert_eq!(i, code.len() - 1, "nothing after the end token");
            return out;
        }
        let op = t & 0xffff;
        let len = ((t >> 24) & 0xf) as usize;
        assert!(KNOWN.contains(&op), "opcode {op:#x} at token {i}");
        assert!(len > 0 && i + len < code.len(), "length at token {i}");
        out.push((op, code[i + 1..=i + len].to_vec()));
        i += 1 + len;
    }
}

/// Register type of a parameter token (bits 28-30 and 11-12).
fn reg_type(t: u32) -> u32 {
    ((t >> 28) & 7) | (((t >> 11) & 3) << 3)
}

const TEMP: u32 = 0;
const INPUT_T: u32 = 3;
const COLOR_OUT: u32 = 8;
const DEPTH_OUT: u32 = 9;
const SAMPLER: u32 = 10;

#[test]
fn every_shader_is_well_formed() {
    for code in [&FLAT[..], &CUTOUT, &DEPTH_COPY, &RING] {
        let ins = instructions(code);
        // Every parameter token has its top bit set.
        for (_, ops) in &ins {
            for &t in ops {
                assert!(t & 0x8000_0000 != 0, "parameter token {t:#x}");
            }
        }
        // Each writes the colour.
        assert!(
            ins.iter()
                .any(|(op, ops)| *op == 0x01 && reg_type(ops[0]) == COLOR_OUT)
        );
    }
}

#[test]
fn shaders_that_sample_declare_what_they_read() {
    for code in [&CUTOUT[..], &DEPTH_COPY, &RING] {
        let ins = instructions(code);
        let declared: Vec<u32> = ins
            .iter()
            .filter(|(op, _)| *op == 0x1f)
            .map(|(_, ops)| ops[1])
            .collect();
        for (op, ops) in &ins {
            if *op == 0x42 {
                // texld r, t0, sN: t0 and sN declared.
                assert!(
                    declared
                        .iter()
                        .any(|&d| reg_type(d) == INPUT_T && d & 0x7ff == ops[1] & 0x7ff)
                );
                assert!(
                    declared
                        .iter()
                        .any(|&d| reg_type(d) == SAMPLER && d & 0x7ff == ops[2] & 0x7ff)
                );
            }
        }
    }
}

#[test]
fn the_depth_shaders_write_a_depth_from_a_temp() {
    for code in [&DEPTH_COPY[..], &RING] {
        let ins = instructions(code);
        let (_, ops) = ins
            .iter()
            .find(|(op, ops)| *op == 0x01 && reg_type(ops[0]) == DEPTH_OUT)
            .expect("mov oDepth");
        assert_eq!(reg_type(ops[1]), TEMP);
        // A scalar: .x replicated.
        assert_eq!((ops[1] >> 16) & 0xff, 0);
    }
    // The flat and cut-out ones leave the depth alone.
    for code in [&FLAT[..], &CUTOUT] {
        assert!(
            !instructions(code)
                .iter()
                .any(|(_, ops)| reg_type(ops[0]) == DEPTH_OUT)
        );
    }
}

/// A depth buffer's value at `distance`, perspective as the client's:
/// z = f (d - n) / (d (f - n)), mapped into [0, max_z].
fn depth(distance: f32, near: f32, far: f32, max_z: f32) -> f32 {
    max_z * far * (distance - near) / (distance * (far - near))
}

/// What the ring's shader writes for a unit at depth `d`.
fn ring_depth(d: f32, max_z: f32, k: f32) -> f32 {
    let u = max_z - d;
    d - k * u * u
}

/// How many yards nearer the ring's depth is than a unit at `distance`.
fn lead_at(distance: f32) -> f32 {
    let (near, far, max_z) = (0.2, 1000.0, 0.94);
    let k = lead_factor(max_z, near);
    let d = depth(distance, near, far, max_z);
    let ring = ring_depth(d, max_z, k);
    // The distance whose depth the ring now has, by bisection.
    let (mut lo, mut hi) = (near, distance);
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if depth(mid, near, far, max_z) < ring {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    distance - lo
}

#[test]
fn the_ring_is_put_most_of_the_lead_nearer_and_never_more() {
    let b = RING_LEAD_YARDS;
    for distance in [3.0f32, 5.0, 10.0, 30.0, 60.0, 100.0] {
        let lead = lead_at(distance);
        // Less up close (lead * distance / (distance + lead)) and a little
        // less far off (the far plane), as ps::lead_factor says.
        let least = if distance < 10.0 { 0.4 } else { 0.6 };
        assert!(
            lead >= least * b && lead <= b,
            "{distance} yards: {lead} nearer"
        );
    }
}

#[test]
fn an_unknown_near_plane_or_range_falls_back() {
    assert_eq!(lead_factor(0.94, 0.0), lead_factor(0.94, 0.2));
    assert_eq!(lead_factor(0.94, f32::NAN), lead_factor(0.94, 0.2));
    assert_eq!(lead_factor(0.0, 0.2), lead_factor(1.0, 0.2));
    assert!(lead_factor(0.94, 0.2).is_finite());
}
