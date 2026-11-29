use serde::{Deserialize, Serialize};

use crate::{BREAK_SPEED, MAX_SPEED, RADIUS, Shot};

const GRAVITY: f32 = 9.81 * RADIUS / 0.028575;
const SLIDING: f32 = 0.20 * GRAVITY;
const ROLLING: f32 = 0.014 * GRAVITY;
const INVERSE_INERTIA_RATIO: f32 = 2.5;
const SIDE_SPIN_DECAY: f32 = 16.0;

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
pub struct TipOffset {
    pub side: f32,
    pub top: f32,
}

impl TipOffset {
    pub const LIMIT: f32 = 0.82;

    pub fn valid(self) -> bool {
        self.side.is_finite()
            && self.top.is_finite()
            && self.side.hypot(self.top) <= Self::LIMIT + 0.0001
    }

    pub fn clamped(self) -> Self {
        if !self.side.is_finite() || !self.top.is_finite() {
            return Self::default();
        }
        let scale = (Self::LIMIT / self.side.hypot(self.top)).min(1.);
        Self {
            side: self.side * scale,
            top: self.top * scale,
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct ClothMotion {
    // Surface speed from spin about the two horizontal axes.
    rolling: [f32; 2],
}

impl ClothMotion {
    pub fn strike(shot: Shot, breaking: bool) -> (Self, [f32; 2], f32) {
        let (sin, cos) = shot.angle.sin_cos();
        let speed = shot.power.powf(1.18) * if breaking { BREAK_SPEED } else { MAX_SPEED };
        let velocity = [cos * speed, sin * speed];
        let tip = shot.tip.clamped();
        let spin = INVERSE_INERTIA_RATIO * tip.top;
        (
            Self {
                rolling: velocity.map(|axis| axis * spin),
            },
            velocity,
            INVERSE_INERTIA_RATIO * tip.side * speed / RADIUS,
        )
    }

    pub fn advance(&mut self, mut velocity: [f32; 2], side_spin: f32, dt: f32) -> ([f32; 2], f32) {
        let slip = [velocity[0] - self.rolling[0], velocity[1] - self.rolling[1]];
        let slip_speed = slip[0].hypot(slip[1]);
        if slip_speed > 0.5 {
            // One cloth impulse changes both linear speed and the spin that drives rolling.
            let impulse = (SLIDING * dt).min(slip_speed / (1. + INVERSE_INERTIA_RATIO));
            for axis in 0..2 {
                let change = impulse * slip[axis] / slip_speed;
                velocity[axis] -= change;
                self.rolling[axis] += INVERSE_INERTIA_RATIO * change;
            }
        } else {
            let speed = velocity[0].hypot(velocity[1]);
            if speed > 0. {
                let next = (speed - (ROLLING + 0.085 * speed) * dt).max(0.);
                velocity = velocity.map(|axis| axis * next / speed);
            }
            self.rolling = velocity;
        }
        let spin_loss = (SIDE_SPIN_DECAY + 0.35 * side_spin.abs()) * dt;
        let side_spin = side_spin.signum() * (side_spin.abs() - spin_loss).max(0.);
        (velocity, side_spin)
    }

    pub fn rolling_speed(self) -> [f32; 2] {
        self.rolling
    }

    pub fn is_moving(self, velocity: [f32; 2], side_spin: f32) -> bool {
        velocity[0].hypot(velocity[1]) > crate::STOP_SPEED
            || self.rolling[0].hypot(self.rolling[1]) > 5.
            || side_spin.abs() > 0.75
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_strike_slides_then_rolls_and_stops() {
        let (mut motion, mut velocity, mut spin) = ClothMotion::strike(
            Shot {
                angle: 0.,
                power: 0.5,
                tip: TipOffset::default(),
            },
            false,
        );
        let start_speed = velocity[0];
        for _ in 0..45 {
            (velocity, spin) = motion.advance(velocity, spin, 1. / 120.);
        }
        assert!(velocity[0] < start_speed);
        assert!((velocity[0] - motion.rolling[0]).abs() < 1.);
        for _ in 0..1200 {
            (velocity, spin) = motion.advance(velocity, spin, 1. / 120.);
        }
        assert!(!motion.is_moving(velocity, spin));
    }

    #[test]
    fn backspin_draws_the_cue_ball_after_a_square_contact() {
        let (mut motion, _, spin) = ClothMotion::strike(
            Shot {
                angle: 0.,
                power: 0.5,
                tip: TipOffset {
                    side: 0.,
                    top: -0.65,
                },
            },
            false,
        );
        let (velocity, _) = motion.advance([0., 0.], spin, 1. / 120.);
        assert!(velocity[0] < 0.);
    }
}
