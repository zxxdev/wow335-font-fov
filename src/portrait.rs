//! Larger unit portraits from `portrait_size` in the ini: what to write
//! into the client's code, given what is there now, and the round mask for
//! the sizes the client has none for. No Win32 here, so the host's tests
//! take it by #[path] (tests/portrait.rs); portraits.rs reads and writes.
//!
//! The 12340 client draws unit portraits (what SetPortraitTexture asks
//! for, among them) into textures 64 texels a side. Four places in its
//! code hold that 64 (0x40); patches of Wow.exe known as "HD128" turn each
//! into 128 (0x80), and this turns them into the size asked for:
//!
//!   0x616e09  mov eax,0x40              b8 40 00 00 00
//!   0x619fae  mov edi,0x40              bf 40 00 00 00
//!   0x6180e0  push 0x40; push 0x40; push esi; mov [ebp-4],eax;
//!             call 0x4b8c80             (the 0x40 are its 2nd and 3rd)
//!   0x619b6a  push 2; push 2; push 0x40; push 0x40;
//!             call 0x4b9200             (the 0x40 are its 1st and 2nd)
//!
//! The first two take the new value in place. The pushes do not: `push`
//! of a byte is sign-extended, so 0x80 would arrive as -128, and a push of
//! four bytes is longer than the two it would replace. So those two calls
//! are pointed at small functions of the proxy's own (portraits.rs) that
//! set those arguments to the size and jump on to the client's function.
//!
//! The round mask. 0x6176a0 makes the alpha that rounds a portrait, once a
//! size, from Interface\CharacterFrame\TempPortraitAlphaMaskSmall (64) or
//! TempPortraitAlphaMask (128); for any other size it has no file and
//! leaves every texel opaque, a square portrait. So for 256 and 512 the
//! call that asks for the portrait's mask (0x619fcb, `mov eax,edi` before
//! it) goes through the proxy too, which fills the client's square once
//! with `disk`.
//!
//! What stays 64: SetPortraitToTexture (an icon made round, as addons put
//! in a portrait) has a path of its own (0x619330): its own cache, a
//! buffer of 64x64 and the 64 mask, and textures that are freed, not
//! pooled with the portraits'. An icon file is 64x64 anyway.
//!
//! All or none: each place is compared first with build 12340's bytes, and
//! on any difference nothing is written. A Wow.exe that already carries
//! such a patch differs there, so it is left as it is.

/// Where the code is checked, what must be there, and where in it the
/// write goes.
pub struct Place {
    pub at: u32,
    pub code: &'static [u8],
    /// Offset in `code` of the four bytes written.
    pub field: u32,
}

/// add esp,8; mov eax,0x40
pub const SIZE_EAX: Place = Place {
    at: 0x0061_6e06,
    code: &[0x83, 0xc4, 0x08, 0xb8, 0x40, 0x00, 0x00, 0x00],
    field: 4,
};

/// xor eax,eax; lea edx,[ebp-0x1c]; mov edi,0x40
pub const SIZE_EDI: Place = Place {
    at: 0x0061_9fa9,
    code: &[0x33, 0xc0, 0x8d, 0x55, 0xe4, 0xbf, 0x40, 0x00, 0x00, 0x00],
    field: 6,
};

/// push 0x40; push 0x40; push esi; mov [ebp-4],eax; call 0x4b8c80
pub const CALL_A: Place = Place {
    at: 0x0061_80e0,
    code: &[
        0x6a, 0x40, 0x6a, 0x40, 0x56, 0x89, 0x45, 0xfc, 0xe8, 0x93, 0x0b, 0xea, 0xff,
    ],
    field: 9,
};

/// push 2; push 2; push 0x40; push 0x40; call 0x4b9200
pub const CALL_B: Place = Place {
    at: 0x0061_9b6a,
    code: &[
        0x6a, 0x02, 0x6a, 0x02, 0x6a, 0x40, 0x6a, 0x40, 0xe8, 0x89, 0xf6, 0xe9, 0xff,
    ],
    field: 9,
};

