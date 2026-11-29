use bevy::prelude::*;

use crate::{flat, model_box};

pub fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    compact: bool,
) {
    let floor = materials.add(Color::srgb(0.13, 0.14, 0.18));
    model_box(
        commands,
        meshes,
        floor,
        Vec3::new(3760., 3760., 8.),
        Vec3::new(0., 0., -215.),
    );
    stands(commands, meshes, materials, compact);
    let spotlights: &[(f32, f32)] = if compact {
        &[(0., 3.0e9)]
    } else {
        &[(-290., 2.4e9), (290., 2.4e9)]
    };
    for &(x, intensity) in spotlights {
        commands.spawn((
            SpotLight {
                color: Color::srgb(0.80, 0.90, 1.),
                intensity,
                range: 1450.,
                inner_angle: 0.26,
                outer_angle: 0.67,
                ..default()
            },
            Transform::from_xyz(x, 0., 570.).looking_at(Vec3::new(x * 0.63, 0., 0.), Vec3::Y),
        ));
    }
    let wall = materials.add(Color::srgb(0.046, 0.079, 0.15));
    let panel = materials.add(Color::srgb(0.085, 0.118, 0.20));
    let trim = materials.add(Color::srgb(0.22, 0.29, 0.45));
    let brass = materials.add(StandardMaterial {
        base_color: Color::srgb(0.54, 0.35, 0.16),
        metallic: 0.48,
        perceptual_roughness: 0.34,
        ..default()
    });
    let glass = materials.add(flat(Color::srgb(0.55, 0.80, 1.)));
    let arena_bar = materials.add(flat(Color::srgb(0.24, 0.57, 0.98)));
    let accent = materials.add(flat(Color::srgb(0.88, 0.14, 0.26)));
    for side in [-1., 1.] {
        for x in [-1190., 0., 1190.] {
            model_box(
                commands,
                meshes,
                panel.clone(),
                Vec3::new(1070., 28., 112.),
                Vec3::new(x, side * 865., -135.),
            );
            model_box(
                commands,
                meshes,
                arena_bar.clone(),
                Vec3::new(1070., 4., 5.),
                Vec3::new(x, side * 850., -78.),
            );
        }
        for y in [-572., 0., 572.] {
            model_box(
                commands,
                meshes,
                panel.clone(),
                Vec3::new(28., 530., 112.),
                Vec3::new(side * 1150., y, -135.),
            );
            model_box(
                commands,
                meshes,
                accent.clone(),
                Vec3::new(4., 530., 5.),
                Vec3::new(side * 1135., y, -78.),
            );
        }
    }
    let lamp = meshes.add(Sphere::new(19.).mesh().uv(16, 10));
    let ceramic = meshes.add(Cylinder::new(24., 6.));
    for side in [-1., 1.] {
        for axis in [false, true] {
            let orient = |x, y, z| {
                if axis {
                    Vec3::new(y, x, z)
                } else {
                    Vec3::new(x, y, z)
                }
            };
            for (length, thickness, height, offset, z, material) in [
                (3760., 35., 1320., 1840., 450., wall.clone()),
                (3760., 22., 254., 1815., -83., panel.clone()),
                (3760., 34., 10., 1798., 49., trim.clone()),
                (3760., 32., 18., 1798., -200., trim.clone()),
            ] {
                model_box(
                    commands,
                    meshes,
                    material,
                    orient(length, thickness, height),
                    orient(0., side * offset, z),
                );
            }
            for i in -4_i32..=4 {
                let x = i as f32 * 385.;
                model_box(
                    commands,
                    meshes,
                    trim.clone(),
                    orient(12., 26., 232.),
                    orient(x, side * 1803., -79.),
                );
                if i % 2 == 0 && i.abs() < 4 {
                    commands.spawn((
                        Mesh3d(lamp.clone()),
                        MeshMaterial3d(glass.clone()),
                        Transform::from_translation(orient(x, side * 1774., 278.))
                            .with_scale(Vec3::new(0.75, 0.75, 1.7)),
                    ));
                    commands.spawn((
                        Mesh3d(ceramic.clone()),
                        MeshMaterial3d(brass.clone()),
                        Transform::from_translation(orient(x, side * 1774., 246.))
                            .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                    ));
                }
            }
        }
    }

    // A layered, opaque contact shadow anchors the table on the floor without a WebGL shadow map.
    for (width, depth, elevation, value) in [
        (1025., 635., -208.7, 0.100),
        (970., 575., -208.5, 0.083),
        (916., 527., -208.3, 0.066),
    ] {
        commands.spawn((
            Mesh3d(meshes.add(Ellipse::new(width / 2., depth / 2.))),
            MeshMaterial3d(materials.add(flat(Color::srgb(value * 0.68, value * 0.77, value)))),
            Transform::from_xyz(47., 21., elevation),
        ));
    }

    let shade = materials.add(Color::srgb(0.055, 0.084, 0.14));
    let canopy = meshes.add(Cylinder::new(59., 28.));
    let diffuser = meshes.add(Circle::new(54.));
    let rod = meshes.add(Cylinder::new(3., 101.));
    let upright = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    for x in [-245., 0., 245.] {
        commands.spawn((
            Mesh3d(canopy.clone()),
            MeshMaterial3d(shade.clone()),
            Transform::from_xyz(x, 0., 1370.).with_rotation(upright),
        ));
        commands.spawn((
            Mesh3d(diffuser.clone()),
            MeshMaterial3d(glass.clone()),
            Transform::from_xyz(x, 0., 1355.)
                .with_rotation(Quat::from_rotation_x(std::f32::consts::PI)),
        ));
        commands.spawn((
            Mesh3d(rod.clone()),
            MeshMaterial3d(brass.clone()),
            Transform::from_xyz(x, 0., 1434.).with_rotation(upright),
        ));
    }
}

