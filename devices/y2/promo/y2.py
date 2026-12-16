# SPDX-License-Identifier: AGPL-3.0-only
"""The Innioasis Y2 as a model, for pictures and films of Sonora Pocket
running on it (Blender 4.5, Cycles).

The player is modeled here from its published size and from measuring
photographs of it; nothing is traced or imported. Its maker's logo and the
regulatory marks on its back are left off. Where the ports sit along the
bottom edge is a guess.

    blender -b -P y2.py -- --shot hero --screen now-playing.png --out hero.png
    blender -b -P y2.py -- --shot trio --screens a.png,b.png,c.png --colors black,silver,teal --out trio.png
    blender -b -P y2.py -- --save y2.blend --screen home.png

  --shot NAME      hero (three-quarter view), front (straight on), trio
                   (three players fanned), pair (two, one behind the other),
                   edge (lying back, seen from below its bottom edge)
  --screen FILE    the 480x360 picture on the screen
  --screens LIST   with trio or pair: one picture per player
  --color NAME     black, silver, teal, pink, yellow, light-yellow, red, purple
                   or blue
  --colors LIST    with trio or pair: one color per player
  --out FILE       the PNG to write (transparent around the player)
  --size WxH       the picture's size in pixels
  --samples N      Cycles samples (default 160)
  --glare N        with front: bands of light mirrored across the glass, N
                   times as bright (1 is light)
  --save FILE      also save the scene as a .blend, pictures packed in

In the scene, each player is an empty named Y2 (Y2.001, ...) with its parts
as children, so a player moves as one thing. The front faces -Y and the
top is +Z; one unit is a meter. A screen's picture is the image node named
"Screen" in that player's "Y2 Screen" material: point it at a movie or an
image sequence to show the interface in motion.
"""
import math
import os
import sys

import bmesh
import bpy
from mathutils import Vector

HERE = os.path.dirname(os.path.abspath(__file__))


def mm(v):
    return v * 0.001


# The body, in millimeters. Width along X, height along Z, depth along Y.
WIDTH, HEIGHT, DEPTH = 61.0, 100.0, 10.0
CORNER = 7.6          # radius of the body's corners, seen from the front
ROUND = 2.7           # how far the front and back edges are rounded over
GLASS_W, GLASS_H = 51.9, 40.2
GLASS_R = 3.0
GLASS_Z = 25.7        # the glass's center, up from the body's
SCREEN_W = 47.1       # the lit part; its height follows from 4:3
WHEEL_Z = -21.0
WHEEL_R = 18.9
BUTTON_R = 6.8
FRONT = -DEPTH / 2

# Body, wheel, the wheel's marks.
COLORS = {
    'black':  ((0.105, 0.110, 0.120), (0.012, 0.012, 0.013), (0.42, 0.42, 0.43)),
    'silver': ((0.520, 0.530, 0.540), (0.430, 0.430, 0.425), (0.10, 0.10, 0.11)),
    'teal':   ((0.230, 0.560, 0.500), (0.430, 0.430, 0.425), (0.10, 0.10, 0.11)),
    'pink':   ((0.760, 0.470, 0.500), (0.430, 0.430, 0.425), (0.10, 0.10, 0.11)),
    'yellow': ((0.850, 0.580, 0.080), (0.430, 0.430, 0.425), (0.10, 0.10, 0.11)),
    'light-yellow': ((0.880, 0.770, 0.300), (0.430, 0.430, 0.425), (0.10, 0.10, 0.11)),
    'red':    ((0.560, 0.070, 0.070), (0.430, 0.430, 0.425), (0.10, 0.10, 0.11)),
    'purple': ((0.400, 0.330, 0.620), (0.430, 0.430, 0.425), (0.10, 0.10, 0.11)),
    'blue':   ((0.170, 0.330, 0.620), (0.430, 0.430, 0.425), (0.10, 0.10, 0.11)),
}


def args():
    rest = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
    out = {}
    i = 0
    while i < len(rest):
        out[rest[i].lstrip('-')] = rest[i + 1]
        i += 2
    return out


# --- scene ---------------------------------------------------------------