/// mov eax,edi; call 0x6176a0 (the portrait's mask, edi its side)
pub const CALL_MASK: Place = Place {
    at: 0x0061_9fc9,
    code: &[0x8b, 0xc7, 0xe8, 0xd0, 0xd6, 0xff, 0xff],
    field: 3,
};

/// Every place, checked whatever the size.
pub const PLACES: [&Place; 5] = [&SIZE_EAX, &SIZE_EDI, &CALL_A, &CALL_B, &CALL_MASK];

/// The client's functions the calls reach, where the proxy's own jump on
/// to.
pub const TARGET_A: u32 = 0x004b_8c80;
pub const TARGET_B: u32 = 0x004b_9200;
pub const TARGET_MASK: u32 = 0x0061_76a0;

/// The client's own side, and the ones `portrait_size` may ask for.
pub const CLIENT_SIDE: u32 = 64;
pub const SIDES: [u32; 3] = [128, 256, 512];

/// The side to draw portraits at for a setting: None for "the client's
/// own" (0, 64 or anything not in SIDES, which the log names).
pub fn side(setting: f32) -> Option<u32> {
    SIDES.iter().copied().find(|&s| s as f32 == setting)
}

/// Whether the client has a mask file for `side` (64 and 128 only).
pub fn client_has_mask(side: u32) -> bool {
    side == 64 || side == 128
}

/// The rel32 of a 5-byte `call` at `call` that lands on `to`.
pub fn rel32(call: u32, to: u32) -> u32 {
    to.wrapping_sub(call.wrapping_add(5))
}

/// Why nothing is written.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// A place could not be read.
    Unreadable(u32),
    /// A place holds other bytes than build 12340's (another build, or a
    /// Wow.exe patched there).
    Differs(u32),
}

/// The proxy's functions the calls are pointed at.
pub struct Stubs {
    pub widen_a: u32,
    pub widen_b: u32,
    pub mask: u32,
}

/// The writes, (address, bytes), for portraits `side` texels a side, if
/// every place holds build 12340's code; `read` gives the bytes at an
/// address. Four, and a fifth (the mask's call) where the client has no
/// mask of that size.
pub fn writes(
    read: impl Fn(u32, usize) -> Option<Vec<u8>>,
    side: u32,
    stubs: &Stubs,
) -> Result<Vec<(u32, [u8; 4])>, Refused> {
    for p in PLACES {
        let got = read(p.at, p.code.len()).ok_or(Refused::Unreadable(p.at))?;
        if got != p.code {
            return Err(Refused::Differs(p.at));
        }
    }
    let field = |p: &Place| p.at + p.field;
    // The call's own address: the byte before its rel32.
    let call = |p: &Place| field(p) - 1;
    let mut w = vec![
        (field(&SIZE_EAX), side.to_le_bytes()),
        (field(&SIZE_EDI), side.to_le_bytes()),
        (
            field(&CALL_A),
            rel32(call(&CALL_A), stubs.widen_a).to_le_bytes(),
        ),
        (
            field(&CALL_B),
            rel32(call(&CALL_B), stubs.widen_b).to_le_bytes(),
        ),
    ];
    if !client_has_mask(side) {
        w.push((
            field(&CALL_MASK),
            rel32(call(&CALL_MASK), stubs.mask).to_le_bytes(),
        ));
    }
    Ok(w)
}

/// A round mask `side` texels a side, row by row, one alpha byte a texel:
/// opaque inside the circle the square holds, clear outside, and the
/// texels the edge crosses in between (by how far their centre is from
/// it), so the edge is not stepped.
pub fn disk(side: u32) -> Vec<u8> {
    let r = side as f32 / 2.0;
    let mut m = Vec::with_capacity((side * side) as usize);
    for y in 0..side {
        for x in 0..side {
            let dx = x as f32 + 0.5 - r;
            let dy = y as f32 + 0.5 - r;
            let cover = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            m.push((cover * 255.0).round() as u8);
        }
    }
    m
}
