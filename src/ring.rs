//! The outline itself, in Direct3D 9: units.rs says which draws are whose
//! and when the world is done; this stamps and composes.
//!
//! 1. Stamp. A draw of an outlined model is drawn twice: once more, before
//!    the client's own, into a mask of our own at twice the screen's size,
//!    in the outline's colour. Alpha-blended draws are left out (particles
//!    and glows, which stamp as boxes). Alpha-tested ones (hair, manes,
//!    feathers) keep their cut-out: a pixel shader drops what the client's
//!    alpha test would, at the client's own reference. Its depth goes into
//!    a depth texture of our own (INTZ, which can be read back), not tested
//!    against the scene: the whole silhouette is kept, walls or not.
//! 2. Compose, once a frame, when the world is drawn and before the
//!    interface: the mask is brought down to the screen's size, each pixel
//!    the most of its 2x2 block (so a part thinner than a pixel does not
//!    flicker), spread by drawing it shifted over the glow's offsets
//!    (ps::GLOW), each at its strength, with a MAX blend, and the original
//!    taken off again with a reverse subtraction: a thin line that fades
//!    out, outside the silhouette. Its depth is brought down and spread the
//!    same way, the nearest kept by a depth test. The ring is then drawn
//!    over the scene with the client's own depth buffer on and that depth as
//!    each pixel's: where a tree or a wall is nearer than the unit, the
//!    depth test drops the ring.
//!
//! Why then and not at the stamp: a model is stamped as the client draws
//! it, and the client draws trees and walls after units as often as before,
//! so at that moment what will stand in front is not yet in the depth
//! buffer (measured in the game: the same pixels pass with the depth test
//! and without). By the time the interface starts, everything is. The
//! client's depth buffer is multisampled, which Direct3D 9 cannot read as a
//! texture; the ring's depth can be written, though (oDepth), and the
//! hardware compares the two.
//!
//! Without INTZ (it is a vendor format, though every current driver and
//! DXVK have it) the ring is drawn without depth, through walls, and the
//! log says so once.
//!
//! Every call goes to the device's own methods (not through our hooks),
//! and the client's state is put back as it was: around a stamp, the
//! render states it sets one by one, the render target, depth buffer,
//! viewport, scissor rectangle, pixel shader and its constants c0-c1; a
//! state block around the composition.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use crate::{HRESULT, Ptr, dev_orig, log, ps};

// IDirect3DDevice9 methods.
const GET_BACK_BUFFER: usize = 18;
const CREATE_TEXTURE: usize = 23;
const SET_RENDER_TARGET: usize = 37;
const GET_RENDER_TARGET: usize = 38;
const SET_DEPTH_STENCIL: usize = 39;
const GET_DEPTH_STENCIL: usize = 40;
const CLEAR: usize = 43;
const SET_VIEWPORT: usize = 47;
const GET_VIEWPORT: usize = 48;
const SET_RENDER_STATE: usize = 57;
const GET_RENDER_STATE: usize = 58;
const CREATE_STATE_BLOCK: usize = 59;
const SET_TEXTURE: usize = 65;
const SET_TEXTURE_STAGE_STATE: usize = 67;
const SET_SAMPLER_STATE: usize = 69;
pub const DRAW_INDEXED_PRIMITIVE: usize = 82;
const DRAW_PRIMITIVE_UP: usize = 83;
const SET_FVF: usize = 89;
const SET_VERTEX_SHADER: usize = 92;
const CREATE_PIXEL_SHADER: usize = 106;
const SET_PIXEL_SHADER: usize = 107;
const GET_PIXEL_SHADER: usize = 108;
const SET_PS_CONSTANT_F: usize = 109;
const GET_PS_CONSTANT_F: usize = 110;
const SET_SCISSOR_RECT: usize = 75;
const GET_SCISSOR_RECT: usize = 76;
// Other interfaces.
const RELEASE: usize = 2;
const TEXTURE_GET_SURFACE_LEVEL: usize = 18;
const SURFACE_GET_DESC: usize = 12;
const STATE_BLOCK_CAPTURE: usize = 4;
const STATE_BLOCK_APPLY: usize = 5;

