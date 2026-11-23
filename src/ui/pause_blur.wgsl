// Pause blur: averages many samples of the game image around each pixel (a soft disk blur)
// and darkens the result a little. See `blur.rs` for how it is hooked up.

// Bound by Bevy's `FullscreenMaterialPlugin`: the game image, a sampler, and our settings.
@group(0) @binding(0) var screen_texture: texture_2d<f32>;
@group(0) @binding(1) var texture_sampler: sampler;

// Must match `PauseBlur` in `blur.rs`, field for field.
struct PauseBlur {
    strength: f32,
    darken: f32,
    _padding: vec2<f32>,
}
@group(0) @binding(2) var<uniform> settings: PauseBlur;

// Number of samples per pixel. More = smoother, slower; fine for a pause screen.
const SAMPLES: i32 = 64;
// Blur radius at full strength, as a fraction of the screen height.
const MAX_RADIUS: f32 = 0.012;
// Spreads the samples evenly over a disk (a "Vogel" or sunflower spiral).
const GOLDEN_ANGLE: f32 = 2.39996323;

// Bevy's fullscreen vertex shader gives each pixel its texture coordinate in location 0.
@fragment
fn fragment(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(screen_texture));
    // Same radius in pixels horizontally and vertically, whatever the window's shape.
    let radius = vec2<f32>(size.y / size.x, 1.0) * MAX_RADIUS * settings.strength;

    var sum = vec3<f32>(0.0);
    var total_weight = 0.0;
    for (var i = 0; i < SAMPLES; i++) {
        // Sample i sits at distance r (0..1) and angle theta on the spiral.
        let r = sqrt((f32(i) + 0.5) / f32(SAMPLES));
        let theta = f32(i) * GOLDEN_ANGLE;
        let offset = vec2<f32>(cos(theta), sin(theta)) * r * radius;
        // Closer samples count more (roughly Gaussian), which looks softer than a flat average.
        let weight = exp(-2.0 * r * r);
        sum += textureSampleLevel(screen_texture, texture_sampler, uv + offset, 0.0).rgb * weight;
        total_weight += weight;
    }
    let darkening = 1.0 - settings.darken * settings.strength;
    return vec4<f32>(sum / total_weight * darkening, 1.0);
}
