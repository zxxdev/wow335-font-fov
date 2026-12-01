//! Which units get an outline (src/pick.rs): the object manager walked over
//! a fake memory, the quest log read, and the colours chosen.

use std::collections::HashMap;

use crate::pick::{
    BUCKET_SIZE, DESC_ENTRY, DESC_TYPE, Kind, MAX_OUTLINED, MGR_BUCKETS, MGR_MASK, Mem, OBJ_DESC,
    QUEST_COMPLETE, QUEST_SLOT_WORDS, QUEST_SLOTS, TYPE_PLAYER, TYPE_UNIT, color, creatures, kind,
    log_signature, objects, open_quests, outlined,
};

/// Memory as a map of words; whatever is not in it cannot be read.
#[derive(Default)]
struct Fake(HashMap<u32, u32>);

impl Fake {
    fn set(&mut self, addr: u32, v: u32) {
        self.0.insert(addr, v);
    }
}

impl Mem for Fake {
    fn u32(&self, addr: u32) -> Option<u32> {
        self.0.get(&addr).copied()
    }
    fn bytes(&self, addr: u32, len: usize) -> Option<Vec<u8>> {
        (0..len as u32 / 4)
            .map(|i| self.u32(addr + 4 * i))
            .collect::<Option<Vec<u32>>>()
            .map(|w| w.iter().flat_map(|x| x.to_le_bytes()).collect())
    }
}

const MGR: u32 = 0x1000;
const BUCKETS: u32 = 0x2000;
/// Where an object's link sits inside it.
const LINK: u32 = 0x30;

/// A manager with `chains`, one bucket each, its objects linked in order.
fn manager(chains: &[&[u32]]) -> Fake {
    let mut m = Fake::default();
    m.set(MGR + MGR_BUCKETS, BUCKETS);
    m.set(MGR + MGR_MASK, chains.len() as u32 - 1);
    for (b, chain) in chains.iter().enumerate() {
        let at = BUCKETS + b as u32 * BUCKET_SIZE;
        m.set(at, LINK);
        m.set(at + 4, 0);
        // An empty bucket ends at once: a pointer with its low bit set.
        m.set(at + 8, chain.first().copied().unwrap_or(at | 1));
        for (i, &obj) in chain.iter().enumerate() {
            let next = chain.get(i + 1).copied().unwrap_or(at | 1);
            m.set(obj + LINK + 4, next);
        }
    }
    m
}

#[test]
fn every_object_in_every_bucket() {
    let m = manager(&[&[0x10000, 0x10100], &[], &[0x10200]]);
    assert_eq!(objects(&m, MGR), vec![0x10000, 0x10100, 0x10200]);
}

#[test]
fn an_unreadable_link_ends_its_chain_only() {
    let mut m = manager(&[&[0x10000, 0x10100], &[0x10200]]);
    m.0.remove(&(0x10000 + LINK + 4));
    assert_eq!(objects(&m, MGR), vec![0x10000, 0x10200]);
}

#[test]
fn no_manager_or_a_silly_mask_gives_nothing() {
    assert!(objects(&Fake::default(), MGR).is_empty());
    let mut m = manager(&[&[0x10000]]);
    m.set(MGR + MGR_MASK, 0x10_0000);
    assert!(objects(&m, MGR).is_empty());
}

#[test]
fn a_chain_that_loops_stops_at_the_guard() {
    let mut m = manager(&[&[0x10000, 0x10100]]);
    m.set(0x10100 + LINK + 4, 0x10000);
    assert_eq!(objects(&m, MGR).len(), crate::pick::MAX_OBJECTS);
}

/// An object at `obj` with its descriptor at `obj + 0x1000`.
fn object(m: &mut Fake, obj: u32, ty: u32, entry: u32) {
    let desc = obj + 0x1000;
    m.set(obj + OBJ_DESC, desc);
    m.set(desc + DESC_TYPE, ty);
    m.set(desc + DESC_ENTRY, entry);
}

#[test]
fn creatures_are_units_that_are_not_players() {
    let mut m = Fake::default();
    object(&mut m, 0x10000, TYPE_UNIT | 1, 6);
    object(&mut m, 0x20000, TYPE_UNIT | TYPE_PLAYER | 1, 0);
    object(&mut m, 0x30000, 0x20 | 1, 1234); // a game object
    object(&mut m, 0x40000, TYPE_UNIT | 1, 0); // no entry
    let c = creatures(&m, &[0x10000, 0x20000, 0x30000, 0x40000, 0x50000]);
    assert_eq!(c.len(), 1);
    assert_eq!((c[0].obj, c[0].desc, c[0].entry), (0x10000, 0x11000, 6));
}

fn log(slots: &[(u32, u32)]) -> Vec<u32> {
    let mut l = vec![0u32; QUEST_SLOTS * QUEST_SLOT_WORDS];
    for (i, &(id, state)) in slots.iter().enumerate() {
        l[i * QUEST_SLOT_WORDS] = id;
        l[i * QUEST_SLOT_WORDS + 1] = state;
    }
    l
}

#[test]
fn open_quests_leave_out_empty_slots_and_complete_ones() {
    let l = log(&[(7, 0), (0, 0), (33, QUEST_COMPLETE), (21, 2)]);
    assert_eq!(open_quests(&l), vec![7, 21]);
    assert!(open_quests(&log(&[])).is_empty());
}

#[test]
fn a_log_that_changes_changes_its_signature() {
    let a = log(&[(7, 0)]);
    let mut b = a.clone();
    assert_eq!(log_signature(&a), log_signature(&b));
    b[2] = 1; // a count moved
    assert_ne!(log_signature(&a), log_signature(&b));
}

#[test]
fn the_most_telling_kind_wins() {
    assert_eq!(kind(true, 4, false, true), Kind::Me);
    assert_eq!(kind(false, 1, true, true), Kind::AttacksMe);
    // A friendly unit targeting the player is not attacking.
    assert_eq!(kind(false, 5, true, true), Kind::Quest);
    assert_eq!(kind(false, 2, false, true), Kind::Quest);
    assert_eq!(kind(false, 4, false, false), Kind::Friendly);
    assert_eq!(kind(false, 2, false, false), Kind::Other);
}

#[test]
fn attacking_is_red_and_a_quest_yellow() {
    let red = color(Kind::AttacksMe);
    let quest = color(Kind::Quest);
    assert!(red[0] > 0.9 && red[1] < 0.2);
    assert!(quest[0] > 0.9 && quest[1] > 0.8 && quest[2] < 0.2);
    for k in [
        Kind::Me,
        Kind::AttacksMe,
        Kind::Quest,
        Kind::Friendly,
        Kind::Other,
    ] {
        assert_eq!(color(k)[3], 1.0);
    }
}

#[test]
fn outlined_keeps_one_of_each_model_in_a_fixed_order() {
    let a = [1.0, 0.0, 0.0, 1.0];
    let b = [0.0, 1.0, 0.0, 1.0];
    let o = outlined(vec![(0x30, a), (0x10, b), (0x30, b), (0, a)]);
    assert_eq!(o, vec![(0x10, b), (0x30, a)]);
    let many = (1..=100u32).map(|m| (m, a)).collect();
    assert_eq!(outlined(many).len(), MAX_OUTLINED);
}