// Render states.
const RS_ZENABLE: u32 = 7;
const RS_ZWRITEENABLE: u32 = 14;
const RS_ALPHATESTENABLE: u32 = 15;
const RS_SRCBLEND: u32 = 19;
const RS_DESTBLEND: u32 = 20;
const RS_CULLMODE: u32 = 22;
const RS_ZFUNC: u32 = 23;
const RS_ALPHAREF: u32 = 24;
const RS_ALPHABLENDENABLE: u32 = 27;
const RS_FOGENABLE: u32 = 28;
const RS_STENCILENABLE: u32 = 52;
const RS_TEXTUREFACTOR: u32 = 60;
const RS_LIGHTING: u32 = 137;
const RS_COLORWRITEENABLE: u32 = 168;
const RS_BLENDOP: u32 = 171;
const RS_SCISSORTESTENABLE: u32 = 174;
const RS_SRGBWRITEENABLE: u32 = 194;
const RS_SEPARATEALPHABLENDENABLE: u32 = 206;

const BLEND_ONE: u32 = 2;
const BLEND_SRCALPHA: u32 = 5;
const BLEND_INVSRCALPHA: u32 = 6;
const BLENDOP_ADD: u32 = 1;
const BLENDOP_REVSUBTRACT: u32 = 3;
const BLENDOP_MAX: u32 = 5;
const CMP_LESSEQUAL: u32 = 4;
const CULL_NONE: u32 = 1;
const CLEAR_TARGET: u32 = 1;
const CLEAR_ZBUFFER: u32 = 2;
const FORMAT_A8R8G8B8: u32 = 21;
/// A depth-stencil format whose texture can be sampled for its depth.
const FORMAT_INTZ: u32 = u32::from_le_bytes(*b"INTZ");
const USAGE_RENDERTARGET: u32 = 1;
const USAGE_DEPTHSTENCIL: u32 = 2;
const POOL_DEFAULT: u32 = 0;
const SBT_ALL: u32 = 1;
const FVF_XYZRHW_TEX1: u32 = 0x104;
const PT_TRIANGLESTRIP: u32 = 5;

/// The render states a stamp changes, put back after it.
const STAMP_STATES: [u32; 10] = [
    RS_ZENABLE,
    RS_ZWRITEENABLE,
    RS_ZFUNC,
    RS_ALPHATESTENABLE,
    RS_ALPHABLENDENABLE,
    RS_FOGENABLE,
    RS_STENCILENABLE,
    RS_COLORWRITEENABLE,
    RS_SCISSORTESTENABLE,
    RS_SRGBWRITEENABLE,
];

/// The four samples of the stamps' 2x2 block under a screen pixel, as
/// shifts of a screen-sized quad: a quarter of a pixel each way puts each
/// on a texel's centre.
const BLOCK: [(f32, f32); 4] = [(-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)];

/// The camera's near plane, from the client (units.rs); 0 if unknown.
static NEAR: AtomicU32 = AtomicU32::new(0);

pub fn set_near(near: f32) {
    NEAR.store(near.to_bits(), Relaxed);
}

/// Stamped this frame and not composed yet: read at each draw, so a flag
/// of its own rather than the frame's lock.
static PENDING: AtomicBool = AtomicBool::new(false);

pub fn pending() -> bool {
    PENDING.load(Relaxed)
}

/// What composing did, over a stretch of frames, for the log (units.rs).
#[derive(Clone, Copy, Default)]
pub struct Diag {
    /// Composed when the interface began, and at the end of the frame
    /// because it never seemed to.
    pub at_interface: u32,
    pub at_end: u32,
    /// Stamps after the ring was composed: those units had no outline.
    pub late_stamps: u32,
    /// Asked to compose while drawing into something else than the back
    /// buffer (a texture of the client's), so not composed then.
    pub elsewhere: u32,
    /// Composed with no depth buffer bound: through walls.
    pub without_depth: u32,
    /// The viewport when last composed: width, height, min and max z; and
    /// the world's max z, from the first stamp.
    pub viewport: (u32, u32, f32, f32),
    pub world_max_z: f32,
}

static DIAG: Mutex<Diag> = Mutex::new(Diag {
    at_interface: 0,
    at_end: 0,
    late_stamps: 0,
    elsewhere: 0,
    without_depth: 0,
    viewport: (0, 0, 0.0, 0.0),
    world_max_z: 0.0,
});

fn diag() -> std::sync::MutexGuard<'static, Diag> {
    DIAG.lock().unwrap_or_else(|e| e.into_inner())
}

/// The counts so far, which start again.
pub fn take_diag() -> Diag {
    std::mem::take(&mut *diag())
}

/// D3DVIEWPORT9.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Viewport {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    min_z: f32,
    max_z: f32,
}

#[derive(Clone, Copy)]
struct Target {
    tex: usize,
    surf: usize,
}

const NONE: Target = Target { tex: 0, surf: 0 };

