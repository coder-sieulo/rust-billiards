use std::sync::mpsc::{Receiver, channel};

use rapier2d::prelude::*;
use shared::{
    BALL_FRICTION, BALL_MASS, BALL_RESTITUTION, BallMotion, ClothMotion, HEIGHT, Match, PHYSICS_HZ,
    Phase, Position, RADIUS, RAIL_FRICTION, RAIL_NOSE_RADIUS, RAIL_RESTITUTION, STOP_TICKS, Shot,
    ShotFacts, ShotResult, WIDTH,
};

const SCALE: f32 = 100.0;
const RAIL: u128 = 16;
const POCKET: u128 = 17;

pub struct Table {
    pipeline: PhysicsPipeline,
    parameters: IntegrationParameters,
    islands: IslandManager,
    broad: BroadPhaseBvh,
    narrow: NarrowPhase,
    bodies: RigidBodySet,
    colliders: ColliderSet,
    impulses: ImpulseJointSet,
    joints: MultibodyJointSet,
    ccd: CCDSolver,
    events: ChannelEventCollector,
    collisions: Receiver<CollisionEvent>,
    balls: [Option<RigidBodyHandle>; 16],
    cloth: [ClothMotion; 16],
    facts: ShotFacts,
    still: u8,
    pub game: Match,
    pub pocket_locations: [Option<Position>; 16],
    pub pocketed_order: Vec<u8>,
    pub contacts: u64,
    pub phase: Phase,
    pub winner: Option<usize>,
}

impl Table {
    pub fn new() -> Self {
        let (collision_tx, collisions) = channel();
        let (force_tx, _) = channel();
        let mut table = Self {
            pipeline: PhysicsPipeline::new(),
            parameters: IntegrationParameters {
                dt: 1.0 / PHYSICS_HZ as f32,
                ..Default::default()
            },
            islands: IslandManager::new(),
            broad: BroadPhaseBvh::new(),
            narrow: NarrowPhase::new(),
            bodies: RigidBodySet::new(),
            colliders: ColliderSet::new(),
            impulses: ImpulseJointSet::new(),
            joints: MultibodyJointSet::new(),
            ccd: CCDSolver::new(),
            events: ChannelEventCollector::new(collision_tx, force_tx),
            collisions,
            balls: [None; 16],
            cloth: [ClothMotion::default(); 16],
            facts: ShotFacts::default(),
            still: 0,
            game: Match::default(),
            pocket_locations: [None; 16],
            pocketed_order: Vec::new(),
            contacts: 0,
            phase: Phase::Waiting,
            winner: None,
        };
        for (center, half) in shared::rails() {
            table.colliders.insert(
                ColliderBuilder::round_cuboid(
                    (half.x - RAIL_NOSE_RADIUS) / SCALE,
                    (half.y - RAIL_NOSE_RADIUS) / SCALE,
                    RAIL_NOSE_RADIUS / SCALE,
                )
                .translation(vector![center.x / SCALE, center.y / SCALE])
                .restitution(RAIL_RESTITUTION)
                .friction(RAIL_FRICTION)
                .friction_combine_rule(CoefficientCombineRule::Max)
                .user_data(RAIL),
            );
        }
        for (center, half) in shared::pocket_backstops() {
            table.colliders.insert(
                ColliderBuilder::cuboid(half.x / SCALE, half.y / SCALE)
                    .translation(vector![center.x / SCALE, center.y / SCALE])
                    .restitution(0.35)
                    .user_data(RAIL),
            );
        }
        for (index, pocket) in shared::pocket_specs().into_iter().enumerate() {
            let center = pocket.center;
            table.colliders.insert(
                ColliderBuilder::ball(pocket.sensor_radius() / SCALE)
                    .translation(vector![center.x / SCALE, center.y / SCALE])
                    .sensor(true)
                    .user_data(POCKET + index as u128),
            );
        }
        table.rack();
        table
    }

    fn rack(&mut self) {
        self.pocketed_order.clear();
        for number in 0..16 {
            self.remove(number);
        }
        for (number, position) in shared::rack() {
            self.spawn(usize::from(number), position);
        }
    }

