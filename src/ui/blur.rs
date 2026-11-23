//! The pause blur: a fullscreen post-process shader that blurs (and slightly darkens) the game
//! while the pause menu is open.
//!
//! ## How a post-process effect works in Bevy
//! The 3D camera first renders the scene into a texture. Post-process passes then run a
//! *fragment shader* over every pixel of that texture, reading the original and writing a new
//! color. Bevy's `FullscreenMaterialPlugin<T>` does all the render-graph plumbing: we only
//! - define a component `T` holding the shader's settings (here `strength` and `darken`),
//! - say which shader to run (`pause_blur.wgsl`, embedded in the game binary),
//! - put `T` on the camera while the effect should run, and remove it otherwise.
//!
//! The UI is drawn after post-processing, so menus stay sharp on top of the blurred game.
//! Without a renderer (tests, headless runs) the plugin isn't added, and the pause menu falls
//! back to a darker overlay.

use bevy::asset::embedded_asset;
use bevy::core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;
use bevy::shader::ShaderRef;

use crate::core::states::PauseState;

/// Where `embedded_asset!` puts the shader: `embedded://<crate>/<path from src/>`.
const SHADER_PATH: &str = "embedded://project_x/ui/pause_blur.wgsl";

/// How long the blur takes to fade in or out (real seconds).
const FADE_SECS: f32 = 0.2;

/// The blur's settings, sent to the shader every frame (`ShaderType` lays the fields out the
/// way the GPU expects; `ExtractComponent` copies the component to the render world).
///
/// The WGSL struct must match field for field. `_padding` makes the struct 16 bytes, which
/// uniform buffers require on some platforms (WebGL2).
#[derive(Component, ExtractComponent, Clone, Copy, ShaderType, Default, Debug)]
#[extract_app(RenderApp)]
pub struct PauseBlur {
    /// 0 = no blur, 1 = full blur.
    pub strength: f32,
    /// How much darker the game gets at full strength (0..1).
    pub darken: f32,
    pub _padding: Vec2,
}

impl FullscreenMaterial for PauseBlur {
    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }
}

/// Present when the blur shader is available (there is a renderer).
#[derive(Resource, Debug)]
pub struct BlurAvailable;

/// Current blur level, 0..1, moving towards 1 while paused and 0 otherwise.
#[derive(Resource, Debug, Default)]
pub struct BlurFade(pub f32);

/// Adds the shader and its render plumbing when the app renders.
pub fn add_blur(app: &mut App) {
    app.init_resource::<BlurFade>();
    if app.get_sub_app(RenderApp).is_none() {
        return;
    }
    // Compiles `pause_blur.wgsl` into the game binary, so it needs no file in `assets/`.
    embedded_asset!(app, "pause_blur.wgsl");
    app.add_plugins(FullscreenMaterialPlugin::<PauseBlur>::default())
        .insert_resource(BlurAvailable);
}

/// Fades the blur in while the pause menu is open (`PauseState::Paused`), and out otherwise.
/// A window that only *freezes* the game (`Frozen`) gets no blur. Uses real time: virtual time
/// is stopped while paused.
pub fn update_blur(
    mut commands: Commands,
    time: Res<Time<Real>>,
    state: Option<Res<State<PauseState>>>,
    available: Option<Res<BlurAvailable>>,
    mut fade: ResMut<BlurFade>,
    mut cameras: Query<(Entity, Option<&mut PauseBlur>), With<Camera3d>>,
) {
    if available.is_none() {
        return;
    }
    let target = match state.as_deref().map(State::get) {
        Some(PauseState::Paused) => 1.0,
        _ => 0.0,
    };
    // A constant-speed ramp (not smoothing), so `SecondOrder` isn't needed here.
    let step = time.delta_secs() / FADE_SECS;
    fade.0 = if fade.0 < target {
        (fade.0 + step).min(target)
    } else {
        (fade.0 - step).max(target)
    };

    for (camera, blur) in &mut cameras {
        match (fade.0 > 0.0, blur) {
            (true, Some(mut blur)) => blur.strength = fade.0,
            (true, None) => {
                commands.entity(camera).insert(PauseBlur {
                    strength: fade.0,
                    darken: 0.35,
                    ..default()
                });
            }
            (false, Some(_)) => {
                commands.entity(camera).remove::<PauseBlur>();
            }
            (false, None) => {}
        }
    }
}