struct Res {
    w: u32,
    h: u32,
    flat: usize,
    cutout: usize,
    /// The stamps, at twice the size; brought down to `mask`; spread into
    /// `ring`.
    big: Target,
    mask: Target,
    ring: Target,
    block: usize,
    /// The stamps' depth, at twice the size; the nearest of each 2x2 block
    /// at the screen's (`small_depth`); and that spread (`depth`). None
    /// without INTZ.
    big_depth: Target,
    small_depth: Target,
    depth: Target,
    depth_copy: usize,
    ring_ps: usize,
}

impl Res {
    fn occludes(&self) -> bool {
        self.big_depth.surf != 0
            && self.small_depth.surf != 0
            && self.depth.surf != 0
            && self.depth_copy != 0
            && self.ring_ps != 0
    }
}

enum Made {
    None,
    Ready(Res),
    /// Tried and failed: not again until the device is reset.
    Failed,
}

struct Frame {
    made: Made,
    stamped: bool,
    composed: bool,
    /// The world's viewport, as the first stamp of the frame found it.
    world: Viewport,
}

static FRAME: Mutex<Frame> = Mutex::new(Frame {
    made: Made::None,
    stamped: false,
    composed: false,
    world: Viewport {
        x: 0,
        y: 0,
        w: 0,
        h: 0,
        min_z: 0.0,
        max_z: 1.0,
    },
});

fn frame() -> std::sync::MutexGuard<'static, Frame> {
    FRAME.lock().unwrap_or_else(|e| e.into_inner())
}

/// Method `i` of a COM object's vtable.
unsafe fn method(obj: usize, i: usize) -> usize {
    unsafe { *(*(obj as *const *const usize)).add(i) }
}

unsafe fn release(obj: usize) {
    if obj != 0 {
        let f: unsafe extern "system" fn(usize) -> u32 =
            unsafe { std::mem::transmute(method(obj, RELEASE)) };
        unsafe { f(obj) };
    }
}

/// The device's own method `slot`, as a function pointer of type `F`.
fn orig_fn<F: Copy>(slot: usize) -> F {
    assert_eq!(std::mem::size_of::<F>(), std::mem::size_of::<usize>());
    let p = dev_orig(slot);
    // A function pointer and a usize are the same word on this target.
    unsafe { std::mem::transmute_copy(&p) }
}

macro_rules! dev {
    ($slot:expr, fn($($t:ty),*) -> $r:ty) => {
        orig_fn::<unsafe extern "system" fn(Ptr, $($t),*) -> $r>($slot)
    };
}

unsafe fn get_rs(dev: Ptr, state: u32) -> u32 {
    let mut v = 0u32;
    unsafe { dev!(GET_RENDER_STATE, fn(u32, *mut u32) -> HRESULT)(dev, state, &mut v) };
    v
}

unsafe fn set_rs(dev: Ptr, state: u32, v: u32) {
    unsafe { dev!(SET_RENDER_STATE, fn(u32, u32) -> HRESULT)(dev, state, v) };
}

unsafe fn get_rt(dev: Ptr) -> usize {
    let mut p = 0usize;
    unsafe { dev!(GET_RENDER_TARGET, fn(u32, *mut usize) -> HRESULT)(dev, 0, &mut p) };
    p
}

unsafe fn get_ds(dev: Ptr) -> usize {
    let mut p = 0usize;
    unsafe { dev!(GET_DEPTH_STENCIL, fn(*mut usize) -> HRESULT)(dev, &mut p) };
    p
}

unsafe fn set_rt(dev: Ptr, surf: usize) {
    unsafe { dev!(SET_RENDER_TARGET, fn(u32, usize) -> HRESULT)(dev, 0, surf) };
}

unsafe fn set_ds(dev: Ptr, surf: usize) {
    unsafe { dev!(SET_DEPTH_STENCIL, fn(usize) -> HRESULT)(dev, surf) };
}

unsafe fn get_viewport(dev: Ptr) -> Viewport {
    let mut v = Viewport::default();
    unsafe { dev!(GET_VIEWPORT, fn(*mut Viewport) -> HRESULT)(dev, &mut v) };
    v
}

unsafe fn set_viewport(dev: Ptr, v: &Viewport) {
    unsafe { dev!(SET_VIEWPORT, fn(*const Viewport) -> HRESULT)(dev, v) };
}

/// Clear what is bound: the colour to 0, the depth to the farthest.
unsafe fn clear(dev: Ptr, flags: u32) {
    unsafe {
        dev!(CLEAR, fn(u32, *const c_void, u32, u32, f32, u32) -> HRESULT)(
            dev,
            0,
            std::ptr::null(),
            flags,
            0,
            1.0,
            0,
        )
    };
}

