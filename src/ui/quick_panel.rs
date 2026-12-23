use std::path::PathBuf;
use std::process::Command;

use bevy::prelude::*;

use crate::animations::SparrowAtlas;
use crate::mods::ModRegistry;
use crate::ui::main_menu::{MainMenuState, MainMenuSubScreen};
use crate::ui::menu_shared::{ActiveScene, AppScene, MenuSharedState, play_menu_sfx};
use crate::utils::constants::FONT_VCR_OSD_MONO;

/// Official standalone editor repository opened when the local binary is not installed.
pub const HEAVEN_COMPOSER_URL: &str = "https://github.com/andereii/heaven-composer";

const PANEL_BG_PNG: &str = "ui/quick-panel/panel-bg.png";
const PANEL_BG_XML: &str = "ui/quick-panel/panel-bg.xml";
const TAB_KEYBOARD_PNG: &str = "ui/quick-panel/tabSquareKeyboard/spritemap1.png";
const FONT_FUNKIN_OPTIONS: &str = "ui/fonts/FunkinOptions.otf";
const OPEN_SFX_PATH: &str = "ui/quick-panel/sounds/open-tab-soft.ogg";
const CLOSE_SFX_PATH: &str = "ui/quick-panel/sounds/close-tab-soft.ogg";
const SCROLL_SFX_PATH: &str = "ui/quick-panel/sounds/menu-scroll.ogg";
const CONFIRM_SFX_PATH: &str = "ui/quick-panel/sounds/menu-press.ogg";

/// Mirrors V-Slice `QuickPanelState` timing & layout constants (`preview/public-playtest`).
pub const MOVE_DURATION_S: f32 = 0.4;
/// How long `TAB` is held to open the panel; a tap is left to the screen under it.
pub const OPEN_HOLD_S: f32 = 0.8;

/// Height the description bar slides by before its text has been laid out.
const DESC_BAR_MIN_HEIGHT_PX: f32 = 96.0;
pub const BG_ALPHA: f32 = 0.6;
/// How long the pull tab stays opaque after the panel closes or the menu opens.
pub const TAB_FADE_DELAY_S: f32 = 0.75;
/// How long an opaque pull tab takes to fade out.
pub const TAB_FADE_DURATION_S: f32 = 0.4;
/// Opacity of the idle pull tab.
pub const TAB_MIN_ALPHA: f32 = 0.04;
/// Steepness of the pull tab's exponential opacity curve (`2^TAB_CURVE_EXP` end-to-end growth).
const TAB_CURVE_EXP: f32 = 5.0;
pub const SCROLL_REPEAT_DELAY_S: f32 = 0.4;
pub const SCROLL_REPEAT_INTERVAL_S: f32 = 0.12;
const PANEL_WIDTH_PX: f32 = 467.0;
const SELECTED_BAR_YELLOW: Color = Color::srgb(1.0, 0.875, 0.17);
const UNSELECTED_ITEM_GRAY: Color = Color::srgb(0.84, 0.84, 0.84);
const RADIAL_MAX_TILT_DEG: f32 = 4.5;
const RADIAL_BASE_LEFT_PX: f32 = 42.0;
const RADIAL_CURVE_EXTRA_PX: f32 = 26.0;

