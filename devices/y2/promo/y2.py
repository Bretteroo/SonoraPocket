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

  --shot NAME      hero (three-quarter view), mark (the same from the other
                   side, facing right), front (straight on), trio
                   (three players fanned), pair (two, one behind the other),
                   edge (lying back, seen from below its bottom edge),
                   lineage (two older controllers and the Y2 walking in a
                   line; --first and --second are pictures of the older
                   two's fronts, transparent around them)
  --screen FILE    the 480x360 picture on the screen
  --screens LIST   with trio or pair: one picture per player
  --color NAME     black, silver, teal, pink, yellow, light-yellow, red, purple
                   or blue
  --colors LIST    with trio or pair: one color per player
  --out FILE       the PNG to write (transparent around the player)
  --size WxH       the picture's size in pixels
  --samples N      Cycles samples (default 160)
  --lens MM        front only: the camera's lens (default 150; longer fills the frame)
  --glare N        how bright the light mirrored in each glass is (default
                   0.25; 0 for none)
  --save FILE      also save the scene as a .blend, pictures packed in
  --gltf FILE      instead of rendering, write the players and the camera as
                   a binary glTF (.glb), for a web page to draw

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
ROUND = 3.0           # how far the front edge is rounded over
ROUND_BACK = 5.6      # and the back edge: seen edge on, the case is nearly a pill
SEAM = 0.22           # where the flat front meets the rounding, back from the front
GLASS_W, GLASS_H = 51.9, 40.2
GLASS_R = 3.0
GLASS_Z = 25.7        # the glass's center, up from the body's
SCREEN_W = 47.1       # the lit part; its height follows from 4:3
WHEEL_Z = -21.0
WHEEL_R = 18.9
BUTTON_R = 6.8
FRONT = -DEPTH / 2

# Body, wheel, the wheel's marks: measured from the maker's own pictures of
# each color, whose names are the maker's too (its blue is a turquoise).
WHITE, GRAY = (0.560, 0.560, 0.574), (0.090, 0.092, 0.102)
COLORS = {
    'black':  ((0.105, 0.110, 0.125), (0.008, 0.008, 0.010), (0.170, 0.185, 0.215)),
    'silver': ((0.550, 0.565, 0.630), WHITE, GRAY),
    'teal':   ((0.380, 0.535, 0.555), WHITE, GRAY),
    'pink':   ((0.650, 0.470, 0.555), WHITE, GRAY),
    'yellow': ((0.800, 0.460, 0.010), WHITE, GRAY),
    'light-yellow': ((0.875, 0.705, 0.118), WHITE, GRAY),
    'red':    ((0.700, 0.033, 0.030), WHITE, GRAY),
    'purple': ((0.700, 0.425, 0.680), WHITE, GRAY),
    'blue':   ((0.085, 0.650, 0.590), WHITE, GRAY),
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


def players():
    return [ob for ob in bpy.context.scene.objects if ob.type == 'EMPTY' and ob.name.startswith('Y2')]


def glass_of(player):
    return [ob for ob in player.children if ob.name.split('.')[0] in ('Y2 Glass', 'Y2 Screen')]


def mirrored(player, cam, z=GLASS_Z):
    """A point on a player's front, `z` millimeters up it (the middle of
    the glass unless told), which way a ray from the camera leaves there,
    and how far the camera's image in the front is behind it."""
    m = player.matrix_world
    at = m @ Vector((0, mm(FRONT), mm(z)))
    normal = (m.to_3x3() @ Vector((0, -1, 0))).normalized()
    eye = cam.matrix_world.translation
    image = eye - 2 * (eye - at).dot(normal) * normal
    return at, (at - image).normalized(), (at - image).length


def lights(glare_strength):
    """Light from the upper left, as the maker's own pictures have it: a
    key and a strip along the left edge, a sheet of light before each
    player that lays a sheen across its case, and glare on each glass."""
    bpy.context.view_layer.update()
    cam = bpy.context.scene.camera
    c = (0, 0, 0)
    key = area('Key', (-0.40, -0.42, 0.36), c, 0.45, 2.0, color=(1.0, 0.98, 0.95))
    area('Fill', (0.12, -0.50, -0.30), c, 0.5, 0.4, color=(0.92, 0.95, 1.0))
    area('Rim left', (-0.34, -0.03, 0.04), c, 0.06, 1.5, size_y=0.6)
    area('Rim right', (0.30, 0.12, 0.10), c, 0.05, 0.4, size_y=0.6)
    area('Top', (0.0, -0.05, 0.38), c, 0.30, 0.4)

    # The glass takes its light from the glare alone: the studio would lie
    # over the picture as a haze, and the key as a hard white square.
    unlit = bpy.data.collections.new('Glass')
    for p in players():
        for ob in glass_of(p):
            unlit.objects.link(ob)
    for item in unlit.collection_objects:
        item.light_linking.link_state = 'EXCLUDE'
    key.light_linking.receiver_collection = unlit

    studio().light_linking.receiver_collection = unlit
    for p in players():
        card(p, cam)
        if glare_strength > 0:
            glare(p, cam, glare_strength)


def emitter(name, strength_from, clear=False):
    """A material that only gives light, as bright as the node tree built
    by `strength_from` says. A clear one lets rays through as well, so it
    hides nothing from a surface it does not light."""
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nt = m.node_tree
    nt.nodes.clear()
    emit = nt.nodes.new('ShaderNodeEmission')
    nt.links.new(strength_from(nt), emit.inputs['Strength'])
    last = emit.outputs[0]
    if clear:
        through = nt.nodes.new('ShaderNodeBsdfTransparent')
        add = nt.nodes.new('ShaderNodeAddShader')
        nt.links.new(last, add.inputs[0])
        nt.links.new(through.outputs[0], add.inputs[1])
        last = add.outputs[0]
    done = nt.nodes.new('ShaderNodeOutputMaterial')
    nt.links.new(last, done.inputs['Surface'])
    return m


def studio():
    """A dim shell around the front of the scene, so that nothing a
    player mirrors is quite black."""
    bm = bmesh.new()
    bmesh.ops.create_uvsphere(bm, u_segments=48, v_segments=24, radius=1.7)
    bmesh.ops.delete(bm, geom=[v for v in bm.verts if v.co.y > 0.45], context='VERTS')
    me = bpy.data.meshes.new('Studio')
    bm.to_mesh(me)
    bm.free()

    def strength(nt):
        value = nt.nodes.new('ShaderNodeValue')
        value.outputs[0].default_value = 0.2
        return value.outputs[0]

    ob = link(bpy.data.objects.new('Studio', me))
    ob.data.materials.append(emitter('Studio', strength))
    ob.visible_camera = False
    ob.visible_shadow = False
    return ob


def card(player, cam):
    """A sheet of light close in front of one player, where its face
    mirrors it to the camera: bright up and to the left, dark down and to
    the right, with the slope between lying across the face as a sheen. It
    has to be close, since the metal is too rough to show a slope in
    anything far off. The edges of the case see the far parts of it, which
    lights the left and top edges and leaves the others dark. The camera
    looks through it, and it lights this player's case and nothing else."""
    at, out, eye = mirrored(player, cam, WHEEL_Z / 2)
    near = 0.12
    c = at + out * near
    axes = cam.matrix_world.to_3x3()
    slope = axes @ Vector((-0.80, 0.60, 0))
    slope = (slope - slope.dot(out) * out).normalized()
    side = out.cross(slope).normalized()

    def strength(nt):
        geo = nt.nodes.new('ShaderNodeNewGeometry')
        off = nt.nodes.new('ShaderNodeVectorMath')
        off.operation = 'SUBTRACT'
        off.inputs[1].default_value = c
        nt.links.new(geo.outputs['Position'], off.inputs[0])
        dot = nt.nodes.new('ShaderNodeVectorMath')
        dot.operation = 'DOT_PRODUCT'
        dot.inputs[1].default_value = slope
        nt.links.new(off.outputs[0], dot.inputs[0])
        ramp = nt.nodes.new('ShaderNodeMapRange')
        ramp.interpolation_type = 'SMOOTHSTEP'
        for name, v in (('From Min', -0.060), ('From Max', 0.060), ('To Min', 0.10), ('To Max', 1.32)):
            ramp.inputs[name].default_value = v
        nt.links.new(dot.outputs['Value'], ramp.inputs['Value'])
        return ramp.outputs['Result']

    bm = bmesh.new()
    bm.faces.new([bm.verts.new(c + v) for v in (-slope * 0.4 - side * 0.4, slope * 0.4 - side * 0.4, slope * 0.4 + side * 0.4, -slope * 0.4 + side * 0.4)])
    me = bpy.data.meshes.new('Card')
    bm.to_mesh(me)
    bm.free()
    ob = link(bpy.data.objects.new('Card', me))
    ob.data.materials.append(emitter('Card', strength, clear=True))
    ob.visible_camera = False
    ob.visible_shadow = False
    own = bpy.data.collections.new('Card on ' + player.name)
    for part in player.children:
        if part not in glass_of(player) and not part.hide_render:
            own.objects.link(part)
    ob.light_linking.receiver_collection = own


def glare(player, cam, strength):
    """One broad light placed where this player's glass mirrors it to the
    camera, as the maker's pictures have it: it lies faintly over the upper
    left of the glass and stops at a straight edge that runs from the top,
    right of the middle, down to the left. It lights that glass and nothing
    else."""
    at, out, eye = mirrored(player, cam)
    far = 1.25
    # A point on the glass is mirrored from this many times as far out.
    spread = (eye + far) / eye

    def fading(nt):
        # Full at the edge, less the farther from it.
        coord = nt.nodes.new('ShaderNodeTexCoord')
        sep = nt.nodes.new('ShaderNodeSeparateXYZ')
        nt.links.new(coord.outputs['UV'], sep.inputs[0])
        ramp = nt.nodes.new('ShaderNodeMapRange')
        ramp.inputs['To Min'].default_value = 4.0 * strength
        ramp.inputs['To Max'].default_value = 1.2 * strength
        nt.links.new(sep.outputs['X'], ramp.inputs['Value'])
        return ramp.outputs['Result']

    only = bpy.data.collections.new('Glare on ' + player.name)
    for ob in glass_of(player):
        only.objects.link(ob)
    turn = math.radians(52)
    axes = player.matrix_world.to_3x3()
    along = (axes @ Vector((math.cos(turn), 0, math.sin(turn)))).normalized()
    across = (axes @ Vector((-math.sin(turn), 0, math.cos(turn)))).normalized()
    # Square to the ray, so the light is seen face on.
    along = (along - along.dot(out) * out).normalized()
    across = (across - across.dot(out) * out).normalized()
    # Where the edge meets the top of the glass.
    top = axes @ Vector((mm(0.12 * GLASS_W), 0, mm(GLASS_H / 2)))
    c = at + out * far + top * spread
    a, b = along * 0.40, across * mm(60) * spread
    bm = bmesh.new()
    uv = bm.loops.layers.uv.new('UVMap')
    face = bm.faces.new([bm.verts.new(c + v) for v in (-a, a, a + b, -a + b)])
    for loop, st in zip(face.loops, ((0, 0), (0, 1), (1, 1), (1, 0))):
        loop[uv].uv = st
    me = bpy.data.meshes.new('Glare')
    bm.to_mesh(me)
    bm.free()
    ob = link(bpy.data.objects.new('Glare', me))
    # Clear, or the case would mirror it as a black shape.
    ob.data.materials.append(emitter('Glare', fading, clear=True))
    ob.visible_camera = False
    ob.visible_shadow = False
    ob.light_linking.receiver_collection = only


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


def body_material(color, seam=False):
    """Bead-blasted, anodized aluminum: metal with a fine grain in its
    roughness."""
    m = principled('Y2 Body', color, 0.40, metallic=1.0)
    nt = m.node_tree
    p = nt.nodes['Principled BSDF']
    noise = nt.nodes.new('ShaderNodeTexNoise')
    noise.inputs['Scale'].default_value = 4000
    noise.inputs['Detail'].default_value = 2
    ramp = nt.nodes.new('ShaderNodeMapRange')
    ramp.inputs['To Min'].default_value = 0.20
    ramp.inputs['To Max'].default_value = 0.30
    nt.links.new(noise.outputs['Fac'], ramp.inputs['Value'])
    nt.links.new(ramp.outputs['Result'], p.inputs['Roughness'])
    # The grain of the blasted surface, as specks a little lighter and
    # darker than the color. (Roughening the surface itself to make it
    # scatters the light so widely that the sheen across the case goes.)
    grain = nt.nodes.new('ShaderNodeTexNoise')
    grain.inputs['Scale'].default_value = 3000
    grain.inputs['Detail'].default_value = 2
    grain.inputs['Roughness'].default_value = 0.7
    speck = nt.nodes.new('ShaderNodeMapRange')
    speck.inputs['From Min'].default_value = 0.3
    speck.inputs['From Max'].default_value = 0.7
    speck.inputs['To Min'].default_value = 0.86
    speck.inputs['To Max'].default_value = 1.14
    # In the object's own meters: left to itself the noise is stretched
    # over the part, and far too fine to see.
    where = nt.nodes.new('ShaderNodeTexCoord')
    nt.links.new(where.outputs['Object'], grain.inputs['Vector'])
    nt.links.new(where.outputs['Object'], noise.inputs['Vector'])
    nt.links.new(grain.outputs['Fac'], speck.inputs['Value'])
    tint = nt.nodes.new('ShaderNodeVectorMath')
    tint.operation = 'SCALE'
    tint.inputs[0].default_value = color
    nt.links.new(speck.outputs['Result'], tint.inputs['Scale'])
    nt.links.new(tint.outputs['Vector'], p.inputs['Base Color'])
    if seam:
        # A thin dark line around the side, where the plate meets the shell.
        sep = nt.nodes.new('ShaderNodeSeparateXYZ')
        nt.links.new(where.outputs['Object'], sep.inputs[0])
        near = nt.nodes.new('ShaderNodeMath')
        near.operation = 'COMPARE'
        near.inputs[1].default_value = mm(FRONT + SEAM)
        near.inputs[2].default_value = mm(0.07)
        nt.links.new(sep.outputs['Y'], near.inputs[0])
        dark = nt.nodes.new('ShaderNodeMix')
        dark.data_type = 'RGBA'
        dark.inputs['B'].default_value = (0.004, 0.004, 0.005, 1)
        nt.links.new(near.outputs[0], dark.inputs['Factor'])
        nt.links.new(tint.outputs['Vector'], dark.inputs['A'])
        nt.links.new(dark.outputs['Result'], p.inputs['Base Color'])
    return m


def wheel_material(color, marks, image):
    """Matte plastic with the four marks laid over it from the mask."""
    m = principled('Y2 Wheel', color, 0.46)
    nt = m.node_tree
    p = nt.nodes['Principled BSDF']
    if max(color) < 0.05:
        # A black wheel mirrors enough of the studio to turn gray.
        p.inputs['Specular IOR Level'].default_value = 0.2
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


def slab(name, w, h, r, front, back, bevel=0.0, segments=3, steps=14, back_bevel=None):
    """A rounded rectangle from y=front to y=back, its edges rounded over,
    the back edge by `back_bevel` if that is given."""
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
    if back_bevel is None:
        finish(ob, bevel, segments)
    else:
        n = len(outline)
        ob.vertex_groups.new(name='Front').add(list(range(n)), 1.0, 'REPLACE')
        ob.vertex_groups.new(name='Back').add(list(range(n, 2 * n)), 1.0, 'REPLACE')
        finish(ob, bevel, segments, {'Front': bevel, 'Back': back_bevel})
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


def finish(ob, bevel, segments, groups=None):
    """Rounds the object's sharp edges over by `bevel`, or the edges in
    each of `groups` (vertex group to width) by that group's width."""
    for p in ob.data.polygons:
        p.use_smooth = True
    for group, width in (groups or {None: bevel}).items():
        if not width:
            continue
        b = ob.modifiers.new('Bevel ' + group if group else 'Bevel', 'BEVEL')
        b.width = mm(width)
        b.segments = segments
        if group:
            b.limit_method = 'VGROUP'
            b.vertex_group = group
            # The flat faces beside the turn count for more than the turn
            # does, so they stay flat right up to it.
            b.face_strength_mode = 'FSTR_AFFECTED'
        else:
            b.limit_method = 'ANGLE'
            b.angle_limit = math.radians(40)
        b.harden_normals = not group
    w = ob.modifiers.new('Normals', 'WEIGHTED_NORMAL')
    w.keep_sharp = True
    w.use_face_influence = bool(groups)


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

    body = link(slab('Y2 Body', WIDTH, HEIGHT, CORNER, FRONT, -FRONT, bevel=ROUND, segments=16, steps=20, back_bevel=ROUND_BACK), root)
    body.data.materials.append(body_material(body_color, seam=True))
    plain = body_material(body_color)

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
    button.data.materials.append(plain)

    # Two keys on the right edge: a long one and a short one below it.
    for name, z, length in (('Y2 Key long', 28.6, 18.2), ('Y2 Key short', 8.2, 8.5)):
        key = link(slab(name, 2.7, length, 1.3, 0, 1.4, bevel=0.35), root)
        key.rotation_euler = (0, 0, math.radians(-90))
        # On the narrow band between the two roundings.
        key.location = (mm(WIDTH / 2 - 0.9), mm(-1.3), mm(z))
        key.data.materials.append(plain)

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


def shot_mark(a):
    """The hero's view from the other side, turned a little further: for a
    small mark with words at its right, which it faces."""
    p = player(a.get('color', 'black'), load_screen(a['screen']))
    p.rotation_euler = (math.radians(-7), math.radians(4), math.radians(33))
    camera((0.0, -0.62, 0.035), (0.0, 0, -0.001), lens=172)


def shot_front(a):
    player(a.get('color', 'black'), load_screen(a['screen']))
    camera((0.0, -0.9, 0.0), (0, 0, 0), lens=float(a.get('lens', 150)))


def several(a, count):
    screens = a['screens'].split(',')
    colors = a.get('colors', ','.join(['black'] * count)).split(',')
    return [player(colors[i], load_screen(screens[i])) for i in range(count)]


def shot_trio(a):
    left, middle, right = several(a, 3)
    left.location = (mm(-56), mm(22), mm(-0.6))
    left.rotation_euler = (math.radians(-6), 0, math.radians(-24))
    right.location = (mm(56), mm(22), mm(-0.6))
    right.rotation_euler = (math.radians(-6), 0, math.radians(24))
    middle.rotation_euler = (math.radians(-6), 0, 0)
    camera((0.0, -0.80, -0.01), (0.0, 0, -0.002), lens=135)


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


def face_material(name, image, side):
    """A flat front drawn as a picture: its colors, a little gloss, and the
    outline the picture's transparency gives it."""
    m = principled(name, side, 0.38)
    nt = m.node_tree
    p = nt.nodes['Principled BSDF']
    tex = nt.nodes.new('ShaderNodeTexImage')
    tex.image = image
    tex.extension = 'CLIP'
    tex.interpolation = 'Cubic'
    nt.links.new(tex.outputs['Color'], p.inputs['Base Color'])
    nt.links.new(tex.outputs['Color'], p.inputs['Emission Color'])
    p.inputs['Emission Strength'].default_value = 0.12
    nt.links.new(tex.outputs['Alpha'], p.inputs['Alpha'])
    return m


def drawn(name, path, width, depth, corner, side):
    """A controller given as a picture of its front (transparent around
    it): a rounded case `width` millimeters across, as tall as the picture
    says, with the picture on its face."""
    image = load_screen(path)
    w = width
    h = width * image.size[1] / image.size[0]
    root = link(bpy.data.objects.new(name, None))
    root.empty_display_size = mm(20)
    # Its face toward -Y at y=0, like the Y2's, and its middle at the origin.
    body = link(slab(name + ' Body', w - 0.4, h - 0.4, max(corner - 0.2, 0.3), 0, depth, bevel=min(2.0, corner * 0.6) if corner > 1 else 0.6, segments=6, steps=16), root)
    body.data.materials.append(principled(name + ' Case', side, 0.45))
    bm = bmesh.new()
    uv = bm.loops.layers.uv.new('UVMap')
    corners = [(-w / 2, -h / 2, 0, 0), (w / 2, -h / 2, 1, 0), (w / 2, h / 2, 1, 1), (-w / 2, h / 2, 0, 1)]
    face = bm.faces.new([bm.verts.new((mm(x), mm(-0.05), mm(z))) for x, z, _, _ in corners])
    for loop, (_, _, u, v) in zip(face.loops, corners):
        loop[uv].uv = (u, v)
    if face.normal.y > 0:
        face.normal_flip()
    me = bpy.data.meshes.new(name + ' Face')
    bm.to_mesh(me)
    bm.free()
    front = link(bpy.data.objects.new(name + ' Face', me), root)
    front.data.materials.append(face_material(name + ' Face', image, side))
    return root, h


def shot_lineage(a):
    """Three generations in a row, each nearer than the last and turned
    toward the others: the controller given by --first far back on the
    left, the one given by --second in the middle, and the Y2 in front on
    the right. --first and --second are pictures of the two fronts,
    transparent around them."""
    first, first_h = drawn('First', a['first'], float(a.get('first-width', 160)), 26, float(a.get('first-corner', 10)), (0.86, 0.86, 0.85))
    second, second_h = drawn('Second', a['second'], float(a.get('second-width', 101)), 17, float(a.get('second-corner', 1.5)), (0.62, 0.63, 0.64))
    y2 = player(a.get('color', 'black'), load_screen(a['screen']))
    # They walk in a line toward the front right, each turned the way the
    # line goes, on one floor (z = -60 mm). The camera's eye is at the
    # floor, so the floor is one line across the picture: the horizon all
    # three stand on.
    floor = -60
    turn = math.radians(float(a.get('turn', 32)))
    for ob, x, y, h in ((first, -470, 1100, first_h), (second, -185, 560, second_h), (y2, 0, 0, HEIGHT)):
        ob.location = (mm(x), mm(y), mm(floor + h / 2))
        ob.rotation_euler = (0, 0, turn)
    camera((mm(-70), -0.33, mm(floor + 1)), (mm(-90), mm(450), mm(floor + 90)), lens=float(a.get('lens', 30)))
    # The studio lights sit close around the Y2; the two behind it get a
    # key of their own from the same side.
    area('Key far', (-1.1, 0.2, 0.6), (-0.3, 1.0, -0.02), 1.0, 9.0, color=(1.0, 0.98, 0.95))
    area('Fill far', (0.5, 0.0, 0.1), (-0.3, 1.0, -0.02), 1.0, 2.5, color=(0.92, 0.95, 1.0))


SHOTS = {'hero': shot_hero, 'mark': shot_mark, 'front': shot_front, 'trio': shot_trio, 'pair': shot_pair, 'edge': shot_edge, 'lineage': shot_lineage}
SIZES = {'hero': (1500, 1800), 'front': (1200, 1800), 'trio': (2400, 1500), 'pair': (2000, 1700), 'edge': (1800, 1300), 'lineage': (2400, 1200)}


def main():
    a = args()
    shot = a.get('shot', 'hero')
    w, h = (int(v) for v in a['size'].split('x')) if 'size' in a else SIZES[shot]
    scene = reset(w, h, int(a.get('samples', 160)))
    SHOTS[shot](a)
    if 'gltf' in a:
        # The players and the camera alone, for drawing in a web page: the
        # lights, the studio, and the glare are this renderer's own.
        bpy.context.view_layer.update()
        # The wheel's marks are a mask the exporter cannot carry; the page
        # lays them on itself.
        for m in bpy.data.materials:
            if m.name.startswith('Y2 Wheel'):
                for node in [n for n in m.node_tree.nodes if n.type == 'TEX_IMAGE']:
                    m.node_tree.nodes.remove(node)
        bpy.ops.export_scene.gltf(filepath=os.path.abspath(a['gltf']), export_format='GLB', use_visible=True,
                                  export_apply=True, export_cameras=True, export_lights=False,
                                  export_image_format='WEBP', export_image_quality=88)
        return
    lights(float(a.get('glare', 0.25)))
    if 'save' in a:
        bpy.ops.file.pack_all()
        bpy.ops.wm.save_as_mainfile(filepath=os.path.abspath(a['save']), compress=True)
    if 'out' in a:
        scene.render.filepath = os.path.abspath(a['out'])
        bpy.ops.render.render(write_still=True)


main()
