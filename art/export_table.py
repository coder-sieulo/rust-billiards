"""Create or export the editable Blender model for the Bevy table frame."""

from pathlib import Path
import struct
import sys

import bpy
from mathutils import Vector

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "art" / "table-frame.blend"
OUTPUT = ROOT / "client" / "assets" / "table-frame.mesh"


def bevel_box(name, position, size, radius, material):
    bpy.ops.mesh.primitive_cube_add(size=1, location=position)
    obj = bpy.context.object
    obj.name = name
    obj.dimensions = size
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    bevel = obj.modifiers.new("Rounded edges", "BEVEL")
    bevel.width = radius
    bevel.segments = 4
    bevel.harden_normals = True
    normals = obj.modifiers.new("Face-weighted normals", "WEIGHTED_NORMAL")
    normals.keep_sharp = True
    obj.data.materials.append(material)
    return obj


def pedestal(name, x, material):
    # Broad end supports inspired by the reference table's leg proportions.
    sections = [
        (-207, 37, 128), (-186, 31, 115), (-102, 25, 102),
        (-71, 31, 116), (-49, 47, 142),
    ]
    vertices = [
        (x + sign_x * half_x, sign_y * half_y, z)
        for z, half_x, half_y in sections
        for sign_x, sign_y in [(-1, -1), (1, -1), (1, 1), (-1, 1)]
    ]
    faces = [(3, 2, 1, 0)]
    for index in range(len(sections) - 1):
        base = index * 4
        for edge in range(4):
            current = base + edge
            following = base + (edge + 1) % 4
            faces.append((current, following, following + 4, current + 4))
    end = 4 * (len(sections) - 1)
    faces.append((end, end + 1, end + 2, end + 3))
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(vertices, [], faces)
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    bevel = obj.modifiers.new("Rounded profile", "BEVEL")
    bevel.width = 5
    bevel.segments = 4
    bevel.harden_normals = True
    normals = obj.modifiers.new("Face-weighted normals", "WEIGHTED_NORMAL")
    normals.keep_sharp = True
    obj.data.materials.append(material)


def create_source():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    oak = bpy.data.materials.new("Smoked walnut")
    oak.diffuse_color = (0.32, 0.16, 0.09, 1)
    apron = bevel_box("Apron", (0, 0, -37), (894, 494, 46), 8, oak)
    trim = bevel_box("Lower apron trim", (0, 0, -53), (892, 492, 10), 3, oak)
    for target in (apron, trim):
        bpy.context.view_layer.objects.active = target
        target.select_set(True)
        for modifier in list(target.modifiers):
            bpy.ops.object.modifier_apply(modifier=modifier.name)
    # Center and rim dimensions match the shared table layout in Rust.
    openings = [(x, y, 33.) for x in (-408., 408.) for y in (-208., 208.)]
    openings.extend((0., y, 32.) for y in (-212., 212.))
    for x, y, radius in openings:
        bpy.ops.mesh.primitive_cylinder_add(vertices=64, radius=radius, depth=100, location=(x, y, -38))
        cutter = bpy.context.object
        for target in (apron, trim):
            bpy.context.view_layer.objects.active = target
            cut = target.modifiers.new("Pocket bore", "BOOLEAN")
            cut.operation = "DIFFERENCE"
            cut.object = cutter
            bpy.ops.object.modifier_apply(modifier=cut.name)
        bpy.data.objects.remove(cutter, do_unlink=True)
    bevel_box("Inset chassis", (0, 0, -69), (671, 280, 31), 10, oak)
    for x in (-287, 287):
        pedestal(f"End support {x:+d}", x, oak)
        bevel_box(f"Leveling base {x:+d}", (x, 0, -205), (84, 275, 10), 4, oak)
    bpy.context.preferences.filepaths.save_version = 0
    bpy.ops.wm.save_as_mainfile(filepath=str(SOURCE), compress=True)


def export():
    dependency_graph = bpy.context.evaluated_depsgraph_get()
    temporary = OUTPUT.with_suffix(".tmp")
    with temporary.open("wb") as output:
        for obj in sorted(bpy.context.scene.objects, key=lambda item: item.name):
            if obj.type != "MESH":
                continue
            evaluated = obj.evaluated_get(dependency_graph)
            mesh = evaluated.to_mesh()
            try:
                mesh.calc_loop_triangles()
                world = evaluated.matrix_world
                normal_transform = world.to_3x3().inverted().transposed()
                for triangle in mesh.loop_triangles:
                    for index in triangle.loops:
                        vertex = mesh.vertices[mesh.loops[index].vertex_index]
                        point = world @ vertex.co
                        normal = (normal_transform @ Vector(mesh.corner_normals[index].vector)).normalized()
                        output.write(struct.pack("<6f", *point, *normal))
            finally:
                evaluated.to_mesh_clear()
    temporary.replace(OUTPUT)


args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
if SOURCE.is_file() and "--rebuild-pockets" not in args:
    bpy.ops.wm.open_mainfile(filepath=str(SOURCE))
else:
    create_source()

export()
