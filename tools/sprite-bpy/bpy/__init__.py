"""A stand-in for the part of Blender's `bpy` that a sprite kit uses, drawing with `sculta sprite`.

A recipe written for headless Blender runs unchanged:

    pip install mathutils numpy pillow
    PYTHONPATH=tools/sprite-bpy SCULTA=target/release/sculta python3 recipe.py

It keeps the scene in Python. `bpy.ops.render.render` turns it into one `sculta sprite` job:
the picture, the team mask (materials named mask_on / mask_off) or the shadow (a shadow
catcher plane in the scene). Anything it does not know raises, so nothing is silently dropped.

SCULTA_SPP   multiplies the recipe's Cycles samples (default 1)
SCULTA_JOBS  keeps the job files in this folder, for looking at
"""
import json
import math
import os
import shutil
import subprocess
import sys
import tempfile
from types import SimpleNamespace

from mathutils import Euler, Matrix, Quaternion, Vector


class BVHTree:
    """`mathutils.bvhtree.BVHTree`, as far as recipes use it: which polygons of two
    shapes cut through each other. The pip `mathutils` package leaves it out."""

    def __init__(self, verts, polygons):
        self.triangles = []
        for i, f in enumerate(polygons):
            for a, b in zip(f[1:], f[2:]):
                t = (Vector(verts[f[0]]), Vector(verts[a]), Vector(verts[b]))
                lo, hi = [min(p[k] for p in t) for k in range(3)], [max(p[k] for p in t) for k in range(3)]
                self.triangles.append((lo[0], hi[0], lo, hi, t, i))
        self.triangles.sort(key=lambda t: t[0])

    @classmethod
    def FromPolygons(cls, vertices, polygons, **_):
        return cls(vertices, polygons)

    def overlap(self, other):
        from mathutils.geometry import intersect_ray_tri

        def pierces(a, b):
            return any((hit := intersect_ray_tri(*b, a[(k + 1) % 3] - a[k], a[k], True)) is not None
                       and (hit - a[k]).length <= (a[(k + 1) % 3] - a[k]).length for k in range(3))
        pairs = set()
        for x0, x1, lo, hi, t, i in self.triangles:
            for y0, _, lo2, hi2, u, j in other.triangles:
                if y0 > x1:
                    break
                if all(lo[k] <= hi2[k] and lo2[k] <= hi[k] for k in range(3)) and (pierces(t, u) or pierces(u, t)):
                    pairs.add((i, j))
        return list(pairs)


sys.modules.setdefault('mathutils.bvhtree', SimpleNamespace(BVHTree=BVHTree))


class Bag:
    """Settings that are only stored; the renderer reads what it needs."""

    def __init__(self, **values):
        self.__dict__.update(values)


class Named(list):
    """A Blender ID collection: by index or name, unique names."""

    def __init__(self, make):
        super().__init__()
        self.make = make

    def unique(self, name):
        taken, n, out = {x.name for x in self}, 0, name
        while out in taken:
            n += 1
            out = '%s.%03d' % (name, n)
        return out

    def new(self, name, *args):
        item = self.make(self.unique(name), *args)
        self.append(item)
        return item

    def get(self, name, default=None):
        return next((x for x in self if x.name == name), default)

    def __getitem__(self, key):
        if isinstance(key, str):
            found = self.get(key)
            if found is None:
                raise KeyError(key)
            return found
        return super().__getitem__(key)

    def __contains__(self, key):
        return self.get(key) is not None if isinstance(key, str) else super().__contains__(key)

    def remove(self, item, **_):
        super().remove(item)


# ---------------------------------------------------------------- material nodes

class Socket:
    def __init__(self, node, name, kind, value):
        self.node, self.name, self.type, self.default_value, self.links = node, name, kind, value, []


class Sockets(list):
    def __getitem__(self, key):
        if isinstance(key, str):
            for s in self:
                if s.name == key:
                    return s
            raise KeyError(key)
        return super().__getitem__(key)