    fn spawn(&mut self, number: usize, position: Position) {
        let handle = self.bodies.insert(
            RigidBodyBuilder::dynamic()
                .translation(vector![position.x / SCALE, position.y / SCALE])
                .can_sleep(false)
                .ccd_enabled(true),
        );
        self.colliders.insert_with_parent(
            ColliderBuilder::ball(RADIUS / SCALE)
                .mass(BALL_MASS)
                .friction(BALL_FRICTION)
                .restitution(BALL_RESTITUTION)
                .restitution_combine_rule(CoefficientCombineRule::Min)
                .active_events(ActiveEvents::COLLISION_EVENTS)
                .user_data(number as u128),
            handle,
            &mut self.bodies,
        );
        self.balls[number] = Some(handle);
        self.pocket_locations[number] = None;
        self.cloth[number] = ClothMotion::default();
    }

    fn remove(&mut self, number: usize) {
        if let Some(handle) = self.balls[number].take() {
            self.bodies.remove(
                handle,
                &mut self.islands,
                &mut self.colliders,
                &mut self.impulses,
                &mut self.joints,
                true,
            );
        }
    }

    pub fn positions(&self) -> [Option<Position>; 16] {
        self.balls.map(|handle| {
            let center = self.bodies.get(handle?)?.translation();
            Some(Position {
                x: center.x * SCALE,
                y: center.y * SCALE,
            })
        })
    }

    pub fn ball_motion(&self) -> [BallMotion; 16] {
        std::array::from_fn(|number| {
            self.balls[number].map_or_else(BallMotion::default, |handle| BallMotion {
                rolling: self.cloth[number].rolling_speed(),
                side_spin: self.bodies[handle].angvel(),
            })
        })
    }

    pub fn shoot(&mut self, shot: Shot) -> bool {
        if self.phase != Phase::Aiming
            || !shot.angle.is_finite()
            || !(0.05..=1.0).contains(&shot.power)
            || !shot.tip.valid()
        {
            return false;
        }
        let Some(cue) = self.balls[0] else {
            return false;
        };
        let (motion, [x, y], spin) = ClothMotion::strike(shot, self.game.breaking);
        self.cloth[0] = motion;
        self.bodies[cue].set_linvel(vector![x / SCALE, y / SCALE], true);
        self.bodies[cue].set_angvel(spin, true);
        self.still = 0;
        self.phase = Phase::Simulating;
        true
    }

    pub fn place(&mut self, position: Position) -> bool {
        if self.phase != Phase::BallInHand
            || !shared::valid_placement(position, self.positions().into_iter().flatten())
        {
            return false;
        }
        self.spawn(0, position);
        self.phase = Phase::Aiming;
        true
    }

