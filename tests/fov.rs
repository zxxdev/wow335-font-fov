//! The camera's field of view (src/fov.rs): what is written, and what is
//! given back when the setting goes to 0.

use crate::fov::{Fov, MAX_DEG, MIN_DEG, target};

const CAM: u32 = 0x1234_5000;
/// 90 degrees, as a client might hold it.
const CLIENT: f32 = std::f32::consts::FRAC_PI_2;

fn deg(r: f32) -> f32 {
    r.to_degrees()
}

#[test]
fn zero_negative_and_nan_leave_the_client_alone() {
    assert_eq!(target(0.0), None);
    assert_eq!(target(-30.0), None);
    assert_eq!(target(f32::NAN), None);
}

#[test]
fn a_setting_is_clamped_to_the_range_in_radians() {
    assert_eq!(target(90.0), Some(90f32.to_radians()));
    assert_eq!(target(1.0), Some(MIN_DEG.to_radians()));
    assert_eq!(target(400.0), Some(MAX_DEG.to_radians()));
    assert_eq!(target(f32::INFINITY), Some(MAX_DEG.to_radians()));
}

#[test]
fn off_from_the_start_never_writes() {
    let mut f = Fov::new();
    for _ in 0..3 {
        assert_eq!(f.step(CAM, CLIENT, 0.0), None);
    }
    assert!(!f.holds_ours());
}

#[test]
fn on_writes_once_then_holds() {
    let mut f = Fov::new();
    let want = 110f32.to_radians();
    assert_eq!(f.step(CAM, CLIENT, 110.0), Some(want));
    // The camera now holds ours: nothing more to write.
    assert_eq!(f.step(CAM, want, 110.0), None);
    assert_eq!(f.step(CAM, want, 110.0), None);
    assert_eq!(f.original(), CLIENT);
}

#[test]
fn already_holding_the_value_needs_no_write() {
    let mut f = Fov::new();
    let want = 90f32.to_radians();
    assert_eq!(f.step(CAM, want, 90.0), None);
}

#[test]
fn going_to_zero_gives_back_the_clients_value() {
    let mut f = Fov::new();
    let want = 100f32.to_radians();
    f.step(CAM, CLIENT, 100.0);
    assert_eq!(f.step(CAM, want, 0.0), Some(CLIENT));
    // Given back once; after that, off again.
    assert_eq!(f.step(CAM, CLIENT, 0.0), None);
    assert!(!f.holds_ours());
}

#[test]
fn a_change_of_setting_writes_the_new_value() {
    let mut f = Fov::new();
    f.step(CAM, CLIENT, 100.0);
    let got = f.step(CAM, 100f32.to_radians(), 120.0).map(deg);
    assert!((got.unwrap() - 120.0).abs() < 1e-3);
    // The client's own is still the one to give back.
    assert_eq!(f.original(), CLIENT);
}

#[test]
fn a_value_put_there_by_someone_else_is_overwritten_but_kept() {
    let mut f = Fov::new();
    let want = 100f32.to_radians();
    f.step(CAM, CLIENT, 100.0);
    // The client (or another tool) sets 1.2 rad: ours goes back on, and
    // 1.2 becomes what is given back at 0.
    assert_eq!(f.step(CAM, 1.2, 100.0), Some(want));
    assert_eq!(f.step(CAM, want, 0.0), Some(1.2));
}

#[test]
fn off_never_overwrites_a_value_that_is_not_ours() {
    let mut f = Fov::new();
    f.step(CAM, CLIENT, 100.0);
    // Someone else wrote 1.2 since: turning off leaves it there.
    assert_eq!(f.step(CAM, 1.2, 0.0), None);
}

#[test]
fn a_new_camera_starts_from_its_own_value() {
    let mut f = Fov::new();
    let want = 100f32.to_radians();
    f.step(CAM, CLIENT, 100.0);
    // A loading screen: a camera at another address, with 1.4 rad.
    assert_eq!(f.step(CAM + 0x100, 1.4, 100.0), Some(want));
    assert_eq!(f.original(), 1.4);
    assert_eq!(f.step(CAM + 0x100, want, 0.0), Some(1.4));
}

#[test]
fn a_new_camera_holding_ours_keeps_the_clients_original() {
    let mut f = Fov::new();
    let want = 100f32.to_radians();
    f.step(CAM, CLIENT, 100.0);
    // The client made the new camera from the old one, ours and all.
    assert_eq!(f.step(CAM + 0x100, want, 100.0), None);
    assert_eq!(f.original(), CLIENT);
    assert_eq!(f.step(CAM + 0x100, want, 0.0), Some(CLIENT));
}

#[test]
fn no_camera_for_a_while_keeps_what_to_give_back() {
    let mut f = Fov::new();
    let want = 100f32.to_radians();
    f.step(CAM, CLIENT, 100.0);
    assert_eq!(f.step(0, 0.0, 100.0), None);
    assert_eq!(f.camera(), 0);
    // It comes back holding ours: at 0 the client's own goes back.
    assert_eq!(f.step(CAM, want, 0.0), Some(CLIENT));
}

#[test]
fn no_camera_then_one_with_its_own_value_writes_nothing_at_zero() {
    let mut f = Fov::new();
    f.step(CAM, CLIENT, 100.0);
    f.step(0, 0.0, 100.0);
    // A camera with the client's value and the setting off: leave it.
    assert_eq!(f.step(CAM, 1.4, 0.0), None);
    assert!(!f.holds_ours());
}

#[test]
fn nothing_is_read_while_off_and_nothing_of_ours_is_out() {
    let mut f = Fov::new();
    assert!(!f.needs_read(0.0));
    assert!(f.needs_read(100.0));
    f.step(CAM, CLIENT, 100.0);
    // Off, but ours is still in the camera: it has to be read to give
    // the client's back.
    assert!(f.needs_read(0.0));
    f.step(CAM, 100f32.to_radians(), 0.0);
    assert!(!f.needs_read(0.0));
}

#[test]
fn a_failed_write_undone_is_asked_for_again() {
    let mut f = Fov::new();
    let want = 100f32.to_radians();
    f.step(CAM, CLIENT, 100.0);
    // Giving back fails: the state from before the step is put back
    // (camera.rs), so the next frame asks for the same write.
    let before = f.clone();
    assert_eq!(f.step(CAM, want, 0.0), Some(CLIENT));
    f = before;
    assert!(f.needs_read(0.0));
    assert_eq!(f.step(CAM, want, 0.0), Some(CLIENT));
}
