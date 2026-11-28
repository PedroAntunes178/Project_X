// Cloud puffs: Bevy's standard (lit) material, plus soft edges. Where the cloud's surface turns
// away from the camera (its outline, as you see it), it fades out, so a puff has no hard border
// against the ground or the sky. See `CloudMaterial` in `clouds.rs` for how it is hooked up.
//
// It follows Bevy's `extended_material` example: build the standard material's input, change
// it, then let Bevy light it as usual.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

// Must match `SoftEdges` in `clouds.rs`, field for field.
struct SoftEdges {
    // How wide the fade is: the surface is fully opaque once it faces the camera at least this
    // much (0 = side-on, 1 = straight at it).
    softness: f32,
    // WebGL2 needs uniform structs padded to 16 bytes.
    @if(SIXTEEN_BYTE_ALIGNMENT)
    _padding_a: f32,
    @if(SIXTEEN_BYTE_ALIGNMENT)
    _padding_b: f32,
    @if(SIXTEEN_BYTE_ALIGNMENT)
    _padding_c: f32,
}

// Binding 100 and up: 0-99 belong to the standard material.
@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> soft_edges: SoftEdges;

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    // The standard material's colour, normal (N), direction to the camera (V)...
    var pbr_input = pbr_input_from_standard_material(in, is_front);

    // How directly this bit of surface faces the camera: 1 straight at it, 0 side-on.
    let facing = abs(dot(pbr_input.N, pbr_input.V));
    // `smoothstep` eases from 0 to 1 as `facing` goes from 0 to `softness`.
    pbr_input.material.base_color.a *= smoothstep(0.0, soft_edges.softness, facing);

    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    // The usual lighting, then fog and tonemapping.
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
