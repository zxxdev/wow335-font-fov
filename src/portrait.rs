//! Portraits at 128x128 from `hd_portraits` in the ini: what to write into
//! the client's code, given what is there now. No Win32 here, so the
//! host's tests take it by #[path] (tests/portrait.rs); portraits.rs reads
//! and writes.
//!
//! The 12340 client draws unit portraits (what SetPortraitTexture asks
//! for, among them) into textures 64 texels a side. Four places in its
//! code hold that 64 (0x40); patches of Wow.exe known as "HD128" turn each
//! into 128 (0x80), and so does this:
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
//! set those arguments to 0x80 and jump on to the client's function.
//!
//! All four or none: each place is compared first with build 12340's
//! bytes, and on any difference nothing is written. A Wow.exe that already
//! carries such a patch differs there, so it is left as it is.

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

pub const PLACES: [&Place; 4] = [&SIZE_EAX, &SIZE_EDI, &CALL_A, &CALL_B];

/// The client's functions the two calls reach, where the proxy's own
/// jump on to.
pub const TARGET_A: u32 = 0x004b_8c80;
pub const TARGET_B: u32 = 0x004b_9200;

/// The side of a portrait, in texels, after.
pub const SIDE: u32 = 0x80;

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

/// The four writes, (address, bytes), if every place holds build 12340's
/// code; `read` gives the bytes at an address, `widen_a` and `widen_b` are
/// the addresses of the proxy's two functions.
pub fn writes(
    read: impl Fn(u32, usize) -> Option<Vec<u8>>,
    widen_a: u32,
    widen_b: u32,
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
    Ok(vec![
        (field(&SIZE_EAX), SIDE.to_le_bytes()),
        (field(&SIZE_EDI), SIDE.to_le_bytes()),
        (field(&CALL_A), rel32(call(&CALL_A), widen_a).to_le_bytes()),
        (field(&CALL_B), rel32(call(&CALL_B), widen_b).to_le_bytes()),
    ])
}
