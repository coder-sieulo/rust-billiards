"""Convert the supplied, Z-up pooltable.obj into aligned Bevy render meshes."""

import argparse
from collections import defaultdict
from math import hypot
from pathlib import Path
from struct import pack

BODY = ("corner", "side09", "side10", "side11", "side12", "support", "leg")
TRIM = ("sidewood", "cap", "side04", "side05")
ROOT = Path(__file__).resolve().parents[1]


def subtract(a, b):
    return tuple(x - y for x, y in zip(a, b))


def cross(a, b):
    x, y, z = a
    u, v, w = b
    return (y * w - z * v, z * u - x * w, x * v - y * u)


def convert(source):
    vertices = []
    triangles = defaultdict(list)
    part = None
    for line in source.read_text().splitlines():
        fields = line.split()
        if not fields:
            continue
        match fields:
            case ["g", name, *_]:
                name = name.lower()
                if name.startswith(BODY):
                    part = "body"
                elif name.startswith(TRIM):
                    part = "trim"
                elif name.startswith("dots"):
                    part = "dots"
                else:
                    part = None
            case ["v", x, y, z, *_]:
                # Inside cushion faces define the 800 × 400 playing area.
                vertices.append(((float(y) + 2.2345) * (800 / 5.527),
                                 -(float(x) + 6.882) * (400 / 2.820),
                                 (float(z) - 1.747) * (210 / (1.747 - 0.033))))
            case ["f", *face] if part:
                indices = [int(item.split("/")[0]) for item in face]
                ids = [value - 1 if value > 0 else len(vertices) + value for value in indices]
                triangles[part].extend((ids[0], a, b) for a, b in zip(ids[1:], ids[2:]))
    for name in ("body", "trim", "dots"):
        faces = triangles[name]
        if not faces:
            raise ValueError(f"Missing {name} geometry")
        normals = defaultdict(lambda: [0., 0., 0.])
        for a, b, c in faces:
            direction = cross(subtract(vertices[b], vertices[a]), subtract(vertices[c], vertices[a]))
            for index in (a, b, c):
                for axis, value in enumerate(direction):
                    normals[index][axis] += value
        output = ROOT / "client" / "assets" / f"pooltable-{name}.mesh"
        with output.open("wb") as stream:
            for face in faces:
                for index in face:
                    normal = normals[index]
                    length = hypot(*normal)
                    stream.write(pack("<6f", *vertices[index],
                                      *(value / length for value in normal)) if length
                                 else pack("<6f", *vertices[index], 0., 0., 1.))
        print(f"{output.name}: {len(faces)} triangles")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("obj", type=Path)
    convert(parser.parse_args().obj)
