"""Build two original, exterior-only game props for Atomic in Blender 4.5.

blender --background --factory-startup --disable-autoexec --python-exit-code 1 --python tools/field_items.py
"""
from math import cos, sin, pi, tau
from pathlib import Path
from random import Random

import bpy
import bmesh
from mathutils import Vector

if not bpy.app.background:
    raise RuntimeError("Run as a background build to avoid replacing an open project")

out = Path(__file__).resolve().parents[1] / "target" / "props"
out.mkdir(parents=True, exist_ok=True)

# Pigments share a single packed texture per prop.
RED, CHIP, IRON, GLINT, DARK, SLATE, EDGE, BLACK, WALNUT, CHECK, BRONZE, CREAM, RUBBER, BROWN, MID, SILVER = range(16)
colors = [
    (159, 45, 37), (179, 54, 43), (99, 104, 109), (166, 168, 159),
    (47, 53, 61), (68, 77, 86), (106, 115, 126), (21, 24, 28),
    (108, 48, 34), (132, 62, 41), (167, 127, 72), (222, 194, 139),
    (44, 44, 42), (73, 33, 25), (83, 91, 98), (187, 190, 185)
]

def start(name):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    global pieces
    pieces = []
    rng = Random(783)
    image = bpy.data.images.new(name+" • worn finish", width=512, height=512)
    data = []
    for y in range(512):
        for x in range(512):
            k = x//128 + y//128*4
            i, j = x%128, y%128
            base = colors[k]
            grain = rng.gauss(0, 5)
            if k in (RED, CHIP):
                patina = sin(i*.29+j*.31)+cos(i*.55-j*.39)+sin(i*1.53+j*.11)
                if patina + rng.random()*.85 > (3.03 if k==RED else 2.64):
                    base = colors[IRON if (i+j)%3 else GLINT]
                grain += 5*patina + rng.uniform(-5,5)
            elif k in (WALNUT, CHECK, BROWN):
                grain += 6*sin(i*.27+3*sin(j*.1))+rng.uniform(-7,7)
                if k==CHECK:
                    grain += 15*sin((i+j)*pi/3.5)+15*sin((i-j)*pi/3.5)
            else:
                grain += 3*sin(j*3.2)+2*cos(j*.18+i*.06)
                if rng.random()<.008:
                    grain += 23
            data.extend([max(0,min(1,(c+grain)/255)) for c in base]+[1])
    image.pixels.foreach_set(data)
    image.pack()
    global mat
    mat = bpy.data.materials.new(name+" finish")
    mat.use_nodes = True
    tex = mat.node_tree.nodes.new('ShaderNodeTexImage')
    tex.image = image
    mat.node_tree.links.new(tex.outputs["Color"], mat.node_tree.nodes.get('Principled BSDF').inputs['Base Color'])

