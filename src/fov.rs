//! The camera's field of view from the ini: what to write into the
//! camera, given what it holds now. No Win32 here, so the host's tests
//! take it by #[path] (tests/fov.rs); camera.rs reads and writes.
//!
//! The client keeps the field of view in radians and draws with that plus
//! an offset of its own, the sum limited to 3.124 (about 179 degrees).
//! The ini gives degrees: 0 (or nothing) leaves the camera alone.

/// The narrowest and widest the ini may ask for, in degrees. Past 175 the
/// client's own limit cuts in once its offset is added.
pub const MIN_DEG: f32 = 20.0;
pub const MAX_DEG: f32 = 175.0;

/// The radians to hold for a setting in degrees, or None for "leave the
/// client's own" (0, negative, NaN). Outside the range it is clamped.
pub fn target(setting_deg: f32) -> Option<f32> {
    if setting_deg.is_nan() || setting_deg <= 0.0 {
        return None;
    }
    Some(setting_deg.clamp(MIN_DEG, MAX_DEG).to_radians())
}

/// What is known about the camera between frames.
#[derive(Debug, Default)]
pub struct Fov {
    /// The camera's address when last seen; 0 for none.
    camera: u32,
    /// The client's own field of view for that camera, before ours.
    original: f32,
    /// What we last wrote into that camera, if we did.
    ours: Option<f32>,
}

impl Fov {
    pub const fn new() -> Fov {
        Fov {
            camera: 0,
            original: 0.0,
            ours: None,
        }
    }

    /// One frame: the camera's address (0 if there is none now), the field
    /// of view it holds, and the setting in degrees. Some(radians) is what
    /// to write into the camera; None, leave it.
    ///
    /// A camera the client makes anew (a loading screen) starts from the
    /// client's own value again, and that is what goes back when the
    /// setting goes to 0. A value that is neither ours nor the one we found
    /// was put there by someone else (the client, another tool): it becomes
    /// the one to restore, and is never overwritten on the way out.
    pub fn step(&mut self, camera: u32, held: f32, setting_deg: f32) -> Option<f32> {
        if camera == 0 {
            *self = Fov::new();
            return None;
        }
        if camera != self.camera {
            *self = Fov {
                camera,
                original: held,
                ours: None,
            };
        }
        let is_ours = self.ours.is_some_and(|w| w.to_bits() == held.to_bits());
        match target(setting_deg) {
            Some(want) => {
                if !is_ours {
                    self.original = held;
                }
                self.ours = Some(want);
                (held.to_bits() != want.to_bits()).then_some(want)
            }
            None => {
                let back = is_ours.then_some(self.original);
                self.ours = None;
                back
            }
        }
    }

    /// The client's own field of view for the camera last seen.
    pub fn original(&self) -> f32 {
        self.original
    }

    /// Whether the camera last seen may still hold a value of ours.
    pub fn holds_ours(&self) -> bool {
        self.ours.is_some()
    }
}
