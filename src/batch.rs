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

/// The context, if word `i` of `words` (the stack from address `sp` up) is
/// the return address of a frame of 0x8203b0.
///
/// A word equal to the return address could also be data; what makes it a
/// frame is the word below it, the saved ebp, pointing up the stack past it
/// (the loop's frame), and a context that is not null.
pub fn frame_at(words: &[u32], sp: u32, i: usize) -> Option<u32> {
    let below = (CONTEXT_BELOW / 4) as usize;
    if i < below || i >= words.len() || words[i] != RETURN {
        return None;
    }
    let top = sp as u64 + 4 * words.len() as u64;
    let slot = sp as u64 + 4 * i as u64;
    let saved_ebp = words[i - 1] as u64;
    let ctx = words[i - below];
    (saved_ebp > slot && saved_ebp < top && ctx != 0).then_some(ctx)
}

/// The innermost frame of 0x8203b0 in `words`: its word and its context.
pub fn scan(words: &[u32], sp: u32) -> Option<(usize, u32)> {
    (0..words.len()).find_map(|i| frame_at(words, sp, i).map(|c| (i, c)))
}

/// Words searched before the frame's depth is known (4 KiB), and at least
/// once it is.
pub const FIRST_WORDS: usize = 1024;
pub const MIN_WORDS: usize = 128;

/// The same search, cheaper: a draw comes down the same path each time, so
/// the frame sits at the same depth below the probe. The word where it was
/// last is tried first; failing that, the stack is searched only to twice
/// the deepest it has been found at. Most draws are not in a batch at all,
/// and for them it is the length of that search that costs.
///
/// A frame deeper than the limit would never be found, since the limit
/// only grows on a find within it; so now and then (`widen`, one frame
/// each time units.rs looks for what to outline) a miss searches at least
/// FIRST_WORDS again, and a deeper find there grows the limit.
pub struct Finder {
    last: Option<usize>,
    limit: usize,
    wide: bool,
}

impl Default for Finder {
    fn default() -> Self {
        Self::new()
    }
}

impl Finder {
    pub const fn new() -> Finder {
        Finder {
            last: None,
            limit: FIRST_WORDS,
            wide: false,
        }
    }

    /// Words searched past the last place: what a miss costs.
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// While on, a miss searches at least FIRST_WORDS, past the limit.
    pub fn widen(&mut self, on: bool) {
        self.wide = on;
    }

    pub fn find(&mut self, words: &[u32], sp: u32) -> Option<u32> {
        if let Some(c) = self.last.and_then(|i| frame_at(words, sp, i)) {
            return Some(c);
        }
        let reach = if self.wide {
            self.limit.max(FIRST_WORDS)
        } else {
            self.limit
        };
        let n = words.len().min(reach);
        let (i, c) = scan(&words[..n], sp)?;
        // The frame's saved ebp has to lie inside what was searched, so a
        // frame near the limit is only found once the limit has grown past
        // it; growing to twice the depth leaves room for the next.
        let first = self.last.is_none();
        self.last = Some(i);
        let want = (2 * i).max(MIN_WORDS);
        self.limit = if first { want } else { self.limit.max(want) };
        Some(c)
    }
}

/// Which of `targets` the `model` is, or hangs from (a weapon from its
/// wielder, a rider from a mount): its index. The parents are followed at
/// most PARENT_HOPS times; `parent` gives None where it cannot read.
pub fn owner(model: u32, targets: &[u32], parent: impl Fn(u32) -> Option<u32>) -> Option<usize> {
    let mut m = model;
    for _ in 0..=PARENT_HOPS {
        if m == 0 {
            return None;
        }
        if let Some(i) = targets.iter().position(|&t| t == m) {
            return Some(i);
        }
        match parent(m) {
            Some(p) if p != m => m = p,
            _ => return None,
        }
    }
    None
}
