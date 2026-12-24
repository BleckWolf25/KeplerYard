import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

struct StarfieldUniforms {
    view_params: vec4<f32>, // xy: parallax offset, z: exposure, w: sun_luminance
    sun_params: vec4<f32>,  // xy: sun uv offset from center, z: sun disk radius (height uv), w: viewport aspect
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: StarfieldUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var star_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var star_samp: sampler;

fn hash21(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    return fract(dot(q, q + 45.32));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = fract(in.uv + u.view_params.xy);
    var col = textureSampleLevel(star_tex, star_samp, uv, 0.0).rgb * u.view_params.z;

    // HDR sun disk with limb darkening, corona, and a subtle four-point diffraction spike.
    let aspect = max(u.sun_params.w, 0.1);
    let centered = vec2<f32>(
        (in.uv.x - 0.5 - u.sun_params.x) * aspect,
        in.uv.y - 0.5 - u.sun_params.y,
    );
    let d_sun = length(centered);
    let disk_r = max(u.sun_params.z, 0.002);
    let r_n = d_sun / disk_r;
    let disk = 1.0 - smoothstep(0.88, 1.06, r_n);
    // Brighter at the centre, softer and dimmer toward the limb like a real photosphere.
    let disk_light = mix(1.30, 0.62, clamp(r_n * r_n, 0.0, 1.0));
    let corona = exp(-d_sun / (disk_r * 3.2)) * 0.32 + exp(-d_sun / (disk_r * 12.0)) * 0.05;
    let ang = atan2(centered.y, centered.x);
    let spike = pow(abs(cos(ang * 2.0)), 24.0) * exp(-d_sun / (disk_r * 6.5));
    let sun_lum = u.view_params.w;
    let sun_rgb = vec3<f32>(1.0, 0.96, 0.90)
        * (disk * disk_light * sun_lum * 0.9
            + corona * sun_lum * 0.22
            + spike * sun_lum * 0.085);

    col += sun_rgb;
    // Tiny dither breaks 8-bit banding in the dark sky gradient after tonemapping.
    let dither = (hash21(in.uv * vec2<f32>(1920.0, 1080.0)) - 0.5) * (1.0 / 255.0);
    col += vec3<f32>(dither);
    return vec4<f32>(col, 1.0);
}
