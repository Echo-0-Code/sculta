"""Checks of the stand-in `bpy`: run with `python3 tools/sprite-bpy/test_bpy.py` (needs mathutils).

It looks at the job that would be drawn, so it needs no `sculta` binary."""
import json
import math
import os
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bpy
from mathutils import Quaternion, Vector


def scene(samples=16):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    s = bpy.context.scene
    s.render.resolution_x, s.render.resolution_y = 100, 50
    s.cycles.samples = samples
    s.camera = bpy.data.objects.new('camera', bpy.data.cameras.new('camera'))
    s.camera.data.type, s.camera.data.ortho_scale = 'ORTHO', 2.0
    s.camera.rotation_euler = (math.radians(45), 0, 0)
    sun = bpy.data.objects.new('sun', bpy.data.lights.new('sun', 'SUN'))
    s.collection.objects.link(sun)
    s.world = bpy.data.worlds.new('world')
    return s


def ball(material=None):
    bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=1)
    ob = bpy.context.object
    if material:
        ob.data.materials.append(material)
    return ob


def job(s, **env):
    with tempfile.TemporaryDirectory() as folder:
        s.render.filepath = os.path.join(folder, 'out.png')
        with mock.patch.dict(os.environ, SCULTA_JOBS=folder, SCULTA='sculta', **env), mock.patch.object(bpy.subprocess, 'run'):
            bpy.ops.render.render(write_still=True)
        with open(os.path.join(folder, 'out.json')) as f:
            return json.load(f)


def glow(strength):
    m = bpy.data.materials.new('glow')
    m.node_tree.nodes.clear()
    e, out = m.node_tree.nodes.new('ShaderNodeEmission'), m.node_tree.nodes.new('ShaderNodeOutputMaterial')
    e.inputs['Color'].default_value, e.inputs['Strength'].default_value = (1, .5, 0, 1), strength
    m.node_tree.links.new(e.outputs[0], out.inputs[0])
    return m


class StandIn(unittest.TestCase):
    def test_emission_strength_counts(self):
        s = scene()
        ball(glow(3.0))
        self.assertEqual(job(s)['materials']['glow']['emission'], [3.0, 1.5, 0.0])

    def test_unknown_settings_raise(self):
        for kind, change in (('MapRange', lambda n: setattr(n, 'clamp', False)),
                             ('MapRange', lambda n: setattr(n, 'interpolation_type', 'STEPPED')),
                             ('ValToRGB', lambda n: setattr(n.color_ramp, 'interpolation', 'CONSTANT'))):
            s = scene()
            m = bpy.data.materials.new('m')
            n = m.node_tree.nodes.new('ShaderNode' + kind)
            m.node_tree.links.new(n.outputs[0], m.node_tree.nodes['Principled BSDF'].inputs['Base Color'])
            ball(m)
            job(s)
            change(n)
            self.assertRaises(NotImplementedError, job, s)

    def test_a_hidden_catcher_leaves_a_picture(self):
        s = scene()
        ball()
        bpy.ops.mesh.primitive_plane_add(size=60)
        plane = bpy.context.object
        plane.is_shadow_catcher = True
        self.assertIn('shadow', job(s))
        plane.hide_render = True
        self.assertIn('picture', job(s))

    def test_half_samples_halve_the_shadow(self):
        for samples, full in ((16, 32), (64, 64)):
            s = scene(samples)
            ball()
            bpy.ops.mesh.primitive_plane_add(size=60)
            bpy.context.object.is_shadow_catcher = True
            self.assertEqual(job(s)['shadow_samples'], full)
            self.assertEqual(job(s, SCULTA_SPP='0.5')['shadow_samples'], full // 2)

    def test_the_scale_spans_the_longer_side_or_the_chosen_one(self):
        s = scene()
        lens = s.camera.data
        ball()
        for fit, wide, tall in (('AUTO', 50, 50), ('HORIZONTAL', 50, 25), ('VERTICAL', 25, 50)):
            lens.sensor_fit = fit
            s.render.resolution_x, s.render.resolution_y = 100, 50
            self.assertEqual(job(s)['camera']['px_per_unit'], wide)
            s.render.resolution_x, s.render.resolution_y = 50, 100
            self.assertEqual(job(s)['camera']['px_per_unit'], tall)

    def test_apply_keeps_the_object_where_it_was(self):
        scene()
        parent, child = ball(), ball()
        parent.location, child.parent, child.location = (1, 2, 3), parent, (0, 0, 1)
        child.rotation_mode, child.rotation_quaternion = 'QUATERNION', Quaternion((0, 0, 1), 1.0)
        bpy.ops.object.select_all(action='DESELECT')
        child.select_set(True)
        before = [child.matrix_world @ v.co for v in child.data.vertices]
        bpy.ops.object.transform_apply()
        for a, v in zip(before, child.data.vertices):
            self.assertLess((a - child.matrix_world @ v.co).length, 1e-5)
        self.assertEqual(child.location, Vector((0, 0, 0)))

    def test_join_keeps_materials_and_smooth_faces(self):
        s = scene()
        red, blue = bpy.data.materials.new('red'), bpy.data.materials.new('blue')
        one, two = ball(red), ball(blue)
        for p in two.data.polygons:
            p.use_smooth = True
        n = len(one.data.polygons)
        for ob in (one, two):
            ob.select_set(True)
        bpy.context.view_layer.objects.active = one
        bpy.ops.object.join()
        entry, = job(s)['objects']
        self.assertEqual((entry['material'], entry['slots']), ('red', ['blue']))
        self.assertEqual(entry['face_slot'], [0] * n + [1] * n)
        self.assertEqual([p.use_smooth for p in one.data.polygons], [False] * n + [True] * n)


if __name__ == '__main__':
    unittest.main()