unsafe fn texture(dev: Ptr, w: u32, h: u32, usage: u32, format: u32) -> Option<Target> {
    let mut tex = 0usize;
    let r = unsafe {
        dev!(
            CREATE_TEXTURE,
            fn(u32, u32, u32, u32, u32, u32, *mut usize, *mut c_void) -> HRESULT
        )(
            dev,
            w,
            h,
            1,
            usage,
            format,
            POOL_DEFAULT,
            &mut tex,
            std::ptr::null_mut(),
        )
    };
    if r < 0 || tex == 0 {
        log(&format!(
            "unit_outline: texture {w}x{h}, format {format:#x} -> {r:#x}"
        ));
        return None;
    }
    let mut surf = 0usize;
    let f: unsafe extern "system" fn(usize, u32, *mut usize) -> HRESULT =
        unsafe { std::mem::transmute(method(tex, TEXTURE_GET_SURFACE_LEVEL)) };
    if unsafe { f(tex, 0, &mut surf) } < 0 || surf == 0 {
        unsafe { release(tex) };
        return None;
    }
    Some(Target { tex, surf })
}

unsafe fn pixel_shader(dev: Ptr, code: &[u32]) -> usize {
    let mut ps = 0usize;
    let r = unsafe {
        dev!(CREATE_PIXEL_SHADER, fn(*const u32, *mut usize) -> HRESULT)(
            dev,
            code.as_ptr(),
            &mut ps,
        )
    };
    if r < 0 { 0 } else { ps }
}

/// The back buffer's size: what the world is drawn at.
unsafe fn screen(dev: Ptr) -> Option<(u32, u32)> {
    let mut bb = 0usize;
    let r = unsafe {
        dev!(GET_BACK_BUFFER, fn(u32, u32, u32, *mut usize) -> HRESULT)(dev, 0, 0, 0, &mut bb)
    };
    if r < 0 || bb == 0 {
        return None;
    }
    // D3DSURFACE_DESC: format, type, usage, pool, multisample, quality, w, h.
    let mut desc = [0u32; 8];
    let f: unsafe extern "system" fn(usize, *mut u32) -> HRESULT =
        unsafe { std::mem::transmute(method(bb, SURFACE_GET_DESC)) };
    let ok = unsafe { f(bb, desc.as_mut_ptr()) } >= 0;
    unsafe { release(bb) };
    (ok && desc[6] > 0 && desc[7] > 0 && desc[6] <= 8192 && desc[7] <= 8192)
        .then_some((desc[6], desc[7]))
}

unsafe fn make(dev: Ptr) -> Option<Res> {
    let (w, h) = unsafe { screen(dev) }?;
    let rt = |w, h| unsafe { texture(dev, w, h, USAGE_RENDERTARGET, FORMAT_A8R8G8B8) };
    let depth = |w, h| unsafe { texture(dev, w, h, USAGE_DEPTHSTENCIL, FORMAT_INTZ) };
    let mut block = 0usize;
    unsafe { dev!(CREATE_STATE_BLOCK, fn(u32, *mut usize) -> HRESULT)(dev, SBT_ALL, &mut block) };
    let mut res = Res {
        w,
        h,
        flat: unsafe { pixel_shader(dev, &ps::FLAT) },
        cutout: unsafe { pixel_shader(dev, &ps::CUTOUT) },
        big: rt(2 * w, 2 * h).unwrap_or(NONE),
        mask: rt(w, h).unwrap_or(NONE),
        ring: rt(w, h).unwrap_or(NONE),
        block,
        big_depth: depth(2 * w, 2 * h).unwrap_or(NONE),
        small_depth: depth(w, h).unwrap_or(NONE),
        depth: depth(w, h).unwrap_or(NONE),
        depth_copy: unsafe { pixel_shader(dev, &ps::DEPTH_COPY) },
        ring_ps: unsafe { pixel_shader(dev, &ps::RING) },
    };
    let complete = res.flat != 0
        && res.cutout != 0
        && res.big.surf != 0
        && res.mask.surf != 0
        && res.ring.surf != 0
        && res.block != 0;
    if !complete {
        unsafe { free(&res) };
        return None;
    }
    if !res.occludes() {
        // Half of it is no use: let it go, and draw through walls.
        for t in [res.big_depth, res.small_depth, res.depth] {
            unsafe {
                release(t.surf);
                release(t.tex);
            }
        }
        unsafe {
            release(res.depth_copy);
            release(res.ring_ps);
        }
        res.big_depth = NONE;
        res.small_depth = NONE;
        res.depth = NONE;
        res.depth_copy = 0;
        res.ring_ps = 0;
    }
    log(&format!(
        "unit_outline: ready at {w}x{h}, stamping at {}x{}; {}",
        2 * w,
        2 * h,
        if res.occludes() {
            "walls and trees hide it"
        } else {
            "no INTZ depth here, so it shows through walls"
        }
    ));
    Some(res)
}

