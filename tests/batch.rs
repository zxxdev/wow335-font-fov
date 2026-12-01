//! Which model a draw belongs to (src/batch.rs): the context found on a
//! stack, and a model's parents followed up to the target.

use crate::batch::{CONTEXT_BELOW, RETURN, Seen, belongs, context};

const SP: u32 = 0x0019_f000;
const CTX: u32 = 0x1234_5670;

/// A stack of `len` words with 0x8203b0's frame at word `at`: the return
/// address there, the loop's ebp just below it, the context 0x18 below.
fn stack(len: usize, at: usize, saved_ebp: u32, ctx: u32) -> Vec<u32> {
    let mut w = vec![0xdead_beef; len];
    w[at] = RETURN;
    w[at - 1] = saved_ebp;
    w[at - (CONTEXT_BELOW / 4) as usize] = ctx;
    w
}

fn addr(i: usize) -> u32 {
    SP + 4 * i as u32
}

#[test]
fn the_context_sits_below_the_return_address() {
    let w = stack(64, 20, addr(40), CTX);
    assert_eq!(context(&w, SP), Some(CTX));
}

#[test]
fn no_return_address_no_context() {
    let w = vec![0u32; 64];
    assert_eq!(context(&w, SP), None);
}

#[test]
fn a_saved_ebp_that_does_not_point_up_the_stack_is_data() {
    // Below the slot, and past what was read: neither is the loop's frame.
    assert_eq!(context(&stack(64, 20, addr(10), CTX), SP), None);
    assert_eq!(context(&stack(64, 20, addr(80), CTX), SP), None);
}

#[test]
fn a_null_context_is_not_one() {
    assert_eq!(context(&stack(64, 20, addr(40), 0), SP), None);
}

#[test]
fn too_near_the_bottom_to_hold_a_context() {
    // The return address in the first words: no room below for the context.
    let mut w = vec![0u32; 64];
    w[3] = RETURN;
    w[2] = addr(40);
    assert_eq!(context(&w, SP), None);
}

#[test]
fn the_innermost_frame_wins_and_a_false_one_is_passed_over() {
    let mut w = stack(128, 90, addr(110), 0x2222_0000);
    // A nearer word equal to the return address, with nothing like a frame
    // under it, then a real nearer frame.
    w[15] = RETURN;
    w[14] = 7;
    w[40] = RETURN;
    w[39] = addr(60);
    w[40 - (CONTEXT_BELOW / 4) as usize] = CTX;
    assert_eq!(context(&w, SP), Some(CTX));
}

/// Parents as a list of (model, parent).
fn parents(list: &'static [(u32, u32)]) -> impl Fn(u32) -> Option<u32> {
    move |m| list.iter().find(|(c, _)| *c == m).map(|(_, p)| *p)
}

#[test]
fn a_model_belongs_to_itself_and_to_what_it_hangs_from() {
    let p = parents(&[(0x30, 0x20), (0x20, 0x10), (0x10, 0)]);
    assert!(belongs(0x10, 0x10, &p));
    assert!(belongs(0x30, 0x10, &p));
    assert!(!belongs(0x10, 0x30, &p));
    assert!(!belongs(0x99, 0x10, &p));
}

#[test]
fn no_target_nothing_belongs() {
    let p = parents(&[]);
    assert!(!belongs(0x10, 0, &p));
}

#[test]
fn parents_are_followed_a_bounded_number_of_times() {
    // A loop of parents, and one too long a chain: neither hangs the probe.
    let looped = parents(&[(0x10, 0x20), (0x20, 0x10)]);
    assert!(!belongs(0x10, 0x30, &looped));
    let chain: &'static [(u32, u32)] = Box::leak(
        (1..=20u32)
            .map(|i| (i, i + 1))
            .collect::<Vec<_>>()
            .into_boxed_slice(),
    );
    assert!(belongs(1, 9, parents(chain)));
    assert!(!belongs(1, 15, parents(chain)));
}

#[test]
fn a_parent_that_cannot_be_read_ends_the_walk() {
    assert!(!belongs(0x30, 0x10, |_| None));
}

#[test]
fn draws_are_counted_by_model_and_by_target() {
    let mut s = Seen::default();
    s.draw();
    s.model_draw(0x10);
    s.model_draw(0x30);
    s.model_draw(0x10);
    s.model_draw(0x50);
    s.mismatch();
    assert_eq!(s.draws, 6);
    assert_eq!(s.in_batch, 4);
    assert_eq!(s.mismatched, 1);
    assert_eq!(s.models, vec![(0x10, 2), (0x30, 1), (0x50, 1)]);
    // 0x30 is a weapon hanging from 0x10.
    let p = parents(&[(0x30, 0x10), (0x10, 0), (0x50, 0)]);
    assert_eq!(s.draws_of(0x10, &p), 3);
    assert_eq!(s.draws_of(0x50, &p), 1);
    assert_eq!(s.draws_of(0, &p), 0);
}
