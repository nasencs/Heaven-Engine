//! Character select, opened from the V-Slice Freeplay (V-Slice `CharacterSelectState`).
//!
//! Every playable character with a `charSelect` section gets a slot; the grid has as many pages
//! of nine slots as they need. The art of the page on screen and the ones next to it loads in
//! the background. [`model`] holds the rules, [`atlas`] draws the sprites and [`veil`] covers
//! the change of screen on both sides.

mod draw;
mod loading;
mod performer;
mod stage;
mod tick;

use performer::*;
use tick::*;

pub(crate) mod atlas;

pub(crate) mod model;

pub(crate) mod veil;

mod video;

use crate::animations::BaseAnimationData;
use crate::core::audio::backend::{
    AudioPlayer, AudioSource, PlaybackMode, PlaybackSettings, Volume,
};
use crate::core::save::GameSave;
use crate::input::{Action, Controls};
use crate::mods::ModRegistry;
use crate::play::shaders::defs::{FunkinBlendMode, SpriteFilter};
use crate::ui::freeplay::FreeplayModel;
use crate::ui::freeplay::vslice::{pixel_icon_path, smooth_lerp_precision};
use crate::ui::freeplay_data::PlayableCharacters;
use crate::ui::genesis_style::{flx, load_menu_image, png_size};
use crate::ui::main_menu::{MainMenuState, MainMenuSubScreen};
use crate::ui::menu_shared::{ActiveScene, AppScene, MenuSharedState, play_menu_sfx};
use crate::ui::results::data::{CharSelectSpriteData, strip_library};
use crate::ui::sprite_fx::MenuSpriteFx;
use crate::utils::easing::EaseKind;
use atlas::{
    Actor, ActorLoad, ActorLook, ActorPiece, ActorPose, PieceQuery, SheetKind, SheetSource,
    image_settled,
};
use bevy::prelude::*;
use model::{
    CONFIRM_S, DirectionRepeat, EXIT_S, Pose, SLOTS_PER_PAGE, cursor_pos, icon_alpha, icon_pos,
    layout_slots, lock_tint, nametag_mosaic, page_cell, page_scroll_y, parse_icon_bop, pose,
    step_slot, tween,
};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use veil::CharSelectVeil;
use video::IntroVideo;
const DIR: &str = "ui/character-select";
const INTERFACE_DIR: &str = "ui/character-select/interface";
const MUSIC_PATH: &str = "ui/character-select/stay-funky/stay-funky.ogg";
const MUSIC_METADATA_PATH: &str = "ui/character-select/stay-funky/stay-funky-metadata.json";
const MUSIC_BPM: f64 = 90.0;
/// Character id of a slot nobody has, or whose character has not been unlocked yet.
const LOCKED: &str = "locked";
const Z_NAMETAG: f32 = 27.2;

/// Everything the screen spawned.
#[derive(Component, Clone)]
pub(crate) struct CharSelectEntity;

/// Images that only move, fade and change colour.
#[derive(Component)]
pub(crate) struct StillSprite;

/// The character select and its loaded art.
#[derive(Resource, Default)]
pub(crate) struct CharSelectScreen {
    /// Freeplay is leaving for this screen: load it already.
    pub(crate) preload: bool,
    scene: Option<Box<Scene>>,
}

/// Characters the player can pick: unlocked, with a `charSelect` section.
pub(crate) fn selectable_characters(
    characters: &PlayableCharacters,
) -> impl Iterator<Item = &crate::ui::freeplay_data::PlayableCharacter> {
    characters
        .iter()
        .filter(|c| c.data.unlocked && c.data.char_select.is_some())
}

/// Icon of one slot.
struct Icon {
    slot: usize,
    actor: Actor,
    is_lock: bool,
    offsets: [f32; 2],
    /// The scale animation of a character just unlocked.
    bop_s: Option<f32>,
}

/// Where the screen is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Loading,
    /// The intro video plays over the scene.
    Video,
    Unlocking(Unlock),
    Idle,
    Confirmed(f32),
    Exiting(f32),
}

/// Steps of `playUnlockAnimation`, with their elapsed time.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Unlock {
    /// The scene waits before the first one.
    Waiting(f32),
    /// The slot is selected.
    Selected(f32),
    /// Its lock opens.
    LockOpens,
    /// The locked figure turns into the character.
    Revealing,
    /// The character plays its animation before the next unlock.
    Presenting,
}

/// A fade of the music's volume and pitch.
#[derive(Debug, Clone, Copy)]
struct MusicTween {
    volume: [f32; 2],
    volume_s: f32,
    pitch: [f32; 2],
    pitch_s: f32,
    ease: EaseKind,
    elapsed_s: f32,
}

struct Nametag {
    id: String,
    since_s: f32,
    size: Vec2,
    entity: Entity,
}

