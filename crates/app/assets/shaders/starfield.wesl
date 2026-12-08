import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

struct StarfieldUniforms {
    view_params: vec4<f32>, // xy: parallax offset, z: exposure, w: sun_luminance
    sun_params: vec4<f32>,  // xy: sun_uv_offset from center, z: sun_disk_radius_uv, w: time_s
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: StarfieldUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var star_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var star_samp: sampler;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = fract(in.uv + u.view_params.xy);
    var col = textureSampleLevel(star_tex, star_samp, uv, 0.0).rgb * u.view_params.z;

    // HDR sun disk + corona in background sky space (bloom produces natural atmospheric flare)
    let centered = in.uv - vec2<f32>(0.5, 0.5);
    let d_sun = length(centered - u.sun_params.xy);
    let disk_r = max(u.sun_params.z, 0.004);
    let disk = smoothstep(disk_r * 1.25, disk_r * 0.65, d_sun);
    let corona = exp(-d_sun / (disk_r * 3.5)) * 0.35 + exp(-d_sun / (disk_r * 14.0)) * 0.06;
    let sun_rgb = vec3<f32>(1.0, 0.96, 0.90) * (disk * u.view_params.w + corona * (u.view_params.w * 0.25));

    col += sun_rgb;
    return vec4<f32>(col, 1.0);
}
