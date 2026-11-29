// Split-screen: combines the players' pictures (one image per game camera) into the window.
// See `composite.rs` for how it is hooked up and `split.rs` for where the cutting line comes from.

import bevy_ui_render::ui_vertex_output::UiVertexOutput;

// Must match `SplitSettings` in `composite.rs`, field for field.
struct SplitSettings {
    // The cutting line's normal, in pixel directions (x right, y down). The second picture is
    // shown where dot(pixel - centre, normal) > 0.
    normal: vec2<f32>,
    // How visible the dividing line is, 0..1.
    divider: f32,
    // How many pictures: 1 = just the first one, 2 = split by the line.
    views: u32,
}

@group(1) @binding(0) var<uniform> settings: SplitSettings;
@group(1) @binding(1) var view0_texture: texture_2d<f32>;
@group(1) @binding(2) var view0_sampler: sampler;
@group(1) @binding(3) var view1_texture: texture_2d<f32>;
@group(1) @binding(4) var view1_sampler: sampler;
@group(1) @binding(5) var view2_texture: texture_2d<f32>;
@group(1) @binding(6) var view2_sampler: sampler;
@group(1) @binding(7) var view3_texture: texture_2d<f32>;
@group(1) @binding(8) var view3_sampler: sampler;

// The dividing line's colour and its width as a fraction of the screen's height.
const DIVIDER_COLOR: vec3<f32> = vec3<f32>(0.04, 0.04, 0.05);
const DIVIDER_WIDTH: f32 = 0.005;

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    // Both pictures are sampled every time (a texture sample inside an `if` that differs between
    // neighbouring pixels isn't allowed to use mip-mapping; sampling both keeps it simple).
    let first = textureSampleLevel(view0_texture, view0_sampler, in.uv, 0.0).rgb;
    if settings.views < 2u {
        return vec4<f32>(first, 1.0);
    }
    let second = textureSampleLevel(view1_texture, view1_sampler, in.uv, 0.0).rgb;

    // Signed distance (pixels) from the cutting line through the screen's centre.
    let from_centre = (in.uv - vec2<f32>(0.5)) * in.size;
    let distance = dot(from_centre, settings.normal);
    // A one-pixel soft edge between the pictures, so the cut isn't jagged.
    let pick = clamp(distance + 0.5, 0.0, 1.0);
    var color = mix(first, second, pick);

    // The dividing line, fading in as the pictures part.
    let half_width = max(1.0, in.size.y * DIVIDER_WIDTH * 0.5);
    let on_line = clamp(half_width + 0.5 - abs(distance), 0.0, 1.0);
    color = mix(color, DIVIDER_COLOR, on_line * settings.divider);
    return vec4<f32>(color, 1.0);
}
