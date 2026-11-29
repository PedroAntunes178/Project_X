//! Putting the players' pictures together on the screen.
//!
//! ## Render to texture, then combine
//! A Bevy camera with a `viewport` can only draw into a rectangle, but the two-player split runs
//! along a turning diagonal line. So each game camera draws into its own *image* (a texture the
//! size of the window: `RenderTarget::Image`) instead of the window, and a 2D camera draws one
//! full-window UI node whose material ([`SplitScreenMaterial`], shader `split_screen.wesl`) picks,
//! for every pixel, which player's image to show and draws the dividing line.
//!
//! The rest of the UI (HUD, windows) is drawn by that same 2D camera on top. The 2D camera is the
//! "default UI camera" ([`IsDefaultUiCamera`]), so every UI node lands on it.
//!
//! Without a renderer (headless tests, `MinimalPlugins`) none of this exists: the game cameras
//! then keep their default target, which is never drawn anyway.

use bevy::asset::embedded_asset;
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureFormat};
use bevy::shader::ShaderRef;
use bevy::window::PrimaryWindow;

use crate::core::states::AppState;

/// Where `embedded_asset!` puts the shader: compiled into the game binary.
const SHADER_PATH: &str = "embedded://project_x/camera/split_screen.wesl";

/// The most game cameras (= players) the material combines.
pub const MAX_VIEWS: usize = 4;

/// Adds the material and its shader when the app renders.
pub fn add_composite(app: &mut App) {
    // `UiMaterialPlugin` needs the render app; `ImagePlugin` gives us `Assets<Image>`.
    if app.get_sub_app(bevy::render::RenderApp).is_none() {
        return;
    }
    embedded_asset!(app, "split_screen.wesl");
    app.add_plugins(UiMaterialPlugin::<SplitScreenMaterial>::default())
        .insert_resource(CompositeAvailable);
}

/// Present when the game renders (so the cameras draw into images and get combined).
#[derive(Resource, Debug)]
pub struct CompositeAvailable;

/// The settings the shader reads. Must match `SplitSettings` in `split_screen.wesl`, field for
/// field (`ShaderType` lays them out the way the GPU expects).
///
/// Sites are in half screen heights from the screen's centre, y down (see `split.rs`). Every
/// pixel shows the picture of its nearest site.
#[derive(ShaderType, Debug, Clone, Copy, Default, PartialEq)]
pub struct SplitSettings {
    /// Sites 0 and 1 (x, y, x, y).
    pub sites01: Vec4,
    /// Sites 2 and 3.
    pub sites23: Vec4,
    /// Which image (0..3) each site shows.
    pub image_of: Vec4,
    /// How visible the line between two sites' cells is: pairs 0-1, 0-2, 0-3, 1-2 ...
    pub divider_a: Vec4,
    /// ... and pairs 1-3, 2-3 (z, w unused).
    pub divider_b: Vec4,
    /// How many sites (0 or 1: the first image fills the screen).
    pub count: u32,
}

impl SplitSettings {
    /// One picture: the first image everywhere.
    pub fn shared() -> Self {
        Self {
            count: 1,
            ..default()
        }
    }

    /// Settings for up to four sites, the image each shows, and the dividers between them.
    pub fn from_views(sites: &[Vec2], image_of: &[usize], divider: &[Vec<f32>]) -> Self {
        let site = |i: usize| sites.get(i).copied().unwrap_or(Vec2::splat(1e4));
        let image = |i: usize| image_of.get(i).copied().unwrap_or(0) as f32;
        let line = |i: usize, j: usize| {
            divider
                .get(i)
                .and_then(|row| row.get(j))
                .copied()
                .unwrap_or(0.0)
        };
        Self {
            sites01: Vec4::new(site(0).x, site(0).y, site(1).x, site(1).y),
            sites23: Vec4::new(site(2).x, site(2).y, site(3).x, site(3).y),
            image_of: Vec4::new(image(0), image(1), image(2), image(3)),
            divider_a: Vec4::new(line(0, 1), line(0, 2), line(0, 3), line(1, 2)),
            divider_b: Vec4::new(line(1, 3), line(2, 3), 0.0, 0.0),
            count: sites.len().min(MAX_VIEWS) as u32,
        }
    }
}

/// The full-window material that combines the players' pictures.
///
/// `AsBindGroup` turns the fields into GPU bindings: the uniform at binding 0, then a texture and
/// its sampler for each view. Views that don't exist get the first view's image.
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct SplitScreenMaterial {
    #[uniform(0)]
    pub settings: SplitSettings,
    #[texture(1)]
    #[sampler(2)]
    pub view0: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub view1: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    pub view2: Handle<Image>,
    #[texture(7)]
    #[sampler(8)]
    pub view3: Handle<Image>,
}

impl UiMaterial for SplitScreenMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }
}