    pub fn step(&mut self) {
        if self.phase != Phase::Simulating {
            return;
        }
        for (number, handle) in self.balls.iter().enumerate() {
            if let Some(handle) = handle {
                let body = &mut self.bodies[*handle];
                let velocity = body.linvel() * SCALE;
                let ([x, y], spin) = self.cloth[number].advance(
                    [velocity.x, velocity.y],
                    body.angvel(),
                    self.parameters.dt,
                );
                body.set_linvel(vector![x / SCALE, y / SCALE], true);
                body.set_angvel(spin, true);
            }
        }
        self.pipeline.step(
            &Vector::zeros(),
            &self.parameters,
            &mut self.islands,
            &mut self.broad,
            &mut self.narrow,
            &mut self.bodies,
            &mut self.colliders,
            &mut self.impulses,
            &mut self.joints,
            &mut self.ccd,
            &(),
            &self.events,
        );
        while let Ok(event) = self.collisions.try_recv() {
            let CollisionEvent::Started(a, b, _) = event else {
                continue;
            };
            let (Some(a), Some(b)) = (self.colliders.get(a), self.colliders.get(b)) else {
                continue;
            };
            let (ball, other) = if a.user_data < b.user_data {
                (a, b)
            } else {
                (b, a)
            };
            match (ball.user_data, other.user_data) {
                (0, 1..=15) => {
                    self.facts
                        .first_contact
                        .get_or_insert(other.user_data as u8);
                    self.contacts += 1;
                }
                (1..=15, 1..=15) => self.contacts += 1,
                (0..=15, RAIL) if self.facts.first_contact.is_some() => {
                    self.facts.rails |= 1 << ball.user_data
                }
                (0..=15, kind) if (POCKET..POCKET + 6).contains(&kind) => {
                    let center = shared::pocket_specs()[(kind - POCKET) as usize].center;
                    self.pocket(ball.user_data as usize, Some(center));
                }
                _ => {}
            }
        }
        // Recover from floating-point or CCD overshoot without awarding a pocket.
        for (number, handle) in self.balls.iter().enumerate() {
            let Some(handle) = handle else {
                continue;
            };
            let body = &mut self.bodies[*handle];
            let position = *body.translation() * SCALE;
            if position.x.abs() > WIDTH / 2. + 53. || position.y.abs() > HEIGHT / 2. + 53. {
                body.set_translation(
                    vector![
                        position.x.clamp(-WIDTH / 2. + RADIUS, WIDTH / 2. - RADIUS) / SCALE,
                        position
                            .y
                            .clamp(-HEIGHT / 2. + RADIUS, HEIGHT / 2. - RADIUS)
                            / SCALE,
                    ],
                    true,
                );
                body.set_linvel(Vector::zeros(), true);
                body.set_angvel(0., true);
                self.cloth[number] = ClothMotion::default();
            }
        }
        if self.balls.iter().enumerate().any(|(number, handle)| {
            handle.is_some_and(|handle| {
                let body = &self.bodies[handle];
                let velocity = body.linvel() * SCALE;
                self.cloth[number].is_moving([velocity.x, velocity.y], body.angvel())
            })
        }) {
            self.still = 0;
            return;
        }
        self.still += 1;
        if self.still < STOP_TICKS {
            return;
        }
        for &handle in self.balls.iter().flatten() {
            self.bodies[handle].set_linvel(Vector::zeros(), true);
            self.bodies[handle].set_angvel(0., true);
        }
        self.cloth.fill(ClothMotion::default());
        let facts = std::mem::take(&mut self.facts);
        self.phase = match self.game.finish_shot(&facts) {
            ShotResult::Pass | ShotResult::Continue => Phase::Aiming,
            ShotResult::BallInHand => {
                self.remove(0);
                Phase::BallInHand
            }
            ShotResult::ReRack => {
                self.rack();
                Phase::Aiming
            }
            ShotResult::Winner(player) => {
                self.winner = Some(player);
                Phase::GameOver
            }
        };
    }

