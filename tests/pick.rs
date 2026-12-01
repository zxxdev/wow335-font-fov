//! Which units get an outline (src/pick.rs): the object manager walked over
//! a fake memory, the quest log read, and the colours chosen.

use std::collections::HashMap;
use std::time::Instant;

use crate::pick::{
    BUCKET_SIZE, Candidate, DESC_ENTRY, DESC_HEALTH, DESC_TYPE, Kind, MAX_DISTANCE, MAX_OUTLINED,
    MGR_BUCKETS, MGR_MASK, MOUSEOVER_FADE, Mem, OBJ_DESC, Outline, QUEST_COMPLETE,
    QUEST_SLOT_WORDS, QUEST_SLOTS, SETTLED, TARGET_FADE, TYPE_PLAYER, TYPE_UNIT, color, creatures,
    distance, flash, log_signature, objects, open_quests, outlined, plausible, reaction_kind,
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

#[test]
fn a_creature_with_no_health_is_dead_and_an_unread_one_alive() {
    let mut m = Fake::default();
    object(&mut m, 0x10000, TYPE_UNIT | 1, 6);
    m.set(0x11000 + DESC_HEALTH, 0);
    object(&mut m, 0x20000, TYPE_UNIT | 1, 6);
    m.set(0x21000 + DESC_HEALTH, 55);
    object(&mut m, 0x30000, TYPE_UNIT | 1, 6);
    let alive: Vec<bool> = creatures(&m, &[0x10000, 0x20000, 0x30000])
        .iter()
        .map(|c| c.alive)
        .collect();
    assert_eq!(alive, vec![false, true, true]);
}

#[test]
fn a_position_must_look_like_one() {
    assert!(plausible([-8913.2, -136.5, 82.1]));
    assert!(!plausible([0.0, 0.0, 0.0]));
    assert!(!plausible([f32::NAN, 1.0, 1.0]));
    assert!(!plausible([1.0e9, 1.0, 1.0]));
    assert_eq!(distance([0.0, 0.0, 0.0], [3.0, 4.0, 12.0]), 13.0);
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
fn reactions_as_retail() {
    assert_eq!(reaction_kind(0, false), Kind::Hostile);
    assert_eq!(reaction_kind(1, true), Kind::Hostile);
    assert_eq!(reaction_kind(2, false), Kind::Neutral);
    assert_eq!(reaction_kind(3, true), Kind::Neutral);
    assert_eq!(reaction_kind(4, false), Kind::Friendly);
    // A friendly player not flagged for PvP is blue.
    assert_eq!(reaction_kind(5, true), Kind::Unflagged);
}

#[test]
fn hostile_red_friendly_green_quest_yellow_unflagged_blue() {
    let [r, g, b, _] = color(Kind::Hostile);
    assert!(r > 0.9 && g < 0.2 && b < 0.2);
    let [r, g, b, _] = color(Kind::Friendly);
    assert!(g > 0.9 && r < 0.3 && b < 0.3);
    let [r, g, b, _] = color(Kind::Quest);
    assert!(r > 0.9 && g > 0.7 && b < 0.1);
    let [r, _, b, _] = color(Kind::Unflagged);
    assert!(b > 0.9 && r < 0.3);
    for k in [
        Kind::Quest,
        Kind::Hostile,
        Kind::Neutral,
        Kind::Friendly,
        Kind::Unflagged,
    ] {
        assert_eq!(color(k)[3], SETTLED);
    }
}

#[test]
fn a_flash_starts_full_and_settles() {
    assert_eq!(flash(SETTLED, 0.0, MOUSEOVER_FADE), 1.0);
    let half = flash(SETTLED, MOUSEOVER_FADE / 2.0, MOUSEOVER_FADE);
    assert!(half < 1.0 && half > SETTLED);
    assert_eq!(flash(SETTLED, MOUSEOVER_FADE, MOUSEOVER_FADE), SETTLED);
    assert_eq!(flash(SETTLED, 60.0, TARGET_FADE), SETTLED);
    // Never brighter than full nor dimmer than settled, and only easing.
    let mut last = 1.0;
    for i in 0..=100 {
        let a = flash(SETTLED, i as f32 * TARGET_FADE / 100.0, TARGET_FADE);
        assert!((SETTLED..=1.0).contains(&a));
        assert!(a <= last + 1e-6);
        last = a;
    }
    assert_eq!(flash(SETTLED, 0.1, 0.0), SETTLED);
    assert_eq!(flash(SETTLED, f32::NAN, 0.5), SETTLED);
}

const A: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const B: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

fn at(model: u32, color: [f32; 4], distance: Option<f32>) -> Candidate {
    Candidate {
        model,
        color,
        distance,
        always: false,
        quest: false,
        flash: None,
    }
}

/// The unit under the mouse (or targeted), in colour `color`.
fn under_mouse(model: u32, color: [f32; 4], since: Instant, fade: f32) -> Candidate {
    Candidate {
        model,
        color,
        distance: None,
        always: true,
        quest: false,
        flash: Some((since, fade)),
    }
}

/// An outlined list as (model, colour).
fn pairs(o: &[Outline]) -> Vec<(u32, [f32; 4])> {
    o.iter().map(|o| (o.model, o.color)).collect()
}

#[test]
fn outlined_keeps_one_of_each_model_in_a_fixed_order() {
    let o = outlined(vec![
        at(0x30, A, None),
        at(0x10, B, None),
        at(0x30, B, None),
        at(0, A, None),
    ]);
    assert_eq!(pairs(&o), vec![(0x10, B), (0x30, A)]);
    let many = (1..=100u32).map(|m| at(m, A, None)).collect();
    assert_eq!(outlined(many).len(), MAX_OUTLINED);
}

#[test]
fn the_nearest_are_kept_and_none_too_far() {
    let mut found: Vec<Candidate> = (1..=40u32)
        .map(|m| at(m, A, Some(m as f32 * 3.0)))
        .collect();
    found.reverse();
    let o: Vec<u32> = outlined(found).iter().map(|o| o.model).collect();
    assert_eq!(o, (1..=MAX_OUTLINED as u32).collect::<Vec<_>>());
    let far = outlined(vec![
        at(1, A, Some(MAX_DISTANCE + 1.0)),
        at(2, A, Some(5.0)),
    ]);
    assert_eq!(pairs(&far), vec![(2, A)]);
    // Of the same model, the nearest's colour.
    assert_eq!(
        pairs(&outlined(vec![at(7, A, Some(30.0)), at(7, B, Some(10.0))])),
        vec![(7, B)]
    );
}

#[test]
fn the_mouse_wins_however_far_and_keeps_its_flash() {
    let since = Instant::now();
    let mut found: Vec<Candidate> = (1..=40u32).map(|m| at(m, A, Some(5.0))).collect();
    found.push(under_mouse(3, B, since, MOUSEOVER_FADE));
    found.push(under_mouse(999, B, since, TARGET_FADE));
    found.push(at(500, A, None));
    let o = outlined(found);
    let three = o.iter().find(|o| o.model == 3).unwrap();
    assert_eq!(three.color, B);
    assert_eq!(three.flash, Some((since, MOUSEOVER_FADE)));
    assert!(o.iter().any(|o| o.model == 999));
    assert!(!o.iter().any(|o| o.model == 500));
    assert_eq!(o.len(), MAX_OUTLINED);
}

#[test]
fn a_quest_objective_under_the_mouse_stays_yellow_and_flashes() {
    let since = Instant::now();
    let quest = |model| Candidate {
        quest: true,
        color: color(Kind::Quest),
        ..at(model, A, Some(10.0))
    };
    let red = color(Kind::Hostile);
    // The mouse over quest objective 3; and over 8, which is no objective.
    let o = outlined(vec![
        quest(3),
        quest(4),
        under_mouse(3, red, since, MOUSEOVER_FADE),
        under_mouse(8, red, since, MOUSEOVER_FADE),
    ]);
    let three = o.iter().find(|o| o.model == 3).unwrap();
    assert_eq!(three.color, color(Kind::Quest));
    assert_eq!(three.flash, Some((since, MOUSEOVER_FADE)));
    let eight = o.iter().find(|o| o.model == 8).unwrap();
    assert_eq!(eight.color, red);
    // Even a quest objective too far to be outlined of itself.
    let far = outlined(vec![
        Candidate {
            distance: Some(MAX_DISTANCE * 2.0),
            ..quest(5)
        },
        under_mouse(5, red, since, MOUSEOVER_FADE),
    ]);
    assert_eq!(pairs(&far), vec![(5, color(Kind::Quest))]);
}