def piece(name, points, faces, tile, bevel=0, smooth=False, uv_axes=None):
    mesh=bpy.data.meshes.new(name)
    mesh.from_pydata(points,[],faces)
    mesh.materials.append(mat)
    bm=bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.recalc_face_normals(bm,faces=list(bm.faces))
    if bevel:
        bmesh.ops.bevel(bm,geom=list(bm.edges),offset=bevel,segments=2 if bevel>=.001 else 1,affect='EDGES',clamp_overlap=True)
    bm.to_mesh(mesh)
    bm.free()
    mesh.update()
    uv=mesh.uv_layers.new(name="Finish")
    minimum=[min(v.co[k] for v in mesh.vertices) for k in range(3)]
    span=[max(.00001,max(v.co[k] for v in mesh.vertices)-minimum[k]) for k in range(3)]
    for poly in mesh.polygons:
        poly.use_smooth=smooth and len(poly.vertices)<=4
        a,b=uv_axes or sorted(range(3),key=lambda k:abs(poly.normal[k]))[:2]
        for li in poly.loop_indices:
            p=mesh.vertices[mesh.loops[li].vertex_index].co
            u,v=(p[a]-minimum[a])/span[a],(p[b]-minimum[b])/span[b]
            uv.data[li].uv=((tile%4+.03+.94*u)/4,(tile//4+.03+.94*v)/4)
    obj=bpy.data.objects.new(name,mesh)
    bpy.context.scene.collection.objects.link(obj)
    pieces.append(obj)

def profile(name, contour, width, tint, bevel=0, x=0):
    # A closed silhouette in the artist's side view.
    n=len(contour)
    points=[(x+s*width/2,y,z) for s in (-1,1) for y,z in contour]
    faces=[tuple(range(n)),tuple(range(n,2*n))]
    faces.extend((i,(i+1)%n,n+(i+1)%n,n+i) for i in range(n))
    piece(name,points,faces,tint,bevel,uv_axes=(1,2))

def box(name,center,size,tint,bevel=0):
    x,y,z=center
    w,d,h=size
    profile(name,[(y-d/2,z-h/2),(y+d/2,z-h/2),(y+d/2,z+h/2),(y-d/2,z+h/2)],w,tint,bevel,x)

def disc(name,x,y,z,r,depth,tint,n=20):
    contour=[(y+r*cos(tau*i/n),z+r*sin(tau*i/n)) for i in range(n)]
    profile(name,contour,depth,tint,.00025,x)

def loft(name,path,tint,sides=10,smooth=False):
    points=[]
    for i,(y,z,w,d) in enumerate(path):
        start,end=path[max(i-1,0)],path[min(i+1,len(path)-1)]
        tangent=Vector((0,end[0]-start[0],end[1]-start[1])).normalized()
        across=Vector((0,tangent.z,-tangent.y))
        for j in range(sides):
            a=tau*(j+.5)/sides
            points.append(Vector((w*cos(a),y,z))+across*d*sin(a))
    faces=[tuple(range(sides)),tuple(range(len(points)-sides,len(points)))]
    for i in range(len(path)-1):
        for j in range(sides):
            k=i*sides+j
            l=i*sides+(j+1)%sides
            faces.append((k,l,l+sides,k+sides))
    piece(name,points,faces,tint,smooth=smooth)

def finish(filename, scale=1.):
    for obj in pieces:
        for vertex in obj.data.vertices:
            vertex.co *= scale
    scene=bpy.context.scene
    for area in bpy.context.screen.areas:
        if area.type=='VIEW_3D':
            view=area.spaces.active
            view.shading.color_type='TEXTURE'
            view.overlay.show_overlays=False
            view.region_3d.view_distance=1.6 if filename=="crowbar" else .45
            view.region_3d.view_rotation=Vector((1,.25,-.16)).to_track_quat('-Z','Y')
    bpy.ops.wm.save_as_mainfile(filepath=str(out/(filename+".blend")))
    # Keep editable pieces in the source and batch the single material for the game.
    bpy.ops.object.select_all(action='SELECT')
    bpy.context.view_layer.objects.active=pieces[0]
    bpy.ops.object.join()
    bpy.context.object.name=filename
    bpy.ops.export_scene.gltf(filepath=str(out/(filename+".glb")),export_format='GLB',export_animations=False,
        export_yup=True,export_image_format='AUTO',export_cameras=False,export_lights=False)

def crowbar():
    start("Depot red")
    # Origin is the hand socket. A faceted shank leads into a curved, worn claw.
    r=.016
    path=[(0,-.268,r,r),(0,.337,r,r)]
    for j in range(1,20):
        a=j*pi/15
        t=max(0,(j-12)/7)
        path.append((.054*(1-cos(a)),.337+.054*sin(a),r+.004*t,r-.005*t))
    loft("Oxide enamel",path,RED,8)
    loft("Bright shoulder",[(.094,.307,.019,.012),(.087,.295,.021,.010),(.074,.286,.022,.009)],IRON,8)
    for sign in (-1,1):
        profile("Chipped claw",[(.085,.302),(.071,.294),(.045,.274),(.043,.266),(.058,.271),(.082,.282)],.017,GLINT,.0018,sign*.012)
    loft("Forged heel",[(0,-.25,.016,.016),(0,-.272,.017,.016),(-.012,-.30,.020,.012),(-.038,-.333,.024,.004)],IRON,8)
    loft("Polished end",[(-.030,-.323,.023,.006),(-.042,-.34,.024,.003),(-.046,-.345,.023,.0012)],GLINT,8)
    def collar(name,z,h,r,c):
        loft(name,[(0,z-h/2,r,r),(0,z+h/2,r,r)],c,12)
    collar("Wrapped grip",0,.164,.019,RUBBER)
    for j in range(11):
        collar("Grip rib",-.074+j*.0148,.003,.0198,BLACK)
    for end in (-1,1):
        collar("Grip end",end*.083,.011,.0205,DARK)
        collar("Cream band",end*.099,.009,.0169,CREAM)
        collar("Thin stripe",end*.110,.003,.0168,CREAM)
    for side in (-1,1):
        for j,(z,l) in enumerate([(.147,.022),(.235,.043),(.268,.007),(-.158,.02),(-.218,.012)]):
            box("Paint scratch",(side*.01482,(-1)**j*.004,z),(.00025,.0013,l),GLINT)
    finish("crowbar")

def pistol():
    start("Oxblood")
    # Solid low-poly prop with a rounded profile and a patterned, inset grip.
    profile("Dark frame",[(-.079,.054),(-.08,.067),(.115,.065),(.115,.045),(.068,.040),(.022,.038),
        (.011,.014),(-.012,-.057),(-.066,-.056),(-.046,.026),(-.049,.043)],.033,DARK,.003)
    profile("Blued upper",[(-.074,.065),(-.071,.086),(-.061,.092),(.117,.092),(.124,.086),(.124,.063),(.119,.058),(-.068,.058)],.037,SLATE,.004)
    box("Upper ridge",(.0,.025,.092),(.019,.18,.005),MID,.0018)
    box("Back notch",(0,-.051,.097),(.028,.012,.008),DARK,.001)
    box("Small tab",(0,.11,.097),(.007,.009,.007),DARK,.001)
    profile("Rear contour",[(-.072,.068),(-.085,.071),(-.09,.088),(-.078,.084),(-.069,.079)],.017,BLACK,.001)
    for r,y,tile in [(.012,.124,IRON),(.009,.125,BLACK)]:
        loft("Painted end",[(y,.075,r,r),(y+.001,.075,r,r)],tile,24)
    loft("Rounded guard",[(.009,.013,.007,.004),(.033,.011,.007,.003),(.056,.013,.007,.003),(.066,.019,.007,.003),(.069,.031,.007,.003),(.066,.045,.007,.004)],DARK,10,True)
    profile("Inner silhouette",[(.028,.045),(.035,.043),(.032,.031),(.038,.022),(.033,.021),(.025,.029)],.009,IRON,.001)
    profile("Red grip",[(-.051,.037),(.012,.036),(.011,.005),(-.006,-.049),(-.013,-.060),(-.064,-.056),(-.068,-.049),(-.052,.017)],.041,WALNUT,.002)
    profile("Heel trim",[(-.066,-.052),(-.009,-.057),(-.007,-.064),(-.069,-.06)],.043,BLACK,.0015)
    for side in (-1,1):
        profile("Checker panel",[(-.045,.027),(.005,.024),(.003,.005),(-.013,-.047),(-.058,-.044),(-.045,.01)],.002,CHECK,.0006,side*.0206)
        for radius,offset,mat_id in [(.016,.022,BROWN),(.0145,.023,WALNUT),(.0128,.024,BROWN)]:
            disc("Grip medallion",side*offset,-.023,.004,radius,.0018,mat_id,32)
        star=[]
        for i in range(10):
            a=tau*i/10+.25
            r=.0115 if i%2==0 else .0055
            star.append((-.023+r*cos(a),.004+r*sin(a)))
        profile("Raised star",star,.0015,WALNUT,.0003,side*.025)
        for j in range(10):
            y=-.063+j*.0035
            profile("Fluting",[(y,.062),(y+.0019,.062),(y+.003,.086),(y+.0011,.086)],.001,BLACK,.00025,side*.0184)
        box("Worn bevel",(side*.01845,.033,.085),(.0004,.162,.0011),EDGE)
        box("Edge",(side*.01845,.046,.062),(.0004,.139,.0007),IRON)
        disc("Rivet",side*.018,-.017,.049,.0048,.004,MID)
        disc("Rivet inset",side*.0203,-.017,.049,.0024,.001,BLACK)
        disc("Grip stud",side*.022,-.038,-.034,.004,.002,BRONZE)
        box("Grip slot",(side*.0232,-.038,-.034),(.0007,.005,.0008),BROWN)
        disc("Metal badge",side*.019,-.054,.077,.007,.004,DARK)
        disc("Red enamel",side*.0212,-.042,.082,.002,.001,CHIP)
        box("Side detail",(side*.018,.01,.049),(.006,.026,.008),IRON,.0015)
    finish("compact", scale=.87)

crowbar()
pistol()
