//! The credits: who made the game, the art, the tools and the sounds.
//!
//! The text lives in one place, [`CREDITS`]. The credits screen (opened from the main menu)
//! draws it, and `credits_markdown` turns it into the text of `CREDITS.md` at the project
//! root; a test checks that the file still matches, so the two can't drift apart. To change the
//! credits, edit [`CREDITS`], run `cargo test credits`, and copy the text the failing test
//! prints into `CREDITS.md`.
//!
//! ## The font
//! Bevy's built-in font is a small subset of Fira Mono that only covers basic ASCII: names like
//! "Elīna Kalniņa" would show boxes for ī and ņ. The credits use the full Fira Mono Medium
//! (`assets/fonts/FiraMono-Medium.ttf`, SIL Open Font License), so they look like the rest of
//! the UI but have every Latin letter.
//!
//! ## Scrolling
//! The list scrolls slowly by itself ([`AUTO_SCROLL_SPEED`]). The mouse wheel, the arrow keys,
//! Page Up / Page Down, Home / End, and a controller's sticks or D-pad scroll it by hand; after
//! a manual scroll, the automatic scrolling waits [`MANUAL_PAUSE_SECS`] before it carries on.
//! Esc, the Back button or the controller's B return to the main menu (B arrives as Esc, see
//! `gamepad.rs`).

use bevy::input_focus::InputFocus;
use bevy::prelude::*;

use crate::core::input::text_field_has_focus;
use crate::core::settings::Settings;

use super::theme;

/// The full font, with the letters Bevy's built-in subset lacks (ī, ņ, ...).
pub const CREDITS_FONT: &str = "fonts/FiraMono-Medium.ttf";

