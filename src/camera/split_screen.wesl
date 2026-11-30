// Split-screen: combines the players' pictures (one image per game camera) into the window.
// Every pixel shows the picture of the nearest "site" (a Voronoi split); see `split.rs` for
// where the sites come from and `composite.rs` for how this is hooked up.

import bevy_ui_render::ui_vertex_output::UiVertexOutput;

// Must match `SplitSettings` in `composite.rs`, field for field.
struct SplitSettings {
    // Sites in half screen heights from the centre, y down: (x0, y0, x1, y1), (x2, y2, x3, y3).
    sites01: vec4<f32>,
    sites23: vec4<f32>,
    // Which image (0..3) each site shows.
    image_of: vec4<f32>,
    // How visible the line between two cells is: pairs 01, 02, 03, 12 and 13, 23.
    divider_a: vec4<f32>,
    divider_b: vec4<f32>,
    // How many sites; 0 or 1 = the first image everywhere.
    count: u32,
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

fn site(i: u32) -> vec2<f32> {
    switch i {
        case 0u: { return settings.sites01.xy; }
        case 1u: { return settings.sites01.zw; }
        case 2u: { return settings.sites23.xy; }
        default: { return settings.sites23.zw; }
    }
}

fn image_of(i: u32) -> u32 {
    return u32(settings.image_of[i] + 0.5);
}

// How visible the line between cells i and j is.
fn divider(i: u32, j: u32) -> f32 {
    let a = min(i, j);
    let b = max(i, j);
    if a == 0u {
        return settings.divider_a[b - 1u];
    }
    if a == 1u {
        if b == 2u {
            return settings.divider_a.w;
        }
        return settings.divider_b.x;
    }
    return settings.divider_b.y;
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    // Every picture is sampled, then one is picked (a texture sample inside an `if` that differs
    // between neighbouring pixels isn't allowed to use mip-mapping; sampling them all is simple).
    var colors: array<vec3<f32>, 4>;
    colors[0] = textureSampleLevel(view0_texture, view0_sampler, in.uv, 0.0).rgb;
    colors[1] = textureSampleLevel(view1_texture, view1_sampler, in.uv, 0.0).rgb;
    colors[2] = textureSampleLevel(view2_texture, view2_sampler, in.uv, 0.0).rgb;
    colors[3] = textureSampleLevel(view3_texture, view3_sampler, in.uv, 0.0).rgb;
    if settings.count < 2u {
        return vec4<f32>(colors[0], 1.0);
    }

    // This pixel in half screen heights from the centre (y down, like the sites).
    let half_height = in.size.y * 0.5;
    let p = (in.uv - vec2<f32>(0.5)) * in.size / half_height;

    // The nearest and second nearest sites.
    var first = 0u;
    var second = 1u;
    var d_first = 1e20;
    var d_second = 1e20;
    for (var i = 0u; i < settings.count; i++) {
        let d = dot(p - site(i), p - site(i));
        if d < d_first {
            second = first;
            d_second = d_first;
            first = i;
            d_first = d;
        } else if d < d_second {
            second = i;
            d_second = d;
        }
    }
    // Distance (pixels) to the line between their cells: the perpendicular bisector.
    let gap = length(site(first) - site(second));
    var to_line = 1e6;
    if gap > 1e-5 {
        to_line = (d_second - d_first) / (2.0 * gap) * half_height;
    }
    // A one-pixel soft edge between the pictures, so the cut isn't jagged.
    let blend = clamp(0.5 - to_line, 0.0, 0.5);
    var color = mix(colors[image_of(first)], colors[image_of(second)], blend);

    // The dividing line, fading in as the pictures part.
    let half_width = max(1.0, in.size.y * DIVIDER_WIDTH * 0.5);
    let on_line = clamp(half_width + 0.5 - to_line, 0.0, 1.0);
    color = mix(color, DIVIDER_COLOR, on_line * divider(first, second));
    return vec4<f32>(color, 1.0);
}