fn stands(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    compact: bool,
) {
    let steps = materials.add(Color::srgb(0.075, 0.073, 0.10));
    let stair_light = materials.add(flat(Color::srgb(0.58, 0.095, 0.17)));
    let mut crowd: Option<Mesh> = None;
    let torso = Cuboid::new(53., 34., 60.).mesh().build();
    let head = Sphere::new(19.).mesh().uv(8, 5);
    for side in [-1., 1.] {
        for swap in [false, true] {
            let orient = |x, y, z| {
                if swap {
                    Vec3::new(y, x, z)
                } else {
                    Vec3::new(x, y, z)
                }
            };
            for row in 0..3 {
                let tier = row as f32;
                let depth = side * (1240. + tier * 154.);
                let top = -129. + tier * 57.;
                model_box(
                    commands,
                    meshes,
                    steps.clone(),
                    orient(2150., 150., top + 211.),
                    orient(0., depth, (top - 211.) / 2.),
                );
                model_box(
                    commands,
                    meshes,
                    stair_light.clone(),
                    orient(115., 7., 4.),
                    orient(0., depth - side * 75., top + 2.),
                );
                if compact {
                    continue;
                }
                for index in -13_i32..=13 {
                    if index.abs() <= 1 || (index * 73 + row * 17).rem_euclid(11) < 2 {
                        continue;
                    }
                    let offset =
                        index as f32 * 75. + ((index * 13 + row * 7).rem_euclid(17) - 8) as f32;
                    let shade = ((index * 37 + row * 11).rem_euclid(9) as f32) / 150.;
                    for (mesh, color, z) in [
                        (
                            &torso,
                            Color::srgb(0.15 + shade, 0.045 + shade, 0.073 + shade),
                            top + 36.,
                        ),
                        (
                            &head,
                            Color::srgb(0.21 + shade, 0.11 + shade, 0.095 + shade),
                            top + 79.,
                        ),
                    ] {
                        let color = color.to_linear();
                        let mut piece = mesh
                            .clone()
                            .transformed_by(Transform::from_translation(orient(offset, depth, z)));
                        piece.insert_attribute(
                            Mesh::ATTRIBUTE_COLOR,
                            vec![[color.red, color.green, color.blue, 1.]; piece.count_vertices()],
                        );
                        match &mut crowd {
                            Some(batch) => {
                                batch
                                    .merge(&piece)
                                    .expect("compatible spectator attributes");
                            }
                            None => crowd = Some(piece),
                        }
                    }
                }
            }
        }
    }
    if let Some(crowd) = crowd {
        commands.spawn((
            Mesh3d(meshes.add(crowd)),
            MeshMaterial3d(materials.add(flat(Color::WHITE))),
        ));
    }
}
