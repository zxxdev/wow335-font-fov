//! The outline's pixel shaders (ring.rs), ps_2_0 Direct3D 9 bytecode
//! written by hand: the build has no shader compiler for this model. Each
//! one's assembly is above it. tests/ps.rs walks their tokens; their
//! disassembly by vkd3d-compiler was read against these comments.
//!
//! How a token reads, for checking by eye: an instruction is its opcode in
//! the low 16 bits and, in bits 24-27, how many tokens follow it. A
//! register is 0x8000_0000, its type split over bits 28-30 and 11-12
//! (temp r 0x8000_0000, input t 0xb000_0000, constant c 0xa000_0000,
//! sampler s 0xa000_0800, colour out oC 0x8000_0800, depth out oDepth
//! 0x9000_0800), its number in the low bits, and as a destination its write
//! mask in bits 16-19 (0x000f_0000 all, 0x0001_0000 .x); as a source its
//! swizzle in bits 16-23 (0x00e4_0000 .xyzw, 0x0000_0000 .x, 0x0055_0000
//! .y) and 0x0100_0000 for a negation.

/// How much nearer than the unit the ring is put, in yards: what stands
/// right in front of it, the ground at its feet and the grass around it,
/// writes its depth like a wall, and would cut the ring into specks (seen
/// in the game around a wolf in Northshire's grass at 1 yard). A tree or a
/// wall further in front still hides it.
pub const RING_LEAD_YARDS: f32 = 3.0;
/// The camera's near plane when the client's cannot be read.
pub const NEAR_DEFAULT: f32 = 0.2;

/// k in RING: the ring's depth is d - k (maxZ - d)^2.
///
/// With a far plane well past the units, a depth buffer holds about
/// maxZ (1 - near / distance), so u = maxZ - d is maxZ near / distance, and
/// a yard nearer is maxZ near / distance^2 = u^2 / (maxZ near) of depth:
/// a lead in yards is k u^2 with k = lead / (maxZ near). That is the
/// slope at the unit; over the whole lead the depth bends, and the lead
/// comes out as lead * distance / (distance + lead), half of it at its own
/// distance, and the far plane takes about (1 - distance / far)^2 off it
/// far off: never more than asked for, most of it from 10 to 100 yards
/// (tests/ps.rs).
pub fn lead_factor(max_z: f32, near: f32) -> f32 {
    let near = if near.is_finite() && near > 0.0 {
        near
    } else {
        NEAR_DEFAULT
    };
    let max_z = if max_z.is_finite() && max_z > 0.0 {
        max_z
    } else {
        1.0
    };
    RING_LEAD_YARDS / (max_z * near)
}

/// The ring's glow: the offsets, in screen pixels, a silhouette is spread
/// over, and how strong it is at each (by distance: 1 at 1 pixel, 0.85 at
/// 1.4, 0.5 at 2, 0.3 at 2.2). A thin bright line against the silhouette
/// that fades out over another pixel or so: the retail outline is "a thin
/// glow" (Blizzard's forums), not a band.
pub const GLOW: [(i32, i32, f32); 20] = [
    (0, -1, 1.0),
    (-1, 0, 1.0),
    (1, 0, 1.0),
    (0, 1, 1.0),
    (-1, -1, 0.85),
    (1, -1, 0.85),
    (-1, 1, 0.85),
    (1, 1, 0.85),
    (0, -2, 0.5),
    (-2, 0, 0.5),
    (2, 0, 0.5),
    (0, 2, 0.5),
    (-1, -2, 0.3),
    (1, -2, 0.3),
    (-2, -1, 0.3),
    (2, -1, 0.3),
    (-2, 1, 0.3),
    (2, 1, 0.3),
    (-1, 2, 0.3),
    (1, 2, 0.3),
];

pub const VERSION: u32 = 0xffff_0200;
pub const END: u32 = 0x0000_ffff;

/// ps_2_0
/// mov oC0, c0                 the outline's colour
pub const FLAT: [u32; 5] = [VERSION, 0x0200_0001, 0x800f_0800, 0xa0e4_0000, END];

/// ps_2_0
/// dcl t0.xy
/// dcl_2d s0
/// texld r0, t0, s0            the client's texture, for its alpha
/// sub r1, r0.a, c1.x          c1.x the client's alpha reference
/// texkill r1                  dropped where the client's test would
/// mov oC0, c0
///
/// Dropped inside the shader, so what is kept is solid: a mask with soft
/// alpha would ring every gradient of a texture.
pub const CUTOUT: [u32; 21] = [
    VERSION,
    0x0200_001f,
    0x8000_0000,
    0xb003_0000,
    0x0200_001f,
    0x9000_0000,
    0xa00f_0800,
    0x0300_0042,
    0x800f_0000,
    0xb0e4_0000,
    0xa0e4_0800,
    0x0300_0003,
    0x800f_0001,
    0x80ff_0000,
    0xa000_0001,
    0x0100_0041,
    0x800f_0001,
    0x0200_0001,
    0x800f_0800,
    0xa0e4_0000,
    END,
];

/// ps_2_0
/// dcl t0.xy
/// dcl_2d s0
/// texld r0, t0, s0            a depth texture (INTZ): the depth in .x
/// mov oC0, r0
/// mov oDepth, r0.x            tested and written as the pixel's depth
pub const DEPTH_COPY: [u32; 18] = [
    VERSION,
    0x0200_001f,
    0x8000_0000,
    0xb003_0000,
    0x0200_001f,
    0x9000_0000,
    0xa00f_0800,
    0x0300_0042,
    0x800f_0000,
    0xb0e4_0000,
    0xa0e4_0800,
    0x0200_0001,
    0x800f_0800,
    0x80e4_0000,
    0x0200_0001,
    0x900f_0800,
    0x8000_0000,
    END,
];

/// ps_2_0
/// dcl t0.xy
/// dcl_2d s0
/// dcl_2d s1
/// texld r0, t0, s0            the ring's colour
/// texld r1, t0, s1            the nearest outlined depth around (INTZ)
/// add r2.x, c0.x, -r1.x       u = maxZ - d, about maxZ near / distance
/// mul r2.x, r2.x, r2.x        u squared
/// mad r3.x, -r2.x, c0.y, r1.x d - k u^2: the same distance nearer for any d
/// mov oC0, r0
/// mov oDepth, r3.x
///
/// c0 = (the world's viewport maxZ, k, 0, 0); see ring.rs for k.
pub const RING: [u32; 38] = [
    VERSION,
    0x0200_001f,
    0x8000_0000,
    0xb003_0000,
    0x0200_001f,
    0x9000_0000,
    0xa00f_0800,
    0x0200_001f,
    0x9000_0000,
    0xa00f_0801,
    0x0300_0042,
    0x800f_0000,
    0xb0e4_0000,
    0xa0e4_0800,
    0x0300_0042,
    0x800f_0001,
    0xb0e4_0000,
    0xa0e4_0801,
    0x0300_0002,
    0x8001_0002,
    0xa000_0000,
    0x8100_0001,
    0x0300_0005,
    0x8001_0002,
    0x8000_0002,
    0x8000_0002,
    0x0400_0004,
    0x8001_0003,
    0x8100_0002,
    0xa055_0000,
    0x8000_0001,
    0x0200_0001,
    0x800f_0800,
    0x80e4_0000,
    0x0200_0001,
    0x900f_0800,
    0x8000_0003,
    END,
];
