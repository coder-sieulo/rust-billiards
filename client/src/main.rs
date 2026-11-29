mod room;

use bevy::{
    asset::RenderAssetUsages,
    core_pipeline::tonemapping::Tonemapping,
    ecs::system::EntityCommands,
    prelude::*,
    render::{
        render_resource::{Extent3d, PrimitiveTopology, TextureDimension, TextureFormat},
        view::Msaa,
    },
    window::{PrimaryWindow, WindowPlugin},
};
use bevy_rapier2d::prelude::*;
use shared::{
    BALL_FRICTION, BALL_MASS, BALL_RESTITUTION, ClothMotion, Group, HEIGHT, Match, PHYSICS_HZ,
    Phase, Position, RADIUS, RAIL_FRICTION, RAIL_NOSE_RADIUS, RAIL_RESTITUTION, RoomAction,
    RoomState, STOP_TICKS, Shot, ShotFacts, ShotResult, TipOffset, WIDTH,
};

const BALL_Z: f32 = RADIUS + 1.0;
const FPS: f64 = PHYSICS_HZ as f64;

#[derive(Component)]
struct Ball(u8);

#[derive(Component, Default)]
struct ClothState(ClothMotion);

#[derive(Component, Default)]
struct BallSurface {
    last_position: Option<Vec2>,
}

#[derive(Component)]
struct Pocket;

#[derive(Component)]
struct PocketDrop {
    center: Vec2,
    start: Option<Vec3>,
    elapsed: f32,
    keep: bool,
}

impl PocketDrop {
    fn new(center: Vec2, keep: bool) -> Self {
        Self {
            center,
            start: None,
            elapsed: 0.,
            keep,
        }
    }
}

#[derive(Component)]
struct Rail;

#[derive(Component)]
struct AimLine;

#[derive(Component)]
struct CueStick;

#[derive(Component)]
struct ContactMarker;

#[derive(Resource, Default)]
struct Turn {
    direction: Option<Vec2>,
    stroke: Option<(Shot, f32)>,
    cue_view: Option<(Vec2, Vec2)>,
    rolling: bool,
    still_ticks: u8,
    game: Match,
    facts: ShotFacts,
    ball_in_hand: bool,
    winner: Option<usize>,
    online: bool,
    seat: Option<usize>,
    snapshot: Option<RoomState>,
    next_request: u64,
    wins: [u32; 2],
    pocketed_order: Vec<u8>,
}

fn main() {
    App::new()
        .insert_resource(ClearColor(Color::srgb(0.027, 0.045, 0.082)))
        .insert_resource(Time::<Fixed>::from_hz(FPS))
        .insert_resource(TimestepMode::Fixed {
            dt: 1.0 / FPS as f32,
            substeps: 1,
        })
        .init_resource::<Turn>()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Bida 8 bóng".into(),
                canvas: Some("#pool".into()),
                fit_canvas_to_parent: true,
                prevent_default_event_handling: true,
                ..default()
            }),
            ..default()
        }))
        .add_plugins(RapierPhysicsPlugin::<NoUserData>::pixels_per_meter(100.0).in_fixed_schedule())
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                sync_online,
                animate_pockets,
                update_offline_score,
                aim_and_shoot,
                place_cue_ball,
                restart,
                read_discord_profile,
                update_status,
                update_camera,
                roll_ball_surfaces,
            )
                .chain(),
        )
        .add_systems(FixedUpdate, advance_cloth.before(PhysicsSet::SyncBackend))
        .add_systems(
            FixedUpdate,
            (collect_contacts, recover_escaped_balls, settle_shot)
                .chain()
                .after(PhysicsSet::Writeback),
        )
        .run();
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let compact = embedded_activity();
    commands.spawn((
        Camera3d::default(),
        if compact { Msaa::Off } else { Msaa::default() },
        Tonemapping::None,
        Projection::Perspective(PerspectiveProjection {
            fov: 49_f32.to_radians(),
            near: 3.,
            far: 3600.,
            ..default()
        }),
        Transform::from_xyz(-420., 0., 113.).looking_at(Vec3::new(10., 0., 8.), Vec3::Z),
    ));
    commands.insert_resource(AmbientLight {
        color: Color::srgb(0.72, 0.83, 1.0),
        brightness: 110.0,
        ..default()
    });
    commands.spawn((
        DirectionalLight {
            color: Color::srgb(0.88, 0.94, 1.0),
            illuminance: 2650.0,
            ..default()
        },
        Transform::from_xyz(-300.0, -450.0, 700.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    let body = materials.add(StandardMaterial {
        base_color: Color::srgb(0.105, 0.128, 0.165),
        perceptual_roughness: 0.43,
        ..default()
    });
    let rails = materials.add(StandardMaterial {
        base_color: Color::srgb(0.22, 0.26, 0.31),
        metallic: 0.26,
        perceptual_roughness: 0.38,
        ..default()
    });
    let sights = materials.add(flat(Color::srgb(0.82, 0.87, 0.92)));
    let felt = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(felt_image())),
        perceptual_roughness: 0.96,
        reflectance: 0.22,
        ..default()
    });
    let cushion = materials.add(Color::srgb(0.036, 0.21, 0.51));
    let dark = materials.add(flat(Color::srgb(0.025, 0.04, 0.035)));
    for (data, material) in [
        (
            include_bytes!("../assets/pooltable-body.mesh").as_slice(),
            body,
        ),
        (
            include_bytes!("../assets/pooltable-trim.mesh").as_slice(),
            rails,
        ),
        (
            include_bytes!("../assets/pooltable-dots.mesh").as_slice(),
            sights,
        ),
    ] {
        commands.spawn((
            Mesh3d(meshes.add(imported_mesh(data))),
            MeshMaterial3d(material),
        ));
    }
    room::spawn(&mut commands, &mut meshes, &mut materials, compact);
    let playing_half_size = Vec2::new(WIDTH, HEIGHT) * 0.5;
    commands.spawn((
        Mesh3d(meshes.add(cutout_plane(playing_half_size + Vec2::splat(2.), 0.))),
        MeshMaterial3d(felt),
    ));
    // The slate continues under the cushion and imported trim. The pocket cups
    // overlap the slate openings so the floor cannot show through those joints.
    commands.spawn((
        Mesh3d(meshes.add(cutout_plane(playing_half_size + Vec2::splat(36.), -0.8))),
        MeshMaterial3d(dark.clone()),
        Transform::from_xyz(0., 0., -2.),
    ));
    let ink = materials.add(flat(Color::srgb(0.28, 0.50, 0.79)));
    let line = meshes.add(Rectangle::new(0.95, HEIGHT - 26.));
    commands.spawn((
        Mesh3d(line),
        MeshMaterial3d(ink.clone()),
        Transform::from_xyz(-WIDTH / 4., 0., 0.16),
    ));
    let long_mark = meshes.add(Rectangle::new(WIDTH / 4. - 19., 0.85));
    commands.spawn((
        Mesh3d(long_mark),
        MeshMaterial3d(ink.clone()),
        Transform::from_xyz(WIDTH * 0.375, 0., 0.16),
    ));
    let spot = meshes.add(Annulus::new(2.35, 3.5));
    let center = meshes.add(Circle::new(0.9));
    for x in [-WIDTH / 4., 0., WIDTH / 4.] {
        for mesh in [spot.clone(), center.clone()] {
            commands.spawn((
                Mesh3d(mesh),
                MeshMaterial3d(ink.clone()),
                Transform::from_xyz(x, 0., 0.18),
            ));
        }
    }
    for (center, half) in shared::rails() {
        let rise = 14.;
        commands.spawn((
            Mesh3d(meshes.add(cushion_mesh(half.x, half.y, rise))),
            MeshMaterial3d(cushion.clone()),
            Transform::from_xyz(center.x, center.y, 0.),
            Rail,
            Collider::round_cuboid(
                half.x - RAIL_NOSE_RADIUS,
                half.y - RAIL_NOSE_RADIUS,
                RAIL_NOSE_RADIUS,
            ),
            Restitution::coefficient(RAIL_RESTITUTION),
            Friction {
                coefficient: RAIL_FRICTION,
                combine_rule: CoefficientCombineRule::Max,
            },
        ));
    }
    let lip = materials.add(Color::srgb(0.055, 0.067, 0.075));
    let collar = materials.add(StandardMaterial {
        base_color: Color::srgb(0.32, 0.38, 0.47),
        metallic: 0.45,
        perceptual_roughness: 0.42,
        ..default()
    });
    for (center, half) in shared::pocket_backstops() {
        commands.spawn((
            Rail,
            Collider::cuboid(half.x, half.y),
            Restitution::coefficient(0.35),
            Transform::from_xyz(center.x, center.y, 0.),
        ));
    }
    for pocket in shared::pocket_specs() {
        let center = pocket.center;
        let mouth = pocket.mouth_radius;
        commands.spawn((
            Pocket,
            Sensor,
            Collider::ball(pocket.sensor_radius()),
            Transform::from_xyz(center.x, center.y, 0.),
        ));
        commands.spawn((
            Mesh3d(meshes.add(pocket_cup(mouth))),
            MeshMaterial3d(lip.clone()),
            Transform::from_xyz(center.x, center.y, -0.15),
        ));
        commands.spawn((
            Mesh3d(meshes.add(Annulus::new(mouth + 0.4, mouth + 3.2))),
            MeshMaterial3d(collar.clone()),
            Transform::from_xyz(center.x, center.y, 0.14),
        ));
        commands.spawn((
            Mesh3d(meshes.add(Circle::new(19.5))),
            MeshMaterial3d(dark.clone()),
            Transform::from_xyz(center.x, center.y, -67.),
        ));
    }
    let appearance = BallAppearance::new(&mut meshes, &mut materials, &mut images, compact);
    rack_balls(&mut commands, &appearance, false);
    commands.insert_resource(appearance);
    let guide = materials.add(flat(Color::srgb(0.80, 0.93, 1.0)));
    commands.spawn((
        AimLine,
        Mesh3d(meshes.add(Cuboid::new(1., 2., 1.))),
        MeshMaterial3d(guide.clone()),
        Transform::default(),
        Visibility::Hidden,
    ));
    commands.spawn((
        ContactMarker,
        Mesh3d(meshes.add(Annulus::new(RADIUS - 1.4, RADIUS))),
        MeshMaterial3d(guide),
        Transform::default(),
        Visibility::Hidden,
    ));
    commands
        .spawn((CueStick, Transform::default(), Visibility::Hidden))
        .with_children(|cue| {
            for (offset, length, radius, color) in [
                (-32., 40., 3.1, Color::srgb(0.22, 0.11, 0.07)),
                (17., 60., 1.8, Color::srgb(0.76, 0.52, 0.28)),
                (48., 4., 1.5, Color::srgb(0.86, 0.89, 0.79)),
            ] {
                cue.spawn((
                    Mesh3d(meshes.add(Cylinder::new(radius, length))),
                    MeshMaterial3d(materials.add(color)),
                    Transform::from_xyz(offset, 0., 0.)
                        .with_rotation(Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2)),
                ));
            }
        });
}