    fn pocket(&mut self, number: usize, location: Option<Position>) {
        if self.balls[number].is_some() {
            self.facts.pocketed.push(number as u8);
            self.pocket_locations[number] = location;
            if number != 0 {
                self.pocketed_order.push(number as u8);
            }
            self.remove(number);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authoritative_shot_moves_rack_and_settles() {
        let mut table = Table::new();
        assert!(!table.shoot(Shot {
            angle: 0.0,
            power: 1.0,
            tip: Default::default(),
        }));
        table.phase = Phase::Aiming;
        let original = table.positions()[1].unwrap().x;
        assert!(!table.shoot(Shot {
            angle: f32::NAN,
            power: 1.0,
            tip: Default::default(),
        }));
        assert!(table.shoot(Shot {
            angle: 0.0,
            power: 1.0,
            tip: Default::default(),
        }));
        assert!(!table.shoot(Shot {
            angle: 0.0,
            power: 1.0,
            tip: Default::default(),
        }));
        for _ in 0..PHYSICS_HZ * 12 {
            table.step();
        }
        assert_eq!(table.phase, Phase::Aiming);
        assert!(table.positions()[1].is_none_or(|ball| (ball.x - original).abs() > 1.0));
    }

    #[test]
    fn draw_reverses_the_cue_ball_after_object_ball_contact() {
        let mut table = Table::new();
        for number in 1..16 {
            table.remove(number);
        }
        table.spawn(1, Position { x: -141., y: 0. });
        table.game.breaking = false;
        table.phase = Phase::Aiming;
        assert!(table.shoot(Shot {
            angle: 0.,
            power: 0.55,
            tip: shared::TipOffset {
                side: 0.,
                top: -0.68
            },
        }));
        let cue = table.balls[0].unwrap();
        let mut reversed = false;
        for _ in 0..PHYSICS_HZ * 4 {
            table.step();
            if table.facts.first_contact == Some(1) && table.bodies[cue].linvel().x < -0.5 {
                reversed = true;
                break;
            }
        }
        assert!(reversed);
    }

    #[test]
    fn side_spin_deflects_from_the_cushion() {
        fn bounce(side: f32) -> f32 {
            let mut table = Table::new();
            for number in 1..16 {
                table.remove(number);
            }
            table.game.breaking = false;
            table.phase = Phase::Aiming;
            assert!(table.shoot(Shot {
                angle: 0.,
                power: 0.9,
                tip: shared::TipOffset { side, top: 0. },
            }));
            let cue = table.balls[0].unwrap();
            for _ in 0..PHYSICS_HZ * 5 {
                table.step();
                let velocity = table.bodies[cue].linvel();
                if velocity.x < -0.5 {
                    return velocity.y;
                }
            }
            panic!("The cue ball did not rebound");
        }
        assert!(bounce(0.).abs() < 0.001);
        assert!(bounce(0.7).abs() > 0.05);
    }

    #[test]
    fn pocket_event_records_the_hole_and_keeps_the_target_order() {
        let mut table = Table::new();
        table.remove(12);
        table.spawn(
            12,
            Position {
                x: 0.,
                y: HEIGHT / 2. - 4.,
            },
        );
        table.phase = Phase::Simulating;
        table.step();
        assert!(table.positions()[12].is_none());
        assert_eq!(table.pocketed_order, [12]);
        let hole = table.pocket_locations[12].unwrap();
        assert_eq!((hole.x, hole.y), (0., HEIGHT / 2. + 12.));
    }

    #[test]
    fn direct_shots_enter_all_six_rebuilt_pockets() {
        for pocket in shared::pocket_specs() {
            let mut table = Table::new();
            for number in 0..16 {
                table.remove(number);
            }
            let outward = vector![pocket.center.x.signum(), pocket.center.y.signum()];
            let outward = if pocket.center.x == 0. {
                vector![0., outward.y]
            } else {
                outward.normalize()
            };
            table.spawn(
                0,
                Position {
                    x: pocket.center.x - 88. * outward.x,
                    y: pocket.center.y - 88. * outward.y,
                },
            );
            table.phase = Phase::Aiming;
            table.game.breaking = false;
            assert!(table.shoot(Shot {
                angle: outward.y.atan2(outward.x),
                power: 0.46,
                tip: Default::default(),
            }));
            for _ in 0..PHYSICS_HZ * 2 {
                table.step();
            }
            let landed = table.pocket_locations[0].expect("The direct shot missed the opening");
            assert!((landed.x - pocket.center.x).abs() < 0.01);
            assert!((landed.y - pocket.center.y).abs() < 0.01);
        }
    }

    #[test]
    fn grazing_the_side_jaw_does_not_count_as_a_pocket() {
        let mut table = Table::new();
        for number in 0..16 {
            table.remove(number);
        }
        table.spawn(0, Position { x: 32., y: 120. });
        table.phase = Phase::Aiming;
        table.game.breaking = false;
        assert!(table.shoot(Shot {
            angle: std::f32::consts::FRAC_PI_2,
            power: 0.55,
            tip: Default::default(),
        }));
        for _ in 0..PHYSICS_HZ * 2 {
            table.step();
        }
        assert!(table.positions()[0].is_some());
        assert!(table.pocket_locations[0].is_none());
    }

    #[test]
    fn ball_in_hand_rejects_pockets_and_occupied_positions() {
        let mut table = Table::new();
        table.phase = Phase::BallInHand;
        table.remove(0);
        assert!(!table.place(Position {
            x: 0.0,
            y: HEIGHT / 2.0
        }));
        assert!(!table.place(table.positions()[1].unwrap()));
        assert!(table.place(Position { x: -215.0, y: 30.0 }));
        assert_eq!(table.phase, Phase::Aiming);
        assert!(table.positions()[0].is_some());
    }
}