def reset(w, h, samples):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    s = bpy.context.scene
    s.render.engine = 'CYCLES'
    s.cycles.device = 'CPU'
    s.cycles.samples = samples
    s.cycles.use_adaptive_sampling = True
    s.cycles.adaptive_threshold = 0.01
    s.cycles.use_denoising = True
    s.cycles.denoiser = 'OPENIMAGEDENOISE'
    s.cycles.max_bounces = 8
    s.cycles.caustics_reflective = False
    s.cycles.caustics_refractive = False
    s.render.film_transparent = True
    s.render.resolution_x = w
    s.render.resolution_y = h
    s.render.resolution_percentage = 100
    s.render.image_settings.file_format = 'PNG'
    s.render.image_settings.color_mode = 'RGBA'
    s.render.image_settings.compression = 60
    # Standard, so that the screen's colors come out as the interface drew
    # them.
    s.view_settings.view_transform = 'Standard'
    s.view_settings.look = 'None'
    world = bpy.data.worlds.new('World')
    s.world = world
    world.use_nodes = True
    bg = world.node_tree.nodes['Background']
    bg.inputs['Color'].default_value = (0.9, 0.92, 1.0, 1)
    bg.inputs['Strength'].default_value = 0.05
    return s


def link(ob, parent=None):
    bpy.context.scene.collection.objects.link(ob)
    if parent is not None:
        ob.parent = parent
    return ob


def look_at(ob, target):
    d = Vector(target) - ob.location
    ob.rotation_euler = d.to_track_quat('-Z', 'Y').to_euler()


def area(name, loc, target, size, energy, size_y=None, color=(1, 1, 1)):
    li = bpy.data.lights.new(name, 'AREA')
    li.shape = 'RECTANGLE' if size_y else 'SQUARE'
    li.size = size
    if size_y:
        li.size_y = size_y
    li.energy = energy
    li.color = color
    ob = link(bpy.data.objects.new(name, li))
    ob.location = loc
    look_at(ob, target)
    return ob


def camera(loc, target, lens=85):
    cam = bpy.data.cameras.new('Camera')
    cam.lens = lens
    cam.sensor_width = 36
    cam.clip_start = 0.005
    cam.clip_end = 20
    ob = link(bpy.data.objects.new('Camera', cam))
    ob.location = loc
    look_at(ob, target)
    bpy.context.scene.camera = ob
    return ob


def lights(key=-0.32):
    """A broad key from above (to the left unless told where: a player
    turned toward the key mirrors it in its glass), a weak fill from below,
    and two strips behind the player that draw a line of light along its
    rounded edges."""
    c = (0, 0, 0)
    area('Key', (key, -0.42, 0.40), c, 0.45, 3.2, color=(1.0, 0.97, 0.93))
    area('Fill', (0.12, -0.50, -0.30), c, 0.5, 0.9, color=(0.92, 0.95, 1.0))
    area('Rim left', (-0.30, 0.10, 0.05), c, 0.05, 2.6, size_y=0.6)
    area('Rim right', (0.30, 0.12, 0.10), c, 0.05, 3.4, size_y=0.6)
    area('Top', (0.0, -0.05, 0.38), c, 0.30, 1.2)