fn imported_mesh(data: &[u8]) -> Mesh {
    const STRIDE: usize = 6 * std::mem::size_of::<f32>();
    assert_eq!(data.len() % (STRIDE * 3), 0, "Incomplete imported triangle");
    let mut positions = Vec::with_capacity(data.len() / STRIDE);
    let mut normals = Vec::with_capacity(positions.capacity());
    for vertex in data.chunks_exact(STRIDE) {
        let read = |index: usize| {
            let offset = index * 4;
            f32::from_le_bytes(vertex[offset..offset + 4].try_into().unwrap())
        };
        positions.push([read(0), read(1), read(2)]);
        normals.push([read(3), read(4), read(5)]);
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
}

fn triangle_mesh(positions: Vec<[f32; 3]>, normals: Vec<[f32; 3]>) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
}

fn cutout_plane(half_size: Vec2, pocket_radius_offset: f32) -> Mesh {
    let (left, right) = (-half_size.x, half_size.x);
    let (bottom, top) = (-half_size.y, half_size.y);
    let pockets = shared::pocket_specs();
    let mut cuts = vec![bottom, top];
    cuts.extend(
        pockets
            .iter()
            .map(|p| p.center.y)
            .filter(|&y| bottom < y && y < top),
    );
    cuts.sort_by(f32::total_cmp);
    cuts.dedup();
    let mut columns = vec![left, right];
    for pocket in &pockets {
        let radius = pocket.mouth_radius + pocket_radius_offset;
        columns.extend(
            (0..=24)
                .map(|step| {
                    let angle = step as f32 * std::f32::consts::PI / 24.;
                    pocket.center.x + angle.cos() * radius
                })
                .filter(|&x| left < x && x < right),
        );
    }
    columns.sort_by(f32::total_cmp);
    columns.dedup();
    let mut positions = Vec::new();
    for band in cuts.windows(2) {
        let (floor, ceiling) = (band[0], band[1]);
        let bounds = |x: f32| {
            let (mut lo, mut hi) = (floor, ceiling);
            for p in pockets {
                let dx = (x - p.center.x).abs();
                let radius = p.mouth_radius + pocket_radius_offset;
                if dx >= radius {
                    continue;
                }
                let reach = (radius.powi(2) - dx.powi(2)).sqrt();
                if p.center.y <= floor {
                    lo = lo.max((p.center.y + reach).min(ceiling));
                } else if p.center.y >= ceiling {
                    hi = hi.min((p.center.y - reach).max(floor));
                }
            }
            if hi < lo { (hi, hi) } else { (lo, hi) }
        };
        for column in columns.windows(2) {
            let (x0, x1) = (column[0], column[1]);
            let (lo0, hi0) = bounds(x0);
            let (lo1, hi1) = bounds(x1);
            if hi0 == lo0 && hi1 == lo1 {
                continue;
            }
            positions.extend([
                [x0, lo0, 0.],
                [x1, lo1, 0.],
                [x1, hi1, 0.],
                [x0, lo0, 0.],
                [x1, hi1, 0.],
                [x0, hi0, 0.],
            ]);
        }
    }
    let normals = vec![[0., 0., 1.]; positions.len()];
    let uv: Vec<_> = positions
        .iter()
        .map(|[x, y, _]| [x / WIDTH + 0.5, y / HEIGHT + 0.5])
        .collect();
    triangle_mesh(positions, normals).with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
}

