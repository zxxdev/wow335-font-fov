//! Which units get an outline, and in what colour (units.rs reads the
//! client's memory and calls its functions; this decides).
//!
//! The client's objects hang in a hash table of its object manager, which
//! build 12340 walks at 0x4d4bb0: the manager holds the buckets at +0x1c
//! and their mask at +0x24; a bucket is 12 bytes, the offset of the link
//! inside each object at +0, the first object at +8; the next object is at
//! [object + link + 4], and a pointer with its low bit set ends the chain.
//! An object's fields (its descriptor) are at [object + 8], in words:
//!
//!   0x02  OBJECT_FIELD_TYPE    0x08 unit, 0x10 player (a player is a unit)
//!   0x03  OBJECT_FIELD_ENTRY   the creature's id, shared by its kind
//!   0x12  UNIT_FIELD_TARGET    (two words) the GUID the unit is targeting
//!   0x18  UNIT_FIELD_HEALTH    0 once dead
//!   0x9e  PLAYER_QUEST_LOG_1_1 25 slots of 5 words: id, state, counts..
//!
//! The quest log's state word has bit 0 set once a quest is complete. A
//! unit's position is three floats at [object + 0x798] (x, y, z in yards),
//! as the bots written for this build read it; it is not seen in the
//! client's code, so units.rs only trusts it where the player's own reads
//! like a place in the world (`plausible`), and without it outlines are not
//! sorted by distance.

/// The object manager's buckets and their mask.
pub const MGR_BUCKETS: u32 = 0x1c;
pub const MGR_MASK: u32 = 0x24;
pub const BUCKET_SIZE: u32 = 12;
/// An object's descriptor, and its unit model (units.rs).
pub const OBJ_DESC: u32 = 8;
pub const OBJ_MODEL: u32 = 0xb4;
pub const OBJ_POSITION: u32 = 0x798;
/// Byte offsets into a descriptor.
pub const DESC_TYPE: u32 = 0x02 * 4;
pub const DESC_ENTRY: u32 = 0x03 * 4;
pub const DESC_TARGET: u32 = 0x12 * 4;
pub const DESC_HEALTH: u32 = 0x18 * 4;
pub const DESC_QUEST_LOG: u32 = 0x9e * 4;
pub const QUEST_SLOTS: usize = 25;
pub const QUEST_SLOT_WORDS: usize = 5;
pub const QUEST_COMPLETE: u32 = 1;

pub const TYPE_UNIT: u32 = 0x08;
pub const TYPE_PLAYER: u32 = 0x10;

/// Past these the table is not one: a guard, not a limit of the client's.
pub const MAX_MASK: u32 = 0xffff;
pub const MAX_OBJECTS: usize = 8192;
/// Outlines drawn at most, the nearest first; and how far, in yards, when
/// distances are known.
pub const MAX_OUTLINED: usize = 16;
pub const MAX_DISTANCE: f32 = 80.0;

/// Reads of the client's memory, as units.rs makes them (and tests fake).
pub trait Mem {
    fn u32(&self, addr: u32) -> Option<u32>;
    fn bytes(&self, addr: u32, len: usize) -> Option<Vec<u8>>;
}

fn word(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap())
}

/// Every object in the manager at `mgr`. A pointer that cannot be read, a
/// mask too large or a chain too long ends the walk with what it has.
pub fn objects(m: &impl Mem, mgr: u32) -> Vec<u32> {
    let mut out = Vec::new();
    let (Some(base), Some(mask)) = (
        m.u32(mgr.wrapping_add(MGR_BUCKETS)),
        m.u32(mgr.wrapping_add(MGR_MASK)),
    ) else {
        return out;
    };
    if base == 0 || mask > MAX_MASK {
        return out;
    }
    let n = mask as usize + 1;
    let Some(buckets) = m.bytes(base, n * BUCKET_SIZE as usize) else {
        return out;
    };
    for b in 0..n {
        let link = word(&buckets, 3 * b);
        let mut obj = word(&buckets, 3 * b + 2);
        while obj != 0 && obj & 1 == 0 {
            if out.len() >= MAX_OBJECTS {
                return out;
            }
            out.push(obj);
            match m.u32(obj.wrapping_add(link).wrapping_add(4)) {
                Some(next) => obj = next,
                None => break,
            }
        }
    }
    out
}

/// A creature in sight: its object, descriptor and entry, and whether it
/// is alive (a health that cannot be read counts as alive).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Creature {
    pub obj: u32,
    pub desc: u32,
    pub entry: u32,
    pub alive: bool,
}