def _sockets(node, spec):
    return Sockets(Socket(node, name, kind, list(value) if isinstance(value, tuple) else value) for name, kind, value in spec)


def V(name, value=0.0):
    return (name, 'VALUE', value)


def C(name, value=(0.8, 0.8, 0.8, 1.0)):
    return (name, 'RGBA', value)


def X(name, value=(0.0, 0.0, 0.0)):
    return (name, 'VECTOR', value)


# type: (inputs, outputs)
NODES = {
    'ShaderNodeTexCoord': ([], [X('Generated'), X('Normal'), X('UV'), X('Object')]),
    'ShaderNodeTexNoise': ([X('Vector'), V('W'), V('Scale', 5.0), V('Detail', 2.0), V('Roughness', .5), V('Lacunarity', 2.0), V('Distortion')],
                           [V('Fac'), C('Color')]),
    'ShaderNodeMath': ([V('Value', .5), V('Value', .5), V('Value', .5)], [V('Value')]),
    'ShaderNodeVectorMath': ([X('Vector'), X('Vector'), X('Vector'), V('Scale', 1.0)], [X('Vector'), V('Value')]),
    'ShaderNodeSeparateXYZ': ([X('Vector')], [V('X'), V('Y'), V('Z')]),
    'ShaderNodeValToRGB': ([V('Fac', .5)], [C('Color'), V('Alpha')]),
    'ShaderNodeMapRange': ([V('Value', 1.0), V('From Min'), V('From Max', 1.0), V('To Min'), V('To Max', 1.0)], [V('Result')]),
    'ShaderNodeMix': ([V('Factor', .5), X('Factor'), V('A'), V('B'), X('A'), X('B'), C('A'), C('B')], [V('Result'), X('Result'), C('Result')]),
    'ShaderNodeBump': ([V('Strength', 1.0), V('Distance', 1.0), V('Filter Width', 1.0), V('Height', 1.0), X('Normal')], [X('Normal')]),
    'ShaderNodeBsdfPrincipled': ([C('Base Color'), V('Metallic'), V('Roughness', .5), V('IOR', 1.5), V('Alpha', 1.0), X('Normal'),
                                  C('Emission Color', (1.0, 1.0, 1.0, 1.0)), V('Emission Strength')], [('BSDF', 'SHADER', None)]),
    'ShaderNodeEmission': ([C('Color'), V('Strength', 1.0)], [('Emission', 'SHADER', None)]),
    'ShaderNodeOutputMaterial': ([('Surface', 'SHADER', None)], []),
    'ShaderNodeBackground': ([C('Color', (.05, .05, .05, 1.0)), V('Strength', 1.0)], [('Background', 'SHADER', None)]),
}
MATH_OPS = ('ADD', 'SUBTRACT', 'MULTIPLY', 'DIVIDE', 'POWER', 'ABSOLUTE', 'MINIMUM', 'MAXIMUM', 'SINE')


class Node:
    def __init__(self, kind):
        if kind not in NODES:
            raise NotImplementedError('material node %s is not supported by the Sculta stand-in' % kind)
        inputs, outputs = NODES[kind]
        self.kind, self.inputs, self.outputs = kind, _sockets(self, inputs), _sockets(self, outputs)
        self.operation, self.data_type, self.interpolation_type, self.clamp = 'ADD', 'FLOAT', 'LINEAR', False
        self.bl_rna = Bag(properties={'operation': Bag(enum_items=MATH_OPS)})
        if kind == 'ShaderNodeValToRGB':
            self.color_ramp = Bag(elements=[Bag(position=0.0, color=[0, 0, 0, 1]), Bag(position=1.0, color=[1, 1, 1, 1])])


class Nodes(list):
    def new(self, kind):
        self.append(Node(kind))
        return self[-1]

    def __getitem__(self, key):
        if key == 'Principled BSDF':
            return next(n for n in self if n.kind == 'ShaderNodeBsdfPrincipled')
        if key == 'Background':
            return next(n for n in self if n.kind == 'ShaderNodeBackground')
        return super().__getitem__(key)