unsafe fn free(r: &Res) {
    for t in [r.big, r.mask, r.ring, r.big_depth, r.small_depth, r.depth] {
        unsafe {
            release(t.surf);
            release(t.tex);
        }
    }
    for o in [r.flat, r.cutout, r.block, r.depth_copy, r.ring_ps] {
        unsafe { release(o) };
    }
}

/// Before the device is reset: what lives in its default pool goes, and is
/// made again at the next stamp.
pub fn reset() {
    let mut f = frame();
    if let Made::Ready(r) = std::mem::replace(&mut f.made, Made::None) {
        unsafe { free(&r) };
        log("unit_outline: released for the reset");
    }
    f.made = Made::None;
    f.stamped = false;
    f.composed = false;
}

/// Draw the client's draw into the mask, in `color`, then let the client's
/// own draw happen (the caller's). False if it was not stamped.
#[allow(clippy::too_many_arguments)]
pub unsafe fn stamp(
    dev: Ptr,
    ty: u32,
    base_vertex: i32,
    min_index: u32,
    vertices: u32,
    start_index: u32,
    primitives: u32,
    color: &[f32; 4],
) -> bool {
    // Particles, glows, trails: alpha-blended, and boxes in a mask.
    if unsafe { get_rs(dev, RS_ALPHABLENDENABLE) } != 0 {
        return false;
    }
    let mut f = frame();
    if matches!(f.made, Made::None) {
        f.made = match unsafe { make(dev) } {
            Some(r) => Made::Ready(r),
            None => {
                log("unit_outline: could not make its textures and shaders; off until a reset");
                Made::Failed
            }
        };
    }
    if f.composed {
        // Drawn after the interface began: the ring is already in.
        diag().late_stamps += 1;
        return false;
    }
    let first = !f.stamped;
    let vp = unsafe { get_viewport(dev) };
    if first {
        f.world = vp;
        diag().world_max_z = vp.max_z;
    }
    let Made::Ready(r) = &f.made else {
        return false;
    };
    let occludes = r.occludes();
    let cut = unsafe { get_rs(dev, RS_ALPHATESTENABLE) } != 0;
    let alpha_ref = unsafe { get_rs(dev, RS_ALPHAREF) };
    let saved: Vec<u32> = STAMP_STATES
        .iter()
        .map(|&s| unsafe { get_rs(dev, s) })
        .collect();
    let rt = unsafe { get_rt(dev) };
    let ds = unsafe { get_ds(dev) };
    let mut ps = 0usize;
    unsafe { dev!(GET_PIXEL_SHADER, fn(*mut usize) -> HRESULT)(dev, &mut ps) };
    // The pixel shader constants the stamp sets (c0, c1), and the scissor
    // rectangle, which setting a render target resets to the whole target.
    let mut consts = [0f32; 8];
    let mut scissor = [0i32; 4];
    unsafe {
        dev!(GET_PS_CONSTANT_F, fn(u32, *mut f32, u32) -> HRESULT)(dev, 0, consts.as_mut_ptr(), 2);
        dev!(GET_SCISSOR_RECT, fn(*mut i32) -> HRESULT)(dev, scissor.as_mut_ptr());
    }

    // The world's viewport at twice the size, with its own depth range: the
    // depth we keep is then the depth the client's buffer holds there.
    let big_vp = Viewport {
        x: 2 * vp.x,
        y: 2 * vp.y,
        w: 2 * vp.w,
        h: 2 * vp.h,
        min_z: vp.min_z,
        max_z: vp.max_z,
    };
    unsafe {
        set_rt(dev, r.big.surf);
        set_ds(dev, r.big_depth.surf);
        set_viewport(dev, &big_vp);
        // Against the other stamps only: the nearest unit's colour wins.
        set_rs(dev, RS_ZENABLE, occludes as u32);
        set_rs(dev, RS_ZWRITEENABLE, occludes as u32);
        set_rs(dev, RS_ZFUNC, CMP_LESSEQUAL);
        set_rs(dev, RS_ALPHATESTENABLE, 0);
        set_rs(dev, RS_ALPHABLENDENABLE, 0);
        // Fog is applied after a ps_2_0 shader: it would tint the mask.
        set_rs(dev, RS_FOGENABLE, 0);
        set_rs(dev, RS_STENCILENABLE, 0);
        set_rs(dev, RS_COLORWRITEENABLE, 0xf);
        set_rs(dev, RS_SCISSORTESTENABLE, 0);
        set_rs(dev, RS_SRGBWRITEENABLE, 0);
        // After the states: a clear keeps to the scissor rectangle when the
        // client has one on.
        if first {
            clear(dev, CLEAR_TARGET | if occludes { CLEAR_ZBUFFER } else { 0 });
        }
        let c1 = [alpha_ref.min(255) as f32 / 255.0, 0.0, 0.0, 0.0];
        let set_c = dev!(SET_PS_CONSTANT_F, fn(u32, *const f32, u32) -> HRESULT);
        set_c(dev, 0, color.as_ptr(), 1);
        set_c(dev, 1, c1.as_ptr(), 1);
        dev!(SET_PIXEL_SHADER, fn(usize) -> HRESULT)(dev, if cut { r.cutout } else { r.flat });
        dev!(
            DRAW_INDEXED_PRIMITIVE,
            fn(u32, i32, u32, u32, u32, u32) -> HRESULT
        )(
            dev,
            ty,
            base_vertex,
            min_index,
            vertices,
            start_index,
            primitives,
        );
        dev!(SET_PIXEL_SHADER, fn(usize) -> HRESULT)(dev, ps);
        release(ps);
        set_rt(dev, rt);
        set_ds(dev, ds);
        release(rt);
        release(ds);
        set_viewport(dev, &vp);
        dev!(SET_SCISSOR_RECT, fn(*const i32) -> HRESULT)(dev, scissor.as_ptr());
        set_c(dev, 0, consts.as_ptr(), 2);
        for (&s, &v) in STAMP_STATES.iter().zip(&saved) {
            set_rs(dev, s, v);
        }
    }
    f.stamped = true;
    PENDING.store(true, Relaxed);
    true
}