/// Returns `(margin_left_px, rotation_deg)` for item `idx` out of `count` so every row (icon,
/// label, and yellow selection bar) follows the curved dome arc of `panel-bg.png` without
/// touching the left border.
fn radial_row_layout(idx: usize, count: usize) -> (f32, f32) {
    if count <= 1 {
        return (RADIAL_BASE_LEFT_PX, 0.0);
    }
    let center = (count - 1) as f32 * 0.5;
    let t = (idx as f32 - center) / center; // -1.0 (top) .. +1.0 (bottom)
    let margin_left = RADIAL_BASE_LEFT_PX + (t * t) * RADIAL_CURVE_EXTRA_PX;
    let angle_deg = -t * RADIAL_MAX_TILT_DEG;
    (margin_left, angle_deg)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickPanelAction {
    Freeplay,
    Options,
    HeavenComposer,
    CrashLogs,
    ExitToTitle,
}

#[derive(Debug, Clone, Copy)]
pub struct QuickPanelItem {
    pub label: &'static str,
    pub description: &'static str,
    pub icon_path: &'static str,
    pub action: QuickPanelAction,
}

pub const QUICK_PANEL_ITEMS: &[QuickPanelItem] = &[
    QuickPanelItem {
        label: "Freeplay",
        description: "Jump straight into Freeplay song selection.",
        icon_path: "ui/quick-panel/icons/freeplay.png",
        action: QuickPanelAction::Freeplay,
    },
    QuickPanelItem {
        label: "Options",
        description: "Adjust gameplay, audio, scoring, and display preferences.",
        icon_path: "ui/quick-panel/icons/options.png",
        action: QuickPanelAction::Options,
    },
    QuickPanelItem {
        label: "Heaven Composer",
        description: "Launch Heaven Composer if installed, or open its GitHub repository.",
        icon_path: "ui/quick-panel/icons/chart-editor.png",
        action: QuickPanelAction::HeavenComposer,
    },
    QuickPanelItem {
        label: "Crash Logs",
        description: "Open the engine crash logs folder.",
        icon_path: "ui/quick-panel/icons/crash-log.png",
        action: QuickPanelAction::CrashLogs,
    },
    QuickPanelItem {
        label: "Title Screen",
        description: "Return to the base game's title screen.",
        icon_path: "ui/quick-panel/icons/back.png",
        action: QuickPanelAction::ExitToTitle,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorLaunchTarget {
    Binary(bool),
    BrowserUrl(&'static str),
}

/// Resolves whether a local `heaven-composer` executable is available on the system.
pub fn find_heaven_composer_binary() -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("HEAVEN_COMPOSER_BIN") {
        let p = PathBuf::from(env_path.trim());
        if p.is_file() {
            return Some(p);
        }
    }

    let names: &[&str] = if cfg!(target_os = "windows") {
        &["heaven-composer.exe", "HeavenComposer.exe"]
    } else {
        &["heaven-composer", "HeavenComposer"]
    };

    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// Launches the installed Heaven Composer binary, or opens its GitHub repository in the browser.
pub fn launch_heaven_composer_or_open_repo() -> EditorLaunchTarget {
    if let Some(bin) = find_heaven_composer_binary() {
        let ok = Command::new(&bin).spawn().is_ok();
        if ok {
            return EditorLaunchTarget::Binary(true);
        }
    }
    open_external_target(HEAVEN_COMPOSER_URL);
    EditorLaunchTarget::BrowserUrl(HEAVEN_COMPOSER_URL)
}

fn open_external_target(target: &str) {
    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open").arg(target).spawn();
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(target).spawn();
    #[cfg(target_os = "windows")]
    let _ = Command::new("cmd")
        .args(["/C", "start", "", target])
        .spawn();
}

fn open_crash_logs_folder() {
    let dir = heaven_app::resolve_assets_dir()
        .parent()
        .map(|p| p.join("logs"))
        .unwrap_or_else(|| PathBuf::from("logs"));
    let _ = std::fs::create_dir_all(&dir);
    open_external_target(&dir.to_string_lossy());
}

#[derive(Resource, Debug, Clone)]
pub struct QuickPanelState {
    pub open: bool,
    /// Normalized slide progress: `0.0` = closed, `1.0` = fully open.
    pub slide_progress: f32,
    pub selected_idx: usize,
    pub tab_idle_s: f32,
    pub tab_alpha: f32,
    /// Progress along the pull tab's opacity curve: `0.0` = idle, `1.0` = opaque.
    tab_charge: f32,
    pub bg_anim_timer_s: f32,
    pub bg_frame_count: usize,
    pub repeat_dir: i32,
    pub repeat_hold_s: f32,
    pub repeat_tick_s: f32,
    pub status_hint: String,
    /// Seconds the open key has been held, `None` while it is up (or spent on closing).
    pub open_hold_s: Option<f32>,
    /// The panel key was released before opening the panel, this frame (Freeplay opens the
    /// character select on it).
    pub tapped: bool,
}

impl Default for QuickPanelState {
    fn default() -> Self {
        Self {
            open: false,
            slide_progress: 0.0,
            selected_idx: 0,
            tab_idle_s: 0.0,
            tab_alpha: 1.0,
            tab_charge: 1.0,
            bg_anim_timer_s: 0.0,
            bg_frame_count: 1,
            repeat_dir: 0,
            repeat_hold_s: 0.0,
            repeat_tick_s: 0.0,
            status_hint: String::new(),
            open_hold_s: None,
            tapped: false,
        }
    }
}

impl QuickPanelState {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.tab_idle_s = 0.0;
        self.set_tab_charge(1.0);
        if !self.open {
            self.repeat_dir = 0;
            self.status_hint.clear();
        }
    }

    /// Feeds the panel key: held for [`OPEN_HOLD_S`] it opens the panel, tapped it closes it.
    /// With `allowed` false (the menu is busy) a hold does not count. Returns whether the panel
    /// opened or closed.
    pub fn update_open_key(
        &mut self,
        just_pressed: bool,
        held: bool,
        allowed: bool,
        dt_s: f32,
    ) -> bool {
        // On a slow frame the press and the release arrive together.
        let was_down = just_pressed || self.open_hold_s.is_some();
        self.tapped = !self.open && !held && allowed && was_down;
        if self.open {
            self.open_hold_s = None;
            if just_pressed {
                self.toggle();
            }
            return just_pressed;
        }
        if !held || !allowed {
            self.open_hold_s = None;
            return false;
        }
        if just_pressed {
            self.open_hold_s = Some(0.0);
        } else if let Some(hold_s) = self.open_hold_s.as_mut() {
            *hold_s += dt_s;
            if *hold_s >= OPEN_HOLD_S {
                self.open_hold_s = None;
                self.toggle();
                return true;
            }
        }
        false
    }

    pub fn step_selection(&mut self, delta: i32) {
        let len = QUICK_PANEL_ITEMS.len() as i32;
        if len <= 0 {
            return;
        }
        self.selected_idx = (self.selected_idx as i32 + delta).rem_euclid(len) as usize;
        self.tab_idle_s = 0.0;
        self.status_hint.clear();
    }

    pub fn advance_timers(&mut self, dt: f32) {
        let step = if MOVE_DURATION_S > 0.0 {
            dt / MOVE_DURATION_S
        } else {
            1.0
        };
        if self.open {
            self.slide_progress = (self.slide_progress + step).min(1.0);
            self.tab_idle_s = 0.0;
            self.set_tab_charge(1.0);
            self.bg_anim_timer_s += dt;
        } else {
            self.slide_progress = (self.slide_progress - step).max(0.0);
            if self.open_hold_s.is_some() {
                // Released early, the tab fades back at once.
                self.tab_idle_s = TAB_FADE_DELAY_S;
                self.set_tab_charge(self.tab_charge + dt / OPEN_HOLD_S);
            } else {
                self.tab_idle_s += dt;
                let fading_s = (self.tab_idle_s - TAB_FADE_DELAY_S).clamp(0.0, dt.max(0.0));
                self.set_tab_charge(self.tab_charge - fading_s / TAB_FADE_DURATION_S);
            }
        }
    }

    /// Moves the pull tab along its opacity curve, exponential in and the same curve back out.
    fn set_tab_charge(&mut self, charge: f32) {
        self.tab_charge = charge.clamp(0.0, 1.0);
        let curve = ((self.tab_charge * TAB_CURVE_EXP).exp2() - 1.0) / (TAB_CURVE_EXP.exp2() - 1.0);
        self.tab_alpha = TAB_MIN_ALPHA + (1.0 - TAB_MIN_ALPHA) * curve;
    }

    pub fn eased_slide(&self) -> f32 {
        let t = self.slide_progress.clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    }
}

#[derive(Component)]
struct QuickPanelBackdrop;

#[derive(Component)]
struct QuickPanelDrawer;

#[derive(Component)]
struct QuickPanelBgImage;

#[derive(Component)]
struct QuickPanelPullTabNode;

/// Marks sprites inside the pull-tab whose alpha tracks `qp.tab_alpha`.
/// `boil_base` is `Some(base_idx)` for 3-frame animated sprites (border / inner fill).
#[derive(Component)]
struct QuickPanelPullTabSprite {
    boil_base: Option<usize>,
    is_arrow: bool,
}

#[derive(Component)]
struct QuickPanelPullTabLabelRow;

#[derive(Component)]
struct QuickPanelRowNode(usize);

#[derive(Component)]
struct QuickPanelRowIcon(usize);

#[derive(Component)]
struct QuickPanelRowText(usize);

#[derive(Component)]
struct QuickPanelDescBar;

#[derive(Component)]
struct QuickPanelDescText;

/// Texture atlas indices for `assets/ui/quick-panel/tabSquareKeyboard/spritemap1.png` (`994x310`).
const TAB_ATLAS_OUTLINE: usize = 0;
const TAB_ATLAS_BORDER_BASE: usize = 1; // 3 boil frames: 1, 2, 3
const TAB_ATLAS_FILL_BASE: usize = 4; // 3 boil frames: 4, 5, 6
const TAB_ATLAS_KEYCAP: usize = 7;
const TAB_ATLAS_ARROW: usize = 8;

fn build_tab_keyboard_atlas(
    layouts: &mut Assets<TextureAtlasLayout>,
) -> Handle<TextureAtlasLayout> {
    let mut layout = TextureAtlasLayout::new_empty(UVec2::new(994, 310));
    // 0: outer black curved outline (`[`)
    layout.add_texture(URect::new(2, 2, 139, 215));
    // 1..=3: light-gray curved border trapezoid (3 boil frames)
    layout.add_texture(URect::new(140, 2, 268, 225));
    layout.add_texture(URect::new(269, 2, 395, 223));
    layout.add_texture(URect::new(396, 2, 521, 224));
    // 4..=6: black inner trapezoid fill (3 boil frames)
    layout.add_texture(URect::new(522, 2, 654, 210));
    layout.add_texture(URect::new(655, 2, 786, 209));
    layout.add_texture(URect::new(787, 2, 915, 207));
    // 7: `[TAB]` rounded keycap
    layout.add_texture(URect::new(300, 224, 359, 270));
    // 8: left-pointing triangle arrow (flipped horizontally when panel is open)
    layout.add_texture(URect::new(270, 224, 289, 270));
    layouts.add(layout)
}

/// Exception to `load_texture`: the palette mask is remapped on the CPU, then uploaded GPU-only
/// (`RENDER_WORLD`), so the pixels are freed after the upload.
fn load_panel_bg_remapped(mods: &ModRegistry, images: &mut Assets<Image>) -> Option<Handle<Image>> {
    let path = mods.resolve_file(PANEL_BG_PNG)?;
    let bytes = std::fs::read(&path).ok()?;
    let mut img = Image::from_buffer(
        &bytes,
        bevy::image::ImageType::Extension("png"),
        bevy::image::CompressedImageFormats::NONE,
        true,
        bevy::image::ImageSampler::Default,
        bevy::asset::RenderAssetUsages::MAIN_WORLD,
    )
    .ok()?;
    if img.texture_descriptor.format != bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb
    {
        img = img.convert(bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb)?;
    }
    // Funkin's `panel-bg.png` is an RGB palette mask:
    // R = panel interior fill (black), G = curved border (#CCCCCC matching tabSquareKeyboard),
    // B = outer outline (black).
    if let Some(data) = img.data.as_mut() {
        for px in data.as_chunks_mut::<4>().0 {
            let gray = ((u16::from(px[1]) * 204 + 127) / 255) as u8;
            px[0] = gray;
            px[1] = gray;
            px[2] = gray;
        }
    }
    img.asset_usage = bevy::asset::RenderAssetUsages::RENDER_WORLD;
    Some(images.add(img))
}

fn load_ui_image_gpu_only(
    mods: &ModRegistry,
    asset_server: &AssetServer,
    rel: &str,
) -> Option<Handle<Image>> {
    let path = mods.resolve_asset_server_path(rel)?;
    Some(crate::play::characters::asset_cache::load_gpu_only_texture(
        asset_server,
        path,
        false,
    ))
}

fn setup_quick_panel_ui(
    mut commands: Commands,
    mods: Res<ModRegistry>,
    asset_server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
    mut qp: ResMut<QuickPanelState>,
) {
    let font_path = mods
        .resolve_asset_server_path(FONT_FUNKIN_OPTIONS)
        .or_else(|| mods.resolve_asset_server_path(FONT_VCR_OSD_MONO))
        .unwrap_or_else(|| FONT_VCR_OSD_MONO.to_string());
    let font: bevy::text::FontSource = asset_server.load(font_path).into();

    let panel_bg_atlas: Option<(Handle<Image>, Handle<TextureAtlasLayout>, usize)> = mods
        .resolve_file(PANEL_BG_XML)
        .and_then(|xml| SparrowAtlas::from_file(&xml).ok())
        .and_then(|atlas| {
            let tex = load_panel_bg_remapped(&mods, &mut images)?;
            let count = atlas.frames.len().max(1);
            let (layout, _) = atlas.build_layout();
            Some((tex, layouts.add(layout), count))
        });
    if let Some((_, _, count)) = panel_bg_atlas {
        qp.bg_frame_count = count;
    }

    let tab_tex = load_ui_image_gpu_only(&mods, &asset_server, TAB_KEYBOARD_PNG);
    let tab_layout = tab_tex
        .as_ref()
        .map(|_| build_tab_keyboard_atlas(&mut layouts));

    // Translucent backdrop
    commands.spawn((
        QuickPanelBackdrop,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.0)),
        Visibility::Hidden,
        GlobalZIndex(940),
    ));

    // Bottom description bar (sits behind the curved sidebar drawer just like V-Slice)
    commands
        .spawn((
            QuickPanelDescBar,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                bottom: Val::Px(-DESC_BAR_MIN_HEIGHT_PX),
                width: Val::Percent(100.0),
                padding: UiRect {
                    left: Val::Px(104.0),
                    right: Val::Px(PANEL_WIDTH_PX + 24.0),
                    top: Val::Px(18.0),
                    bottom: Val::Px(18.0),
                },
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.85)),
            GlobalZIndex(946),
            Visibility::Hidden,
        ))
        .with_children(|parent| {
            parent.spawn((
                QuickPanelDescText,
                Text::new(""),
                TextFont {
                    font: font.clone(),
                    font_size: FontSize::Px(28.0),
                    ..default()
                },
                TextColor(Color::WHITE),
            ));
        });

    // Slide-out sidebar drawer backed by Funkin's official `ui/quick-panel/panel-bg.png`
    // remapped from its RGB mask (R=black fill, G=#D9D9D9 border, B=black outline).
    commands
        .spawn((
            QuickPanelDrawer,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(-PANEL_WIDTH_PX),
                top: Val::Px(0.0),
                width: Val::Px(PANEL_WIDTH_PX),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceEvenly,
                padding: UiRect {
                    left: Val::Px(0.0),
                    right: Val::Px(0.0),
                    top: Val::Px(20.0),
                    bottom: Val::Px(20.0),
                },
                overflow: Overflow::visible(),
                ..default()
            },
            BackgroundColor(if panel_bg_atlas.is_some() {
                Color::NONE
            } else {
                Color::BLACK
            }),
            GlobalZIndex(950),
        ))
        .with_children(|parent| {
            if let Some((bg_tex, bg_layout, _)) = panel_bg_atlas {
                parent.spawn((
                    QuickPanelBgImage,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(0.0),
                        right: Val::Px(-12.0),
                        top: Val::Px(-4.0),
                        bottom: Val::Px(-4.0),
                        ..default()
                    },
                    ImageNode::from_atlas_image(
                        bg_tex,
                        TextureAtlas {
                            layout: bg_layout,
                            index: 0,
                        },
                    )
                    .with_mode(bevy::ui::widget::NodeImageMode::Stretch),
                ));
            }

            // Protruding curved `TAB` pull-tab attached to the left border of the drawer so its
            // black interior fuses seamlessly with the panel and slides in lockstep.
            if let (Some(tab_tex), Some(tab_layout)) = (tab_tex, tab_layout) {
                parent
                    .spawn((
                        QuickPanelPullTabNode,
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(-98.0),
                            top: Val::Percent(34.0),
                            width: Val::Px(132.0),
                            height: Val::Px(218.0),
                            ..default()
                        },
                        Visibility::Hidden,
                    ))
                    .with_children(|tab| {
                        // Outer black outline (`[`), clipped before the panel's gray stripe so it
                        // never draws a dark seam across the corner join.
                        tab.spawn((
                            QuickPanelPullTabSprite {
                                boil_base: None,
                                is_arrow: false,
                            },
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(-5.0),
                                top: Val::Px(2.0),
                                width: Val::Px(122.0),
                                height: Val::Px(213.0),
                                ..default()
                            },
                            ImageNode::from_atlas_image(
                                tab_tex.clone(),
                                TextureAtlas {
                                    layout: tab_layout.clone(),
                                    index: TAB_ATLAS_OUTLINE,
                                },
                            )
                            .with_mode(bevy::ui::widget::NodeImageMode::Stretch),
                        ));
                        // Light-gray (#CCCCCC) curved border trapezoid, overlapping cleanly into
                        // `panel-bg.png`'s matching #CCCCCC stripe at top & bottom corners.
                        tab.spawn((
                            QuickPanelPullTabSprite {
                                boil_base: Some(TAB_ATLAS_BORDER_BASE),
                                is_arrow: false,
                            },
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(0.0),
                                top: Val::Px(-2.0),
                                width: Val::Px(128.0),
                                height: Val::Px(222.0),
                                ..default()
                            },
                            ImageNode::from_atlas_image(
                                tab_tex.clone(),
                                TextureAtlas {
                                    layout: tab_layout.clone(),
                                    index: TAB_ATLAS_BORDER_BASE,
                                },
                            ),
                        ));
                        // Black inner trapezoid fill
                        tab.spawn((
                            QuickPanelPullTabSprite {
                                boil_base: Some(TAB_ATLAS_FILL_BASE),
                                is_arrow: false,
                            },
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(10.0),
                                top: Val::Px(6.0),
                                width: Val::Px(134.0),
                                height: Val::Px(206.0),
                                ..default()
                            },
                            ImageNode::from_atlas_image(
                                tab_tex.clone(),
                                TextureAtlas {
                                    layout: tab_layout.clone(),
                                    index: TAB_ATLAS_FILL_BASE,
                                },
                            ),
                        ));
                        // Solid black seam bridge covering `panel-bg.png`'s vertical gray stripe
                        // across all 4 boil frames where the tab opens into the panel interior.
                        tab.spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(110.0),
                                top: Val::Px(16.0),
                                width: Val::Px(38.0),
                                height: Val::Px(186.0),
                                ..default()
                            },
                            BackgroundColor(Color::BLACK),
                        ));
                        // Centered `[TAB] ▸` / `◀ [TAB]` keycap & arrow
                        tab.spawn((
                            QuickPanelPullTabLabelRow,
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(18.0),
                                top: Val::Px(0.0),
                                width: Val::Px(96.0),
                                height: Val::Percent(100.0),
                                flex_direction: FlexDirection::RowReverse,
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::Center,
                                column_gap: Val::Px(6.0),
                                ..default()
                            },
                        ))
                        .with_children(|row| {
                            row.spawn((
                                QuickPanelPullTabSprite {
                                    boil_base: None,
                                    is_arrow: false,
                                },
                                Node {
                                    width: Val::Px(59.0),
                                    height: Val::Px(46.0),
                                    ..default()
                                },
                                ImageNode::from_atlas_image(
                                    tab_tex.clone(),
                                    TextureAtlas {
                                        layout: tab_layout.clone(),
                                        index: TAB_ATLAS_KEYCAP,
                                    },
                                ),
                            ));
                            row.spawn((
                                QuickPanelPullTabSprite {
                                    boil_base: None,
                                    is_arrow: true,
                                },
                                Node {
                                    width: Val::Px(19.0),
                                    height: Val::Px(46.0),
                                    ..default()
                                },
                                ImageNode::from_atlas_image(
                                    tab_tex,
                                    TextureAtlas {
                                        layout: tab_layout,
                                        index: TAB_ATLAS_ARROW,
                                    },
                                ),
                            ));
                        });
                    });
            }

            let item_count = QUICK_PANEL_ITEMS.len();
            for (idx, item) in QUICK_PANEL_ITEMS.iter().enumerate() {
                let icon_handle = load_ui_image_gpu_only(&mods, &asset_server, item.icon_path);
                let (margin_left, angle_deg) = radial_row_layout(idx, item_count);
                parent
                    .spawn((
                        QuickPanelRowNode(idx),
                        Node {
                            width: Val::Px(PANEL_WIDTH_PX),
                            height: Val::Px(108.0),
                            margin: UiRect::left(Val::Px(margin_left)),
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(22.0),
                            padding: UiRect {
                                left: Val::Px(30.0),
                                right: Val::Px(24.0),
                                top: Val::Px(12.0),
                                bottom: Val::Px(12.0),
                            },
                            ..default()
                        },
                        UiTransform::from_rotation(Rot2::degrees(angle_deg)),
                        BackgroundColor(Color::NONE),
                    ))
                    .with_children(|row| {
                        if let Some(icon) = icon_handle {
                            row.spawn((
                                QuickPanelRowIcon(idx),
                                Node {
                                    width: Val::Px(74.0),
                                    height: Val::Px(74.0),
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                                ImageNode::new(icon).with_color(UNSELECTED_ITEM_GRAY),
                            ));
                        }
                        row.spawn((
                            QuickPanelRowText(idx),
                            Text::new(item.label),
                            TextFont {
                                font: font.clone(),
                                font_size: FontSize::Px(32.0),
                                ..default()
                            },
                            TextColor(UNSELECTED_ITEM_GRAY),
                        ));
                    });
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn tick_quick_panel_system(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mods: Res<ModRegistry>,
    asset_server: Res<AssetServer>,
    mut app_scene: ResMut<AppScene>,
    mut shared: ResMut<MenuSharedState>,
    mut main_menu: Option<ResMut<MainMenuState>>,
    mut qp: ResMut<QuickPanelState>,
    freeplay: Option<Res<crate::ui::freeplay::FreeplayModel>>,
) {
    let dt = time.delta_secs().min(0.1);
    let in_menu = app_scene.current == ActiveScene::MainMenu;
    if !in_menu {
        if qp.open {
            qp.open = false;
            qp.slide_progress = 0.0;
        }
        qp.open_hold_s = None;
        qp.tapped = false;
        return;
    }

    // Not over a confirm, a transition, the replay list or a key being rebound.
    let allowed = shared.pending_scene.is_none()
        && main_menu.as_deref().is_none_or(|m| {
            !(m.interacting
                || m.confirming()
                || m.freeplay_busy
                || m.freeplay_back_requested
                || m.sub_screen == MainMenuSubScreen::CharacterSelect
                || m.rebinding_key.is_some()
                || m.rebinding_mod_key.is_some())
        })
        && !freeplay.is_some_and(|f| f.replays_open);
    if qp.update_open_key(
        keys.just_pressed(KeyCode::Tab),
        keys.pressed(KeyCode::Tab),
        allowed,
        dt,
    ) {
        let sfx = if qp.open {
            OPEN_SFX_PATH
        } else {
            CLOSE_SFX_PATH
        };
        play_menu_sfx(&mut commands, &mods, &asset_server, sfx, 0.65);
    }

    if qp.open {
        if keys.just_pressed(KeyCode::Escape) {
            qp.toggle();
            play_menu_sfx(&mut commands, &mods, &asset_server, CLOSE_SFX_PATH, 0.65);
        } else {
            let up_just = keys.just_pressed(KeyCode::ArrowUp) || keys.just_pressed(KeyCode::KeyW);
            let down_just =
                keys.just_pressed(KeyCode::ArrowDown) || keys.just_pressed(KeyCode::KeyS);
            let up_held = keys.pressed(KeyCode::ArrowUp) || keys.pressed(KeyCode::KeyW);
            let down_held = keys.pressed(KeyCode::ArrowDown) || keys.pressed(KeyCode::KeyS);

            if up_just {
                qp.step_selection(-1);
                qp.repeat_dir = -1;
                qp.repeat_hold_s = 0.0;
                qp.repeat_tick_s = 0.0;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.6);
            } else if down_just {
                qp.step_selection(1);
                qp.repeat_dir = 1;
                qp.repeat_hold_s = 0.0;
                qp.repeat_tick_s = 0.0;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.6);
            } else if (qp.repeat_dir < 0 && up_held) || (qp.repeat_dir > 0 && down_held) {
                qp.repeat_hold_s += dt;
                if qp.repeat_hold_s >= SCROLL_REPEAT_DELAY_S {
                    qp.repeat_tick_s += dt;
                    if qp.repeat_tick_s >= SCROLL_REPEAT_INTERVAL_S {
                        qp.repeat_tick_s -= SCROLL_REPEAT_INTERVAL_S;
                        let dir = qp.repeat_dir;
                        qp.step_selection(dir);
                        play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.5);
                    }
                }
            } else {
                qp.repeat_dir = 0;
            }

            if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Space) {
                let action = QUICK_PANEL_ITEMS[qp.selected_idx].action;
                play_menu_sfx(&mut commands, &mods, &asset_server, CONFIRM_SFX_PATH, 0.7);
                match action {
                    QuickPanelAction::Freeplay => {
                        qp.open = false;
                        if app_scene.current == ActiveScene::Title {
                            shared.transition_to(ActiveScene::MainMenu, 0.35);
                        }
                        if let Some(ref mut mm) = main_menu {
                            mm.sub_screen = MainMenuSubScreen::FreeplaySelect;
                            mm.overlay_dirty = true;
                        }
                    }
                    QuickPanelAction::Options => {
                        qp.open = false;
                        if app_scene.current == ActiveScene::Title {
                            shared.transition_to(ActiveScene::MainMenu, 0.35);
                        }
                        if let Some(ref mut mm) = main_menu {
                            mm.sub_screen = MainMenuSubScreen::Options;
                            mm.overlay_dirty = true;
                        }
                    }
                    QuickPanelAction::HeavenComposer => match launch_heaven_composer_or_open_repo()
                    {
                        EditorLaunchTarget::Binary(_) => {
                            qp.status_hint = "Launched Heaven Composer!".to_string();
                        }
                        EditorLaunchTarget::BrowserUrl(_) => {
                            qp.status_hint = format!("Opened {HEAVEN_COMPOSER_URL} in browser.");
                        }
                    },
                    QuickPanelAction::CrashLogs => {
                        open_crash_logs_folder();
                        qp.status_hint = "Opened crash logs folder.".to_string();
                    }
                    QuickPanelAction::ExitToTitle => {
                        qp.open = false;
                        if app_scene.current != ActiveScene::Title {
                            app_scene.current = ActiveScene::Title;
                            shared.transition_to(ActiveScene::Title, 0.35);
                        }
                    }
                }
            }
        }
    }

    qp.advance_timers(dt);
}