/// One line of the credits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Credit {
    /// A person or a thing being credited, in large letters.
    Name(&'static str),
    /// A sentence or two about it.
    Text(&'static str),
    /// One entry of a list (the KayKit packs, the crates).
    Item(&'static str),
}

/// A heading and its lines.
#[derive(Debug, Clone, Copy)]
pub struct CreditSection {
    pub heading: &'static str,
    pub lines: &'static [Credit],
}

/// Everything the credits say, in order. `CREDITS.md` is generated from this.
pub const CREDITS: &[CreditSection] = &[
    CreditSection {
        heading: "Created by",
        lines: &[
            Credit::Name("Pedro Antunes"),
            Credit::Text("Design, programming and direction."),
        ],
    },
    CreditSection {
        heading: "Ideas and support",
        lines: &[Credit::Name("Elīna Kalniņa")],
    },
    CreditSection {
        heading: "3D art",
        lines: &[
            Credit::Name("Kay Lousberg, KayKit"),
            Credit::Text(
                "www.kaylousberg.com. Released under CC0 (public domain). Characters, animations, \
                 props, items and buildings come from these packs:",
            ),
            Credit::Item("KayKit Adventurers 2.0"),
            Credit::Item("KayKit Character Animations 1.1"),
            Credit::Item("KayKit Dungeon Pack 1.1"),
            Credit::Item("KayKit Forest Nature Pack 1.0"),
            Credit::Item("KayKit Halloween Bits 1.0"),
            Credit::Item("KayKit Medieval Hexagon Pack 1.0.1"),
            Credit::Item("KayKit Mystery Monthly Series 4 (1.1)"),
            Credit::Item("KayKit Mystery Monthly Series 5 (1.1)"),
            Credit::Item("KayKit Mystery Monthly Series 6 (1.1)"),
            Credit::Item("KayKit Resource Bits 1.0"),
            Credit::Item("KayKit Restaurant Bits 1.0"),
            Credit::Item("KayKit RPG Tools Bits 1.0"),
            Credit::Item("KayKit Skeletons 1.1"),
            Credit::Text(
                "Some models were changed or combined for the game; assets/models/LICENSES.md \
                 lists every file and where it came from.",
            ),
        ],
    },
    CreditSection {
        heading: "Made with AI assistance",
        lines: &[
            Credit::Name("Claude (Anthropic)"),
            Credit::Text(
                "Most of the code, the Blender scripts, the placeholder sounds and the \
                 documentation were written with Claude, an AI assistant, following the \
                 owner's design and task briefs. Every change was directed, reviewed and \
                 playtested by Pedro Antunes.",
            ),
        ],
    },
    CreditSection {
        heading: "Engine and libraries",
        lines: &[
            Credit::Name("Bevy"),
            Credit::Text("bevyengine.org. MIT or Apache 2.0. Thanks to everyone who builds it."),
            Credit::Name("Rust crates"),
            Credit::Item("rand (MIT or Apache 2.0)"),
            Credit::Item("chacha20, RustCrypto (MIT or Apache 2.0)"),
            Credit::Item("serde (MIT or Apache 2.0)"),
            Credit::Item("ron (MIT or Apache 2.0)"),
            Credit::Text("And the many crates they and Bevy are built on."),
            Credit::Name("Fira Mono"),
            Credit::Text("The Mozilla Foundation and Telefonica S.A. SIL Open Font License 1.1."),
        ],
    },
    CreditSection {
        heading: "Sounds",
        lines: &[Credit::Text(
            "Placeholder music, ambience and sound effects generated by the project's own \
             script (tools/audio/make_placeholder_sounds.py), CC0. Real sounds will be \
             credited here.",
        )],
    },
    CreditSection {
        heading: "Playtesters",
        lines: &[Credit::Text("Your name could be here.")],
    },
    CreditSection {
        heading: "Thank you for playing",
        lines: &[],
    },
];

/// The text of `CREDITS.md` (only the test needs it).
#[cfg(test)]
pub fn credits_markdown() -> String {
    let mut out = String::from(
        "# Credits\n\n<!-- Generated from src/ui/credits.rs: edit the list there, then run `cargo test credits` and copy the text it prints. -->\n",
    );
    for section in CREDITS {
        out.push_str(&format!("\n## {}\n", section.heading));
        let mut previous: Option<Credit> = None;
        for line in section.lines {
            // A blank line between paragraphs, but none inside a list.
            let in_list =
                matches!(previous, Some(Credit::Item(_))) && matches!(line, Credit::Item(_));
            if !in_list {
                out.push('\n');
            }
            match line {
                Credit::Name(name) => out.push_str(&format!("**{name}**\n")),
                Credit::Text(text) => out.push_str(&format!("{text}\n")),
                Credit::Item(item) => out.push_str(&format!("- {item}\n")),
            }
            previous = Some(*line);
        }
    }
    out
}

// ------------------------------------------------------------------------------ screen

/// Pixels per second the credits scroll by themselves.
pub const AUTO_SCROLL_SPEED: f32 = 30.0;
/// Seconds the automatic scrolling waits after the player scrolled by hand (or after opening).
pub const MANUAL_PAUSE_SECS: f32 = 2.5;
/// Pixels per second while an arrow key is held, or a stick is pushed all the way.
const MANUAL_SPEED: f32 = 600.0;

/// The scrolling area of the credits screen.
#[derive(Component, Debug)]
pub struct CreditsScroll {
    /// Seconds until automatic scrolling (re)starts.
    wait: f32,
    /// Where this system left the scroll position: anything else means the mouse wheel moved it.
    /// Sub-pixel progress is kept here too, so slow scrolling stays smooth.
    exact: f32,
}

impl Default for CreditsScroll {
    fn default() -> Self {
        Self {
            wait: MANUAL_PAUSE_SECS,
            exact: 0.0,
        }
    }
}

/// A text node in the credits font.
fn credit_text(content: &str, size: f32, color: Color, font: &Option<Handle<Font>>) -> impl Bundle {
    (
        Text::new(content),
        TextFont {
            // Without an asset server (headless tests) the default font is fine.
            font: font.clone().map(FontSource::from).unwrap_or_default(),
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
        TextLayout::justify(Justify::Center),
    )
}

/// Spawns the credits panel: a heading, the scrolling list and a Back button.
/// `font` is the credits font, if there is an asset server to load it.
pub fn spawn_credits_screen(menu: &mut ChildSpawnerCommands, font: Option<Handle<Font>>) {
    use super::widgets::{UiAction, button};

    // `insert` replaces the panel's `Node`: one entity can't have two.
    menu.spawn(theme::panel_node())
        .insert(Node {
            width: px(760),
            // Fill the rest of the screen below the game's title, and no more: a zero basis
            // means "size me from the free space", not from my (very tall) content.
            flex_basis: px(0),
            flex_grow: 1.0,
            min_height: px(0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(10),
            padding: px(18).all(),
            border: px(2).all(),
            border_radius: BorderRadius::all(px(8)),
            ..default()
        })
        .with_children(|panel| {
            panel.spawn(theme::title("Credits"));
            panel
                .spawn((
                    Name::new("Credits list"),
                    CreditsScroll::default(),
                    super::widgets::Scrollable,
                    ScrollPosition::default(),
                    Node {
                        width: percent(100),
                        flex_basis: px(0),
                        flex_grow: 1.0,
                        min_height: px(0),
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        overflow: Overflow::scroll_y(),
                        ..default()
                    },
                ))
                .with_children(|list| {
                    for section in CREDITS {
                        list.spawn((
                            credit_text(section.heading, 22.0, theme::GOLD, &font),
                            Node {
                                margin: UiRect::new(px(0), px(0), px(28), px(8)),
                                ..default()
                            },
                        ));
                        for line in section.lines {
                            let (bundle, margin) = match line {
                                Credit::Name(name) => {
                                    (credit_text(name, 26.0, theme::TEXT, &font), 6.0)
                                }
                                Credit::Text(text) => {
                                    (credit_text(text, 15.0, theme::TEXT_DIM, &font), 6.0)
                                }
                                Credit::Item(item) => {
                                    (credit_text(item, 15.0, theme::TEXT, &font), 1.0)
                                }
                            };
                            list.spawn((
                                bundle,
                                Node {
                                    max_width: px(640),
                                    margin: UiRect::vertical(px(margin)),
                                    ..default()
                                },
                            ));
                        }
                    }
                    // Room at the end, so the last heading can scroll up into the middle.
                    list.spawn(Node {
                        height: px(160),
                        flex_shrink: 0.0,
                        ..default()
                    });
                });
            panel.spawn(theme::small(
                "Mouse wheel, arrow keys or stick to scroll. Esc or B to go back.",
            ));
            panel.spawn(button("Back", UiAction::Back));
        });
}

/// Scrolls the credits: slowly by itself, or by hand with the keys and the controller.
/// (The mouse wheel is handled by `widgets::scroll_with_wheel`; this system notices it moved the
/// list and pauses the automatic scrolling.)
#[allow(clippy::too_many_arguments)]
pub fn scroll_credits(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<Settings>,
    focus: Option<Res<InputFocus>>,
    windows: Query<(), With<Window>>,
    gamepads: Query<&Gamepad>,
    mut lists: Query<(&mut CreditsScroll, &mut ScrollPosition, &ComputedNode)>,
) {
    let dt = time.delta_secs();
    // Positive = down the list (towards the end).
    let mut manual = 0.0;
    let mut jump = None;
    if !text_field_has_focus(focus.as_deref(), &windows) {
        if keys.pressed(KeyCode::ArrowDown) {
            manual += MANUAL_SPEED * dt;
        }
        if keys.pressed(KeyCode::ArrowUp) {
            manual -= MANUAL_SPEED * dt;
        }
        if keys.just_pressed(KeyCode::Home) {
            jump = Some(f32::NEG_INFINITY);
        }
        if keys.just_pressed(KeyCode::End) {
            jump = Some(f32::INFINITY);
        }
    }
    for gamepad in &gamepads {
        // Either stick (stick up = +y = towards the top of the list).
        for stick in [gamepad.left_stick(), gamepad.right_stick()] {
            let stick = settings.gamepad.apply_dead_zone(stick);
            if stick.y.is_finite() {
                manual -= stick.y * MANUAL_SPEED * dt;
            }
        }
        if gamepad.pressed(GamepadButton::DPadDown) {
            manual += MANUAL_SPEED * dt;
        }
        if gamepad.pressed(GamepadButton::DPadUp) {
            manual -= MANUAL_SPEED * dt;
        }
    }

    for (mut scroll, mut position, computed) in &mut lists {
        // `ComputedNode` sizes are in physical pixels; `ScrollPosition` is in logical pixels.
        let scale = computed.inverse_scale_factor();
        let view = computed.size().y * scale;
        let max = (computed.content_size().y * scale - view).max(0.0);
        let mut page = 0.0;
        if keys.just_pressed(KeyCode::PageDown) {
            page += view * 0.8;
        }
        if keys.just_pressed(KeyCode::PageUp) {
            page -= view * 0.8;
        }

        // The mouse wheel moved it since last frame: that's a manual scroll too.
        let wheeled = (position.y - scroll.exact.round()).abs() > 0.5;
        if wheeled {
            scroll.exact = position.y;
        }
        let by_hand = wheeled || manual != 0.0 || page != 0.0 || jump.is_some();

        let mut target = scroll.exact + manual + page;
        if let Some(jump) = jump {
            target = jump;
        }
        if by_hand {
            scroll.wait = MANUAL_PAUSE_SECS;
        } else if scroll.wait > 0.0 {
            scroll.wait -= dt;
        } else {
            target += AUTO_SCROLL_SPEED * dt;
        }
        let target = if target.is_finite() {
            target.clamp(0.0, max)
        } else if target > 0.0 {
            max
        } else {
            0.0
        };
        scroll.exact = target;
        // Whole pixels, so the text stays crisp; `exact` keeps the fraction.
        let shown = target.round();
        if position.y != shown {
            position.y = shown;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `CREDITS.md` must say what the credits screen says.
    #[test]
    fn credits_md_matches_the_screen() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/CREDITS.md");
        let file = std::fs::read_to_string(path).unwrap_or_default();
        let expected = credits_markdown();
        assert!(
            file == expected,
            "CREDITS.md is out of date. Replace it with:\n\n{expected}"
        );
    }

    #[test]
    fn credits_name_everyone() {
        let names: Vec<_> = CREDITS
            .iter()
            .flat_map(|s| s.lines)
            .filter_map(|line| match line {
                Credit::Name(name) => Some(*name),
                _ => None,
            })
            .collect();
        for who in [
            "Pedro Antunes",
            "Elīna Kalniņa",
            "Kay Lousberg, KayKit",
            "Bevy",
        ] {
            assert!(names.contains(&who), "{who} is missing from the credits");
        }
    }

    /// Every KayKit pack named in `assets/models/LICENSES.md` is credited.
    #[test]
    fn credits_list_every_kaykit_pack() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/models/LICENSES.md");
        let licenses = std::fs::read_to_string(path).expect("assets/models/LICENSES.md");
        let credited = credits_markdown();
        // Table cells look like "| KayKit Dungeon Pack 1.1 |".
        for cell in licenses.split('|').map(str::trim) {
            let Some(pack) = cell.strip_prefix("KayKit ") else {
                continue;
            };
            assert!(
                credited.contains(&format!("KayKit {pack}")),
                "KayKit {pack} (from assets/models/LICENSES.md) is missing from the credits"
            );
        }
    }

    /// The credits font is in the assets folder.
    #[test]
    fn credits_font_exists() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/");
        assert!(std::path::Path::new(&format!("{path}{CREDITS_FONT}")).exists());
    }
}