/// Whether draws are tested against the depth buffer now.
pub unsafe fn depth_test_off(dev: Ptr) -> bool {
    const CMP_ALWAYS: u32 = 8;
    unsafe { get_rs(dev, RS_ZENABLE) == 0 || get_rs(dev, RS_ZFUNC) == CMP_ALWAYS }
}

/// Whether `rt` is the swap chain's back buffer, which the world and the
/// interface are drawn into.
unsafe fn is_back_buffer(dev: Ptr, rt: usize) -> bool {
    let mut bb = 0usize;
    let r = unsafe {
        dev!(GET_BACK_BUFFER, fn(u32, u32, u32, *mut usize) -> HRESULT)(dev, 0, 0, 0, &mut bb)
    };
    let same = r >= 0 && bb != 0 && bb == rt;
    unsafe { release(bb) };
    same
}

/// A full-screen quad, shifted by (dx, dy) pixels: XYZRHW and one UV.
fn quad(w: u32, h: u32, dx: f32, dy: f32) -> [f32; 24] {
    let mut v = [0f32; 24];
    for i in 0..4 {
        let right = i & 1 != 0;
        let bottom = i & 2 != 0;
        // Minus half a pixel: Direct3D 9 puts texel centres on pixel corners.
        v[6 * i] = if right { w as f32 } else { 0.0 } + dx - 0.5;
        v[6 * i + 1] = if bottom { h as f32 } else { 0.0 } + dy - 0.5;
        v[6 * i + 2] = 0.0;
        v[6 * i + 3] = 1.0;
        v[6 * i + 4] = if right { 1.0 } else { 0.0 };
        v[6 * i + 5] = if bottom { 1.0 } else { 0.0 };
    }
    v
}

unsafe fn draw_quad(dev: Ptr, v: &[f32; 24]) {
    unsafe {
        dev!(DRAW_PRIMITIVE_UP, fn(u32, u32, *const f32, u32) -> HRESULT)(
            dev,
            PT_TRIANGLESTRIP,
            2,
            v.as_ptr(),
            24,
        )
    };
}