class Links:
    def new(self, source, target):
        if target.node is None:
            raise ValueError('link goes from an output to an input')
        target.links[:] = [Bag(from_socket=source, from_node=source.node)]


class Tree:
    def __init__(self, *kinds):
        self.nodes, self.links = Nodes(Node(k) for k in kinds), Links()


class Material:
    def __init__(self, name):
        self.name, self.node_tree = name, Tree('ShaderNodeBsdfPrincipled', 'ShaderNodeOutputMaterial')
        self.use_nodes = True

    def copy(self):
        import copy
        twin = copy.deepcopy(self)
        twin.name = data.materials.unique(self.name)
        data.materials.append(twin)
        return twin


def _compile(material):
    """The `materials.NAME` entry of a sprite job."""
    nodes, seen = [], {}

    def emit(node):
        nodes.append(node)
        return {'n': len(nodes) - 1}

    def value(socket, vector=False):
        if not socket.links:
            v = socket.default_value
            return [float(c) for c in v[:3]] if isinstance(v, (list, tuple)) else float(v)
        out = socket.links[0].from_socket
        key = (id(out.node), out.name)
        if key not in seen:
            seen[key] = node_value(out)
        return seen[key]

    def node_value(out):
        n, i = out.node, out.node.inputs
        kind = n.kind[len('ShaderNode'):]
        if kind == 'TexCoord' and out.name == 'Object':
            return emit({'op': 'object'})
        if kind == 'TexNoise' and out.name == 'Fac':
            vector = value(i['Vector']) if i['Vector'].links else emit({'op': 'object'})
            return emit({'op': 'noise', 'vector': vector, 'scale': value(i['Scale']), 'detail': value(i['Detail']),
                         'roughness': value(i['Roughness'])})
        if kind == 'Math':
            return emit({'op': 'math', 'f': n.operation.lower(), 'a': value(i[0]), 'b': value(i[1])})
        if kind == 'VectorMath':
            return emit({'op': 'vector_math', 'f': n.operation.lower(), 'a': value(i[0]), 'b': value(i[1])})
        if kind == 'SeparateXYZ':
            return emit({'op': 'separate', 'a': value(i[0]), 'axis': 'XYZ'.index(out.name)})
        if kind == 'ValToRGB' and out.name == 'Color':
            stops = [[e.position, list(e.color[:3])] for e in n.color_ramp.elements]
            return emit({'op': 'ramp', 'a': value(i[0]), 'stops': stops})
        if kind == 'MapRange':
            return emit({'op': 'map_range', 'a': value(i['Value']), 'from': [value(i['From Min']), value(i['From Max'])],
                         'to': [value(i['To Min']), value(i['To Max'])], 'smooth': n.interpolation_type == 'SMOOTHSTEP'})
        if kind == 'Mix' and n.data_type == 'RGBA':
            colors = [s for s in i if s.type == 'RGBA']
            return emit({'op': 'mix', 'factor': value(i['Factor']), 'a': value(colors[0]), 'b': value(colors[1])})
        raise NotImplementedError('material node %s.%s is not supported' % (kind, out.name))

    tree = material.node_tree.nodes
    output = next((n for n in tree if n.kind == 'ShaderNodeOutputMaterial' and n.inputs[0].links), None)
    emitter = output.inputs[0].links[0].from_socket.node if output else None
    out = {'team': material.name.startswith('team') or material.name == 'mask_on'}
    if emitter is not None and emitter.kind == 'ShaderNodeEmission':
        out.update(base=[0, 0, 0], emission=value(emitter.inputs['Color']))
    else:
        p = tree['Principled BSDF']
        out.update(base=value(p.inputs['Base Color']), roughness=value(p.inputs['Roughness']), metallic=value(p.inputs['Metallic']))
        strength = p.inputs['Emission Strength'].default_value
        if strength:
            out['emission'] = [c * strength for c in p.inputs['Emission Color'].default_value[:3]]
        alpha = p.inputs['Alpha']
        if alpha.links or alpha.default_value < 1:
            out['alpha'] = value(alpha)
        if p.inputs['Normal'].links:
            bump = p.inputs['Normal'].links[0].from_socket.node
            if bump.kind != 'ShaderNodeBump':
                raise NotImplementedError('only a Bump node may feed the normal')
            out['bump'] = {'height': value(bump.inputs['Height']), 'strength': value(bump.inputs['Strength']),
                           'distance': value(bump.inputs['Distance'])}
    out['nodes'] = nodes
    return out