fn felt_image() -> Image {
    let (width, height) = (1024, 512);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    let mut seed = 1751_u32;
    for y in 0..height {
        for x in 0..width {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let grain = (seed >> 28) as f32 - 7.5;
            let u = (x as f32 / width as f32 - 0.5) * 2.;
            let v = (y as f32 / height as f32 - 0.5) * 2.;
            let shade = 1.07 - 0.11 * u * u - 0.09 * v * v;
            for value in [14., 105., 199.] {
                pixels.push((value * shade + grain * 0.66) as u8);
            }
            pixels.push(255);
        }
    }
    Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

fn cushion_mesh(x: f32, y: f32, height: f32) -> Mesh {
    let mut perimeter = Vec::new();
    let r = RAIL_NOSE_RADIUS;
    for (index, (sx, sy)) in [(1., 1.), (-1., 1.), (-1., -1.), (1., -1.)]
        .into_iter()
        .enumerate()
    {
        let center = Vec2::new(sx * (x - r), sy * (y - r));
        for sample in 0..=5 {
            let angle = (index as f32 + sample as f32 / 5.) * std::f32::consts::FRAC_PI_2;
            perimeter.push(center + Vec2::from_angle(angle) * r);
        }
    }
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    for index in 0..perimeter.len() {
        let a = perimeter[index];
        let b = perimeter[(index + 1) % perimeter.len()];
        let edge = b - a;
        let normal = Vec2::new(edge.y, -edge.x)
            .normalize_or_zero()
            .extend(0.)
            .to_array();
        positions.extend([
            [0., 0., height],
            a.extend(height).to_array(),
            b.extend(height).to_array(),
        ]);
        normals.extend([[0., 0., 1.]; 3]);
        positions.extend([
            a.extend(0.).to_array(),
            b.extend(0.).to_array(),
            b.extend(height).to_array(),
            a.extend(0.).to_array(),
            b.extend(height).to_array(),
            a.extend(height).to_array(),
        ]);
        normals.extend([normal; 6]);
    }
    triangle_mesh(positions, normals)
}

fn pocket_cup(radius: f32) -> Mesh {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let segments = 48;
    let depth = 67.;
    let base = 19.5;
    for index in 0..segments {
        let spoke = |i| Vec2::from_angle(i as f32 / segments as f32 * std::f32::consts::TAU);
        let a = spoke(index);
        let b = spoke(index + 1);
        let top_a = (a * radius).extend(0.).to_array();
        let top_b = (b * radius).extend(0.).to_array();
        let foot_a = (a * base).extend(-depth).to_array();
        let foot_b = (b * base).extend(-depth).to_array();
        let normal = |dir: Vec2| {
            (-dir)
                .extend((radius - base) / depth)
                .normalize()
                .to_array()
        };
        positions.extend([top_a, top_b, foot_b, top_a, foot_b, foot_a]);
        normals.extend([
            normal(a),
            normal(b),
            normal(b),
            normal(a),
            normal(b),
            normal(a),
        ]);
    }
    triangle_mesh(positions, normals)
}

fn update_camera(
    window: Single<&Window, With<PrimaryWindow>>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    turn: Res<Turn>,
    time: Res<Time>,
    mut last_shot: Local<Option<(Vec2, Vec2)>>,
) {
    if let Some(shot) = turn.cue_view {
        *last_shot = Some(shot);
    }
    let (cue, direction) = last_shot.unwrap_or((Vec2::new(-215., 0.), Vec2::X));
    let aspect = window.width() / window.height().max(1.);
    let narrow = (0.9 / aspect.max(0.3)).clamp(1., 1.8);
    let placing = turn.ball_in_hand
        || turn
            .snapshot
            .as_ref()
            .is_some_and(|state| state.phase == Phase::BallInHand);
    let watching_opponent = turn.online
        && turn.snapshot.as_ref().is_some_and(|state| {
            matches!(
                state.phase,
                Phase::Aiming | Phase::Simulating | Phase::BallInHand
            ) && turn.seat != Some(state.active)
        });
    let (eye, look) = if watching_opponent {
        let side_view = ((aspect - 0.9) / 0.55).clamp(0., 1.);
        let distance = (0.95 / aspect.max(0.35)).max(1.27);
        let eye =
            Vec3::new(-735., -95., 825.).lerp(Vec3::new(-290., -655., 780.), side_view) * distance;
        (eye, Vec3::ZERO)
    } else if placing {
        let center = Vec2::ZERO;
        (
            (center - direction * 470. * narrow).extend(470. * narrow),
            center.extend(0.),
        )
    } else {
        (
            (cue - direction * 205. * narrow).extend(113. * narrow),
            (cue + direction * 225.).extend(8.),
        )
    };
    let target = Transform::from_translation(eye).looking_at(look, Vec3::Z);
    let follow_rate = if watching_opponent { 9. } else { 25. };
    let blend = 1. - (-follow_rate * time.delta_secs()).exp();
    camera.translation = camera.translation.lerp(target.translation, blend);
    camera.rotation = camera.rotation.slerp(target.rotation, blend);
}

fn flat(color: Color) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        unlit: true,
        ..default()
    }
}

fn model_box<'a>(
    commands: &'a mut Commands,
    meshes: &mut Assets<Mesh>,
    material: Handle<StandardMaterial>,
    size: Vec3,
    position: Vec3,
) -> EntityCommands<'a> {
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::from_size(size))),
        MeshMaterial3d(material),
        Transform::from_translation(position),
    ))
}

#[derive(Resource)]
struct BallAppearance {
    sphere: Handle<Mesh>,
    shadow: Handle<Mesh>,
    shadow_material: Handle<StandardMaterial>,
    finishes: [Handle<StandardMaterial>; 16],
}