unsafe fn sampler(dev: Ptr, stage: u32, tex: usize, linear: bool) {
    unsafe {
        dev!(SET_TEXTURE, fn(u32, usize) -> HRESULT)(dev, stage, tex);
        let samp = dev!(SET_SAMPLER_STATE, fn(u32, u32, u32) -> HRESULT);
        // ADDRESSU, ADDRESSV = BORDER of 0; MAG, MIN filter; no mips.
        samp(dev, stage, 1, 4);
        samp(dev, stage, 2, 4);
        samp(dev, stage, 4, 0);
        samp(dev, stage, 5, if linear { 2 } else { 1 });
        samp(dev, stage, 6, if linear { 2 } else { 1 });
        samp(dev, stage, 7, 0);
    }
}

/// State shared by the full-screen passes: no shaders, `tex` straight
/// through stage 0, nothing else on.
unsafe fn full_screen(dev: Ptr, tex: usize, linear: bool) {
    unsafe {
        dev!(SET_VERTEX_SHADER, fn(usize) -> HRESULT)(dev, 0);
        dev!(SET_PIXEL_SHADER, fn(usize) -> HRESULT)(dev, 0);
        dev!(SET_FVF, fn(u32) -> HRESULT)(dev, FVF_XYZRHW_TEX1);
        for (s, v) in [
            (RS_ZENABLE, 0),
            (RS_ZWRITEENABLE, 0),
            (RS_ALPHATESTENABLE, 0),
            (RS_ALPHABLENDENABLE, 0),
            (RS_CULLMODE, CULL_NONE),
            (RS_FOGENABLE, 0),
            (RS_STENCILENABLE, 0),
            (RS_LIGHTING, 0),
            (RS_COLORWRITEENABLE, 0xf),
            (RS_SCISSORTESTENABLE, 0),
            (RS_SRGBWRITEENABLE, 0),
            (RS_SEPARATEALPHABLENDENABLE, 0),
        ] {
            set_rs(dev, s, v);
        }
        let tss = dev!(SET_TEXTURE_STAGE_STATE, fn(u32, u32, u32) -> HRESULT);
        // COLOROP = SELECTARG1 of the texture; ALPHAOP = the texture's
        // times the texture factor's (`strength`); stage 1 off.
        tss(dev, 0, 1, 2);
        tss(dev, 0, 2, 2);
        tss(dev, 0, 4, 4);
        tss(dev, 0, 5, 2);
        tss(dev, 0, 6, 3);
        tss(dev, 1, 1, 1);
        strength(dev, 1.0);
        sampler(dev, 0, tex, linear);
    }
}

/// What the next quads' alpha is multiplied by (the texture factor's).
unsafe fn strength(dev: Ptr, a: f32) {
    let a = (a.clamp(0.0, 1.0) * 255.0).round() as u32;
    unsafe { set_rs(dev, RS_TEXTUREFACTOR, (a << 24) | 0x00ff_ffff) };
}

