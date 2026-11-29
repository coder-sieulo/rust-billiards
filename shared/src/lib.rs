use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerProfile {
    pub id: String,
    pub name: String,
    pub avatar_url: Option<String>,
    pub instance_id: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Position {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Shot {
    pub angle: f32,
    pub power: f32,
    #[serde(default)]
    pub tip: TipOffset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Solids,
    Stripes,
}

impl Group {
    fn of(ball: u8) -> Option<Self> {
        match ball {
            1..=7 => Some(Self::Solids),
            9..=15 => Some(Self::Stripes),
            _ => None,
        }
    }

    fn other(self) -> Self {
        match self {
            Self::Solids => Self::Stripes,
            Self::Stripes => Self::Solids,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShotResult {
    Continue,
    Pass,
    BallInHand,
    ReRack,
    Winner(usize),
}

#[derive(Debug, Default)]
pub struct ShotFacts {
    pub first_contact: Option<u8>,
    pub pocketed: Vec<u8>,
    pub rails: u16,
}

pub struct Match {
    pub active: usize,
    pub groups: [Option<Group>; 2],
    pub breaking: bool,
    pocketed: u16,
}

impl Default for Match {
    fn default() -> Self {
        Self {
            active: 0,
            groups: [None, None],
            breaking: true,
            pocketed: 0,
        }
    }
}

impl Match {
    pub fn finish_shot(&mut self, facts: &ShotFacts) -> ShotResult {
        let group = self.groups[self.active];
        let on_eight = group.is_some_and(|group| {
            (1..=15)
                .filter(|&ball| Group::of(ball) == Some(group))
                .all(|ball| self.pocketed & (1 << ball) != 0)
        });
        let opponent = 1 - self.active;
        let scratch = facts.pocketed.contains(&0);
        let eight_pocketed = facts.pocketed.contains(&8);
        let object_pocketed = facts.pocketed.iter().any(|&ball| ball > 0);
        for &ball in &facts.pocketed {
            self.pocketed |= 1 << ball;
        }

        if self.breaking {
            if eight_pocketed {
                *self = Self {
                    active: self.active,
                    ..Self::default()
                };
                return ShotResult::ReRack;
            }
            self.breaking = false;
            if scratch
                || facts.first_contact.is_none()
                || (!object_pocketed && (facts.rails & !1).count_ones() < 4)
            {
                self.active = opponent;
                return ShotResult::BallInHand;
            }
            if object_pocketed {
                return ShotResult::Continue;
            }
            self.active = opponent;
            return ShotResult::Pass;
        }

        let legal_contact = match (on_eight, group, facts.first_contact) {
            (true, _, Some(8)) => true,
            (false, Some(group), Some(ball)) => Group::of(ball) == Some(group),
            (false, None, Some(ball)) => Group::of(ball).is_some(),
            _ => false,
        };
        let foul = scratch || !legal_contact || (!object_pocketed && facts.rails == 0);
        if eight_pocketed {
            return ShotResult::Winner(if on_eight && !foul {
                self.active
            } else {
                opponent
            });
        }
        if foul {
            self.active = opponent;
            return ShotResult::BallInHand;
        }

        let solids = facts
            .pocketed
            .iter()
            .any(|&ball| Group::of(ball) == Some(Group::Solids));
        let stripes = facts
            .pocketed
            .iter()
            .any(|&ball| Group::of(ball) == Some(Group::Stripes));
        if group.is_none() && solids != stripes {
            let group = if solids {
                Group::Solids
            } else {
                Group::Stripes
            };
            self.groups[self.active] = Some(group);
            self.groups[opponent] = Some(group.other());
        }
        let keep_turn = match group {
            Some(Group::Solids) => solids,
            Some(Group::Stripes) => stripes,
            None => solids || stripes,
        };
        if keep_turn {
            ShotResult::Continue
        } else {
            self.active = opponent;
            ShotResult::Pass
        }
    }
}

pub const WIDTH: f32 = 800.0;
pub const HEIGHT: f32 = 400.0;
pub const RADIUS: f32 = 12.0;

pub const PHYSICS_HZ: u32 = 120;
pub const MAX_SPEED: f32 = 1850.0;
pub const BREAK_SPEED: f32 = 2850.0;
pub const STOP_SPEED: f32 = 3.0;
pub const STOP_TICKS: u8 = 10;
pub const BALL_MASS: f32 = 0.17;
pub const BALL_RESTITUTION: f32 = 0.96;
pub const BALL_FRICTION: f32 = 0.035;
pub const RAIL_RESTITUTION: f32 = 0.82;
pub const RAIL_FRICTION: f32 = 0.14;
pub const RAIL_NOSE_RADIUS: f32 = 3.0;
pub const FRAME_MARGIN: f32 = 47.0;

mod motion;
pub use motion::{ClothMotion, TipOffset};

pub fn rack() -> [(u8, Position); 16] {
    let order = [1, 10, 3, 11, 8, 5, 6, 12, 4, 13, 7, 14, 2, 15, 9];
    let mut balls = [(0, Position { x: -215.0, y: 0.0 }); 16];
    let spacing = RADIUS * 2.03;
    let mut index = 0;
    for depth in 0..5 {
        for row in 0..=depth {
            balls[index + 1] = (
                order[index],
                Position {
                    x: WIDTH / 4. + depth as f32 * spacing * 0.866,
                    y: (row as f32 - depth as f32 / 2.0) * spacing,
                },
            );
            index += 1;
        }
    }
    balls
}

#[derive(Debug, Clone, Copy)]
pub struct PocketSpec {
    pub center: Position,
    pub mouth_radius: f32,
    pub capture_radius: f32,
}

impl PocketSpec {
    pub fn sensor_radius(self) -> f32 {
        self.capture_radius - RADIUS
    }
}

pub fn pocket_specs() -> [PocketSpec; 6] {
    let corner = |x: f32, y: f32| PocketSpec {
        center: Position {
            x: x * (WIDTH / 2. + 8.),
            y: y * (HEIGHT / 2. + 8.),
        },
        mouth_radius: 32.,
        capture_radius: 24.,
    };
    let side = |y: f32| PocketSpec {
        center: Position {
            x: 0.,
            y: y * (HEIGHT / 2. + 12.),
        },
        mouth_radius: 31.,
        capture_radius: 23.,
    };
    [
        corner(-1., -1.),
        side(-1.),
        corner(1., -1.),
        corner(-1., 1.),
        side(1.),
        corner(1., 1.),
    ]
}

pub fn rails() -> impl Iterator<Item = (Position, Position)> {
    let half_width = WIDTH / 2.;
    let half_height = HEIGHT / 2.;
    let corner_gap = 27.;
    let side_gap = 35.;
    let end = half_width - corner_gap;
    let mid = (end + side_gap) / 2.;
    let half_length = (end - side_gap) / 2.;
    [-1., 1.].into_iter().flat_map(move |sign| {
        [
            (
                Position {
                    x: sign * (half_width + 6.),
                    y: 0.,
                },
                Position {
                    x: 6.,
                    y: half_height - corner_gap,
                },
            ),
            (
                Position {
                    x: -mid,
                    y: sign * (half_height + 6.),
                },
                Position {
                    x: half_length,
                    y: 6.,
                },
            ),
            (
                Position {
                    x: mid,
                    y: sign * (half_height + 6.),
                },
                Position {
                    x: half_length,
                    y: 6.,
                },
            ),
        ]
    })
}

pub fn pocket_backstops() -> impl Iterator<Item = (Position, Position)> {
    let x = WIDTH / 2. + 41.;
    let y = HEIGHT / 2. + 41.;
    [-1., 1.].into_iter().flat_map(move |sign| {
        [
            (
                Position { x: sign * x, y: 0. },
                Position { x: 6., y: y + 6. },
            ),
            (
                Position { x: 0., y: sign * y },
                Position { x: x + 6., y: 6. },
            ),
        ]
    })
}

pub fn valid_placement(position: Position, balls: impl Iterator<Item = Position>) -> bool {
    let distance_squared =
        |other: Position| (position.x - other.x).powi(2) + (position.y - other.y).powi(2);
    position.x.is_finite()
        && position.y.is_finite()
        && position.x.abs() <= WIDTH / 2.0 - RADIUS
        && position.y.abs() <= HEIGHT / 2.0 - RADIUS
        && !balls
            .into_iter()
            .any(|ball| distance_squared(ball) <= (RADIUS * 2.0).powi(2))
        && !pocket_specs()
            .iter()
            .any(|pocket| distance_squared(pocket.center) < (pocket.mouth_radius + RADIUS).powi(2))
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RoomAction {
    Ready { ready: bool },
    Shoot { request: u64, shot: Shot },
    Place { request: u64, position: Position },
    Restart { request: u64 },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Waiting,
    Aiming,
    Simulating,
    BallInHand,
    GameOver,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomState {
    pub sequence: u64,
    pub contacts: u64,
    pub active: usize,
    pub groups: [Option<Group>; 2],
    pub breaking: bool,
    pub phase: Phase,
    pub winner: Option<usize>,
    pub players: [Option<PlayerProfile>; 2],
    pub balls: [Option<Position>; 16],
    #[serde(default)]
    pub ball_motion: Option<[BallMotion; 16]>,
    #[serde(default)]
    pub pocket_locations: [Option<Position>; 16],
    #[serde(default)]
    pub pocketed_order: Vec<u8>,
    #[serde(default)]
    pub wins: [u32; 2],
    #[serde(default)]
    pub ready: [bool; 2],
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RoomMessage {
    Joined { seat: Option<usize> },
    Snapshot { state: Box<RoomState> },
    Rejected { request: u64, reason: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_table_assigns_groups_after_break_and_early_eight_loses() {
        let mut game = Match::default();
        assert_eq!(
            game.finish_shot(&ShotFacts {
                first_contact: Some(1),
                pocketed: vec![1],
                rails: 0
            }),
            ShotResult::Continue
        );
        assert_eq!(game.groups, [None, None]);
        assert_eq!(
            game.finish_shot(&ShotFacts {
                first_contact: Some(9),
                pocketed: vec![9],
                rails: 0
            }),
            ShotResult::Continue
        );
        assert_eq!(game.groups, [Some(Group::Stripes), Some(Group::Solids)]);
        assert_eq!(
            game.finish_shot(&ShotFacts {
                first_contact: Some(10),
                pocketed: vec![8],
                rails: 0
            }),
            ShotResult::Winner(1)
        );
    }

    #[test]
    fn mixed_groups_and_fouls_leave_the_table_open() {
        let mut game = Match {
            breaking: false,
            ..Match::default()
        };
        assert_eq!(
            game.finish_shot(&ShotFacts {
                first_contact: Some(1),
                pocketed: vec![1, 9],
                rails: 0,
            }),
            ShotResult::Continue
        );
        assert_eq!(game.groups, [None, None]);

        assert_eq!(
            game.finish_shot(&ShotFacts {
                first_contact: Some(2),
                pocketed: vec![0, 2],
                rails: 0,
            }),
            ShotResult::BallInHand
        );
        assert_eq!(game.groups, [None, None]);
        assert_eq!(game.active, 1);

        assert_eq!(
            game.finish_shot(&ShotFacts {
                first_contact: Some(3),
                pocketed: vec![10],
                rails: 0,
            }),
            ShotResult::Continue
        );
        assert_eq!(game.groups, [Some(Group::Solids), Some(Group::Stripes)]);
    }

    #[test]
    fn scratch_awards_ball_in_hand_and_legal_eight_wins() {
        let mut game = Match {
            breaking: false,
            ..Match::default()
        };
        assert_eq!(
            game.finish_shot(&ShotFacts {
                first_contact: Some(1),
                pocketed: vec![0],
                rails: 2
            }),
            ShotResult::BallInHand
        );
        assert_eq!(game.active, 1);
        assert_eq!(
            game.finish_shot(&ShotFacts {
                first_contact: Some(1),
                pocketed: (1..=7).collect(),
                rails: 0
            }),
            ShotResult::Continue
        );
        assert_eq!(
            game.finish_shot(&ShotFacts {
                first_contact: Some(8),
                pocketed: vec![8],
                rails: 0
            }),
            ShotResult::Winner(1)
        );
    }
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
pub struct BallMotion {
    pub rolling: [f32; 2],
    pub side_spin: f32,
}
