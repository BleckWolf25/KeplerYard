import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

struct StarfieldUniforms {
    view_params: vec4<f32>, // xy: parallax offset, z: exposure, w: sun_luminance
    sun_params: vec4<f32>,  // xy: sun uv offset from center, z: sun disk radius (height uv), w: viewport aspect
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: StarfieldUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var star_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var star_samp: sampler;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = fract(in.uv + u.view_params.xy);
    var col = textureSampleLevel(star_tex, star_samp, uv, 0.0).rgb * u.view_params.z;

    // HDR sun disk + corona; aspect-corrected so the disk stays round on wide windows.
    let aspect = max(u.sun_params.w, 0.1);
    let centered = vec2<f32>(
        (in.uv.x - 0.5 - u.sun_params.x) * aspect,
        in.uv.y - 0.5 - u.sun_params.y,
    );
    let d_sun = length(centered);
    let disk_r = max(u.sun_params.z, 0.002);
    let disk = smoothstep(disk_r * 1.35, disk_r * 0.75, d_sun);
    let corona = exp(-d_sun / (disk_r * 3.2)) * 0.32 + exp(-d_sun / (disk_r * 12.0)) * 0.05;
    let sun_rgb = vec3<f32>(1.0, 0.96, 0.90)
        * (disk * u.view_params.w * 0.9 + corona * u.view_params.w * 0.22);

    col += sun_rgb;
    return vec4<f32>(col, 1.0);
}
