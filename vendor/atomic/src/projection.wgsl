struct Camera {
    eye: vec3f,
    aspect: f32,
    right: vec3f,
    selected: f32,
    forward: vec3f,
    tangent: f32,
    studio: vec4f,
}
const SUN = normalize(vec3f(-0.88, 0.49, 0.64));
fn sun_space(p: vec3f) -> vec3f {
    let right = normalize(cross(vec3f(0, 1, 0), SUN));
    let up = cross(SUN, right);
    return vec3f(dot(p, right) / 48., dot(p, up) / 48., 0.5 - dot(p, SUN) / 145.);
}
