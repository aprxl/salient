struct Pose {
    // Object ID and first-person flag, followed by skinning matrices.
    info: vec4f,
    matrices: array<mat4x4f>,
}
@group(0) @binding(0) var<storage, read> pose: Pose;
@group(1) @binding(0) var<uniform> view: Camera;
@group(1) @binding(1) var depth_map: texture_depth_2d;
@group(1) @binding(2) var sun_sampler: sampler_comparison;
@group(1) @binding(3) var base_sampler: sampler;
@group(2) @binding(0) var albedo: texture_2d<f32>;

struct ModelInput {
    @location(0) position:vec3f,
    @location(1) normal:vec3f,
    @location(2) uv:vec2f,
    @location(3) joints:vec4u,
    @location(4) weights:vec4f,
    @location(5) color:vec4f,
}

fn skin(v:ModelInput)->mat4x4f {
    return pose.matrices[v.joints.x]*v.weights.x + pose.matrices[v.joints.y]*v.weights.y
        + pose.matrices[v.joints.z]*v.weights.z + pose.matrices[v.joints.w]*v.weights.w;
}

@vertex
fn model_shadow(v:ModelInput)->@builtin(position) vec4f {
    let point=skin(v)*vec4f(v.position,1.);
    return vec4f(sun_space(point.xyz),1.);
}

struct ModelPixel {
    @builtin(position) clip:vec4f,
    @location(0) world:vec3f,
    @location(1) normal:vec3f,
    @location(2) uv:vec2f,
    @location(3) color:vec4f,
}

@vertex
fn model_vertex(v:ModelInput)->ModelPixel {
    let m=skin(v);
    var p=(m*vec4f(v.position,1.)).xyz;
    let a=m[0].xyz;
    let b=m[1].xyz;
    let c=m[2].xyz;
    let adj=mat3x3f(cross(b,c),cross(c,a),cross(a,b));
    var normal=normalize(adj*v.normal)*sign(dot(a,cross(b,c)));
    let basis=mat3x3f(view.right,cross(view.right,view.forward),-view.forward);
    var eye=transpose(basis)*(p-view.eye);
    if pose.info.y>0. {
        eye=p;
        p=view.eye+basis*eye;
        normal=basis*normal;
    }
    let near=select(0.035,0.015,pose.info.y>0.);
    let z=-eye.z;
    let xy=vec2f(eye.x/view.aspect,eye.y)/view.tangent;
    return ModelPixel(vec4f(xy,(z-near)*200./(200.-near),z),p,normal,v.uv,v.color);
}

@fragment
fn model_fragment(p:ModelPixel)->@location(0) vec4f {
    let base=textureSample(albedo,base_sampler,p.uv)*p.color;
    if base.a<0.5 {discard;}
    let n=normalize(p.normal);
    if view.studio.x>0. {
        let eye=normalize(view.eye-p.world);
        let key=normalize(view.right*(-0.55)+vec3f(0.,0.9,0.)-view.forward*0.52);
        let diffuse=max(dot(key,n),0.);
        let shine=pow(max(dot(normalize(key+eye),n),0.),26.);
        let rim=pow(1.-abs(dot(eye,n)),3.);
        let fill=vec3f(0.51,0.58,0.70)+vec3f(1.05,0.93,0.80)*diffuse;
        return vec4f(base.rgb*fill+vec3f(0.11,0.12,0.14)*shine+vec3f(0.13,0.16,0.21)*rim,1.);
    }
    let local=pose.info.y>0.;
    let light=sun_space(p.world+0.04*n);
    var visibility=1.;
    if !local && max(abs(light.x),abs(light.y))<1. {
        visibility=textureSampleCompareLevel(depth_map,sun_sampler,light.xy*vec2f(0.5,-0.5)+0.5,light.z);
    }
    let ambient=vec3f(0.43,0.51,0.65)*(0.85+0.23*n.y);
    let diffuse=vec3f(1.86,1.34,0.90)*max(dot(n,SUN),0.)*visibility;
    let ray=p.world-view.eye;
    var rgb=base.rgb*(ambient+diffuse);
    if local {
        rgb=base.rgb*(vec3f(0.67,0.67,0.69)+diffuse*0.73);
    }else{
        rgb=mix(rgb,vec3f(0.70,0.74,0.83),1.-exp(-0.000104*dot(ray,ray)));
        if pose.info.x==view.selected {
            rgb+=vec3f(1.,0.46,0.07)*0.45*pow(1.-abs(dot(n,normalize(ray))),3.);
        }
    }
    return vec4f(rgb,1.);
}
