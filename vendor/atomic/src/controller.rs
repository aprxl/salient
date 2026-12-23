use std::ops::Index;

/// A controller profile lives in memory. The editor passes it to each play session.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControllerSettings {
    values: [f32; Setting::ALL.len()],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    WalkSpeed,
    SprintSpeed,
    CrouchSpeed,
    Acceleration,
    Braking,
    SprintRamp,
    CrouchTime,
    JumpHeight,
    Gravity,
    AirControl,
    LeanAngle,
    LeanReach,
    LeanTime,
    BobStrength,
    BobCadence,
    Sensitivity,
}

#[derive(Clone, Copy, Debug)]
pub struct Range {
    pub min: f32,
    pub max: f32,
    pub step: f32,
}

impl Setting {
    pub const ALL: [Self; 16] = [
        Self::WalkSpeed,
        Self::SprintSpeed,
        Self::CrouchSpeed,
        Self::Acceleration,
        Self::Braking,
        Self::SprintRamp,
        Self::CrouchTime,
        Self::JumpHeight,
        Self::Gravity,
        Self::AirControl,
        Self::LeanAngle,
        Self::LeanReach,
        Self::LeanTime,
        Self::BobStrength,
        Self::BobCadence,
        Self::Sensitivity,
    ];

    fn spec(self) -> (f32, Range) {
        use Setting::*;
        // Default, minimum, maximum and wheel increment in the displayed units.
        let (default, min, max, step) = match self {
            WalkSpeed => (3.1, 0.1, 10., 0.05),
            SprintSpeed => (5.4, 0.1, 15., 0.05),
            CrouchSpeed => (1.55, 0.1, 8., 0.05),
            Acceleration => (26., 0.5, 60., 0.5),
            Braking => (34., 0.5, 60., 0.5),
            SprintRamp => (0.5, 0.05, 2., 0.01),
            CrouchTime => (0.25, 0.05, 1., 0.01),
            JumpHeight => (0.75, 0., 2., 0.01),
            Gravity => (16., 2., 40., 0.5),
            AirControl => (2.5, 0., 30., 0.5),
            LeanAngle => (10., 0., 45., 1.),
            LeanReach => (0.15, 0., 0.6, 0.01),
            LeanTime => (0.30, 0.03, 0.8, 0.01),
            BobStrength => (130., 0., 250., 1.),
            BobCadence => (100., 25., 250., 1.),
            Sensitivity => (100., 5., 300., 1.),
        };
        (default, Range { min, max, step })
    }
}

impl Default for ControllerSettings {
    fn default() -> Self {
        let mut values = [0.; Setting::ALL.len()];
        for key in Setting::ALL {
            values[key as usize] = key.spec().0;
        }
        Self { values }
    }
}
impl Index<Setting> for ControllerSettings {
    type Output = f32;
    fn index(&self, key: Setting) -> &f32 {
        &self.values[key as usize]
    }
}
impl ControllerSettings {
    pub fn range(&self, key: Setting) -> Range {
        use Setting::*;
        let mut r = key.spec().1;
        match key {
            WalkSpeed => {
                r.min = self[CrouchSpeed];
                r.max = r.max.min(self[SprintSpeed]);
            }
            SprintSpeed => r.min = self[WalkSpeed],
            CrouchSpeed => r.max = r.max.min(self[WalkSpeed]),
            _ => {}
        }
        r
    }

    pub fn set(&mut self, key: Setting, value: f32) -> Result<(), String> {
        let r = self.range(key);
        if !(r.min..=r.max).contains(&value) {
            return Err(format!("Enter a value from {} to {}", r.min, r.max));
        }
        self.values[key as usize] = value;
        Ok(())
    }
}
