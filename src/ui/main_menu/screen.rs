//! Spawning and tearing down the menu, the build watermark, a menu script's look, and hiding
//! the menu while Freeplay covers it.

use super::*;

const MENU_BG_PATH: &str = "ui/main-menu/menu-bg.png";
const MENU_MAGENTA_PATH: &str = "ui/main-menu/menu-bg-magenta.png";
const MENU_DESAT_PATH: &str = "ui/main-menu/menu-desat.png";
const FREAKY_MENU_PATH: &str = "ui/main-menu/freaky-menu/freaky-menu.ogg";

pub(super) const MENU_ITEM_DEFS: [(&str, &str, &str); 5] = [
    ("storymode", "ui/main-menu/items/story-mode", "storymode"),
    ("freeplay", "ui/main-menu/items/freeplay", "freeplay"),
    ("merch", "ui/main-menu/items/merch", "merch"),
    ("options", "ui/main-menu/items/options", "options"),
    ("credits", "ui/main-menu/items/credits", "credits"),
];

pub(super) fn cleanup_main_menu(
    commands: &mut Commands,
    menu: &mut MainMenuState,
    entities: &Query<Entity, With<MainMenuEntity>>,
) {
    for ent in entities {
        commands.entity(ent).despawn();
    }
    menu.active = false;
    menu.interacting = false;
    menu.flicker_timer_s = 0.0;
    menu.fade_out_timer_s = 0.0;
    menu.magenta_visible = false;
    menu.sub_screen = MainMenuSubScreen::Root;
    menu.confirm_timer_s = 0.0;
    menu.pending_confirm = None;
    menu.pending_sub_screen = None;
}