/// Sprites that exist once.
struct Props {
    crowd: Option<Actor>,
    stage: Option<Actor>,
    bar: Option<Actor>,
    speakers: Option<Actor>,
    text: Option<Actor>,
    confirm: Option<Actor>,
    denied: Option<Actor>,
    /// `(entity, position, scroll factor)`.
    stills: Vec<(Entity, [f32; 2], f32)>,
    /// Main, light blue and dark blue.
    cursors: [Entity; 3],
}

struct Scene {
    /// Character of each slot.
    slots: Vec<Option<String>>,
    /// Slots whose lock has been opened.
    revealed: Vec<bool>,
    unlocks: VecDeque<usize>,
    selected: usize,
    /// The character Freeplay was opened with, kept when going back.
    remembered: String,
    phase: Phase,
    /// Seconds since the scene showed; `loading_frames` counts the frames before.
    open_s: f32,
    loading_frames: u32,
    repeat: DirectionRepeat,
    beat: u32,
    camera: [f32; 2],
    icons_y: Option<f32>,
    /// The intro of the icons is over, or a page change ended it.
    icons_settled: bool,
    cursor_at: [[f32; 2]; 3],
    denied: bool,
    /// Seconds since the selection was undone.
    deselect_s: Option<f32>,
    music: Option<MusicTween>,
    sheets: HashMap<String, ActorLoad>,
    images: HashMap<String, (Handle<Image>, Vec2)>,
    icon_bop: Vec<[f32; 2]>,
    props: Option<Props>,
    cast: Vec<Performer>,
    icons: Vec<Icon>,
    /// Outline and shadow of the selected icon, and its slot.
    halo: Vec<([f32; 2], Actor)>,
    halo_slot: Option<usize>,
    nametag: Option<Nametag>,
    video: Option<IntroVideo>,
    static_noise: Option<Entity>,
}

/// Bevy resources the scene draws and loads with.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct SceneAssets<'w> {
    mods: Res<'w, ModRegistry>,
    asset_server: Res<'w, AssetServer>,
    layouts: ResMut<'w, Assets<TextureAtlasLayout>>,
    images: ResMut<'w, Assets<Image>>,
    audio: Option<ResMut<'w, Assets<AudioSource>>>,
    save: Option<ResMut<'w, GameSave>>,
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct SceneQueries<'w, 's> {
    pieces: PieceQuery<'w, 's>,
    stills: Query<
        'w,
        's,
        (
            &'static mut Sprite,
            &'static mut Transform,
            &'static mut Visibility,
            Option<&'static mut MenuSpriteFx>,
        ),
        (With<StillSprite>, Without<ActorPiece>),
    >,
    owned: Query<'w, 's, Entity, With<CharSelectEntity>>,
}

fn sheet_key(role: Role, id: &str) -> String {
    match role {
        Role::Player => format!("player:{id}"),
        Role::Partner => format!("gf:{id}"),
        Role::Locked => "figure:locked".to_string(),
    }
}

fn nametag_path(id: &str) -> String {
    format!("{DIR}/characters/nametag-{id}.png")
}

/// The sheet of a performer, or `None` when the file names none.
fn sprite_source(
    sprite: Option<&CharSelectSpriteData>,
    asset_path: Option<&str>,
    role: Role,
) -> Option<SheetSource> {
    let path = sprite
        .and_then(|s| s.asset_path.as_deref())
        .or(asset_path)
        .map(strip_library)
        .filter(|p| !p.is_empty())?;
    Some(SheetSource {
        kind: SheetKind::parse(sprite.and_then(|s| s.render_type.as_deref())),
        animations: sprite
            .and_then(|s| s.animations.clone())
            .unwrap_or_else(|| default_animations(role)),
        ..SheetSource::whole(path)
    })
}

fn sound(commands: &mut Commands, assets: &SceneAssets, name: &str, volume: f32) {
    let path = format!("{DIR}/sounds/{name}.ogg");
    play_menu_sfx(commands, &assets.mods, &assets.asset_server, &path, volume);
}

fn start_music(commands: &mut Commands, shared: &mut MenuSharedState, assets: &SceneAssets) {
    shared.ensure_menu_music(
        commands,
        &assets.mods,
        &assets.asset_server,
        MUSIC_PATH,
        0.0,
        true,
    );
    let bpm = assets
        .mods
        .read_to_string_merged(MUSIC_METADATA_PATH)
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .and_then(|json| json.pointer("/timeChanges/0/bpm")?.as_f64())
        .filter(|bpm| bpm.is_finite() && *bpm > 0.0)
        .unwrap_or(MUSIC_BPM);
    shared.set_menu_bpm(bpm);
}

/// The veil must be written before it is drawn, and Freeplay writes it too.
pub struct CharSelectPlugin;

impl Plugin for CharSelectPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CharSelectScreen>()
            .init_resource::<CharSelectVeil>()
            .add_systems(
                Update,
                (
                    tick_char_select_system
                        .run_if(resource_exists::<ModRegistry>)
                        .after(crate::ui::freeplay::vslice::sync_vslice_transition),
                    veil::tick_char_select_veil,
                )
                    .chain()
                    .before(crate::ui::sprite_fx::sync_menu_sprite_fx),
            );
    }
}