# ---------------------------------------------------------------- meshes and objects

class Mesh:
    def __init__(self, name):
        self.name, self.vertices, self.polygons, self.materials = name, [], [], []

    def from_pydata(self, verts, edges, faces):
        self.vertices = [Bag(co=Vector(v)) for v in verts]
        self.polygons = [Bag(vertices=list(f), use_smooth=False) for f in faces]

    def update(self):
        pass


class Modifiers(list):
    def new(self, name, kind):
        if kind not in ('BEVEL', 'EDGE_SPLIT'):
            raise NotImplementedError('modifier %s is not supported' % kind)
        self.append(Bag(name=name, type=kind, width=0.0, segments=1, limit_method='NONE', split_angle=math.radians(30)))
        return self[-1]


class Object:
    def __init__(self, name, what=None):
        self.name, self.data = name, what
        self.type = 'MESH' if isinstance(what, Mesh) else 'EMPTY' if what is None else what.kind
        self.location, self.scale = Vector((0, 0, 0)), Vector((1, 1, 1))
        self.rotation_mode, self.rotation_euler, self.rotation_quaternion = 'XYZ', Euler((0, 0, 0)), Quaternion()
        self.parent, self.matrix_parent_inverse = None, Matrix.Identity(4)
        self.modifiers = Modifiers()
        self.visible_camera, self.visible_shadow, self.hide_render, self.is_shadow_catcher = True, True, False, False

    def __setattr__(self, key, value):
        if key in ('location', 'scale'):
            value = Vector(value)
        elif key == 'rotation_euler':
            value = Euler(value, value.order if isinstance(value, Euler) else 'XYZ')
        elif key == 'rotation_quaternion':
            value = Quaternion(value)
        object.__setattr__(self, key, value)

    @property
    def matrix_world(self):
        turn = self.rotation_quaternion if self.rotation_mode == 'QUATERNION' else self.rotation_euler
        own = Matrix.LocRotScale(self.location, turn, self.scale)
        return self.parent.matrix_world @ self.matrix_parent_inverse @ own if self.parent else own

    @matrix_world.setter
    def matrix_world(self, m):
        if self.parent:
            m = (self.parent.matrix_world @ self.matrix_parent_inverse).inverted() @ m
        loc, rot, size = Matrix(m).decompose()
        self.location, self.scale = loc, size
        if self.rotation_mode == 'QUATERNION':
            self.rotation_quaternion = rot
        else:
            self.rotation_euler = rot.to_euler(self.rotation_mode)

    @property
    def bound_box(self):
        cos = [v.co for v in self.data.vertices] or [Vector((0, 0, 0))]
        lo, hi = [min(c[i] for c in cos) for i in range(3)], [max(c[i] for c in cos) for i in range(3)]
        return [(x, y, z) for x in (lo[0], hi[0]) for y in (lo[1], hi[1]) for z in (lo[2], hi[2])]

    @property
    def children(self):
        return [o for o in data.objects if o.parent is self]

    def select_set(self, state):
        pass

    def copy(self):
        """As in Blender: a new object that shares the mesh, not yet in any collection."""
        import copy
        twin = copy.copy(self)
        for key in ('location', 'scale', 'rotation_euler', 'rotation_quaternion', 'matrix_parent_inverse'):
            object.__setattr__(twin, key, getattr(self, key).copy())
        twin.modifiers = Modifiers(copy.copy(m) for m in self.modifiers)
        twin.name = data.objects.unique(self.name)
        data.objects.append(twin)
        return twin


