"""Rebuild Atomic's original first-person sample using Blender 4.5 in background mode.

blender --background --factory-startup --python-exit-code 1 --python tools/field_arms.py
"""
from math import cos, sin, tau, radians
from pathlib import Path
from random import Random

import bpy
from mathutils import Vector as V

root = Path(__file__).resolve().parents[1]
if not bpy.app.background:
    raise RuntimeError("Run as a background build to avoid replacing an open project")
out = root / "target" / "field-kit"
out.mkdir(exist_ok=True)
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.fps = 30
scene.frame_start = 1
scene.frame_end = 73
verts, faces, uv, weights = [], [], [], []
bones = {"Root": ((0,0,0), None)}
rng = Random(213)
X = V((1,0,0))
Y = V((0,1,0))
Z = V((0,0,1))
palette = [
    (100,103,63),(75,80,49),(137,133,85),(54,59,39),
    (49,45,39),(72,64,52),(29,30,27),(104,91,69),
    (181,120,87),(203,146,108),(219,166,131),(136,81,59),
    (151,130,79),(69,68,61),(109,104,86),(200,177,116),
]
atlas = bpy.data.images.new("Canvas and leather", width=256, height=256)
pixels = []
for y in range(256):
    for x in range(256):
        index = (x//64) + (y//64)*4
        grain = rng.gauss(0, 7 if index < 8 else 3)
        if index < 4:
            grain += 5*sin((x+y)*2.1) + 3*sin((x-y)*2.4)
        if 4 <= index < 8 and rng.random() < 0.023:
            grain += 22
        pixels.extend([min(1,max(0,(c+grain)/255)) for c in palette[index]]+[1])
atlas.pixels.foreach_set(pixels)
atlas.pack()
material = bpy.data.materials.new("Field kit")
material.use_nodes = True
nodes = material.node_tree.nodes
tex = nodes.new("ShaderNodeTexImage")
tex.image = atlas
material.node_tree.links.new(tex.outputs["Color"], nodes.get("Principled BSDF").inputs["Base Color"])

def face(indices, tile, u0=0, u1=1):
    faces.append(indices)
    coords = [(u0,0),(u1,0),(u1,1),(u0,1)] if len(indices)==4 else [(0.5,0.5)]*len(indices)
    uv.append([((tile%4+.03+.94*u)/4,(tile//4+.03+.94*v)/4) for u,v in coords])

def tube(rings, bone, tile, sides=12, across=X):
    """Loft tapered elliptical sections. Ring four is an optional surface override."""
    loops = []
    for j,ring in enumerate(rings):
        center, width, thick = ring[:3]
        tangent = (rings[min(j+1,len(rings)-1)][0]-rings[max(0,j-1)][0]).normalized()
        up = across.cross(tangent).normalized()
        right = tangent.cross(up)
        loop = []
        for k in range(sides):
            a = tau*k/sides
            loop.append(len(verts))
            verts.append(center + right*(cos(a)*width) + up*(sin(a)*thick))
            weights.append(bone if isinstance(bone,str) else bone[j])
        if loops:
            previous=loops[-1]
            for k in range(sides):
                nxt=(k+1)%sides
                face([previous[k],loop[k],loop[nxt],previous[nxt]],ring[3] if len(ring)>3 else tile,k/sides,(k+1)/sides)
        loops.append(loop)
    face(loops[0],tile)
    face(list(reversed(loops[-1])),tile)

def band(center, axis, depth, width, height, bone, tile, across=X, sides=12):
    tube([(center+axis*t*depth,width*r,height*r) for t,r in [(-.5,.9),(-.39,1),(.39,1),(.5,.9)]],bone,tile,sides,across)

for sign,side in [(-1,"L"),(1,"R")]:
    elbow=V((sign*.305,.024,-.305))
    wrist=V((sign*.207,.421 if sign<0 else .396,-.168 if sign<0 else -.183))
    arm="Forearm."+side
    hand="Hand."+side
    bones[arm]=(elbow,"Root")
    bones[hand]=(wrist,arm)
    fore=(wrist-elbow).normalized()
    along=V((-sign*.45,.77,.45)).normalized()
    palm_up=V((sign*.05,-.45,.84)).normalized()
    right=along.cross(palm_up).normalized()
    up=right.cross(along)
    def palm(u,v,h):
        return wrist+right*(u*sign)+along*v+up*h
    sleeve=[(0,.073,0),(.30,.078,0),(.46,.069,1),(.48,.073,2),(.56,.074,0),
            (.65,.059,1),(.68,.069,0),(.72,.067,0),(.76,.056,1),(.78,.059,0),
            (.82,.063,0),(.87,.056,0),(.89,.043,1),(.92,.041,3),(.95,.039,3)]
    tube([(elbow.lerp(wrist,t),r,r*.91,tile) for t,r,tile in sleeve],arm,0,14)
    band(wrist-fore*.047,fore,.019,.052,.045,arm,1)
    band(wrist-fore*.042,fore,.002,.0525,.0455,arm,2)
    band(wrist-fore*.024,fore,.016,.042,.038,arm,3)
    hand_rings=[(-.034,.036,.027),(-.012,.037,.028),(.014,.038,.029),(.05,.049,.028),
                (.085,.050,.025),(.102,.048,.021),(.112,.044,.017)]
    tube([(palm(0,v,0),w,h) for v,w,h in hand_rings],
         [arm,{arm:.75,hand:.25},{arm:.35,hand:.65},hand,hand,hand,hand],4,14,right)
    band(palm(0,.002,0),along,.028,.043,.033,hand,6,right)
    band(palm(0,.013,0),along,.003,.0435,.0335,hand,7,right)
    band(palm(0,.003,.032),along,.018,.02,.004,hand,5,right,8)
    band(palm(.009,.004,.036),up,.003,.005,.005,hand,12,right,8)
    band(palm(0,.059,.022),along,.052,.036,.009,hand,5,right,10)
    for k in range(4):
        band(palm((k-1.5)*.021,.086,.023),along,.027,.0095,.008,hand,6,right,8)
        band(palm((k-1.5)*.021,.087,.028),along,.022,.0075,.004,hand,5,right,8)
    for k,(length,r) in enumerate([(.078,.0118),(.085,.012),(.076,.011),(.062,.0096)]):
        u=(k-1.5)*.023
        base=palm(u,.097-max(k-1,0)*.004,.003)
        name=("Index","Middle","Ring","Little")[k]+"."+side
        bones[name]=(base,hand)
        finger=[]
        for t,h,m,tile in [(0,0,1.08,4),(.19,.035,1.05,4),(.27,.055,1,5),(.30,.06,1.06,7),
                           (.32,.063,.88,6),(.42,.075,.86,8),(.58,.065,.88,9),(.72,.032,.81,8),
                           (.84,-.015,.77,9),(.93,-.10,.70,9),(.96,-.17,.43,8)]:
            p=base+along*(t*length)+up*((h-.05*k*t*t)*length)+right*(sign*(k-1.5)*.009*t)
            finger.append((p,r*m,r*m,tile))
        tube(finger,[hand,{hand:.4,name:.6}]+[name]*9,8,9,right)
    thumb="Thumb."+side
    bones[thumb]=(palm(-.026,.03,-.008),hand)
    thumb_path=[(-.019,.024,-.01,.018,4),(-.035,.043,-.014,.019,4),(-.051,.057,-.02,.017,5),
                (-.059,.064,-.024,.017,7),(-.062,.068,-.025,.014,8),(-.069,.080,-.027,.013,9),
                (-.070,.095,-.031,.012,9),(-.069,.102,-.034,.008,8)]
    tube([(palm(u,v,z),r,r*.92,tile) for u,v,z,r,tile in thumb_path], [hand,{hand:.6,thumb:.4}]+[thumb]*6,8,10,up)

mesh=bpy.data.meshes.new("Sleeves and gloves")
mesh.from_pydata(verts,[],faces)
mesh.materials.append(material)
layer=mesh.uv_layers.new(name="UVMap")
for polygon,coords in zip(mesh.polygons,uv):
    for li,coord in zip(polygon.loop_indices,coords):
        layer.data[li].uv=coord
mesh.update()
obj=bpy.data.objects.new("Field gloves",mesh)
scene.collection.objects.link(obj)
skeleton=bpy.data.armatures.new("First person")
rig=bpy.data.objects.new("Arms",skeleton)
scene.collection.objects.link(rig)
bpy.context.view_layer.objects.active=rig
bpy.ops.object.mode_set(mode="EDIT")
for name,(pivot,parent) in bones.items():
    bone=skeleton.edit_bones.new(name)
    bone.head=V(pivot)
    bone.tail=bone.head+Y*(.22 if name.startswith("Forearm") else .05)
    if parent:
        bone.parent=skeleton.edit_bones[parent]
bpy.ops.object.mode_set(mode="OBJECT")
groups={name:obj.vertex_groups.new(name=name) for name in bones}
for i,entry in enumerate(weights):
    for name,value in ({entry:1.} if isinstance(entry,str) else entry).items():
        groups[name].add([i],value,'REPLACE')
obj.modifiers.new("Skin","ARMATURE").object=rig
obj.parent=rig

rig.animation_data_create()
for action_name,period,amplitude in [("Idle",72,.12),("Walk",30,.56),("Sprint",21,1.),("Crouch",44,.28),("Jump",18,.75)]:
    action=bpy.data.actions.new(action_name)
    action.use_fake_user=True
    rig.animation_data.action=action
    for frame in range(1,period+2):
        t=(frame-1)/period
        for sign,side in [(-1,"L"),(1,"R")]:
            swing=amplitude*sign*sin(t*tau)
            bounce=amplitude*cos(t*tau*2.)
            spread=amplitude*cos(t*tau)
            if action_name=="Jump":
                swing=sin(t*tau)*.95
                spread=sin(t*tau*.5)*1.6
                bounce=sin(t*tau*.5)
            if action_name=="Idle":
                swing=.085*sin(t*tau)
                bounce=.12*cos(t*tau)
            arm=rig.pose.bones["Forearm."+side]
            arm.location=(sign*(.01*spread-.024*swing),.044*swing,.018*swing+.006*bounce)
            arm.rotation_mode='XYZ'
            arm.rotation_euler=tuple(map(radians,(5*swing+1.6*bounce,sign*(3*spread-3*swing),sign*(3*swing-2*spread))))
            arm.keyframe_insert("location",frame=frame)
            arm.keyframe_insert("rotation_euler",frame=frame)
            hand=rig.pose.bones["Hand."+side]
            hand.rotation_mode='XYZ'
            hand.rotation_euler=tuple(map(radians,(-3*swing+2*bounce,sign*4*swing,sign*3*spread)))
            hand.keyframe_insert("rotation_euler",frame=frame)
            for k,n in enumerate(("Index","Middle","Ring","Little","Thumb")):
                joint=rig.pose.bones[n+"."+side]
                joint.rotation_mode='XYZ'
                curl=-7*amplitude+3*swing+1.5*cos(t*tau+k*.3)
                if action_name=="Jump":
                    curl=12*spread
                joint.rotation_euler.x=radians(curl*(.45 if k==4 else 1))
                joint.keyframe_insert("rotation_euler",frame=frame)
    rig.animation_data.action=None
rig.animation_data.action=bpy.data.actions["Idle"]
scene.frame_set(1)
camera=bpy.data.cameras.new("Atomic 64 degree vertical")
camera.sensor_fit="VERTICAL"
camera.angle=radians(64)
camera.clip_start=.015
scene.camera=bpy.data.objects.new("Player view",camera)
scene.collection.objects.link(scene.camera)
scene.camera.rotation_euler.x=radians(90)
scene.render.resolution_x=1360
scene.render.resolution_y=800
for area in bpy.context.screen.areas:
    if area.type=="VIEW_3D":
        view=area.spaces.active
        view.region_3d.view_perspective="CAMERA"
        view.shading.color_type="TEXTURE"
        view.overlay.show_overlays=False
bpy.ops.wm.save_as_mainfile(filepath=str(out/"field_arms.blend"))
bpy.ops.export_scene.gltf(filepath=str(out/"field_arms.glb"),export_format='GLB',export_animations=True,
    export_animation_mode='ACTIONS',export_anim_single_armature=True,export_skins=True,
    export_yup=True,export_force_sampling=True,export_anim_slide_to_zero=True,export_image_format='AUTO')
