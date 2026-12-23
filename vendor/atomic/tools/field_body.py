"""Build the Atomic field operator in Blender 4.5 background mode.
blender -b --factory-startup --python-exit-code 1 -P tools/field_body.py
"""
from math import acos, atan2, cos, pi, radians, sin, sqrt, tau
from pathlib import Path
from random import Random

import bpy
import bmesh
from mathutils import Vector as V

if not bpy.app.background:
    raise RuntimeError("Run as a background build to avoid replacing an open project")

out = Path(__file__).resolve().parents[1] / "target" / "body-kit"
out.mkdir(parents=True, exist_ok=True)
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.fps = 30
scene.frame_start, scene.frame_end = 1, 73
X, Y, Z = V((1, 0, 0)), V((0, 1, 0)), V((0, 0, 1))
rng = Random(213)
verts, faces, uvs, weights, head_faces = [], [], [], [], []
bones = {}
head = False
# Sixteen canvas, leather, skin and metal swatches in one packed sRGB atlas.
palette = [
    (100,103,63),(75,80,49),(137,133,85),(52,59,39),
    (49,44,39),(78,66,54),(29,30,27),(112,91,69),
    (176,118,87),(201,144,107),(218,163,129),(145,92,68),
    (162,134,79),(54,62,64),(74,81,79),(193,172,124),
]
atlas = bpy.data.images.new("Field canvas", width=512, height=512)
pixels = []
for y in range(512):
    for x in range(512):
        i = 4*(y//128)+x//128
        cloth = i in (0,1,2,3,13,14)
        grain = rng.gauss(0, 6 if cloth else 4)
        if cloth:
            grain += 5*sin((x+y)*2.1)+4*sin((x-y)*2.4)+3*sin(0.13*x+0.07*y)
        if i in (4,5,6,7) and rng.random()<0.027:
            grain += 24
        pixels.extend([min(1,max(0,(c+grain)/255)) for c in palette[i]]+[1])
atlas.pixels.foreach_set(pixels)
atlas.pack()

def material(name):
    m=bpy.data.materials.new(name)
    m.use_nodes=True
    tex=m.node_tree.nodes.new('ShaderNodeTexImage')
    tex.image=atlas
    m.node_tree.links.new(tex.outputs['Color'],m.node_tree.nodes.get('Principled BSDF').inputs['Base Color'])
    return m

def bone(name,position,parent=None):
    bones[name]=(V(position),parent)
    return name

def blend(a,b,t):
    return {a:1-t,b:t}

def vertex(pos,weight):
    index=len(verts)
    verts.append(V(pos))
    weights.append({weight:1} if isinstance(weight,str) else weight)
    return index

def face(indices,tile,u0=0.,u1=1.,v0=0.,v1=1.):
    faces.append(indices)
    if head:
        head_faces.append(len(faces)-1)
    coords=[(u0,v0),(u1,v0),(u1,v1),(u0,v1)] if len(indices)==4 else [(0.5,0.5)]*len(indices)
    uvs.append([((tile%4+.03+.94*u)/4,(tile//4+.03+.94*v)/4) for u,v in coords])

def ring(center,a,b,weight,n=16,exponent=1.):
    def curve(x):
        return (1 if x>=0 else -1)*abs(x)**exponent
    return [vertex(V(center)+a*curve(cos(tau*i/n))+b*curve(sin(tau*i/n)),weight) for i in range(n)]

def stitch(previous,current,tile,skip=()):
    n=len(current)
    assert n==len(previous)
    for i in range(n):
        if i not in skip:
            j=(i+1)%n
            face([previous[i],previous[j],current[j],current[i]],tile,i/n,(i+1)/n)

def close(loop,tile):
    face(loop,tile)

def bridge(first,second,tile):
    # Match the orientation and seam at a socket using rest-space distances.
    def cost(loop):
        return sum((verts[a]-verts[b]).length_squared for a,b in zip(loop,second))
    choices=[r[i:]+r[:i] for r in [first,first[::-1]] for i in range(len(first))]
    stitch(min(choices,key=cost),second,tile)

def loft(rows,n=16,exponent=1.):
    last=None
    for p,a,b,weight,tile in rows:
        layer=ring(p,a,b,weight,n,exponent)
        if last is None:
            close(layer,tile)
        else:
            stitch(last,layer,tile)
        last=layer
    close(last,tile)

def patch(center,a,b,depth,weight,tile,edge=None,n=12,exponent=.45):
    # Rounded piping, gussets, pocket flaps, cuff straps and fasteners.
    loft([(V(center)+depth*t,a*r,b*r,weight,c) for t,r,c in [
        (-.5,.9,tile),(-.28,1.,tile if edge is None else edge),(.27,1.,tile),(.5,.91,tile)
    ]],n,exponent)

def cord(a,b,r,weight,tile,n=7):
    axis=V(b)-V(a)
    direction=axis.normalized()
    u=direction.orthogonal().normalized()*r
    v=direction.cross(u)
    loft([(V(a)+axis*t,u*m,v*m,weight,tile) for t,m in [(0,.75),(.07,1),(.93,1),(1,.75)]],n)

def stud(p,r,normal,weight,tile=12):
    a=normal.orthogonal().normalized()*r
    patch(p,a,normal.cross(a),normal*.004,weight,tile,4,12,1.)

root=bone("Root",(0,0,0))
hips=bone("Pelvis",(0,-.061,.94),root)
spine=bone("Spine",(0,-.065,1.015),hips)
chest=bone("Chest",(0,-.067,1.236),spine)
neck=bone("Head",(0,-.055,1.515),chest)
# The jacket has open armholes, welded directly to matching sleeve rings.
rows=[
    (.795,.224,.165,hips,1),(.812,.225,.161,hips,3),(.822,.223,.159,hips,2),
    (.858,.219,.154,hips,0),(.93,.212,.142,hips,0),(.984,.199,.136,blend(hips,spine,.45),0),
    (1.01,.188,.128,blend(hips,spine,.6),1),(1.052,.199,.139,spine,0),
    (1.075,.193,.135,spine,1),(1.104,.201,.141,spine,0),
    (1.175,.204,.149,blend(spine,chest,.35),0),(1.235,.21,.157,blend(spine,chest,.8),0),
    (1.303,.215,.153,chest,0),(1.342,.221,.151,chest,0),
    (1.389,.226,.143,chest,0),(1.438,.216,.132,chest,0),(1.465,.179,.111,chest,0),
    (1.500,.132,.093,chest,1),(1.512,.086,.081,chest,1)]
loops=[]
holes={i%32 for i in range(-3,3)}|set(range(13,19))
for k,(z,w,d,b,tile) in enumerate(rows):
    loop=ring((0,-.067,z),X*w,Y*d,b,32,.91)
    if loops:
        stitch(loops[-1],loop,tile,holes if 13<=k<=16 else ())
    loops.append(loop)
close(loops[0],3)
close(loops[-1],3)
loft([((0,-.068,z),X*w,Y*d,chest,t) for z,w,d,t in [(1.485,.112,.094,3),(1.52,.106,.091,1),(1.55,.105,.093,1),(1.555,.102,.091,2)]],24)
# Centre placket, brass zipper teeth and a tab.
for k in range(1,len(rows)):
    z,w,d,b,t=rows[k]
    prev=rows[k-1]
    for x,tile,r in [(-.013,1,.009),(.013,1,.009),(0,3,.005)]:
        cord((x,prev[2]-.064,prev[0]),(x,d-.064,z),r,b,tile)
for i in range(57):
    z=.83+i*.011
    k=next(j for j,r in enumerate(rows) if r[0]>=z)
    za,_,da,_,_=rows[k-1]
    zb,_,db,b,_=rows[k]
    y=da+(db-da)*(z-za)/(zb-za)-.058
    cord((-.004,y,z),(.004,y,z),.0014,b,12,5)
patch((0,.065,1.458),X*.009,Z*.026,Y*.008,chest,12)
for side,s in [('L',-1),('R',1)]:
    # Pleated breast and lower pockets follow the curvature of the torso.
    for z,b,w,h,y in [(1.305,chest,.068,.071,.074),(.922,hips,.076,.065,.067)]:
        u=V((1,-.38*s,0)).normalized()
        v=V((.38*s,1,0)).normalized()
        p=V((s*.106,y,z))
        patch(p,u*w,Z*h,v*.033,b,0,1)
        patch(p+v*.019,u*.011,Z*(h-.003),v*.007,b,1)
        patch(p+v*.023+Z*(h-.015),u*(w+.003),Z*.023,v*.012,b,1,3)
        cord(p-u*(w-.009)+v*.031+Z*(h-.031),p+u*(w-.009)+v*.031+Z*(h-.031),.0013,b,2)
        stud(p+v*.034+Z*(h-.017),.006,v,b)
    # Shoulder socket boundary has 6 + 4 + 6 + 4 edges.
    j=0 if s==1 else 16
    socket=[loops[12][(j+i)%32] for i in range(-3,4)]
    socket += [loops[k][(j+3)%32] for k in range(13,17)]
    socket += [loops[16][(j+i)%32] for i in range(2,-4,-1)]
    socket += [loops[k][(j-3)%32] for k in range(15,12,-1)]
    upper=bone("UpperArm."+side,(s*.201,-.067,1.405),chest)
    fore=bone("Forearm."+side,(s*.263,-.078,1.101),upper)
    hand=bone("Hand."+side,(s*.271,.004,.849),fore)
    first=None
    # Each ring has a separate elbow weight, taper, seam angle and fabric colour.
    for x,y,z,a,r,d,b,tile in [
        (.222,-.067,1.388,36,.091,.092,blend(chest,upper,.5),0),
        (.239,-.066,1.371,66,.087,.09,blend(chest,upper,.78),0),
        (.253,-.067,1.336,82,.08,.087,upper,0),
        (.257,-.068,1.285,88,.075,.082,upper,0),
        (.259,-.069,1.212,90,.073,.077,upper,0),
        (.261,-.073,1.174,90,.068,.071,upper,0),
        (.262,-.079,1.154,90,.074,.076,blend(upper,fore,.12),1),
        (.263,-.079,1.130,90,.067,.072,blend(upper,fore,.27),0),
        (.264,-.077,1.102,90,.071,.073,blend(upper,fore,.50),0),
        (.265,-.068,1.077,90,.066,.071,blend(upper,fore,.76),1),
        (.267,-.056,1.046,90,.074,.076,blend(upper,fore,.92),0),
        (.268,-.046,1.011,90,.071,.072,fore,0),
        (.269,-.032,.977,90,.062,.064,fore,0),
        (.27,-.025,.965,90,.068,.067,fore,1),
        (.27,-.023,.948,90,.067,.065,fore,0),
        (.27,-.017,.931,90,.057,.058,fore,0),
        (.271,-.012,.915,90,.061,.061,fore,1),
        (.271,-.01,.898,90,.055,.057,fore,0),
        (.271,-.008,.895,90,.053,.054,fore,2),
        (.271,-.004,.871,90,.046,.048,fore,1),
        (.271,-.003,.867,90,.041,.045,fore,3),
        (.271,.000,.857,90,.037,.041,blend(fore,hand,.25),6),
        (.271,.005,.844,90,.034,.039,blend(fore,hand,.57),6),
        (.270,.008,.826,90,.03,.039,blend(fore,hand,.87),4),
        (.269,.011,.798,90,.026,.047,hand,4),
        (.266,.014,.771,90,.024,.051,hand,4),
        (.261,.017,.750,90,.022,.05,hand,4),
        (.258,.018,.738,90,.017,.046,hand,6)]:
        v=V((s*sin(radians(a)),0,cos(radians(a))))
        current=ring((s*x,y,z),v*r,Y*d,b,20)
        if first is None:
            bridge(socket,current,0)
            first=current
        else:
            stitch(last,current,tile)
        last=current
    close(last,6)
    patch((s*.331,-.063,1.263),Y*.052,Z*.067,X*(s*.018),upper,1,3)
    patch((s*.339,-.063,1.299),Y*.053,Z*.017,X*(s*.009),upper,2,1)
    # Cuff strap, top stitching and fastening snap.
    patch((s*.269,.039,.885),X*.029,Z*.009,Y*.011,fore,1,3)
    stud(V((s*.279,.046,.886)),.006,Y,fore)
    loft([((s*.271,.003,z),X*r,Y*(r+.004),b,t) for z,r,b,t in [
        (.863,.038,fore,6),(.859,.039,fore,7),(.842,.038,blend(fore,hand,.65),6),(.838,.036,hand,5)]],20)
    patch((s*.306,.01,.849),Y*.02,Z*.009,X*.009,hand,5,6)
    stud(V((s*.312,.016,.849)),.0045,X*s,hand)
    patch((s*.292,.011,.793),Y*.035,Z*.025,X*.009,hand,5,6,n=16)
    for k in range(3):
        cord((s*.298,-.007+k*.016,.809),(s*.298,-.004+k*.016,.78),.0012,hand,7)

    for k,(name,length,rad) in enumerate([('Index',.079,.0113),('Middle',.085,.0116),('Ring',.078,.0108),('Little',.064,.0097)]):
        p=V((s*(.261-.002*k),.051-k*.021,.749+.002*min(k,1)+.004*max(0,k-1)))
        proximal=bone(name+'.01.'+side,p,hand)
        bend=bone(name+'.02.'+side,p+V((-s*.009,0,-length*.46)),proximal)
        tip=bone(name+'.03.'+side,p+V((-s*.02,0,-length*.75)),bend)
        patch(p+V((s*.019,0,.012)),Y*(rad*.89),Z*.016,X*.015,hand,6,4)
        patch(p+V((s*.026,0,.012)),Y*(rad*.68),Z*.012,X*.006,hand,5)
        sections=[]
        for t,r,tile,weight in [
            (-.08,1.06,4,hand),(.08,1.12,4,blend(hand,proximal,.7)),(.22,1.,4,proximal),
            (.27,1.06,7,proximal),(.30,1.,6,proximal),(.32,.89,8,proximal),
            (.414,.88,9,blend(proximal,bend,.2)),(.46,.93,8,blend(proximal,bend,.5)),
            (.52,.88,9,blend(proximal,bend,.9)),(.66,.8,9,bend),(.725,.83,8,blend(bend,tip,.28)),
            (.77,.8,8,blend(bend,tip,.73)),(.86,.78,9,tip),(.94,.68,9,tip),(.98,.47,9,tip),(1.,.18,9,tip)]:
            theta=.17+.5*t
            center=p+V((-s*length*(.155*t+.235*t*t),(.8-k)*.002*t,-length*(t-.055*t*t)))
            sections.append((center,V((cos(theta),0,-s*sin(theta)))*r*rad,Y*(r*rad*.92),weight,tile))
        loft(sections,10)
        patch(p+V((-s*length*.235,(.8-k)*.0017,-length*.847)),Y*.005,V((-s*.005,0,-.007)),V((s*.0016,0,-.0012)),tip,10,8)
    thumb=bone('Thumb.01.'+side,(s*.26,.044,.809),hand)
    end=bone('Thumb.02.'+side,(s*.24,.073,.769),thumb)
    thumb_sections=[]
    for x,y,z,r,b,t in [
        (.263,.034,.812,.019,hand,4),(.255,.049,.797,.02,blend(hand,thumb,.7),4),
        (.246,.062,.783,.018,thumb,4),(.241,.068,.777,.018,thumb,7),
        (.239,.071,.774,.016,blend(thumb,end,.27),6),(.236,.075,.769,.014,blend(thumb,end,.5),8),
        (.229,.080,.757,.013,end,9),(.222,.082,.746,.011,end,9),(.218,.083,.74,.007,end,9),
        (.217,.083,.739,.003,end,9)]:
        thumb_sections.append(((s*x,y,z),V((.84,0,-s*.54))*r,V((.21*s,.94,.33))*r,b,t))
    loft(thumb_sections,12)

    thigh=bone("Thigh."+side,(s*.104,-.061,.94),hips)
    shin=bone("Shin."+side,(s*.104,-.026,.52),thigh)
    foot=bone("Foot."+side,(s*.104,-.061,.10),shin)
    leg=[]
    for z,y,width,depth,b,t in [
        (.947,-.06,.092,.102,hips,13),(.886,-.059,.103,.119,blend(hips,thigh,.65),13),
        (.806,-.05,.101,.116,thigh,13),(.742,-.04,.094,.108,thigh,13),
        (.638,-.033,.087,.094,thigh,13),(.584,-.029,.079,.084,thigh,13),
        (.556,-.029,.076,.085,blend(thigh,shin,.18),14),(.526,-.025,.075,.084,blend(thigh,shin,.47),13),
        (.480,-.028,.072,.077,blend(thigh,shin,.86),13),(.43,-.04,.071,.074,shin,13),
        (.375,-.052,.068,.071,shin,13),(.31,-.057,.059,.067,shin,13),
        (.285,-.058,.064,.066,shin,14),(.266,-.059,.06,.062,shin,13),
        (.248,-.06,.052,.058,shin,6),(.234,-.06,.055,.061,shin,7),
        (.218,-.061,.052,.057,shin,4),(.169,-.061,.049,.054,shin,5),
        (.11,-.061,.051,.056,blend(shin,foot,.72),4),(.067,-.061,.055,.065,foot,5)]:
        leg.append(((s*.104,y,z),X*width,Y*depth,b,t))
    loft(leg,20,.89)
    patch((s*.193,-.027,.7),Y*.083,Z*.08,X*.037,thigh,13,6)
    patch((s*.2,-.027,.746),Y*.084,Z*.023,X*.04,thigh,14,13)
    for k in [-1,1]:
        stud(V((s*.222,-.027+k*.049,.744)),.005,X*s,thigh,6)
    patch((s*.104,.05,.535),X*.055,Z*.055,Y*.022,blend(thigh,shin,.32),14,13)
    # A layered boot sole, shaped instep and rounded scuffed toe.
    shoe=[]
    for z,y,w,d,t in [
        (.003,.005,.062,.141,6),(.018,.005,.066,.148,6),(.029,.005,.067,.148,4),
        (.037,.005,.065,.146,7),(.061,.005,.064,.14,5),(.078,.002,.062,.135,5),
        (.09,-.002,.058,.13,7),(.099,-.016,.057,.105,5),
        (.135,-.043,.056,.075,4),(.172,-.056,.054,.062,5)]:
        shoe.append(((s*.104,y,z),X*w,Y*d,foot,t))
    loft(shoe,24,.63)
    for k in range(5):
        y=.074-.017*k
        z=.106+.012*k
        cord((s*.104-.035,y,z),(s*.104+.035,y-.012,z+.009),.003,foot,7)
        cord((s*.104+.035,y,z),(s*.104-.035,y-.012,z+.009),.003,foot,12)
    cord((s*.056,.081,.094),(s*.152,.081,.094),.002,foot,7)

# The head stays in the same skinned mesh and contributes to the shadow.
head=True
loft([((0,-.055,z),X*r,Y*d,neck,t) for z,r,d,t in [
    (1.487,.067,.067,8),(1.556,.07,.07,8),(1.578,.076,.099,8),
    (1.642,.094,.112,9),(1.681,.091,.114,8),(1.734,.081,.10,4),
    (1.764,.059,.078,4),(1.779,.02,.034,4)]],24)
loft([((0,-.059,z),X*r,Y*(r*1.21),neck,t) for z,r,t in [
    (1.655,.096,3),(1.674,.107,1),(1.708,.105,3),(1.719,.098,1),
    (1.76,.083,1),(1.792,.054,1),(1.8,.021,1)]],24)
# Curved winter gaiter and two inset lenses, kept on the shadow-only material.
loft([((0,-.045,z),X*w,Y*d,neck,t) for z,w,d,t in [
    (1.506,.086,.084,6),(1.54,.088,.093,13),(1.561,.091,.108,6),
    (1.582,.092,.116,13),(1.603,.095,.123,6),(1.616,.091,.122,13)]],24)
cord((-.016,.064,1.638),(.016,.064,1.638),.005,neck,6)
for s in [-1,1]:
    front=V((s*.4,.916,0))
    edge=V((.916,-s*.4,0))
    c=V((s*.042,.047,1.637))
    patch(c,edge*.045,Z*.023,front*.025,neck,6,3,n=20,exponent=.66)
    patch(c+front*.012,edge*.039,Z*.018,front*.004,neck,13,6,n=20,exponent=.7)
    cord(c+front*.015+Z*.009-edge*.022,c+front*.015+Z*.011+edge*.016,.0015,neck,14)
    cord((s*.08,.025,1.642),(s*.094,-.067,1.637),.006,neck,6)
    patch((s*.087,-.057,1.61),Y*.018,Z*.034,X*.022,neck,8)
head=False

mesh=bpy.data.meshes.new("Field uniform")
mesh.from_pydata(verts,[],faces)
mesh.materials.append(material("Field uniform"))
mesh.materials.append(material("AtomicHead"))
for i in head_faces:
    mesh.polygons[i].material_index=1
layer=mesh.uv_layers.new(name="UVMap")
for polygon,coords in zip(mesh.polygons,uvs):
    polygon.use_smooth=len(coords)==4
    for li,coord in zip(polygon.loop_indices,coords):
        layer.data[li].uv=coord
bm=bmesh.new()
bm.from_mesh(mesh)
bmesh.ops.recalc_face_normals(bm,faces=list(bm.faces))
bm.to_mesh(mesh)
bm.free()
mesh.update()
obj=bpy.data.objects.new("Field operator",mesh)
scene.collection.objects.link(obj)
skeleton=bpy.data.armatures.new("Field skeleton")
rig=bpy.data.objects.new("AtomicBody",skeleton)
scene.collection.objects.link(rig)
bpy.context.view_layer.objects.active=rig
bpy.ops.object.mode_set(mode="EDIT")
for name,(pivot,parent) in bones.items():
    joint=skeleton.edit_bones.new(name)
    joint.head=pivot
    joint.tail=pivot+Y*(.04 if name.startswith(("Index","Thumb","Little","Middle","Ring")) else .08)
    if parent:
        joint.parent=skeleton.edit_bones[parent]
bpy.ops.object.mode_set(mode="OBJECT")
groups={name:obj.vertex_groups.new(name=name) for name in bones}
for i,entry in enumerate(weights):
    for name,value in entry.items():
        groups[name].add([i],value,'REPLACE')
obj.modifiers.new("Skin","ARMATURE").object=rig
obj.parent=rig

def key(name,rotation,location=(0,0,0)):
    joint=rig.pose.bones[name]
    joint.rotation_mode='XYZ'
    joint.location=location
    joint.rotation_euler=tuple(map(radians,rotation))
    joint.keyframe_insert("location",frame=frame)
    joint.keyframe_insert("rotation_euler",frame=frame)

def smooth(t):
    t=min(1.,max(0.,t))
    return t*t*(3.-2.*t)

def pulse(t,start,peak,hold,end):
    return smooth((t-start)/(peak-start))*(1-smooth((t-hold)/(end-hold)))

rig.animation_data_create()
leg_length=sqrt(.42**2+.035**2)
rest_angle=atan2(.035,.42)*180/pi
for clip,frames in [("Idle",72),("Walk",30),("Sprint",21),("Crouch",44),
                    ("CrouchWalk",40),("Jump",18),("Reach",21),("Punch",15)]:
    action=bpy.data.actions.new(clip)
    action.use_fake_user=True
    rig.animation_data.action=action
    for frame in range(1,frames+2):
        t=(frame-1)/frames
        phase=t*tau
        moving=clip in ("Walk","Sprint","CrouchWalk")
        run=clip=="Sprint"
        duck=clip.startswith("Crouch")
        jump=sin(pi*t)**2 if clip=="Jump" else 0.
        reach=pulse(t,.0,.40,.55,.98) if clip=="Reach" else 0.
        punch=pulse(t,.03,.43,.49,.95) if clip=="Punch" else 0.
        fist=pulse(t,0,.26,.7,1) if clip=="Punch" else 0.
        # Solve hip and knee against each planted ankle. The swing foot clears the floor.
        bounce=cos(phase)**2 if moving else 0.
        lower=.545 if duck else (.126 if run else .075 if moving else .005)
        hip_y=-.175 if duck else (-.039 if run else -.016)
        hip_z=-lower+.026*bounce-.055*jump
        key("Pelvis",(0,0,0),(0,hip_y,hip_z))
        torso=-13 if duck else (-9 if run else -2)
        key("Spine",(torso,0,0))
        key("Chest",(-2+sin(phase)*.7,0,0))
        key("Head",(-torso,0,0))
        for s,side in [(-1,"L"),(1,"R")]:
            sway=sin(phase)*s if moving else 0.
            stride=.40 if run else (.24 if duck else .325)
            contact=.34 if run else (.45 if duck else .38)
            phase_leg=(t+(.75 if s==1 else .25))%1
            swing_t=max(0.,(phase_leg-contact)/(1-contact))
            lift=sin(pi*swing_t)**2 if moving else 0.
            travel=1-2*phase_leg/contact if phase_leg<contact else 2*smooth(swing_t)-1
            fy=(stride*travel if moving else s*.028)+(.05+s*.12)*jump
            fz=(.215 if run else .105 if not duck else .064)*lift+(.105+s*.055)*jump
            advance=fy-hip_y
            down=.84+hip_z-fz
            half=acos(min(1.,sqrt(down*down+advance*advance)/(2*leg_length)))*180/pi
            thigh=atan2(advance,down)*180/pi+half-rest_angle
            shin=-2*half+2*rest_angle
            key("Thigh."+side,(thigh,0,0))
            key("Shin."+side,(shin,0,0))
            key("Foot."+side,(-thigh-shin+8*lift-10*jump,0,-s*5))
            # The arms hang from the shoulders. Lift one chain for one-shot actions.
            swing=24 if run else (8 if duck else 17)
            upper=-6-swing*sway+sin(phase+s*.6)*1.6
            elbow=49 if run else (63 if duck else 31)
            elbow+=-7*sway+10*jump
            outward=1.5+4*jump
            twist=35+5*sin(phase+s)
            wrist=-8+2*sway
            if s==1:
                upper+=reach*78+punch*100
                elbow+=reach*4-punch*18
                outward-=reach*4+punch*13
                twist+=reach*25+punch*44
                wrist+=reach*12+punch*6
            key("UpperArm."+side,(upper-torso,-s*outward,(reach*10+punch*17) if s==1 else 0))
            key("Forearm."+side,(elbow,0,0))
            key("Hand."+side,(wrist,0,s*twist))
            for k,name in enumerate(("Index","Middle","Ring","Little")):
                c=.85 if run else .14+.055*k+.025*sin(phase)
                if s==1:
                    c=c*(1.-max(reach,fist))+reach*.075+fist
                for j,angle in enumerate([57,73,45]):
                    key(f"{name}.{j+1:02d}.{side}",(0,s*angle*c,0))
            for j in [1,2]:
                curl=(fist*37+reach*3) if s==1 else 0
                key(f"Thumb.{j:02d}.{side}",(-curl,s*curl*.5,0))
    rig.animation_data.action=None
rig.animation_data.action=bpy.data.actions["Idle"]
scene.frame_set(1)
camera=bpy.data.cameras.new("Atomic eye")
camera.sensor_fit="VERTICAL"
camera.angle=radians(64)
camera.clip_start=.025
scene.camera=bpy.data.objects.new("Eye",camera)
scene.camera.location=(0,.34,1.62)
scene.camera.rotation_euler.x=radians(-14)
scene.collection.objects.link(scene.camera)
scene.render.resolution_x=1360
scene.render.resolution_y=800
for area in bpy.context.screen.areas:
    if area.type=="VIEW_3D":
        view=area.spaces.active
        view.region_3d.view_perspective="CAMERA"
        view.shading.color_type="TEXTURE"
        view.overlay.show_overlays=False
bpy.ops.wm.save_as_mainfile(filepath=str(out/"field_body.blend"))
bpy.ops.export_scene.gltf(filepath=str(out/"field_body.glb"),export_format='GLB',export_animations=True,
    export_animation_mode='ACTIONS',export_anim_single_armature=True,export_skins=True,
    export_yup=True,export_force_sampling=True,export_anim_slide_to_zero=True,export_image_format='AUTO')