def glare(strength, cam_y=-0.9):
    """Two soft bands of light behind the camera, placed where the glass
    of a player seen straight on mirrors them: a broad one and a thin one
    beside it, running up to the right across the screen."""
    y = -1.25
    # A point on the glass is mirrored from this many times as far out.
    out = 1 + y / cam_y
    m = bpy.data.materials.new('Glare')
    m.use_nodes = True
    nt = m.node_tree
    nt.nodes.clear()
    coord = nt.nodes.new('ShaderNodeTexCoord')
    sep = nt.nodes.new('ShaderNodeSeparateXYZ')
    nt.links.new(coord.outputs['UV'], sep.inputs[0])
    soft = []
    for axis, edge in (('X', 0.5), ('Y', 0.25)):
        # 1 in the middle, falling to nothing at the edges.
        tent = nt.nodes.new('ShaderNodeMath')
        tent.operation = 'PINGPONG'
        tent.inputs[1].default_value = 0.5
        nt.links.new(sep.outputs[axis], tent.inputs[0])
        ramp = nt.nodes.new('ShaderNodeMapRange')
        ramp.interpolation_type = 'SMOOTHERSTEP'
        ramp.inputs['From Max'].default_value = edge
        nt.links.new(tent.outputs[0], ramp.inputs['Value'])
        soft.append(ramp)
    both = nt.nodes.new('ShaderNodeMath')
    both.operation = 'MULTIPLY'
    nt.links.new(soft[0].outputs['Result'], both.inputs[0])
    nt.links.new(soft[1].outputs['Result'], both.inputs[1])
    scale = nt.nodes.new('ShaderNodeMath')
    scale.operation = 'MULTIPLY'
    scale.inputs[1].default_value = 4.0 * strength
    nt.links.new(both.outputs[0], scale.inputs[0])
    emit = nt.nodes.new('ShaderNodeEmission')
    nt.links.new(scale.outputs[0], emit.inputs['Strength'])
    done = nt.nodes.new('ShaderNodeOutputMaterial')
    nt.links.new(emit.outputs[0], done.inputs['Surface'])

    turn = math.radians(58)
    along = Vector((math.cos(turn), 0, math.sin(turn)))
    across = Vector((-math.sin(turn), 0, math.cos(turn)))
    middle = Vector((0, y, mm(GLASS_Z) * out))
    for name, offset, width in (('Glare', -3.0, 17.0), ('Glare thin', 10.5, 3.2)):
        c = middle + across * mm(offset) * out
        a, b = along * 0.30, across * mm(width) * out / 2
        bm = bmesh.new()
        uv = bm.loops.layers.uv.new('UVMap')
        face = bm.faces.new([bm.verts.new(c + v) for v in (-a - b, a - b, a + b, -a + b)])
        for loop, st in zip(face.loops, ((0, 0), (0, 1), (1, 1), (1, 0))):
            loop[uv].uv = st
        me = bpy.data.meshes.new(name)
        bm.to_mesh(me)
        bm.free()
        ob = link(bpy.data.objects.new(name, me))
        ob.data.materials.append(m)
        ob.visible_camera = False


# --- materials -----------------------------------------------------------

def principled(name, base, rough, metallic=0.0, coat=0.0):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    p = m.node_tree.nodes['Principled BSDF']
    p.inputs['Base Color'].default_value = (*base, 1)
    p.inputs['Roughness'].default_value = rough
    p.inputs['Metallic'].default_value = metallic
    p.inputs['Coat Weight'].default_value = coat
    p.inputs['Coat Roughness'].default_value = 0.05
    return m


def body_material(color):
    """Bead-blasted, anodized aluminum: metal with a fine grain in its
    roughness."""
    m = principled('Y2 Body', color, 0.40, metallic=1.0)
    nt = m.node_tree
    p = nt.nodes['Principled BSDF']
    noise = nt.nodes.new('ShaderNodeTexNoise')
    noise.inputs['Scale'].default_value = 9000
    noise.inputs['Detail'].default_value = 2
    ramp = nt.nodes.new('ShaderNodeMapRange')
    ramp.inputs['To Min'].default_value = 0.34
    ramp.inputs['To Max'].default_value = 0.48
    nt.links.new(noise.outputs['Fac'], ramp.inputs['Value'])
    nt.links.new(ramp.outputs['Result'], p.inputs['Roughness'])
    return m


def wheel_material(color, marks, image):
    """Matte plastic with the four marks laid over it from the mask."""
    m = principled('Y2 Wheel', color, 0.46)
    nt = m.node_tree
    p = nt.nodes['Principled BSDF']
    coord = nt.nodes.new('ShaderNodeTexCoord')
    sep = nt.nodes.new('ShaderNodeSeparateXYZ')
    comb = nt.nodes.new('ShaderNodeCombineXYZ')
    mapping = nt.nodes.new('ShaderNodeMapping')
    half = 0.5 / mm(WHEEL_R)
    mapping.inputs['Scale'].default_value = (half, half, 1)
    mapping.inputs['Location'].default_value = (0.5, 0.5, 0)
    tex = nt.nodes.new('ShaderNodeTexImage')
    tex.name = 'Marks'
    tex.image = image
    tex.extension = 'CLIP'
    mix = nt.nodes.new('ShaderNodeMix')
    mix.data_type = 'RGBA'
    mix.inputs['A'].default_value = (*color, 1)
    mix.inputs['B'].default_value = (*marks, 1)
    nt.links.new(coord.outputs['Object'], sep.inputs[0])
    nt.links.new(sep.outputs['X'], comb.inputs['X'])
    nt.links.new(sep.outputs['Z'], comb.inputs['Y'])
    nt.links.new(comb.outputs[0], mapping.inputs['Vector'])
    nt.links.new(mapping.outputs[0], tex.inputs['Vector'])
    nt.links.new(tex.outputs['Color'], mix.inputs['Factor'])
    nt.links.new(mix.outputs['Result'], p.inputs['Base Color'])
    return m