/// `bottom` of the description bar, in px, and whether it shows, for the panel's eased slide
/// (`0.0` closed) and the bar's height. A long description wraps to a taller bar, so it slides
/// by its own height and hides once closed: a fixed slide left its top over every scene.
pub(crate) fn desc_bar_pose(eased: f32, height_px: f32) -> (f32, bool) {
    (
        -height_px.max(DESC_BAR_MIN_HEIGHT_PX) * (1.0 - eased),
        eased > 0.005,
    )
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn sync_quick_panel_visuals(
    app_scene: Res<AppScene>,
    main_menu: Option<Res<MainMenuState>>,
    char_select_veil: Option<Res<crate::ui::char_select::veil::CharSelectVeil>>,
    qp: Res<QuickPanelState>,
    mut backdrop_q: Query<
        (&mut BackgroundColor, &mut Visibility),
        (
            With<QuickPanelBackdrop>,
            Without<QuickPanelPullTabNode>,
            Without<QuickPanelDrawer>,
            Without<QuickPanelDescBar>,
            Without<QuickPanelRowNode>,
        ),
    >,
    mut drawer_q: Query<
        &mut Node,
        (
            With<QuickPanelDrawer>,
            Without<QuickPanelPullTabNode>,
            Without<QuickPanelPullTabLabelRow>,
            Without<QuickPanelDescBar>,
        ),
    >,
    mut bg_img_q: Query<
        &mut ImageNode,
        (
            With<QuickPanelBgImage>,
            Without<QuickPanelPullTabSprite>,
            Without<QuickPanelRowIcon>,
        ),
    >,
    mut tab_node_q: Query<
        &mut Visibility,
        (
            With<QuickPanelPullTabNode>,
            Without<QuickPanelBackdrop>,
            Without<QuickPanelDrawer>,
            Without<QuickPanelDescBar>,
        ),
    >,
    mut tab_label_row_q: Query<
        &mut Node,
        (
            With<QuickPanelPullTabLabelRow>,
            Without<QuickPanelDrawer>,
            Without<QuickPanelDescBar>,
        ),
    >,
    mut tab_sprites_q: Query<
        (&QuickPanelPullTabSprite, &mut ImageNode),
        (Without<QuickPanelBgImage>, Without<QuickPanelRowIcon>),
    >,
    mut rows_q: Query<
        (&QuickPanelRowNode, &mut BackgroundColor),
        (Without<QuickPanelBackdrop>, Without<QuickPanelPullTabNode>),
    >,
    mut row_icons_q: Query<
        (&QuickPanelRowIcon, &mut ImageNode),
        (Without<QuickPanelBgImage>, Without<QuickPanelPullTabSprite>),
    >,
    mut row_texts_q: Query<(&QuickPanelRowText, &mut TextColor)>,
    mut desc_bar_q: Query<
        (&mut Node, &mut Visibility, &ComputedNode),
        (
            With<QuickPanelDescBar>,
            Without<QuickPanelDrawer>,
            Without<QuickPanelPullTabLabelRow>,
        ),
    >,
    mut desc_text_q: Query<&mut Text, With<QuickPanelDescText>>,
) {
    let in_menu = app_scene.current == ActiveScene::MainMenu;
    let eased = if in_menu { qp.eased_slide() } else { 0.0 };

    for (mut bg, mut vis) in &mut backdrop_q {
        bg.0 = Color::srgba(0.0, 0.0, 0.0, BG_ALPHA * eased);
        *vis = if eased > 0.005 {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }

    let drawer_right = -PANEL_WIDTH_PX * (1.0 - eased);
    for mut node in &mut drawer_q {
        node.right = Val::Px(drawer_right);
    }

    let boil_tick = (qp.bg_anim_timer_s * 12.0) as usize;
    if qp.bg_frame_count > 1 && eased > 0.005 {
        let frame = boil_tick % qp.bg_frame_count;
        for mut img in &mut bg_img_q {
            if let Some(ref mut atlas) = img.texture_atlas
                && atlas.index != frame
            {
                atlas.index = frame;
            }
        }
    }

    for mut vis in &mut tab_node_q {
        // The panel does not open over the character select or on the way there and back.
        let usable = main_menu
            .as_deref()
            .is_none_or(|m| m.sub_screen != MainMenuSubScreen::CharacterSelect)
            && char_select_veil.as_deref().is_none_or(|v| !v.is_active());
        *vis = if in_menu && usable {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    let desired_dir = if qp.open {
        FlexDirection::Row
    } else {
        FlexDirection::RowReverse
    };
    for mut node in &mut tab_label_row_q {
        if node.flex_direction != desired_dir {
            node.flex_direction = desired_dir;
        }
    }
    let tab_tint = Color::srgba(1.0, 1.0, 1.0, qp.tab_alpha);
    for (meta, mut img) in &mut tab_sprites_q {
        img.color = tab_tint;
        if meta.is_arrow {
            img.flip_x = qp.open;
        }
        if let Some(base) = meta.boil_base
            && let Some(ref mut atlas) = img.texture_atlas
        {
            let target = base + (boil_tick % 3);
            if atlas.index != target {
                atlas.index = target;
            }
        }
    }

    for (row, mut bg) in &mut rows_q {
        bg.0 = if row.0 == qp.selected_idx {
            SELECTED_BAR_YELLOW
        } else {
            Color::NONE
        };
    }
    for (icon, mut img) in &mut row_icons_q {
        img.color = if icon.0 == qp.selected_idx {
            Color::BLACK
        } else {
            UNSELECTED_ITEM_GRAY
        };
    }
    for (row, mut tc) in &mut row_texts_q {
        tc.0 = if row.0 == qp.selected_idx {
            Color::BLACK
        } else {
            UNSELECTED_ITEM_GRAY
        };
    }

    for (mut node, mut vis, computed) in &mut desc_bar_q {
        let height = computed.size().y * computed.inverse_scale_factor();
        let (bottom, shown) = desc_bar_pose(eased, height);
        node.bottom = Val::Px(bottom);
        *vis = if shown {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    if let Some(item) = QUICK_PANEL_ITEMS.get(qp.selected_idx) {
        let msg = if qp.status_hint.is_empty() {
            item.description.to_string()
        } else {
            format!("{}  —  {}", item.description, qp.status_hint)
        };
        for mut txt in &mut desc_text_q {
            if txt.0 != msg {
                txt.0 = msg.clone();
            }
        }
    }
}

pub struct QuickPanelPlugin;

impl Plugin for QuickPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<QuickPanelState>()
            .add_systems(Startup, setup_quick_panel_ui)
            .add_systems(
                Update,
                (tick_quick_panel_system, sync_quick_panel_visuals)
                    .chain()
                    // The key that closes the panel must not reach the menu under it.
                    .after(super::main_menu::tick_main_menu_system),
            );
    }
}