class Light:
    kind = 'LIGHT'

    def __init__(self, name, type_):
        self.name, self.type, self.energy, self.angle, self.color = name, type_, 1.0, 0.0, (1, 1, 1)


class Camera:
    kind = 'CAMERA'

    def __init__(self, name):
        self.name, self.type, self.sensor_fit, self.ortho_scale, self.clip_end = name, 'PERSP', 'AUTO', 6.0, 1000.0


class World:
    def __init__(self, name):
        self.name, self.node_tree, self.use_nodes = name, Tree('ShaderNodeBackground'), True


class Linker(list):
    def link(self, ob):
        self.append(ob)

    def unlink(self, ob):
        self.remove(ob)


class Data:
    def __init__(self):
        self.objects, self.meshes = Named(Object), Named(Mesh)
        self.materials, self.worlds = Named(Material), Named(World)
        self.cameras, self.lights = Named(Camera), Named(Light)

        def remove(ob, **_):
            list.remove(self.objects, ob)
            if ob in context.scene.collection.objects:
                context.scene.collection.objects.remove(ob)
        self.objects.remove = remove


class Scene:
    def __init__(self):
        self.collection = Bag(objects=Linker())
        self.render = Bag(filepath='', resolution_x=0, resolution_y=0, pixel_aspect_x=1.0, pixel_aspect_y=1.0,
                          image_settings=Bag())
        self.cycles, self.view_settings, self.camera, self.world = Bag(samples=64, max_bounces=4), Bag(), None, None

    @property
    def objects(self):
        return self.collection.objects


class Context:
    def __init__(self):
        self.scene, self.object = Scene(), None
        self.collection = self.scene.collection
        self.view_layer = Bag(update=lambda: None, objects=Bag(active=None))


data, context = None, None


def _reset(use_empty=False):
    global data, context
    context = Context()
    data = Data()


_reset()


# ---------------------------------------------------------------- operators

def _icosphere(subdivisions=2, radius=1.0, location=(0, 0, 0)):
    t = (1 + 5 ** .5) / 2
    verts = [Vector(v).normalized() for v in ((-1, t, 0), (1, t, 0), (-1, -t, 0), (1, -t, 0), (0, -1, t), (0, 1, t),
                                              (0, -1, -t), (0, 1, -t), (t, 0, -1), (t, 0, 1), (-t, 0, -1), (-t, 0, 1))]
    faces = [(0, 11, 5), (0, 5, 1), (0, 1, 7), (0, 7, 10), (0, 10, 11), (1, 5, 9), (5, 11, 4), (11, 10, 2), (10, 7, 6), (7, 1, 8),
             (3, 9, 4), (3, 4, 2), (3, 2, 6), (3, 6, 8), (3, 8, 9), (4, 9, 5), (2, 4, 11), (6, 2, 10), (8, 6, 7), (9, 8, 1)]
    for _ in range(subdivisions - 1):
        mids, finer = {}, []

        def mid(a, b):
            key = (min(a, b), max(a, b))
            if key not in mids:
                mids[key] = len(verts)
                verts.append((verts[a] + verts[b]).normalized())
            return mids[key]
        for a, b, c in faces:
            ab, bc, ca = mid(a, b), mid(b, c), mid(c, a)
            finer += [(a, ab, ca), (b, bc, ab), (c, ca, bc), (ab, bc, ca)]
        faces = finer
    _add([v * radius for v in verts], faces, location)


def _plane(size=2.0, location=(0, 0, 0)):
    h = size / 2
    _add([(-h, -h, 0), (h, -h, 0), (h, h, 0), (-h, h, 0)], [(0, 1, 2, 3)], location)


def _add(verts, faces, location):
    me = data.meshes.new('mesh')
    me.from_pydata(verts, [], faces)
    ob = data.objects.new('object', me)
    ob.location = location
    context.collection.objects.link(ob)
    context.object = ob


