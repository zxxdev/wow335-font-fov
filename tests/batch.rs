//! Which model a draw belongs to (src/batch.rs): the context found on a
//! stack, the cheaper search that remembers where, and a model's parents
//! followed up to one of the outlined.

use crate::batch::{CONTEXT_BELOW, FIRST_WORDS, Finder, MIN_WORDS, RETURN, owner, scan};

const SP: u32 = 0x0019_f000;
const CTX: u32 = 0x1234_5670;

/// A stack of `len` words with 0x8203b0's frame at word `at`: the return
/// address there, the loop's ebp just below it, the context 0x18 below.
fn stack(len: usize, at: usize, saved_ebp: u32, ctx: u32) -> Vec<u32> {
    let mut w = vec![0xdead_beef; len];
    put(&mut w, at, saved_ebp, ctx);
    w
}

fn put(w: &mut [u32], at: usize, saved_ebp: u32, ctx: u32) {
    w[at] = RETURN;
    w[at - 1] = saved_ebp;
    w[at - (CONTEXT_BELOW / 4) as usize] = ctx;
}

fn addr(i: usize) -> u32 {
    SP + 4 * i as u32
}

fn context(w: &[u32]) -> Option<u32> {
    scan(w, SP).map(|(_, c)| c)
}

#[test]
fn the_context_sits_below_the_return_address() {
    let w = stack(64, 20, addr(40), CTX);
    assert_eq!(scan(&w, SP), Some((20, CTX)));
}

#[test]
fn no_return_address_no_context() {
    assert_eq!(context(&[0u32; 64]), None);
}

#[test]
fn a_saved_ebp_that_does_not_point_up_the_stack_is_data() {
    // Below the slot, and past what was read: neither is the loop's frame.
    assert_eq!(context(&stack(64, 20, addr(10), CTX)), None);
    assert_eq!(context(&stack(64, 20, addr(80), CTX)), None);
}

#[test]
fn a_null_context_is_not_one() {
    assert_eq!(context(&stack(64, 20, addr(40), 0)), None);
}

#[test]
fn too_near_the_bottom_to_hold_a_context() {
    // The return address in the first words: no room below for the context.
    let mut w = vec![0u32; 64];
    w[3] = RETURN;
    w[2] = addr(40);
    assert_eq!(context(&w), None);
}

#[test]
fn the_innermost_frame_wins_and_a_false_one_is_passed_over() {
    let mut w = stack(128, 90, addr(110), 0x2222_0000);
    // A nearer word equal to the return address, with nothing like a frame
    // under it, then a real nearer frame.
    w[15] = RETURN;
    w[14] = 7;
    put(&mut w, 40, addr(60), CTX);
    assert_eq!(context(&w), Some(CTX));
}

#[test]
fn the_finder_learns_the_depth_and_searches_less() {
    let mut f = Finder::new();
    assert_eq!(f.limit(), FIRST_WORDS);
    let w = stack(4096, 100, addr(150), CTX);
    assert_eq!(f.find(&w, SP), Some(CTX));
    assert_eq!(f.limit(), 200);
    // The same place again: found straight away.
    assert_eq!(f.find(&w, SP), Some(CTX));
    // A draw outside any batch: nothing, and the limit stays.
    assert_eq!(f.find(&[0u32; 4096], SP), None);
    assert_eq!(f.limit(), 200);
}

#[test]
fn the_finder_never_searches_less_than_a_minimum() {
    let mut f = Finder::new();
    assert_eq!(f.find(&stack(4096, 10, addr(30), CTX), SP), Some(CTX));
    assert_eq!(f.limit(), MIN_WORDS);
}

#[test]
fn a_frame_past_the_limit_is_missed_and_a_deeper_one_grows_it() {
    let mut f = Finder::new();
    assert_eq!(f.find(&stack(4096, 100, addr(150), CTX), SP), Some(CTX));
    // Deeper than 200 words: not searched for.
    assert_eq!(f.find(&stack(4096, 300, addr(350), CTX), SP), None);
    // Found within the limit at another depth: the limit grows, never shrinks.
    assert_eq!(f.find(&stack(4096, 150, addr(180), CTX), SP), Some(CTX));
    assert_eq!(f.limit(), 300);
    assert_eq!(f.find(&stack(4096, 20, addr(60), CTX), SP), Some(CTX));
    assert_eq!(f.limit(), 300);
}

#[test]
fn a_frame_past_the_limit_is_found_once_the_search_is_widened() {
    let mut f = Finder::new();
    // The first find comes down a shallow path: the limit drops to the minimum.
    assert_eq!(f.find(&stack(4096, 20, addr(60), CTX), SP), Some(CTX));
    assert_eq!(f.limit(), MIN_WORDS);
    let deep = stack(4096, 300, addr(350), CTX);
    assert_eq!(f.find(&deep, SP), None);
    // A widened frame searches FIRST_WORDS: found, and the limit grows to it.
    f.widen(true);
    assert_eq!(f.find(&deep, SP), Some(CTX));
    assert_eq!(f.limit(), 600);
    // Narrow again, both paths are found within the limit.
    f.widen(false);
    assert_eq!(f.find(&stack(4096, 20, addr(60), CTX), SP), Some(CTX));
    assert_eq!(f.find(&deep, SP), Some(CTX));
    // Never past FIRST_WORDS, widened or not.
    f.widen(true);
    assert_eq!(f.find(&stack(4096, 2000, addr(2050), CTX), SP), None);
}

/// Parents as a list of (model, parent).
fn parents(list: &'static [(u32, u32)]) -> impl Fn(u32) -> Option<u32> {
    move |m| list.iter().find(|(c, _)| *c == m).map(|(_, p)| *p)
}

#[test]
fn a_model_is_its_own_or_its_parents() {
    let p = parents(&[(0x30, 0x20), (0x20, 0x10), (0x10, 0)]);
    assert_eq!(owner(0x10, &[0x10], &p), Some(0));
    assert_eq!(owner(0x30, &[0x50, 0x10], &p), Some(1));
    // The nearest outlined wins: a rider outlined on an outlined mount.
    assert_eq!(owner(0x30, &[0x10, 0x20], &p), Some(1));
    assert_eq!(owner(0x10, &[0x30], &p), None);
    assert_eq!(owner(0x99, &[0x10], &p), None);
}

#[test]
fn nothing_outlined_nothing_owns() {
    assert_eq!(owner(0x10, &[], parents(&[])), None);
}

#[test]
fn parents_are_followed_a_bounded_number_of_times() {
    // A loop of parents, and one too long a chain: neither hangs the draw.
    let looped = parents(&[(0x10, 0x20), (0x20, 0x10)]);
    assert_eq!(owner(0x10, &[0x30], &looped), None);
    let chain: &'static [(u32, u32)] = Box::leak(
        (1..=20u32)
            .map(|i| (i, i + 1))
            .collect::<Vec<_>>()
            .into_boxed_slice(),
    );
    assert_eq!(owner(1, &[9], parents(chain)), Some(0));
    assert_eq!(owner(1, &[15], parents(chain)), None);
}

#[test]
fn a_parent_that_cannot_be_read_ends_the_walk() {
    assert_eq!(owner(0x30, &[0x10], |_| None), None);
}