pub(super) fn spawn_main_menu_root(
    commands: &mut Commands,
    mods: &ModRegistry,
    asset_server: &AssetServer,
    layouts: &mut Assets<TextureAtlasLayout>,
    menu: &mut MainMenuState,
    shared: &mut MenuSharedState,
) {
    // Back from a song, Freeplay opens in silence until its own preview starts.
    if menu.sub_screen != MainMenuSubScreen::FreeplaySelect {
        shared.ensure_menu_music(commands, mods, asset_server, FREAKY_MENU_PATH, 0.0, false);
    }

    for sprite in crate::ui::sprite_fx::pipeline_warm_up_sprites() {
        commands.spawn((sprite, MainMenuEntity));
    }

    // Menu BG & Magenta BG (1.2x screen width)
    let bg_srv = mods
        .resolve_asset_server_path(MENU_BG_PATH)
        .unwrap_or_else(|| MENU_BG_PATH.to_string());
    let bg_tex: Handle<Image> =
        crate::play::characters::asset_cache::load_gpu_only_texture(asset_server, bg_srv, false);
    commands.spawn((
        Sprite::from_image(bg_tex),
        Anchor::CENTER,
        Transform::from_xyz(0.0, 0.0, 0.0).with_scale(Vec3::splat(1.2)),
        Visibility::Visible,
        MainMenuEntity,
        MainMenuBg(0.17),
    ));

    let mag_srv = mods
        .resolve_asset_server_path(MENU_MAGENTA_PATH)
        .unwrap_or_else(|| MENU_MAGENTA_PATH.to_string());
    let mag_tex: Handle<Image> =
        crate::play::characters::asset_cache::load_gpu_only_texture(asset_server, mag_srv, false);
    commands.spawn((
        Sprite::from_image(mag_tex),
        Anchor::CENTER,
        Transform::from_xyz(0.0, 0.0, 0.5).with_scale(Vec3::splat(1.2)),
        Visibility::Hidden,
        MainMenuEntity,
        MainMenuMagentaBg,
        MainMenuBg(0.17),
    ));

    let spacing: f32 = 160.0;
    let count = MENU_ITEM_DEFS.len();
    let top_flx = (SCREEN_HEIGHT - spacing * ((count - 1) as f32)) * 0.5;
    menu.selected_index = menu.remembered_index.min(count - 1);

    for (index, (_name, atlas_path, prefix_base)) in MENU_ITEM_DEFS.iter().enumerate() {
        let anims = vec![
            BaseAnimationData {
                name: "idle".to_string(),
                prefix: format!("{prefix_base} idle"),
                frame_rate: 24.0,
                looped: true,
                ..Default::default()
            },
            BaseAnimationData {
                name: "selected".to_string(),
                prefix: format!("{prefix_base} selected"),
                frame_rate: 24.0,
                looped: true,
                ..Default::default()
            },
        ];
        if let Some((spr, mut ctrl)) =
            load_sparrow_sprite(mods, asset_server, layouts, atlas_path, &anims)
        {
            let target_anim = if index == menu.selected_index {
                "selected"
            } else {
                "idle"
            };
            ctrl.play(target_anim, true, false, 0);
            let flx_y = top_flx + spacing * (index as f32);
            let bevy_y = SCREEN_HEIGHT * 0.5 - flx_y;
            commands.spawn((
                spr,
                Anchor::CENTER,
                Transform::from_xyz(0.0, bevy_y, 2.0),
                Visibility::Visible,
                ctrl,
                MainMenuEntity,
                MainMenuItemVisual {
                    index,
                    base_y_world: bevy_y,
                },
            ));
            if index == menu.selected_index {
                menu.cam_follow_y = bevy_y;
                menu.cam_current_y = bevy_y;
            }
        }
    }

    let font_srv = mods
        .resolve_asset_server_path(FONT_VCR_OSD_MONO)
        .unwrap_or_else(|| FONT_VCR_OSD_MONO.to_string());
    let font_h: Handle<Font> = asset_server.load(font_srv);
    // Text is set by `apply_menu_script_look` (scripts can replace it).
    for right in [false, true] {
        let (anchor, justify, x) = if right {
            (
                Anchor::BOTTOM_RIGHT,
                Justify::Right,
                SCREEN_WIDTH * 0.5 - 12.0,
            )
        } else {
            (
                Anchor::BOTTOM_LEFT,
                Justify::Left,
                -SCREEN_WIDTH * 0.5 + 12.0,
            )
        };
        let mut watermark = commands.spawn((
            Text2d::new(""),
            TextFont {
                font: font_h.clone().into(),
                font_size: FontSize::Px(16.0),
                ..default()
            },
            TextColor(Color::WHITE),
            TextLayout::justify(justify),
            bevy::sprite::Text2dShadow {
                offset: Vec2::new(1.0, -1.0),
                color: Color::BLACK,
            },
            anchor,
            Transform::from_xyz(x, -SCREEN_HEIGHT * 0.5 + 10.0, 10.0),
            Visibility::Visible,
            MainMenuEntity,
            MainMenuWatermark { right },
        ));
        if !right {
            spawn_build_watermark(&mut watermark, &font_h);
        }
    }

    // Subscreen overlay (hidden on Root)
    let desat_srv = mods
        .resolve_asset_server_path(MENU_DESAT_PATH)
        .unwrap_or_else(|| MENU_DESAT_PATH.to_string());
    let desat_tex: Handle<Image> =
        crate::play::characters::asset_cache::load_gpu_only_texture(asset_server, desat_srv, false);
    commands.spawn((
        Sprite {
            image: desat_tex,
            color: Color::srgba(0.18, 0.22, 0.42, 0.94),
            ..default()
        },
        Anchor::CENTER,
        Transform::from_xyz(0.0, 0.0, 20.0).with_scale(Vec3::splat(1.1)),
        Visibility::Hidden,
        MainMenuEntity,
        MainMenuSubOverlay,
    ));

    commands.spawn((
        Text2d::new(""),
        TextFont {
            font: font_h.into(),
            font_size: FontSize::Px(26.0),
            ..default()
        },
        TextColor(Color::WHITE),
        bevy::sprite::Text2dShadow {
            offset: Vec2::new(2.0, -2.0),
            color: Color::BLACK,
        },
        Anchor::CENTER,
        Transform::from_xyz(0.0, 0.0, 22.0),
        Visibility::Hidden,
        MainMenuEntity,
        MainMenuOverlayText,
    ));
}

/// Text of the shared overlay. Story Mode, Freeplay and Options are drawn by their own
/// screens (`ui::story_menu`, `ui::freeplay_menu`, `ui::options_menu`) and the controller
/// setup by `ui::controller_setup`; only Credits still uses it.
pub(super) fn format_subscreen_text(menu: &MainMenuState) -> String {
    match menu.sub_screen {
        MainMenuSubScreen::Credits => String::from(
            "CREDITS\n\nFRIDAY NIGHT FUNKIN'\nThe Funkin' Crew Inc.\n\nHEAVEN ENGINE\nPorted in Rust + Bevy\n\n[Esc] Back",
        ),
        _ => String::new(),
    }
}