impl BallAppearance {
    fn new(
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        images: &mut Assets<Image>,
        compact: bool,
    ) -> Self {
        let (sectors, stacks) = if compact { (24, 16) } else { (40, 28) };
        Self {
            sphere: meshes.add(Sphere::new(RADIUS).mesh().uv(sectors, stacks)),
            shadow: meshes.add(Circle::new(RADIUS + 1.)),
            shadow_material: materials.add(flat(Color::srgb(0.042, 0.18, 0.44))),
            finishes: std::array::from_fn(|number| {
                materials.add(StandardMaterial {
                    base_color_texture: Some(images.add(ball_texture(number))),
                    perceptual_roughness: 0.21,
                    reflectance: 0.47,
                    ..default()
                })
            }),
        }
    }
}

fn ball_texture(number: usize) -> Image {
    let colors = [
        [250, 240, 212],
        [245, 176, 18],
        [31, 82, 217],
        [214, 33, 33],
        [138, 51, 184],
        [247, 97, 20],
        [31, 133, 74],
        [140, 28, 54],
        [14, 17, 19],
    ];
    let stripe = number > 8;
    let color = colors[if stripe { number - 8 } else { number }];
    let ivory = [247, 242, 226];
    let label = number.to_string();
    let (width, height) = (512, 256);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height {
        let latitude = std::f32::consts::PI * (0.5 - (row as f32 + 0.5) / height as f32);
        let (z, xy) = latitude.sin_cos();
        for col in 0..width {
            let longitude = std::f32::consts::TAU * (col as f32 + 0.5) / width as f32;
            let (y, x) = longitude.sin_cos();
            let (x, y) = (x * xy, y * xy);
            let mut pixel = if stripe && y.abs() > 0.40 {
                ivory
            } else {
                color
            };
            let (u, v) = (x * RADIUS, y * RADIUS);
            if number > 0 && z > 0. && u * u + v * v < 4.9_f32.powi(2) {
                pixel = if digit_ink(label.as_bytes(), u, v) {
                    [20, 24, 28]
                } else {
                    ivory
                };
            }
            pixels.extend_from_slice(&pixel);
            pixels.push(255);
        }
    }
    Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

fn digit_ink(digits: &[u8], x: f32, y: f32) -> bool {
    const MASKS: [u8; 10] = [
        0b1110111, 0b0100100, 0b1011101, 0b1101101, 0b0101110, 0b1101011, 0b1111011, 0b0100101,
        0b1111111, 0b1101111,
    ];
    const SEGMENTS: [(f32, f32, f32, f32); 7] = [
        (0., 2.35, 1., 0.29),
        (-1.06, 1.18, 0.29, 0.87),
        (1.06, 1.18, 0.29, 0.87),
        (0., 0., 1., 0.29),
        (-1.06, -1.18, 0.29, 0.87),
        (1.06, -1.18, 0.29, 0.87),
        (0., -2.35, 1., 0.29),
    ];
    digits.iter().enumerate().any(|(index, digit)| {
        let offset = (index as f32 - (digits.len() as f32 - 1.) / 2.) * 3.2;
        let mask = MASKS[usize::from(*digit - b'0')];
        SEGMENTS.iter().enumerate().any(|(bit, (cx, cy, w, h))| {
            mask & (1 << bit) != 0 && (x - offset - cx).abs() < *w && (y - cy).abs() < *h
        })
    })
}

fn rack_balls(commands: &mut Commands, appearance: &BallAppearance, online: bool) {
    for (number, position) in shared::rack() {
        spawn_ball(commands, appearance, number, position, online);
    }
}

fn spawn_ball(
    commands: &mut Commands,
    appearance: &BallAppearance,
    number: u8,
    position: Position,
    online: bool,
) {
    let mut ball = commands.spawn((
        Ball(number),
        Transform::from_xyz(position.x, position.y, BALL_Z),
        Visibility::default(),
    ));
    if !online {
        ball.insert(ball_physics());
    }
    ball.with_children(|parent| {
        parent.spawn((
            Mesh3d(appearance.shadow.clone()),
            MeshMaterial3d(appearance.shadow_material.clone()),
            Transform::from_xyz(2., -2., 0.18 - BALL_Z),
        ));
        parent.spawn((
            BallSurface::default(),
            Mesh3d(appearance.sphere.clone()),
            MeshMaterial3d(appearance.finishes[usize::from(number)].clone()),
            Transform::default(),
        ));
    });
}

fn ball_physics() -> impl Bundle {
    (
        RigidBody::Dynamic,
        Collider::ball(RADIUS),
        ColliderMassProperties::Mass(BALL_MASS),
        GravityScale(0.0),
        Sleeping::disabled(),
        ClothState::default(),
        Restitution {
            coefficient: BALL_RESTITUTION,
            combine_rule: CoefficientCombineRule::Min,
        },
        Friction::coefficient(BALL_FRICTION),
        Ccd::enabled(),
        ActiveEvents::COLLISION_EVENTS,
        Velocity::zero(),
    )
}

fn advance_cloth(turn: Res<Turn>, mut balls: Query<(&mut Velocity, &mut ClothState)>) {
    if !turn.rolling || turn.online {
        return;
    }
    for (mut velocity, mut cloth) in &mut balls {
        let ([x, y], spin) = cloth.0.advance(
            velocity.linvel.to_array(),
            velocity.angvel,
            1. / PHYSICS_HZ as f32,
        );
        if velocity.linvel != Vec2::new(x, y) || velocity.angvel != spin {
            velocity.linvel = Vec2::new(x, y);
            velocity.angvel = spin;
        }
    }
}

fn roll_ball_surfaces(
    time: Res<Time>,
    turn: Res<Turn>,
    balls: Query<(&Ball, &Transform, &Visibility, Option<&ClothState>)>,
    mut surfaces: Query<(&ChildOf, &mut BallSurface, &mut Transform), Without<Ball>>,
) {
    for (parent, mut state, mut surface) in &mut surfaces {
        let Ok((number, ball, visibility, cloth)) = balls.get(parent.parent()) else {
            continue;
        };
        if *visibility == Visibility::Hidden {
            state.last_position = None;
            surface.rotation = Quat::IDENTITY;
            continue;
        }
        let position = ball.translation.truncate();
        let delta = state
            .last_position
            .replace(position)
            .map_or(Vec2::ZERO, |last| position - last);
        let online_motion = turn
            .snapshot
            .as_ref()
            .and_then(|state| state.ball_motion.as_ref())
            .map(|motions| motions[usize::from(number.0)]);
        let dt = time.delta_secs();
        let rotation = if let Some(motion) = online_motion {
            let [x, y] = motion.rolling;
            Vec3::new(-y / RADIUS, x / RADIUS, motion.side_spin) * dt
        } else {
            let roll = cloth.map_or(delta, |cloth| {
                Vec2::from_array(cloth.0.rolling_speed()) * dt
            });
            Vec3::new(-roll.y, roll.x, 0.) / RADIUS
        };
        if rotation.length_squared() > 1e-8 && delta.length() < 4. * RADIUS {
            let local = ball.rotation.inverse() * rotation;
            surface.rotation = (Quat::from_scaled_axis(local) * surface.rotation).normalize();
        }
    }
}

fn table_pointer(camera: (&Camera, &GlobalTransform), point: Vec2) -> Option<Vec2> {
    let ray = camera.0.viewport_to_world(camera.1, point).ok()?;
    let depth = ray.intersect_plane(Vec3::Z * BALL_Z, InfinitePlane3d::new(Vec3::Z))?;
    Some(ray.get_point(depth).truncate())
}

fn aim_and_shoot(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut turn: ResMut<Turn>,
    mut balls: Query<(&Ball, &Transform, Option<(&mut Velocity, &mut ClothState)>)>,
    mut guides: Query<
        (&mut Transform, &mut Visibility, Has<AimLine>, Has<CueStick>),
        (
            Without<Ball>,
            Or<(With<AimLine>, With<CueStick>, With<ContactMarker>)>,
        ),
    >,
) {
    let controls = shot_controls();
    let adjustment = fine_aim();
    for (_, mut visibility, _, _) in &mut guides {
        *visibility = Visibility::Hidden;
    }
    if (turn.online && !can_play(&turn, Phase::Aiming))
        || turn.rolling
        || turn.winner.is_some()
        || turn.ball_in_hand
    {
        turn.stroke = None;
        turn.direction = None;
        turn.cue_view = None;
        return;
    }
    let Some((_, cue, _)) = balls.iter().find(|(ball, _, _)| ball.0 == 0) else {
        return;
    };
    let origin = cue.translation.truncate();
    let breaking = if turn.online {
        turn.snapshot.as_ref().is_some_and(|state| state.breaking)
    } else {
        turn.game.breaking
    };
    let mut direction = turn.direction.unwrap_or_else(|| {
        let group = turn
            .snapshot
            .as_ref()
            .map_or(turn.game.groups[turn.game.active], |state| {
                state.groups[state.active]
            });
        let targets = balls.iter().filter(|(ball, _, _)| {
            ball.0 != 0
                && turn
                    .snapshot
                    .as_ref()
                    .is_none_or(|state| state.balls[usize::from(ball.0)].is_some())
        });
        targets
            .clone()
            .filter(|(ball, _, _)| match group {
                Some(Group::Solids) => (1..=7).contains(&ball.0),
                Some(Group::Stripes) => (9..=15).contains(&ball.0),
                None => ball.0 != 8,
            })
            .min_by(|(_, a, _), (_, b, _)| {
                a.translation
                    .truncate()
                    .distance_squared(origin)
                    .total_cmp(&b.translation.truncate().distance_squared(origin))
            })
            .or_else(|| targets.filter(|(ball, _, _)| ball.0 == 8).next())
            .map_or(Vec2::X, |(_, target, _)| {
                (target.translation.truncate() - origin).normalize_or(Vec2::X)
            })
    });
    if adjustment != 0. && turn.stroke.is_none() {
        direction = Vec2::from_angle(direction.to_angle() + adjustment);
        turn.direction = Some(direction);
    }
    turn.cue_view = Some((origin, direction));
    let requested =
        controls.1 || (cfg!(not(target_arch = "wasm32")) && keys.just_pressed(KeyCode::Space));
    if requested && turn.stroke.is_none() {
        turn.stroke = Some((
            Shot {
                angle: direction.to_angle(),
                power: controls.0,
                tip: tip_offset(),
            },
            0.,
        ));
    }
    let mut fraction = controls.0;
    if let Some((shot, elapsed)) = &mut turn.stroke {
        direction = Vec2::from_angle(shot.angle);
        let duration = 0.16 - 0.055 * shot.power;
        *elapsed += time.delta_secs();
        let progress = (*elapsed / duration).min(1.);
        for (mut pose, mut visibility, _, is_cue) in &mut guides {
            if is_cue {
                *visibility = Visibility::Visible;
                let distance = (66. + 37. * shot.power) * (1. - progress.powi(2))
                    + (50. + RADIUS) * progress.powi(2);
                pose.translation = (origin - direction * distance).extend(BALL_Z);
                pose.rotation = Quat::from_rotation_z(shot.angle);
            }
        }
        if progress < 1. {
            return;
        }
        let shot = *shot;
        fraction = shot.power;
        turn.stroke = None;
        if turn.online {
            turn.next_request += 1;
            dispatch(&RoomAction::Shoot {
                request: turn.next_request,
                shot,
            });
        } else if let Some((_, _, Some((mut velocity, mut cloth)))) =
            balls.iter_mut().find(|(ball, _, _)| ball.0 == 0)
        {
            let (motion, velocity_xy, spin) = ClothMotion::strike(shot, breaking);
            cloth.0 = motion;
            velocity.linvel = Vec2::from_array(velocity_xy);
            velocity.angvel = spin;
            turn.facts = ShotFacts::default();
            turn.rolling = true;
            turn.still_ticks = 0;
        }
        play_sound("cue", fraction);
        if breaking && fraction > 0.8 {
            shake();
        }
        return;
    }
    let boundary = Vec2::new(
        if direction.x > 0.0 {
            WIDTH / 2.0 - RADIUS
        } else {
            -WIDTH / 2.0 + RADIUS
        },
        if direction.y > 0.0 {
            HEIGHT / 2.0 - RADIUS
        } else {
            -HEIGHT / 2.0 + RADIUS
        },
    );
    let delta = boundary - origin;
    let axis_distance = |delta: f32, direction: f32| {
        if direction.abs() <= f32::EPSILON {
            f32::INFINITY
        } else {
            delta / direction
        }
    };
    let distance = Vec2::new(
        axis_distance(delta.x, direction.x),
        axis_distance(delta.y, direction.y),
    );
    let rail_limit = distance.x.min(distance.y).max(0.);
    let rail_point = origin + direction * rail_limit;
    let line_limit = shared::pocket_specs()
        .iter()
        .filter_map(|pocket| {
            let center = Vec2::new(pocket.center.x, pocket.center.y);
            if rail_point.distance_squared(center) > pocket.mouth_radius.powi(2) {
                return None;
            }
            let offset = center - origin;
            let along = offset.dot(direction);
            let capture = pocket.capture_radius.powi(2) - (offset.length_squared() - along * along);
            (along > 0. && capture >= 0.).then(|| (along - capture.sqrt()).max(0.))
        })
        .fold(None, |nearest: Option<f32>, next| {
            Some(nearest.map_or(next, |distance| distance.min(next)))
        })
        .unwrap_or(rail_limit);
    let length = balls.iter().fold(line_limit, |limit, (ball, target, _)| {
        if ball.0 == 0
            || turn.online
                && turn
                    .snapshot
                    .as_ref()
                    .is_some_and(|state| state.balls[usize::from(ball.0)].is_none())
        {
            return limit;
        }
        let offset = target.translation.truncate() - origin;
        let along = offset.dot(direction);
        let perpendicular = offset.length_squared() - along * along;
        let contact = (2.0 * RADIUS).powi(2) - perpendicular;
        if along <= 0.0 || contact < 0.0 {
            limit
        } else {
            limit.min((along - contact.sqrt()).max(0.0))
        }
    });
    for (mut pose, mut visibility, line, cue) in &mut guides {
        *visibility = Visibility::Visible;
        if line {
            pose.translation = (origin + direction * (length / 2.0)).extend(1.8);
            pose.rotation = Quat::from_rotation_z(direction.to_angle());
            pose.scale.x = length.max(0.1);
        } else if cue {
            pose.translation = (origin - direction * (66. + 37. * fraction)).extend(BALL_Z);
            pose.rotation = Quat::from_rotation_z(direction.to_angle());
        } else {
            pose.translation = (origin + direction * length).extend(1.8);
        }
    }
}

fn collect_contacts(
    mut commands: Commands,
    mut events: MessageReader<CollisionEvent>,
    pockets: Query<&Transform, With<Pocket>>,
    rails: Query<(), With<Rail>>,
    balls: Query<(Entity, &Ball, &Transform)>,
    mut turn: ResMut<Turn>,
) {
    for event in events.read() {
        let CollisionEvent::Started(a, b, _) = *event else {
            continue;
        };
        if !turn.rolling || turn.online {
            continue;
        }
        match (balls.get(a).ok(), balls.get(b).ok()) {
            (Some((_, Ball(0), _)), Some((_, Ball(number), _)))
            | (Some((_, Ball(number), _)), Some((_, Ball(0), _))) => {
                turn.facts.first_contact.get_or_insert(*number);
                play_sound("ball", 0.45);
            }
            (Some(_), Some(_)) => play_sound("ball", 0.38),
            (Some((ball, Ball(number), _)), None) | (None, Some((ball, Ball(number), _))) => {
                let surface = if ball == a { b } else { a };
                if let Ok(pocket) = pockets.get(surface)
                    && !turn.facts.pocketed.contains(number)
                {
                    mark_pocketed(&mut turn, *number);
                    commands
                        .entity(ball)
                        .remove::<(Ball, RigidBody, Collider, Velocity, ClothState)>()
                        .insert(PocketDrop::new(pocket.translation.truncate(), false));
                    play_sound("pocket", 0.7);
                } else if rails.contains(surface) && turn.facts.first_contact.is_some() {
                    turn.facts.rails |= 1 << number;
                }
            }
            _ => {}
        }
    }
}

fn recover_escaped_balls(
    mut balls: Query<(&mut Transform, &mut Velocity, &mut ClothState), With<Ball>>,
) {
    for (mut pose, mut velocity, mut cloth) in &mut balls {
        let position = pose.translation;
        if position.x.abs() > WIDTH / 2. + 53. || position.y.abs() > HEIGHT / 2. + 53. {
            pose.translation.x = position.x.clamp(-WIDTH / 2. + RADIUS, WIDTH / 2. - RADIUS);
            pose.translation.y = position
                .y
                .clamp(-HEIGHT / 2. + RADIUS, HEIGHT / 2. - RADIUS);
            *velocity = Velocity::zero();
            cloth.0 = ClothMotion::default();
        }
    }
}

fn mark_pocketed(turn: &mut Turn, number: u8) {
    turn.facts.pocketed.push(number);
    if number != 0 {
        turn.pocketed_order.push(number);
    }
}

fn animate_pockets(
    mut commands: Commands,
    time: Res<Time>,
    mut balls: Query<(Entity, &mut Transform, &mut Visibility, &mut PocketDrop)>,
) {
    for (entity, mut transform, mut visibility, mut drop) in &mut balls {
        let start = *drop.start.get_or_insert(transform.translation);
        drop.elapsed += time.delta_secs();
        let progress = (drop.elapsed / 0.36).min(1.);
        let slide = (progress * 1.7).min(1.);
        let center = start
            .truncate()
            .lerp(drop.center, 1. - (1. - slide).powi(3));
        transform.translation = center.extend(start.z - 96. * progress.powi(2));
        if progress == 1. {
            if drop.keep {
                *visibility = Visibility::Hidden;
                commands.entity(entity).remove::<PocketDrop>();
            } else {
                commands.entity(entity).despawn();
            }
        }
    }
}

fn settle_shot(
    mut commands: Commands,
    mut turn: ResMut<Turn>,
    mut balls: Query<(Entity, &Ball, &mut Velocity, &mut ClothState)>,
    appearance: Res<BallAppearance>,
) {
    if !turn.rolling || turn.online {
        return;
    }
    if balls.iter().any(|(_, _, velocity, cloth)| {
        cloth
            .0
            .is_moving(velocity.linvel.to_array(), velocity.angvel)
    }) {
        turn.still_ticks = 0;
        return;
    }
    turn.still_ticks += 1;
    if turn.still_ticks < STOP_TICKS {
        return;
    }
    for (_, _, mut velocity, mut cloth) in &mut balls {
        *velocity = Velocity::zero();
        cloth.0 = ClothMotion::default();
    }
    turn.rolling = false;
    let facts = std::mem::take(&mut turn.facts);
    match turn.game.finish_shot(&facts) {
        ShotResult::BallInHand => {
            turn.ball_in_hand = true;
            if let Some((entity, _, _, _)) = balls.iter().find(|(_, ball, _, _)| ball.0 == 0) {
                commands.entity(entity).try_despawn();
            }
        }
        ShotResult::Winner(player) => {
            turn.winner = Some(player);
            turn.wins[player] = turn.wins[player].saturating_add(1);
        }
        ShotResult::ReRack => {
            turn.pocketed_order.clear();
            for (entity, _, _, _) in &balls {
                commands.entity(entity).try_despawn();
            }
            rack_balls(&mut commands, &appearance, false);
        }
        ShotResult::Pass | ShotResult::Continue => {}
    }
}

fn placement_viewport_pointer(camera: &Camera, point: Option<Vec2>) -> Option<Vec2> {
    #[cfg(target_arch = "wasm32")]
    if embedded_activity() {
        // The canvas is CSS-scaled inside the Activity. Use its visible bounds for picking.
        let position = read_placement_pointer();
        let x = position.get(0).as_f64()? as f32;
        let y = position.get(1).as_f64()? as f32;
        return Some(Vec2::new(x, y) * camera.logical_viewport_size()?);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = camera;
    point
}

fn place_cue_ball(
    mut commands: Commands,
    mut turn: ResMut<Turn>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    balls: Query<&Transform, With<Ball>>,
    appearance: Res<BallAppearance>,
) {
    if !(turn.ball_in_hand || turn.online && can_play(&turn, Phase::BallInHand)) {
        return;
    }
    let touch = touches
        .iter_just_pressed()
        .next()
        .map(|touch| touch.position());
    if touch.is_none() && !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let pointer = placement_viewport_pointer(camera.0, touch.or_else(|| window.cursor_position()));
    let Some(position) = pointer.and_then(|point| table_pointer(*camera, point)) else {
        return;
    };
    let point = Position {
        x: position.x,
        y: position.y,
    };
    if turn.online {
        turn.next_request += 1;
        dispatch(&RoomAction::Place {
            request: turn.next_request,
            position: point,
        });
        return;
    }
    if !shared::valid_placement(
        point,
        balls.iter().map(|ball| Position {
            x: ball.translation.x,
            y: ball.translation.y,
        }),
    ) {
        return;
    }
    spawn_ball(&mut commands, &appearance, 0, point, false);
    turn.ball_in_hand = false;
}

#[derive(Resource)]
struct DiscordPlayer(shared::PlayerProfile);

fn read_discord_profile(mut commands: Commands, mut profile: Local<bool>) {
    if *profile {
        return;
    }
    #[cfg(target_arch = "wasm32")]
    {
        use js_sys::Reflect;
        use wasm_bindgen::JsValue;

        let Some(player) = Reflect::get(&js_sys::global(), &JsValue::from_str("poolPlayer"))
            .ok()
            .filter(|value| value.is_object())
        else {
            return;
        };
        let field = |key| {
            Reflect::get(&player, &JsValue::from_str(key))
                .ok()?
                .as_string()
        };
        let (Some(id), Some(name), Some(instance_id)) =
            (field("id"), field("name"), field("instanceId"))
        else {
            return;
        };
        commands.insert_resource(DiscordPlayer(shared::PlayerProfile {
            id,
            name,
            avatar_url: field("avatar").filter(|avatar| !avatar.is_empty()),
            instance_id,
        }));
        *profile = true;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = &mut commands;
        *profile = true;
    }
}

fn update_status(
    turn: Res<Turn>,
    profile: Option<Res<DiscordPlayer>>,
    mut last: Local<(String, bool, bool, bool, bool, i32)>,
) {
    let status = if turn.online {
        match turn.snapshot.as_ref() {
            None => "Đang kết nối phòng…".to_owned(),
            Some(state) => {
                let name = state.players[state.active]
                    .as_ref()
                    .map_or("Người chơi", |player| player.name.as_str());
                match state.phase {
                    Phase::Waiting => "Đang chờ người chơi thứ hai…".to_owned(),
                    Phase::Aiming => format!(
                        "{name} · {}",
                        if state.breaking {
                            "Phá bi"
                        } else {
                            group_label(state.groups[state.active])
                        }
                    ),
                    Phase::Simulating => "Bi đang lăn".to_owned(),
                    Phase::BallInHand => format!("{name} · đặt bi cái"),
                    Phase::GameOver => state
                        .winner
                        .and_then(|seat| state.players[seat].as_ref())
                        .map_or_else(
                            || "Ván kết thúc".to_owned(),
                            |winner| format!("{} thắng", winner.name),
                        ),
                }
            }
        }
    } else {
        let player = turn.game.active + 1;
        if let Some(winner) = turn.winner {
            format!("Người chơi {} thắng", winner + 1)
        } else if turn.rolling {
            "Bi đang lăn".to_owned()
        } else if turn.ball_in_hand {
            format!("Người chơi {player} · Chạm bàn để đặt bi cái")
        } else if turn.game.breaking {
            format!("Người chơi {player} · Phá bi")
        } else {
            format!(
                "Người chơi {player} · {}",
                group_label(turn.game.groups[turn.game.active])
            )
        }
    };
    let label = match profile {
        Some(ref player) => format!("{} · {status}", player.0.name),
        None => status,
    };
    let can_restart = turn.winner.is_some()
        || turn.seat.is_some()
            && turn
                .snapshot
                .as_ref()
                .is_some_and(|state| state.phase == Phase::GameOver);
    let can_shoot = if turn.online {
        can_play(&turn, Phase::Aiming)
    } else {
        !turn.rolling && !turn.ball_in_hand && turn.winner.is_none()
    };
    let breaking = if turn.online {
        turn.snapshot.as_ref().is_none_or(|state| state.breaking)
    } else {
        turn.game.breaking
    };
    let ended = turn.winner.is_some()
        || turn
            .snapshot
            .as_ref()
            .is_some_and(|state| state.phase == Phase::GameOver);
    let winner = turn
        .snapshot
        .as_ref()
        .and_then(|state| state.winner)
        .or(turn.winner)
        .map_or(-1, |seat| seat as i32);
    let status = (
        label,
        can_restart,
        can_shoot && turn.stroke.is_none(),
        breaking,
        ended,
        winner,
    );
    if *last != status {
        #[cfg(target_arch = "wasm32")]
        set_status(&status.0, status.1, status.2, status.3, status.4, status.5);
        *last = status;
    }
}

fn update_offline_score(turn: Res<Turn>, mut last: Local<String>) {
    if turn.online {
        return;
    }
    let active = if turn.winner.is_none() {
        turn.game.active as i32
    } else {
        -1
    };
    let groups = turn.game.groups.map(|group| match group {
        Some(Group::Solids) => "solids",
        Some(Group::Stripes) => "stripes",
        None => "",
    });
    let order = turn
        .pocketed_order
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let state = format!("{:?}:{active}:{groups:?}:{order}", turn.wins);
    if *last != state {
        #[cfg(target_arch = "wasm32")]
        set_local_score(
            turn.wins[0],
            turn.wins[1],
            active,
            groups[0],
            groups[1],
            &order,
        );
        *last = state;
    }
}

fn group_label(group: Option<Group>) -> &'static str {
    match group {
        Some(Group::Solids) => "bi trơn",
        Some(Group::Stripes) => "bi sọc",
        None => "bàn mở",
    }
}

fn can_play(turn: &Turn, phase: Phase) -> bool {
    turn.snapshot
        .as_ref()
        .is_some_and(|state| state.phase == phase && turn.seat == Some(state.active))
}

fn sync_online(
    mut commands: Commands,
    mut turn: ResMut<Turn>,
    mut balls: Query<(
        Entity,
        &Ball,
        &mut Transform,
        &mut Visibility,
        Option<&PocketDrop>,
    )>,
    time: Res<Time>,
    appearance: Res<BallAppearance>,
    mut physics: Single<&mut RapierConfiguration>,
) {
    if !online_enabled() {
        return;
    }
    if !turn.online {
        physics.physics_pipeline_active = false;
        for (entity, _, _, _, _) in &balls {
            commands.entity(entity).despawn();
        }
        *turn = Turn {
            online: true,
            ..default()
        };
        rack_balls(&mut commands, &appearance, true);
        return;
    }
    let previous_snapshot = turn.snapshot.is_some();
    if let Some((seat, snapshot)) = take_snapshot() {
        if let Some(previous) = &turn.snapshot {
            if snapshot.contacts > previous.contacts {
                play_sound("ball", 0.45);
            }
            if snapshot.phase == Phase::Simulating
                && previous.phase != Phase::Simulating
                && seat != Some(snapshot.active)
            {
                play_sound("cue", 0.6);
            }
        }
        turn.seat = seat;
        turn.snapshot = Some(snapshot);
    }
    let Some(snapshot) = &turn.snapshot else {
        return;
    };
    for (entity, ball, mut transform, mut visibility, drop) in &mut balls {
        let number = usize::from(ball.0);
        if let Some(position) = snapshot.balls[number] {
            if drop.is_some() {
                commands.entity(entity).remove::<PocketDrop>();
            }
            let target = Vec3::new(position.x, position.y, BALL_Z);
            transform.translation = if snapshot.phase == Phase::Simulating
                && *visibility == Visibility::Visible
                && drop.is_none()
            {
                transform
                    .translation
                    .lerp(target, 1.0 - (-38.0 * time.delta_secs()).exp())
            } else {
                target
            };
            *visibility = Visibility::Visible;
        } else if drop.is_none() {
            if previous_snapshot
                && *visibility == Visibility::Visible
                && let Some(pocket) = snapshot.pocket_locations[number]
                && transform
                    .translation
                    .truncate()
                    .distance(Vec2::new(pocket.x, pocket.y))
                    < 100.
            {
                commands
                    .entity(entity)
                    .insert(PocketDrop::new(Vec2::new(pocket.x, pocket.y), true));
                play_sound("pocket", 0.7);
            } else {
                *visibility = Visibility::Hidden;
            }
        }
    }
}

fn restart(
    mut commands: Commands,
    mut turn: ResMut<Turn>,
    balls: Query<Entity, With<Ball>>,
    appearance: Res<BallAppearance>,
) {
    if !restart_requested() {
        return;
    }
    if turn.online {
        turn.next_request += 1;
        dispatch(&RoomAction::Restart {
            request: turn.next_request,
        });
    } else if turn.winner.is_some() {
        for ball in &balls {
            commands.entity(ball).despawn();
        }
        rack_balls(&mut commands, &appearance, false);
        *turn = Turn {
            wins: turn.wins,
            ..default()
        };
    }
}

fn dispatch(action: &RoomAction) {
    #[cfg(target_arch = "wasm32")]
    if let Ok(json) = serde_json::to_string(action) {
        send_action(&json);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = action;
}

fn take_snapshot() -> Option<(Option<usize>, RoomState)> {
    #[cfg(target_arch = "wasm32")]
    {
        let json = take_state()?;
        serde_json::from_str(&json).ok()
    }
    #[cfg(not(target_arch = "wasm32"))]
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn embedded_activity() -> bool {
    false
}

#[cfg(not(target_arch = "wasm32"))]
fn online_enabled() -> bool {
    false
}
#[cfg(not(target_arch = "wasm32"))]
fn restart_requested() -> bool {
    false
}
#[cfg(not(target_arch = "wasm32"))]
fn shake() {}
#[cfg(not(target_arch = "wasm32"))]
fn play_sound(_: &str, _: f32) {}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(inline_js = "
export function setStatus(label, restart, shoot, breaking, ended, winner) {
    document.querySelector('#game-status').textContent = label;
    document.querySelector('#restart').hidden = !restart;
    document.querySelector('#shoot').disabled = !shoot;
    globalThis.poolSetPullEnabled?.(shoot, breaking);
    globalThis.poolSetResult?.(label, ended, restart, winner);
}
export function readPlacementPointer() { return globalThis.poolPlacementPointer?.() ?? []; }
export function readFineAim() { return globalThis.poolFineAim?.() ?? 0; }
export function tipSide() { return Number(document.querySelector('#tip-side').value) / 100; }
export function tipTop() { return Number(document.querySelector('#tip-top').value) / 100; }
export function shotPower() { return globalThis.poolShotPower?.() ?? 0; }
export function setLocalScore(a, b, active, first, second, order) {
    globalThis.poolSetLocalScore?.(a, b, active, first, second, order);
}
export function shotRequested() {
    return globalThis.poolConsumeShot?.() ?? false;
}
export function embeddedActivity() {
    return window.parent !== window && new URLSearchParams(window.location.search).has('frame_id');
}
export function onlineEnabled() { return globalThis.poolOnline === true; }
export function sendAction(json) { globalThis.poolSend?.(json); }
export function takeState() { return globalThis.poolTakeState?.(); }
export function restartRequested() {
    const pending = globalThis.poolRestart === true;
    globalThis.poolRestart = false;
    return pending;
}
export function playSound(kind, volume) { globalThis.poolSound?.(kind, volume); }
export function shake() {
    if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
        document.querySelector('#pool').animate(
            [{ transform: 'translateX(0)' }, { transform: 'translateX(2px)' }, { transform: 'translateX(-2px)' }, { transform: 'translateX(0)' }],
            { duration: 130 }
        );
    }
}
")]
extern "C" {
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = setStatus)]
    fn set_status(
        label: &str,
        restart: bool,
        shoot: bool,
        breaking: bool,
        ended: bool,
        winner: i32,
    );
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = embeddedActivity)]
    fn embedded_activity() -> bool;
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = onlineEnabled)]
    fn online_enabled() -> bool;
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = sendAction)]
    fn send_action(json: &str);
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = takeState)]
    fn take_state() -> Option<String>;
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = restartRequested)]
    fn restart_requested() -> bool;
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = playSound)]
    fn play_sound(kind: &str, volume: f32);
    fn shake();
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = shotPower)]
    fn shot_power() -> f32;
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = setLocalScore)]
    fn set_local_score(a: u32, b: u32, active: i32, group_a: &str, group_b: &str, order: &str);
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = shotRequested)]
    fn shot_requested() -> bool;
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = readPlacementPointer)]
    fn read_placement_pointer() -> js_sys::Array;
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = readFineAim)]
    fn fine_aim() -> f32;
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = tipSide)]
    fn tip_side() -> f32;
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = tipTop)]
    fn tip_top() -> f32;
}

fn shot_controls() -> (f32, bool) {
    #[cfg(target_arch = "wasm32")]
    {
        (shot_power().clamp(0.0, 1.0), shot_requested())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        (0.80, false)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn fine_aim() -> f32 {
    0.
}

fn tip_offset() -> TipOffset {
    #[cfg(target_arch = "wasm32")]
    {
        TipOffset {
            side: tip_side(),
            top: tip_top(),
        }
        .clamped()
    }
    #[cfg(not(target_arch = "wasm32"))]
    TipOffset::default()
}