/// Compose the ring over the scene, if anything was stamped this frame
/// and it has not been composed yet.
///
/// `at_end` from EndScene, when the interface never seemed to begin. Only
/// into the back buffer: asked while the client draws into a texture of
/// its own, it waits for a later chance.
pub unsafe fn compose(dev: Ptr, at_end: bool) {
    let mut f = frame();
    if !f.stamped || f.composed {
        return;
    }
    let world = f.world;
    let Made::Ready(r) = &f.made else {
        return;
    };
    let (w, h) = (r.w, r.h);
    let rt = unsafe { get_rt(dev) };
    if !unsafe { is_back_buffer(dev, rt) } {
        unsafe { release(rt) };
        diag().elsewhere += 1;
        return;
    }
    let ds = unsafe { get_ds(dev) };
    let vp = unsafe { get_viewport(dev) };
    {
        let mut d = diag();
        if at_end {
            d.at_end += 1;
        } else {
            d.at_interface += 1;
        }
        if ds == 0 {
            d.without_depth += 1;
        }
        d.viewport = (vp.w, vp.h, vp.min_z, vp.max_z);
    }
    let occludes = r.occludes();
    unsafe {
        let capture: unsafe extern "system" fn(usize) -> HRESULT =
            std::mem::transmute(method(r.block, STATE_BLOCK_CAPTURE));
        let apply: unsafe extern "system" fn(usize) -> HRESULT =
            std::mem::transmute(method(r.block, STATE_BLOCK_APPLY));
        capture(r.block);

        // Down to the screen's size, each pixel the most of its 2x2 block:
        // a part thinner than a pixel (a tail, a weapon's edge) counts in
        // full wherever it touches one, instead of coming and going as a
        // fraction of it while it moves. That was the flicker.
        let max_blend = |dev| {
            set_rs(dev, RS_ALPHABLENDENABLE, 1);
            set_rs(dev, RS_SRCBLEND, BLEND_ONE);
            set_rs(dev, RS_DESTBLEND, BLEND_ONE);
            set_rs(dev, RS_BLENDOP, BLENDOP_MAX);
        };
        set_rt(dev, r.mask.surf);
        set_ds(dev, 0);
        full_screen(dev, r.big.tex, false);
        clear(dev, CLEAR_TARGET);
        max_blend(dev);
        for &(dx, dy) in &BLOCK {
            draw_quad(dev, &quad(w, h, dx, dy));
        }

        if occludes {
            // The depth the same way, the nearest kept: each quad's depth is
            // the texture's (the shader writes it), and the depth test keeps
            // the least. First the nearest of each 2x2 block, as the colour
            // (else a thin part could leave its ring without a depth, and the
            // ground would hide it); then spread over the glow's offsets.
            // The colour is left alone.
            let nearest = |dev, into: Target, from: Target, at: &[(f32, f32)]| {
                set_ds(dev, into.surf);
                full_screen(dev, from.tex, false);
                clear(dev, CLEAR_ZBUFFER);
                dev!(SET_PIXEL_SHADER, fn(usize) -> HRESULT)(dev, r.depth_copy);
                set_rs(dev, RS_ZENABLE, 1);
                set_rs(dev, RS_ZWRITEENABLE, 1);
                set_rs(dev, RS_ZFUNC, CMP_LESSEQUAL);
                set_rs(dev, RS_COLORWRITEENABLE, 0);
                for &(dx, dy) in at {
                    draw_quad(dev, &quad(w, h, dx, dy));
                }
            };
            nearest(dev, r.small_depth, r.big_depth, &BLOCK);
            let spread: Vec<(f32, f32)> = std::iter::once((0.0, 0.0))
                .chain(ps::GLOW.iter().map(|&(dx, dy, _)| (dx as f32, dy as f32)))
                .collect();
            nearest(dev, r.depth, r.small_depth, &spread);
            set_ds(dev, 0);
            // Before the next clear, which some implementations mask.
            set_rs(dev, RS_COLORWRITEENABLE, 0xf);
        }

        // The glow: the mask shifted over the offsets, each at its strength,
        // the most kept.
        set_rt(dev, r.ring.surf);
        full_screen(dev, r.mask.tex, false);
        clear(dev, CLEAR_TARGET);
        max_blend(dev);
        for &(dx, dy, s) in &ps::GLOW {
            strength(dev, s);
            draw_quad(dev, &quad(w, h, dx as f32, dy as f32));
        }
        // The silhouette taken off again (destination minus source): what
        // is left lies outside it.
        strength(dev, 1.0);
        set_rs(dev, RS_BLENDOP, BLENDOP_REVSUBTRACT);
        draw_quad(dev, &quad(w, h, 0.0, 0.0));

        // Over the scene, with the client's depth buffer where it can hide it.
        set_rt(dev, rt);
        set_ds(dev, ds);
        set_viewport(dev, &vp);
        full_screen(dev, r.ring.tex, false);
        if occludes && ds != 0 {
            sampler(dev, 1, r.depth.tex, false);
            let near = f32::from_bits(NEAR.load(Relaxed));
            let c0 = [world.max_z, ps::lead_factor(world.max_z, near), 0.0, 0.0];
            dev!(SET_PS_CONSTANT_F, fn(u32, *const f32, u32) -> HRESULT)(dev, 0, c0.as_ptr(), 1);
            dev!(SET_PIXEL_SHADER, fn(usize) -> HRESULT)(dev, r.ring_ps);
            set_rs(dev, RS_ZENABLE, 1);
            set_rs(dev, RS_ZWRITEENABLE, 0);
            set_rs(dev, RS_ZFUNC, CMP_LESSEQUAL);
        }
        set_rs(dev, RS_ALPHABLENDENABLE, 1);
        set_rs(dev, RS_BLENDOP, BLENDOP_ADD);
        set_rs(dev, RS_SRCBLEND, BLEND_SRCALPHA);
        set_rs(dev, RS_DESTBLEND, BLEND_INVSRCALPHA);
        draw_quad(dev, &quad(w, h, 0.0, 0.0));

        release(rt);
        release(ds);
        apply(r.block);
    }
    f.composed = true;
    PENDING.store(false, Relaxed);
}

/// The end of a frame (EndScene): compose if the interface never came,
/// then start the next frame's mask afresh.
pub unsafe fn end_frame(dev: Ptr) {
    unsafe { compose(dev, true) };
    PENDING.store(false, Relaxed);
    let mut f = frame();
    f.stamped = false;
    f.composed = false;
}
