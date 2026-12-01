//! Which of the client's models a draw belongs to, found on the stack: no
//! code of the client's is patched for it (units.rs reads, this decides).
//!
//! In build 12340 the client draws an M2 model's batches from a loop at
//! 0x823130, which keeps its render context in esi and, for each batch,
//! stores the model in [esi+0x60] and calls 0x8203b0 with the context in
//! ecx. 0x8203b0 is the only function that loop calls there (0x823a83, the
//! only call to it in the image), and every Direct3D draw of the batch
//! happens beneath it. Its prologue:
//!
//!   0x8203b0:  push ebp; mov ebp,esp; sub esp,0x10; push esi; mov esi,ecx
//!
//! So while a batch is drawn, the stack holds, from higher addresses down:
//! 0x823a88 (where 0x8203b0 returns to), the loop's ebp, 16 bytes of
//! locals, then the loop's esi: the context. Found from the return
//! address, the context sits 0x18 bytes below it.

/// Where 0x8203b0 returns to, in the loop at 0x823130.
pub const RETURN: u32 = 0x0082_3a88;
/// From the return address's slot down to the saved esi: ebp+4 to ebp-0x14.
pub const CONTEXT_BELOW: u32 = 0x18;
/// The context's field with the model being drawn, and with the entry of
/// the draw list it came from (whose word at +4 is the same model).
pub const CONTEXT_MODEL: u32 = 0x60;
pub const CONTEXT_ENTRY: u32 = 0x50;
pub const ENTRY_MODEL: u32 = 4;
/// A model's parent (weapons, mounts, held items hang from one).
pub const MODEL_PARENT: u32 = 0x48;
/// How far up the parents are followed.
pub const PARENT_HOPS: usize = 8;

/// The context of the innermost batch being drawn, if any. `words` is the
/// stack from address `sp` upwards (callers are at higher addresses).
///
/// A word equal to the return address could also be data; what makes it a
/// frame of 0x8203b0 is the word below it, the saved ebp, pointing up the
/// stack past it (the loop's frame), and a context that is not null.
pub fn context(words: &[u32], sp: u32) -> Option<u32> {
    let below = (CONTEXT_BELOW / 4) as usize;
    let top = sp as u64 + 4 * words.len() as u64;
    words.iter().enumerate().skip(below).find_map(|(i, &w)| {
        if w != RETURN {
            return None;
        }
        let slot = sp as u64 + 4 * i as u64;
        let saved_ebp = words[i - 1] as u64;
        let ctx = words[i - below];
        (saved_ebp > slot && saved_ebp < top && ctx != 0).then_some(ctx)
    })
}

/// Whether `model` is `target` or hangs from it, following `parent` at
/// most PARENT_HOPS times. `parent` gives None where it cannot read.
pub fn belongs(model: u32, target: u32, parent: impl Fn(u32) -> Option<u32>) -> bool {
    if target == 0 {
        return false;
    }
    let mut m = model;
    for _ in 0..=PARENT_HOPS {
        if m == 0 {
            return false;
        }
        if m == target {
            return true;
        }
        match parent(m) {
            Some(p) if p != m => m = p,
            _ => return false,
        }
    }
    false
}

/// What the probe saw over a stretch of frames: how many draws, how many
/// of them inside a model's batch, and the batches each model had.
#[derive(Default)]
pub struct Seen {
    pub frames: u32,
    pub draws: u64,
    pub in_batch: u64,
    /// The context said one model and its draw list another: a context
    /// that is not one after all.
    pub mismatched: u64,
    /// Model and how many of the draws were its.
    pub models: Vec<(u32, u64)>,
}

impl Seen {
    /// A draw with no batch of a model around it.
    pub fn draw(&mut self) {
        self.draws += 1;
    }

    /// A draw inside a batch of `model`.
    pub fn model_draw(&mut self, model: u32) {
        self.draws += 1;
        self.in_batch += 1;
        // A frame has a few hundred models at most, and the last one
        // drawn is usually the one drawn again: search from the end.
        match self.models.iter_mut().rev().find(|(m, _)| *m == model) {
            Some((_, n)) => *n += 1,
            None => self.models.push((model, 1)),
        }
    }

    pub fn mismatch(&mut self) {
        self.draws += 1;
        self.mismatched += 1;
    }

    /// Draws of `target` and of what hangs from it.
    pub fn draws_of(&self, target: u32, parent: impl Fn(u32) -> Option<u32>) -> u64 {
        self.models
            .iter()
            .filter(|(m, _)| belongs(*m, target, &parent))
            .map(|(_, n)| n)
            .sum()
    }
}