impl SplitScreenMaterial {
    /// The image of view `i`.
    pub fn view_mut(&mut self, i: usize) -> Option<&mut Handle<Image>> {
        match i {
            0 => Some(&mut self.view0),
            1 => Some(&mut self.view1),
            2 => Some(&mut self.view2),
            3 => Some(&mut self.view3),
            _ => None,
        }
    }
}

/// The 2D camera that shows the combined picture and all the UI.
#[derive(Component, Debug)]
pub struct CompositeCamera;

/// The full-window node with the [`SplitScreenMaterial`].
#[derive(Component, Debug)]
pub struct CompositeNode;

/// The image a game camera draws into.
#[derive(Component, Debug, Clone)]
pub struct ViewImage(pub Handle<Image>);

/// A blank render-target image `size` physical pixels big.
pub fn target_image(size: UVec2) -> Image {
    let mut image = Image::new_target_texture(
        size.x.max(1),
        size.y.max(1),
        // sRGB, like the window: the camera writes encoded colours, the material reads them back
        // as linear ones, and the window encodes them again, so nothing changes on the way.
        TextureFormat::Rgba8UnormSrgb,
        None,
    );
    // Drawn by the GPU, never uploaded from the CPU: no need to keep a buffer of zeroes.
    image.data = None;
    // Nothing to keep when the window is resized: the next frame draws it again. (Bevy would
    // otherwise try to copy the old picture over, and warn that there is none.)
    image.copy_on_resize = false;
    image
}

/// The window's size in physical pixels and its scale factor (1 when there is no window).
pub fn window_size(window: Option<&Window>) -> (UVec2, f32) {
    window.map_or((UVec2::new(1280, 720), 1.0), |window| {
        (
            window.physical_size().max(UVec2::ONE),
            window.scale_factor(),
        )
    })
}

/// The render target for an image: drawing at the window's scale factor means the camera's
/// "logical" viewport matches the window's, so the mouse cursor (in logical window pixels) can be
/// passed to `Camera::viewport_to_world` as it is.
pub fn image_target(image: &Handle<Image>, scale_factor: f32) -> RenderTarget {
    RenderTarget::Image(ImageRenderTarget {
        handle: image.clone(),
        scale_factor,
    })
}

/// The 2D camera and the full-window node, for the duration of a run.
pub fn spawn_composite(
    mut commands: Commands,
    available: Option<Res<CompositeAvailable>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut images: Option<ResMut<Assets<Image>>>,
    mut materials: Option<ResMut<Assets<SplitScreenMaterial>>>,
) {
    let (Some(_), Some(images), Some(materials)) = (available, images.as_mut(), materials.as_mut())
    else {
        return;
    };
    let (size, _) = window_size(windows.single().ok());
    // A placeholder until the first game camera brings its image.
    let blank = images.add(target_image(size));
    let material = materials.add(SplitScreenMaterial {
        settings: SplitSettings::shared(),
        view0: blank.clone(),
        view1: blank.clone(),
        view2: blank.clone(),
        view3: blank,
    });
    commands.spawn((
        Name::new("Split-screen camera"),
        CompositeCamera,
        Camera2d,
        // After the game cameras (which draw into their images first).
        Camera {
            order: 10,
            ..default()
        },
        IsDefaultUiCamera,
        DespawnOnExit(AppState::InRun),
    ));
    commands.spawn((
        Name::new("Split-screen picture"),
        CompositeNode,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        MaterialNode(material),
        // Behind every other UI node, and invisible to the mouse (clicks go to the world).
        GlobalZIndex(-1_000_000),
        Pickable::IGNORE,
        DespawnOnExit(AppState::InRun),
    ));
}

/// Keeps every game camera's image the size of the window (and its scale factor in step), so the
/// pictures stay sharp when the window is resized or moved to another screen.
pub fn resize_view_images(
    windows: Query<&Window, (With<PrimaryWindow>, Changed<Window>)>,
    mut images: Option<ResMut<Assets<Image>>>,
    mut cameras: Query<(&ViewImage, &mut RenderTarget)>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let Some(images) = images.as_mut() else {
        return;
    };
    let (size, scale_factor) = window_size(Some(window));
    for (view, mut target) in &mut cameras {
        if let Some(mut image) = images.get_mut(&view.0) {
            let current = image.texture_descriptor.size;
            if current.width != size.x || current.height != size.y {
                // A render target holds no CPU data, so changing its size is enough: the GPU
                // texture is re-created at the new size.
                image.texture_descriptor.size = Extent3d {
                    width: size.x,
                    height: size.y,
                    depth_or_array_layers: 1,
                };
            }
        }
        let up_to_date = matches!(
            &*target,
            RenderTarget::Image(current)
                if current.handle == view.0 && current.scale_factor == scale_factor
        );
        if !up_to_date {
            *target = image_target(&view.0, scale_factor);
        }
    }
}