def screen_material(image):
    """The lit panel: the picture as light, under the same gloss as the
    glass around it."""
    m = principled('Y2 Screen', (0.0, 0.0, 0.0), 0.05, coat=1.0)
    nt = m.node_tree
    p = nt.nodes['Principled BSDF']
    tex = nt.nodes.new('ShaderNodeTexImage')
    tex.name = 'Screen'
    tex.image = image
    tex.extension = 'EXTEND'
    tex.interpolation = 'Cubic'
    nt.links.new(tex.outputs['Color'], p.inputs['Emission Color'])
    p.inputs['Emission Strength'].default_value = 1.0
    return m


# --- shapes --------------------------------------------------------------

def rounded_outline(w, h, r, steps=14):
    """A rounded rectangle's corners in order, counterclockwise, in X and Z."""
    pts = []
    for cx, cz, start in ((w / 2 - r, h / 2 - r, 0), (-w / 2 + r, h / 2 - r, 90), (-w / 2 + r, -h / 2 + r, 180), (w / 2 - r, -h / 2 + r, 270)):
        for i in range(steps + 1):
            a = math.radians(start + 90 * i / steps)
            pts.append((cx + r * math.cos(a), cz + r * math.sin(a)))
    return pts


def slab(name, w, h, r, front, back, bevel=0.0, segments=3, steps=14):
    """A rounded rectangle from y=front to y=back, its edges rounded over."""
    bm = bmesh.new()
    outline = rounded_outline(w, h, r, steps)
    near = [bm.verts.new((mm(x), mm(front), mm(z))) for x, z in outline]
    far = [bm.verts.new((mm(x), mm(back), mm(z))) for x, z in outline]
    bm.faces.new(near)
    bm.faces.new(list(reversed(far)))
    n = len(outline)
    for i in range(n):
        j = (i + 1) % n
        bm.faces.new((near[j], near[i], far[i], far[j]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    ob = bpy.data.objects.new(name, me)
    finish(ob, bevel, segments)
    return ob


def lathe(name, profile, bevel=0.0, segments=3, around=96):
    """A shape turned around the Y axis from (radius, y) points, front
    first."""
    bm = bmesh.new()
    rings = []
    for r, y in profile:
        if r == 0:
            rings.append([bm.verts.new((0, mm(y), 0))])
        else:
            rings.append([bm.verts.new((mm(r) * math.cos(2 * math.pi * i / around), mm(y), mm(r) * math.sin(2 * math.pi * i / around))) for i in range(around)])
    for a, b in zip(rings, rings[1:]):
        for i in range(around):
            j = (i + 1) % around
            if len(a) == 1:
                bm.faces.new((a[0], b[i], b[j]))
            elif len(b) == 1:
                bm.faces.new((a[j], a[i], b[0]))
            else:
                bm.faces.new((a[j], a[i], b[i], b[j]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    ob = bpy.data.objects.new(name, me)
    finish(ob, bevel, segments)
    return ob


def finish(ob, bevel, segments):
    for p in ob.data.polygons:
        p.use_smooth = True
    if bevel:
        b = ob.modifiers.new('Bevel', 'BEVEL')
        b.width = mm(bevel)
        b.segments = segments
        b.limit_method = 'ANGLE'
        b.angle_limit = math.radians(40)
        b.harden_normals = True
    w = ob.modifiers.new('Normals', 'WEIGHTED_NORMAL')
    w.keep_sharp = True


def cut(ob, cutter):
    """Takes the cutter's shape out of the object; the cutter stays in the
    scene, hidden, so the cut can still be moved."""
    link(cutter, ob.parent)
    cutter.display_type = 'WIRE'
    cutter.hide_render = True
    cutter.hide_viewport = True
    b = ob.modifiers.new('Cut ' + cutter.name, 'BOOLEAN')
    b.operation = 'DIFFERENCE'
    b.solver = 'EXACT'
    b.object = cutter
    # The cut comes after the rounding and before the normals.
    names = [m.name for m in ob.modifiers]
    ob.modifiers.move(names.index(b.name), names.index('Normals'))


def screen_plane(image):
    w, h = SCREEN_W, SCREEN_W * 3 / 4
    y = FRONT - 0.012
    bm = bmesh.new()
    uv = bm.loops.layers.uv.new('UVMap')
    corners = [(-w / 2, -h / 2, 0, 0), (w / 2, -h / 2, 1, 0), (w / 2, h / 2, 1, 1), (-w / 2, h / 2, 0, 1)]
    face = bm.faces.new([bm.verts.new((mm(x), mm(y), mm(GLASS_Z + z))) for x, z, _, _ in corners])
    for loop, (_, _, u, v) in zip(face.loops, corners):
        loop[uv].uv = (u, v)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    if face.normal.y > 0:
        face.normal_flip()
    me = bpy.data.meshes.new('Y2 Screen')
    bm.to_mesh(me)
    bm.free()
    ob = bpy.data.objects.new('Y2 Screen', me)
    ob.data.materials.append(screen_material(image))
    return ob


def player(color='black', screen=None):
    """One player, as an empty with its parts as children."""
    body_color, wheel_color, mark_color = COLORS[color]
    root = link(bpy.data.objects.new('Y2', None))
    root.empty_display_size = mm(20)

    body = link(slab('Y2 Body', WIDTH, HEIGHT, CORNER, FRONT, -FRONT, bevel=ROUND, segments=10, steps=20), root)
    body.data.materials.append(body_material(body_color))

    # The glass sits in a pocket, level with the front.
    pocket = slab('Y2 Glass pocket', GLASS_W + 0.2, GLASS_H + 0.2, GLASS_R + 0.1, FRONT - 1, FRONT + 1.0)
    pocket.location.z = mm(GLASS_Z)
    cut(body, pocket)
    glass = link(slab('Y2 Glass', GLASS_W, GLASS_H, GLASS_R, FRONT, FRONT + 1.0, bevel=0.18), root)
    glass.location.z = mm(GLASS_Z)
    glass.data.materials.append(principled('Y2 Glass', (0.004, 0.004, 0.005), 0.05, coat=1.0))
    if screen is not None:
        link(screen_plane(screen), root)

    # The wheel, level with the front in a pocket of its own, and the
    # button in its middle, a little dished.
    pocket = lathe('Y2 Wheel pocket', [(0, FRONT - 1), (WHEEL_R + 0.12, FRONT - 1), (WHEEL_R + 0.12, FRONT + 0.9), (0, FRONT + 0.9)])
    pocket.location.z = mm(WHEEL_Z)
    cut(body, pocket)
    marks = bpy.data.images.load(os.path.join(HERE, 'wheel-icons.png'), check_existing=True)
    marks.colorspace_settings.name = 'Non-Color'
    wheel = link(lathe('Y2 Wheel', [(BUTTON_R + 0.1, FRONT + 0.9), (BUTTON_R + 0.1, FRONT + 0.02), (WHEEL_R, FRONT + 0.02), (WHEEL_R, FRONT + 0.9)], bevel=0.25), root)
    wheel.location.z = mm(WHEEL_Z)
    wheel.data.materials.append(wheel_material(wheel_color, mark_color, marks))
    dish = [(0, FRONT + 0.38)] + [(BUTTON_R * t, FRONT + 0.38 - 0.28 * t * t) for t in (0.25, 0.5, 0.75, 0.93)] + [(BUTTON_R, FRONT + 0.06), (BUTTON_R, FRONT + 0.9), (0, FRONT + 0.9)]
    button = link(lathe('Y2 Button', dish, bevel=0.2), root)
    button.location.z = mm(WHEEL_Z)
    button.data.materials.append(body_material(body_color) if color == 'black' else principled('Y2 Button', body_color, 0.42))

    # Two keys on the right edge: a long one and a short one below it.
    for name, z, length in (('Y2 Key long', 28.6, 18.2), ('Y2 Key short', 8.2, 8.5)):
        key = link(slab(name, 2.7, length, 1.3, 0, 1.4, bevel=0.35), root)
        key.rotation_euler = (0, 0, math.radians(-90))
        key.location = (mm(WIDTH / 2 - 0.9), 0, mm(z))
        key.data.materials.append(body.data.materials[0])

    # Along the bottom edge: the headphone jack, USB-C, and the speaker.
    def down(ob, x):
        ob.rotation_euler = (math.radians(-90), 0, 0)
        ob.location = (mm(x), 0, mm(-HEIGHT / 2 + 3))
        cut(body, ob)
    down(lathe('Y2 Jack', [(0, -6), (1.8, -6), (1.8, 6), (0, 6)], around=40), -19)
    down(slab('Y2 USB-C', 8.6, 2.8, 1.38, -6, 6, steps=8), 0)
    for i in range(6):
        down(lathe('Y2 Speaker hole', [(0, -6), (0.55, -6), (0.55, 1), (0, 1)], around=16), 12 + i * 2.0)
    dark = principled('Y2 Inside', (0.004, 0.004, 0.004), 0.6)
    for name, x, w, h in (('Y2 Jack floor', -19, 3.6, 3.6), ('Y2 USB-C floor', 0, 8.6, 2.8)):
        floor = link(slab(name, w, h, min(w, h) / 2 - 0.02, -0.2, 0.2, steps=8), root)
        floor.rotation_euler = (math.radians(-90), 0, 0)
        floor.location = (mm(x), 0, mm(-HEIGHT / 2 + 2.4))
        floor.data.materials.append(dark)
    return root


def load_screen(path):
    img = bpy.data.images.load(os.path.abspath(path))
    img.colorspace_settings.name = 'sRGB'
    return img


# --- shots ---------------------------------------------------------------

def shot_hero(a):
    p = player(a.get('color', 'black'), load_screen(a['screen']))
    p.rotation_euler = (math.radians(-9), math.radians(-4), math.radians(-27))
    camera((0.0, -0.62, 0.035), (0.0, 0, -0.001), lens=172)


def shot_front(a):
    player(a.get('color', 'black'), load_screen(a['screen']))
    camera((0.0, -0.9, 0.0), (0, 0, 0), lens=150)


def several(a, count):
    screens = a['screens'].split(',')
    colors = a.get('colors', ','.join(['black'] * count)).split(',')
    return [player(colors[i], load_screen(screens[i])) for i in range(count)]


def shot_trio(a):
    left, middle, right = several(a, 3)
    left.location = (mm(-56), mm(22), mm(-3))
    left.rotation_euler = (math.radians(-6), 0, math.radians(-24))
    right.location = (mm(56), mm(22), mm(-3))
    right.rotation_euler = (math.radians(-6), 0, math.radians(24))
    middle.rotation_euler = (math.radians(-6), 0, 0)
    camera((0.0, -0.80, 0.05), (0.0, 0, -0.002), lens=135)


def shot_pair(a):
    front, behind = several(a, 2)
    front.location = (mm(-20), 0, mm(-4))
    front.rotation_euler = (math.radians(-7), 0, math.radians(-16))
    behind.location = (mm(34), mm(34), mm(4))
    behind.rotation_euler = (math.radians(-7), 0, math.radians(20))
    camera((0.0, -0.72, 0.05), (mm(6), 0, 0), lens=105)


def shot_edge(a):
    p = player(a.get('color', 'black'), load_screen(a['screen']))
    p.rotation_euler = (math.radians(-58), 0, math.radians(18))
    camera((0.0, -0.60, -0.02), (0.0, 0, 0.0), lens=170)


SHOTS = {'hero': shot_hero, 'front': shot_front, 'trio': shot_trio, 'pair': shot_pair, 'edge': shot_edge}
SIZES = {'hero': (1500, 1800), 'front': (1200, 1800), 'trio': (2400, 1500), 'pair': (2000, 1700), 'edge': (1800, 1300)}


def main():
    a = args()
    shot = a.get('shot', 'hero')
    w, h = (int(v) for v in a['size'].split('x')) if 'size' in a else SIZES[shot]
    scene = reset(w, h, int(a.get('samples', 160)))
    lights({'hero': 0.32, 'trio': 0.0, 'pair': 0.0}.get(shot, -0.32))
    SHOTS[shot](a)
    if 'glare' in a:
        glare(float(a['glare']))
    if 'save' in a:
        bpy.ops.file.pack_all()
        bpy.ops.wm.save_as_mainfile(filepath=os.path.abspath(a['save']), compress=True)
    if 'out' in a:
        scene.render.filepath = os.path.abspath(a['out'])
        bpy.ops.render.render(write_still=True)


main()