/// The units among `objs` that are not players.
pub fn creatures(m: &impl Mem, objs: &[u32]) -> Vec<Creature> {
    objs.iter()
        .filter_map(|&obj| {
            let desc = m.u32(obj.wrapping_add(OBJ_DESC)).filter(|&d| d != 0)?;
            // The type and the entry are neighbours: one read.
            let at = ((DESC_ENTRY - DESC_TYPE) / 4) as usize;
            let b = m.bytes(desc.wrapping_add(DESC_TYPE), 4 * (at + 1))?;
            let (ty, entry) = (word(&b, 0), word(&b, at));
            if ty & TYPE_UNIT == 0 || ty & TYPE_PLAYER != 0 || entry == 0 {
                return None;
            }
            let alive = m.u32(desc.wrapping_add(DESC_HEALTH)) != Some(0);
            Some(Creature {
                obj,
                desc,
                entry,
                alive,
            })
        })
        .collect()
}

/// Whether three floats read as a position in the world: finite, inside
/// the maps' extent (about 17 000 yards each way), and not all zero.
pub fn plausible(p: [f32; 3]) -> bool {
    p.iter().all(|v| v.is_finite() && v.abs() < 20_000.0) && p != [0.0; 3]
}

/// Distance between two positions, in yards.
pub fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d: Vec<f32> = (0..3).map(|i| a[i] - b[i]).collect();
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// A model that may be outlined.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidate {
    pub model: u32,
    pub color: [f32; 4],
    /// From the player, in yards, where known.
    pub distance: Option<f32>,
    /// The target and the unit under the mouse: outlined however far.
    pub always: bool,
}

/// The quests in a quest log (25 slots of 5 words) not yet complete.
pub fn open_quests(log: &[u32]) -> Vec<u32> {
    log.chunks(QUEST_SLOT_WORDS)
        .take(QUEST_SLOTS)
        .filter(|s| s.len() >= 2 && s[0] != 0 && s[1] & QUEST_COMPLETE == 0)
        .map(|s| s[0])
        .collect()
}

/// What an outline says about its unit, most telling first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The player's own character.
    Me,
    /// Not friendly, and targeting the player: it is attacking.
    AttacksMe,
    /// Wanted by a quest in the player's log.
    Quest,
    Friendly,
    /// Can be attacked, and is not attacking.
    Other,
}

/// `reaction` is the client's (0-1 hostile, 2-3 neutral, 4 and up friendly).
pub fn kind(is_me: bool, reaction: i32, targets_me: bool, quest: bool) -> Kind {
    if is_me {
        Kind::Me
    } else if reaction < 4 && targets_me {
        Kind::AttacksMe
    } else if quest {
        Kind::Quest
    } else if reaction >= 4 {
        Kind::Friendly
    } else {
        Kind::Other
    }
}

/// The outline's colour, RGBA from 0 to 1.
pub fn color(k: Kind) -> [f32; 4] {
    match k {
        Kind::Me | Kind::Friendly => [0.2, 1.0, 0.3, 1.0],
        Kind::AttacksMe => [1.0, 0.12, 0.12, 1.0],
        Kind::Quest => [1.0, 0.92, 0.1, 1.0],
        Kind::Other => [1.0, 0.85, 0.15, 1.0],
    }
}

/// Models to outline and their colours: those always outlined first, then
/// the nearest (those of unknown distance after, as found), none past
/// MAX_DISTANCE, one of each model, at most MAX_OUTLINED; returned in a
/// fixed order, so that the same units in sight give the same list.
pub fn outlined(mut found: Vec<Candidate>) -> Vec<(u32, [f32; 4])> {
    let key = |c: &Candidate| {
        (
            !c.always,
            c.distance.is_none(),
            c.distance.unwrap_or(0.0).max(0.0),
        )
    };
    // A stable sort keeps the order found among equals.
    found.sort_by(|a, b| {
        key(a)
            .partial_cmp(&key(b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut out: Vec<(u32, [f32; 4])> = Vec::new();
    for c in found {
        let near = c.always || c.distance.is_none_or(|d| d <= MAX_DISTANCE);
        if c.model != 0 && near && !out.iter().any(|(o, _)| *o == c.model) {
            out.push((c.model, c.color));
            if out.len() == MAX_OUTLINED {
                break;
            }
        }
    }
    out.sort_by_key(|(m, _)| *m);
    out
}

/// A quest log changes when a quest is taken, given up or handed in, and
/// when a count moves: whether a creature is still wanted is asked again.
pub fn log_signature(log: &[u32]) -> u64 {
    // FNV-1a over the words: equal logs, equal signatures; that is all.
    log.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &w| {
        (h ^ w as u64).wrapping_mul(0x0000_0100_0000_01b3)
    })
}