/// Screens that show the shared darkened `menu-desat` overlay behind them.
pub(super) fn uses_shared_overlay(screen: MainMenuSubScreen) -> bool {
    matches!(
        screen,
        MainMenuSubScreen::Credits | MainMenuSubScreen::ControllerSetup
    )
}

/// Version label (yellow) after the engine name and, on prototype builds, the notice (blue) on
/// the lines below, as spans of the left watermark. Scripts replace only the engine name, so the
/// build information stays. See `crate::build_info`.
fn spawn_build_watermark(watermark: &mut EntityCommands, font: &Handle<Font>) {
    use crate::build_info::{BUILD_ID, RELEASE_CHANNEL, watermark_notice, watermark_version};

    const VERSION_COLOR: Color = Color::srgb(1.0, 0.9, 0.2);
    const NOTICE_COLOR: Color = Color::srgb(0.45, 0.75, 1.0);
    // Wraps the notice before it reaches a script's right-hand watermark.
    const MAX_WIDTH: f32 = SCREEN_WIDTH * 0.72;

    let span_font = |size: f32| TextFont {
        font: font.clone().into(),
        font_size: FontSize::Px(size),
        ..default()
    };
    // The black outline keeps the yellow and blue readable on any menu background (the default
    // one is yellow); `TextOutline` mirrors the spans onto its copies.
    watermark.insert((
        bevy::text::TextBounds::new_horizontal(MAX_WIDTH),
        crate::ui::text_outline::TextOutline::black(1.5),
    ));
    watermark.with_children(|spans| {
        spans.spawn((
            TextSpan::new(format!(" {}", watermark_version(RELEASE_CHANNEL, BUILD_ID))),
            span_font(16.0),
            TextColor(VERSION_COLOR),
        ));
        if let Some(notice) = watermark_notice(RELEASE_CHANNEL) {
            spans.spawn((
                TextSpan::new(format!("\n{notice}")),
                span_font(14.0),
                TextColor(NOTICE_COLOR),
            ));
        }
    });
}

/// Applies script changes (`set_watermark_text`, `set_menu_bg`, `set_menu_flash_bg`) to the
/// main menu, when it opens and whenever scripts change them.
#[allow(clippy::type_complexity)]
pub(super) fn apply_menu_script_look(
    mods: Res<ModRegistry>,
    asset_server: Res<AssetServer>,
    look: Res<crate::ui::menu_scripts::MenuScriptLook>,
    mut applied_generation: Local<Option<u64>>,
    spawned: Query<(), Added<MainMenuWatermark>>,
    mut watermarks: Query<(&MainMenuWatermark, &mut Text2d)>,
    mut backgrounds: Query<(&mut Sprite, &mut Transform, Has<MainMenuMagentaBg>), With<MainMenuBg>>,
) {
    if spawned.is_empty() && *applied_generation == Some(look.generation) {
        return;
    }
    *applied_generation = Some(look.generation);
    for (mark, mut text) in &mut watermarks {
        let wanted = look.watermark_text(mark.right);
        if text.0 != wanted {
            text.0 = wanted.to_string();
        }
    }
    for (mut sprite, mut transform, is_flash) in &mut backgrounds {
        let default_path = if is_flash {
            MENU_MAGENTA_PATH
        } else {
            MENU_BG_PATH
        };
        let (path, scale) = look.menu_bg(is_flash).unwrap_or((default_path, 1.2));
        sprite.image = crate::ui::genesis_style::load_menu_image(&mods, &asset_server, path);
        transform.scale = Vec3::splat(scale);
    }
}

/// Blackens the main menu while Freeplay or the character select covers it, so that no gap of
/// their transitions shows it (V-Slice stops drawing it).
pub(super) fn black_out_covered_menu(
    menu: Res<MainMenuState>,
    mut backgrounds: Query<&mut Sprite, With<MainMenuBg>>,
    mut watermarks: Query<&mut Visibility, With<MainMenuWatermark>>,
) {
    let covered = menu.freeplay_covers || menu.sub_screen == MainMenuSubScreen::CharacterSelect;
    let (color, visibility) = if covered {
        (Color::BLACK, Visibility::Hidden)
    } else {
        (Color::WHITE, Visibility::Inherited)
    };
    for mut sprite in &mut backgrounds {
        if sprite.color != color {
            sprite.color = color;
        }
    }
    for mut vis in &mut watermarks {
        vis.set_if_neq(visibility);
    }
}
