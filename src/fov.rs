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

/// What is known about the camera between frames. A copy taken before a
/// step is how a write that failed is undone (camera.rs): the next frame
/// then asks for the same write again.
#[derive(Debug, Clone, Default)]
pub struct Fov {
    /// The camera's address when last seen; 0 for none.
    camera: u32,
    /// The client's own field of view, before ours.
    original: f32,
    /// What we last wrote, if it may still be in a camera.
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

    /// Whether the camera has to be read at all this frame: only while the
    /// setting is on, or a value of ours may still have to be given back.
    /// Off from the start, nothing of the client's is ever read.
    pub fn needs_read(&self, setting_deg: f32) -> bool {
        target(setting_deg).is_some() || self.ours.is_some()
    }

    /// One frame: the camera's address (0 if there is none now), the field
    /// of view it holds, and the setting in degrees. Some(radians) is what
    /// to write into the camera; None, leave it.
    ///
    /// A camera the client makes anew (a loading screen) holding the
    /// client's own value starts from that; one holding ours (copied over
    /// from the old camera) keeps the original we had. That original goes
    /// back when the setting goes to 0. A value that is neither ours nor
    /// the one we found was put there by someone else (the client, another
    /// tool): it becomes the one to give back, and is never overwritten on
    /// the way out.
    pub fn step(&mut self, camera: u32, held: f32, setting_deg: f32) -> Option<f32> {
        let holds = |ours: Option<f32>| ours.is_some_and(|w| w.to_bits() == held.to_bits());
        if camera == 0 {
            // Between cameras: what is ours and what to give back is kept
            // for the next one.
            self.camera = 0;
            return None;
        }
        if camera != self.camera {
            if !holds(self.ours) {
                self.original = held;
                self.ours = None;
            }
            self.camera = camera;
        }
        let is_ours = holds(self.ours);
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

    /// The camera last seen; 0 for none.
    pub fn camera(&self) -> u32 {
        self.camera
    }

    /// The client's own field of view, as last found.
    pub fn original(&self) -> f32 {
        self.original
    }

    /// Whether a value of ours may still be in a camera.
    pub fn holds_ours(&self) -> bool {
        self.ours.is_some()
    }
}