def _job():
    s = context.scene
    w, h = s.render.resolution_x, s.render.resolution_y
    cam, lens = s.camera, s.camera.data
    if lens.type != 'ORTHO' or cam.rotation_euler.y or cam.rotation_euler.z:
        raise NotImplementedError('only an orthographic camera tilted about X is supported')
    ppu = (w if lens.sensor_fit != 'VERTICAL' else h) / lens.ortho_scale
    aspect = s.render.pixel_aspect_x / s.render.pixel_aspect_y
    seen = cam.matrix_world.inverted() @ Vector((0, 0, 0))
    lamps = [o for o in s.objects if o.type == 'LIGHT']
    if len(lamps) != 1 or lamps[0].data.type != 'SUN':
        raise NotImplementedError('exactly one sun is supported')
    sun = lamps[0]
    toward = sun.matrix_world.to_3x3() @ Vector((0, 0, -1))
    sky = s.world.node_tree.nodes['Background']
    return dict(
        width=w, height=h,
        camera=dict(px_per_unit=ppu, elevation=90 - math.degrees(cam.rotation_euler.x), pixel_aspect=aspect,
                    anchor=[w / 2 + seen.x * ppu, h / 2 - seen.y * ppu * aspect]),
        sun=dict(dir=list(toward), energy=sun.data.energy, color=list(sun.data.color), angle=math.degrees(sun.data.angle)),
        world=dict(color=list(sky.inputs[0].default_value[:3]), strength=sky.inputs[1].default_value),
        bounces=s.cycles.max_bounces, materials={}, objects=[])


def _render(write_still=False):
    s = context.scene
    job = _job()
    catching = any(o.is_shadow_catcher for o in s.objects)
    meshes = [o for o in s.objects if o.type == 'MESH' and not o.hide_render and not o.is_shadow_catcher
              and (o.visible_camera or catching)]
    for ob in meshes:
        me = ob.data
        if not me.materials:
            raise ValueError('object %s has no material' % ob.name)
        m = me.materials[0]
        job['materials'].setdefault(m.name, _compile(m))
        entry = dict(material=m.name, matrix=[c for row in ob.matrix_world for c in row],
                     verts=[list(v.co) for v in me.vertices], faces=[p.vertices for p in me.polygons],
                     smooth=any(p.use_smooth for p in me.polygons), shadow=ob.visible_shadow)
        for mod in ob.modifiers:
            if mod.type == 'BEVEL':
                entry['bevel'] = mod.width
            else:
                entry['split'] = math.degrees(mod.split_angle)
        job['objects'].append(entry)
    mask = any(name in ('mask_on', 'mask_off') for name in job['materials'])
    target = os.path.abspath(s.render.filepath)
    spp = max(1, int(s.cycles.samples * float(os.environ.get('SCULTA_SPP', '1'))))
    if catching:
        job.update(shadow=target, samples=spp, shadow_samples=max(32, spp))
    elif mask:
        job.update(team=target, samples=max(16, spp))
    else:
        job.update(picture=target, samples=spp)
    keep = os.environ.get('SCULTA_JOBS')
    folder = keep or tempfile.mkdtemp(prefix='sculta-')
    os.makedirs(folder, exist_ok=True)
    path = os.path.join(folder, os.path.basename(target)[:-4] + '.json')
    with open(path, 'w') as f:
        json.dump(job, f)
    program = os.environ.get('SCULTA') or shutil.which('sculta')
    if not program:
        raise RuntimeError('set SCULTA to the sculta binary')
    try:
        subprocess.run([program, 'sprite', path], check=True)
    finally:
        if not keep:
            shutil.rmtree(folder, ignore_errors=True)


def _nothing(*args, **kwargs):
    return {'FINISHED'}


ops = SimpleNamespace(
    wm=SimpleNamespace(read_factory_settings=lambda use_empty=False: _reset(use_empty)),
    object=SimpleNamespace(mode_set=_nothing),
    # Winding is left as written: the renderer shades whichever side a ray meets.
    mesh=SimpleNamespace(select_all=_nothing, normals_make_consistent=_nothing,
                         primitive_ico_sphere_add=_icosphere, primitive_plane_add=_plane),
    render=SimpleNamespace(render=_render))
