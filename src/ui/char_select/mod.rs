//! Character select, opened from the V-Slice Freeplay (V-Slice `CharacterSelectState`).
//!
//! Every playable character with a `charSelect` section gets a slot; the grid has as many pages
//! of nine slots as they need. The art of the page on screen and the ones next to it loads in
//! the background. [`model`] holds the rules, [`atlas`] draws the sprites and [`veil`] covers
//! the change of screen on both sides.

pub(crate) mod atlas;
pub(crate) mod model;
pub(crate) mod veil;
mod video;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use bevy::prelude::*;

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
use model::{
    CONFIRM_S, DirectionRepeat, EXIT_S, Pose, SLOTS_PER_PAGE, cursor_pos, icon_alpha, icon_pos,
    layout_slots, lock_tint, nametag_mosaic, page_cell, page_scroll_y, parse_icon_bop, pose,
    step_slot, tween,
};
use veil::CharSelectVeil;
use video::IntroVideo;

const DIR: &str = "ui/character-select";
const INTERFACE_DIR: &str = "ui/character-select/interface";
const MUSIC_PATH: &str = "ui/character-select/stay-funky/stay-funky.ogg";
const MUSIC_METADATA_PATH: &str = "ui/character-select/stay-funky/stay-funky-metadata.json";
const MUSIC_BPM: f64 = 90.0;
const MUSIC_VOLUME: f32 = 0.8;
const CANCEL_SFX: &str = "ui/main-menu/cancel-menu.ogg";
/// Character id of a slot nobody has, or whose character has not been unlocked yet.
const LOCKED: &str = "locked";

const Z_BACKDROP: f32 = 25.0;
const Z_BG: f32 = 25.1;
const Z_CROWD: f32 = 25.2;
const Z_STAGE: f32 = 25.4;
const Z_CURTAINS: f32 = 25.6;
const Z_BAR: f32 = 25.7;
const Z_LIGHTS: f32 = 25.8;
const Z_CAST: f32 = 26.0;
const Z_LOCKED: f32 = 26.4;
const Z_SPEAKERS: f32 = 26.6;
const Z_BLUR: f32 = 26.8;
const Z_TEXT: f32 = 27.0;
const Z_NAMETAG: f32 = 27.2;
const Z_CURSORS: f32 = 27.4;
const Z_ICONS: f32 = 28.0;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Player,
    Partner,
    /// The figure shown for a locked slot.
    Locked,
}

/// One figure on the stage. It keeps its entities after leaving, to come back at once.
struct Performer {
    id: String,
    role: Role,
    actor: Option<Actor>,
    /// On stage. A performer whose art is still loading appears when it is ready.
    alive: bool,
    /// Clip to start with once the art is ready.
    queued: &'static str,
    /// The partner's entrance or exit: whether it leaves, and its elapsed time.
    slide: Option<(bool, f32)>,
    dance_every: u32,
    offsets: [f32; 2],
    /// Repeats `idle` without music (while an unlock waits).
    loop_idle: bool,
}

impl Performer {
    /// Plays a clip; the exit is not interrupted unless forced (`playAnimation`).
    fn play(&mut self, clip: &'static str, force: bool) {
        let Some(actor) = &mut self.actor else {
            self.queued = clip;
            return;
        };
        if !force && self.alive && actor.playback.clip == "slideOut" {
            return;
        }
        actor.play(clip);
    }

    fn clip(&self) -> &str {
        self.actor.as_ref().map_or("", |a| &a.playback.clip)
    }

    /// Advances the clip and follows it with the next one (`onAnimationFinish`).
    fn step(&mut self, dt_s: f32, beat: Option<u32>) {
        if !self.alive {
            return;
        }
        if let Some((_, elapsed_s)) = &mut self.slide {
            *elapsed_s += dt_s;
        }
        match self.slide {
            Some((true, elapsed_s)) if elapsed_s >= PARTNER_OUT_S => {
                self.slide = None;
                self.alive = false;
                return;
            }
            Some((false, elapsed_s)) if elapsed_s >= PARTNER_IN_S => self.slide = None,
            _ => {}
        }
        let Some(actor) = &mut self.actor else {
            return;
        };
        if actor.step(dt_s) {
            let ended = actor.playback.clip.clone();
            actor.play(&format!("{ended}-hold"));
            match ended.as_str() {
                "slideIn" => {
                    if !actor.play("slideInPoint") {
                        actor.play("idle");
                    }
                }
                "slideInPoint" | "locked" => {
                    actor.play("idle");
                }
                "unlock" if self.role != Role::Locked => {
                    actor.play("idle");
                }
                "unlock" | "slideOut" => self.alive = false,
                _ => {}
            }
        }
        let bops = beat.is_some_and(|b| b.is_multiple_of(self.dance_every.max(1)));
        if (bops || self.loop_idle) && actor.playback.clip == "idle" && actor.playback.finished {
            actor.play("idle");
        }
    }

    fn pose(&self, camera: [f32; 2]) -> ActorPose {
        let size = self.actor.as_ref().map_or([0.0; 2], |a| a.sheet.size());
        let mut pose = ActorPose::at(self.offsets[0] - camera[0], self.offsets[1] - camera[1]);
        match self.slide {
            Some((true, t)) => {
                let p = tween(t, PARTNER_OUT_S, EaseKind::CubeOut);
                pose.alpha = 1.0 - p;
                pose.pos[1] -= size[1] * p;
            }
            Some((false, t)) => {
                let p = tween(t, PARTNER_IN_S, EaseKind::CubeOut);
                pose.alpha = p;
                pose.pos[0] -= size[0] * (1.0 - p);
            }
            None => {}
        }
        pose
    }
}

const PARTNER_OUT_S: f32 = 0.30;
const PARTNER_IN_S: f32 = 0.28;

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

/// V-Slice's `PlayerCharSelectData.getDefaultAnimations`.
fn default_animations(role: Role) -> Vec<BaseAnimationData> {
    let list: &[(&str, &str, bool)] = match role {
        Role::Partner => &[
            ("idle", "idle", false),
            ("select", "confirm", true),
            ("deselect", "deselect", false),
        ],
        Role::Player => &[
            ("idle", "idle", false),
            ("unlock", "unlock", false),
            ("select", "select", false),
            ("deselect", "deselect", false),
            ("deselect-hold", "deselect loop start", false),
            ("slideOut", "slideout", false),
            ("slideIn", "slidein", false),
            ("slideInPoint", "slidein idle point", false),
        ],
        Role::Locked => &[
            ("idle", "idle", true),
            ("unlock", "unlock", false),
            ("locked", "cannot select", false),
            ("slideOut", "slideout", false),
            ("slideIn", "slidein", false),
        ],
    };
    labels(list)
}

fn labels(list: &[(&str, &str, bool)]) -> Vec<BaseAnimationData> {
    list.iter()
        .map(|(name, prefix, looped)| BaseAnimationData {
            name: (*name).to_string(),
            prefix: (*prefix).to_string(),
            looped: *looped,
            ..Default::default()
        })
        .collect()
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

impl Scene {
    fn new(model: &FreeplayModel, assets: &mut SceneAssets) -> Self {
        let wanted: Vec<(String, Option<i64>)> = selectable_characters(&model.characters)
            .map(|c| {
                let position = c.data.char_select.as_ref().and_then(|d| d.position);
                (c.id.clone(), position)
            })
            .collect();
        let slots = layout_slots(&wanted);
        let mut unlocks = VecDeque::new();
        let revealed = slots
            .iter()
            .enumerate()
            .map(|(slot, id)| {
                let Some(id) = id else {
                    return false;
                };
                let seen = assets
                    .save
                    .as_deref()
                    .is_none_or(|s| s.is_character_seen(id));
                if !seen {
                    unlocks.push_back(slot);
                }
                seen
            })
            .collect();
        let selected = slots
            .iter()
            .position(|id| id.as_deref() == Some(model.character_id.as_str()))
            .unwrap_or(4);
        let mut scene = Self {
            slots,
            revealed,
            unlocks,
            selected,
            remembered: model.character_id.clone(),
            phase: Phase::Loading,
            open_s: 0.0,
            loading_frames: 0,
            repeat: DirectionRepeat::default(),
            beat: 0,
            camera: [0.0, -150.0],
            icons_y: None,
            icons_settled: false,
            cursor_at: [[0.0; 2]; 3],
            denied: false,
            deselect_s: None,
            music: None,
            sheets: HashMap::new(),
            images: HashMap::new(),
            icon_bop: assets
                .mods
                .read_to_string_merged(&format!("{INTERFACE_DIR}/icon-bop/info.txt"))
                .map(|raw| parse_icon_bop(&raw))
                .unwrap_or_default(),
            props: None,
            cast: Vec::new(),
            icons: Vec::new(),
            halo: Vec::new(),
            halo_slot: None,
            nametag: None,
            video: None,
            static_noise: None,
        };
        scene.load_common(assets);
        scene.load_pages(&model.characters, assets);
        scene
    }

    fn load_sheet(&mut self, key: String, source: SheetSource, assets: &mut SceneAssets) {
        self.sheets.entry(key).or_insert_with(|| {
            ActorLoad::start(
                source,
                &assets.mods,
                &assets.asset_server,
                &mut assets.layouts,
            )
        });
    }

    fn load_image(&mut self, rel: String, assets: &SceneAssets) {
        if self.images.contains_key(&rel) {
            return;
        }
        // Without its size the image is missing or broken; drawn as nothing.
        let size = png_size(&assets.mods, &rel).unwrap_or(Vec2::ZERO);
        if size == Vec2::ZERO {
            crate::core::missing_assets::report_unresolved(rel, "image not found");
            return;
        }
        let image = load_menu_image(&assets.mods, &assets.asset_server, &rel);
        self.images.insert(rel, (image, size));
    }

    /// Art that does not depend on the characters.
    fn load_common(&mut self, assets: &mut SceneAssets) {
        for name in [
            "crowd",
            "char-select-stage",
            "bar-thing",
            "speakers",
            "dipshit-text",
        ] {
            let source = SheetSource::whole(&format!("{INTERFACE_DIR}/{name}"));
            self.load_sheet(name.to_string(), source, assets);
        }
        let lock = SheetSource {
            animations: labels(&[
                ("idle", "idle", false),
                ("selected", "selected", false),
                ("clicked", "clicked", false),
                ("unlock", "unlock", false),
            ]),
            tint_layer: Some("color"),
            ..SheetSource::whole(&format!("{INTERFACE_DIR}/lock"))
        };
        self.load_sheet("lock".to_string(), lock, assets);
        let locked = SheetSource {
            animations: default_animations(Role::Locked),
            ..SheetSource::whole(&format!("{DIR}/characters/locked"))
        };
        self.load_sheet(sheet_key(Role::Locked, LOCKED), locked, assets);
        for (name, looped) in [("confirm", true), ("denied", false)] {
            let mut source = SheetSource::whole(&format!("{INTERFACE_DIR}/char-selector-{name}"));
            source.kind = SheetKind::Sparrow;
            source.animations = labels(&[("play", "", looped)]);
            self.load_sheet(name.to_string(), source, assets);
        }
        for name in [
            "char-select-bg",
            "curtains",
            "char-light",
            "foreground-blur",
            "char-selector",
        ] {
            self.load_image(format!("{INTERFACE_DIR}/{name}.png"), assets);
        }
        self.load_image(nametag_path(LOCKED), assets);
    }

    /// Art of the characters on the current page and the ones around it.
    fn load_pages(&mut self, characters: &PlayableCharacters, assets: &mut SceneAssets) {
        for slot in self.near_slots() {
            let Some(id) = self.slots.get(slot).cloned().flatten() else {
                continue;
            };
            let Some(data) = characters
                .get(&id)
                .and_then(|c| c.data.char_select.as_ref())
            else {
                continue;
            };
            let player = sprite_source(
                data.character_data.as_ref(),
                data.asset_path.as_deref(),
                Role::Player,
            )
            .unwrap_or_else(|| SheetSource {
                animations: default_animations(Role::Player),
                ..SheetSource::whole(&format!("{DIR}/characters/{id}"))
            });
            self.load_sheet(sheet_key(Role::Player, &id), player, assets);
            if let Some(partner) = data.gf.as_ref().and_then(|gf| {
                sprite_source(
                    gf.character_data.as_ref(),
                    gf.asset_path.as_deref(),
                    Role::Partner,
                )
            }) {
                self.load_sheet(sheet_key(Role::Partner, &id), partner, assets);
            }
            let icon = pixel_icon_path(&id, |rel| assets.mods.resolve_file(rel).is_some());
            if let Some(icon) = icon {
                let mut source = SheetSource::whole(&icon);
                source.kind = SheetKind::Sparrow;
                source.pixel_art = true;
                source.animations = labels(&[
                    ("idle", "idle0", true),
                    ("confirm", "confirm0", false),
                    ("confirm-hold", "confirm-hold0", true),
                ]);
                for anim in &mut source.animations {
                    anim.frame_rate = 10.0;
                }
                self.load_sheet(format!("icon:{id}"), source, assets);
            }
            self.load_image(nametag_path(&id), assets);
        }
    }

    /// Slots of the current page, the previous one and the next one.
    fn near_slots(&self) -> std::ops::Range<usize> {
        let page = self.selected / SLOTS_PER_PAGE;
        let from = page.saturating_sub(1) * SLOTS_PER_PAGE;
        from..((page + 2) * SLOTS_PER_PAGE).min(self.slots.len())
    }

    fn poll_loads(&mut self, assets: &mut SceneAssets) {
        for load in self.sheets.values_mut() {
            load.poll(
                &assets.mods,
                &assets.asset_server,
                &mut assets.layouts,
                &mut assets.images,
            );
        }
    }

    fn loaded(&self, asset_server: &AssetServer) -> bool {
        self.sheets.values().all(|l| l.settled(asset_server))
            && self
                .images
                .values()
                .all(|(image, _)| image_settled(asset_server, image))
    }

    /// Character of a slot as the player sees it: `locked` until its lock opens.
    fn shown_id(&self, slot: usize) -> &str {
        self.slots
            .get(slot)
            .and_then(Option::as_deref)
            .filter(|_| self.revealed.get(slot) == Some(&true))
            .unwrap_or(LOCKED)
    }

    /// Spawns the scene, once its art is loaded.
    fn show(&mut self, commands: &mut Commands, characters: &PlayableCharacters) {
        let mut still = |image: Option<&(Handle<Image>, Vec2)>, z: f32, fx: MenuSpriteFx| {
            let mut entity = commands.spawn((
                Sprite {
                    image: image.map(|(image, _)| image.clone()).unwrap_or_default(),
                    ..default()
                },
                bevy::sprite::Anchor::TOP_LEFT,
                Transform::from_xyz(0.0, 0.0, z),
                if image.is_some() {
                    Visibility::Visible
                } else {
                    Visibility::Hidden
                },
                StillSprite,
                CharSelectEntity,
            ));
            if fx.config().is_some() {
                entity.insert(fx);
            }
            entity.id()
        };
        let image = |name: &str| self.images.get(&format!("{INTERFACE_DIR}/{name}.png"));
        let plain = MenuSpriteFx::default;
        let light = image("char-light");
        let stills = vec![
            (
                still(image("char-select-bg"), Z_BG, plain()),
                [-153.0, -140.0],
                0.1,
            ),
            (
                still(image("curtains"), Z_CURTAINS, plain()),
                [-212.0, -99.0],
                1.4,
            ),
            (still(light, Z_LIGHTS, plain()), [800.0, 250.0], 1.0),
            (still(light, Z_LIGHTS + 0.01, plain()), [180.0, 240.0], 1.0),
            (
                still(
                    image("foreground-blur"),
                    Z_BLUR,
                    MenuSpriteFx::blend(FunkinBlendMode::Multiply),
                ),
                [-125.0, 170.0],
                1.0,
            ),
        ];
        let cursor = image("char-selector");
        let screen = || MenuSpriteFx::blend(FunkinBlendMode::Screen);
        let cursors = [
            still(cursor, Z_CURSORS + 0.02, plain()),
            still(cursor, Z_CURSORS + 0.01, screen()),
            still(cursor, Z_CURSORS, screen()),
        ];
        commands.spawn((
            Sprite::from_color(Color::BLACK, Vec2::new(2560.0, 1440.0)),
            Transform::from_xyz(0.0, 0.0, Z_BACKDROP),
            CharSelectEntity,
        ));

        let sheets = &self.sheets;
        let mut prop = |key: &str, clip: &str, z: f32, stage_matrix: bool, fx: MenuSpriteFx| {
            let sheet = sheets.get(key).and_then(ActorLoad::ready)?;
            let look = ActorLook {
                z,
                stage_matrix,
                fx,
                ..default()
            };
            let mut actor = Actor::spawn(commands, Arc::clone(sheet), look, CharSelectEntity);
            actor.play(clip);
            Some(actor)
        };
        let whole = atlas::WHOLE_TIMELINE;
        let mut props = Props {
            crowd: prop("crowd", whole, Z_CROWD, true, plain()),
            stage: prop("char-select-stage", whole, Z_STAGE, true, plain()),
            bar: prop(
                "bar-thing",
                whole,
                Z_BAR,
                true,
                MenuSpriteFx::blend(FunkinBlendMode::Multiply),
            ),
            speakers: prop("speakers", whole, Z_SPEAKERS, true, plain()),
            text: prop("dipshit-text", whole, Z_TEXT, true, plain()),
            confirm: prop("confirm", "play", Z_CURSORS + 0.03, false, plain()),
            denied: prop("denied", "play", Z_CURSORS + 0.04, false, plain()),
            stills,
            cursors,
        };
        for actor in [
            &mut props.crowd,
            &mut props.stage,
            &mut props.bar,
            &mut props.text,
        ]
        .into_iter()
        .flatten()
        {
            actor.playback.looped = true;
        }
        self.props = Some(props);

        let target = self.cursor_target();
        self.cursor_at = [target; 3];
        let id = self.shown_id(self.selected).to_string();
        self.enter_stage(&id, "idle", false, characters);
        self.set_nametag(&id, false, commands);
        self.open_s = 0.0;
    }

    fn cursor_target(&self) -> [f32; 2] {
        let size = self
            .images
            .get(&format!("{INTERFACE_DIR}/char-selector.png"))
            .map_or(Vec2::ZERO, |(_, size)| *size);
        cursor_pos(self.selected, size.x, size.y)
    }

    /// Brings a character and its partner on stage; `slide` moves the partner in.
    fn enter_stage(
        &mut self,
        id: &str,
        clip: &'static str,
        slide: bool,
        characters: &PlayableCharacters,
    ) {
        let data = characters
            .get(id)
            .filter(|_| id != LOCKED)
            .and_then(|c| c.data.char_select.as_ref());
        let roles = if id == LOCKED {
            vec![(Role::Locked, None)]
        } else {
            let mut roles = vec![(Role::Player, data.and_then(|d| d.character_data.as_ref()))];
            if let Some(gf) = data.and_then(|d| d.gf.as_ref()) {
                roles.push((Role::Partner, gf.character_data.as_ref()));
            }
            roles
        };
        for (role, sprite) in roles {
            let index = match self.cast.iter().position(|p| p.id == id && p.role == role) {
                Some(index) => index,
                None => {
                    self.cast.push(Performer {
                        id: id.to_string(),
                        role,
                        actor: None,
                        alive: false,
                        queued: "idle",
                        slide: None,
                        dance_every: sprite
                            .and_then(|s| s.dance_every)
                            .map_or(1, |d| d.round().clamp(1.0, 64.0) as u32),
                        offsets: sprite.and_then(|s| s.offsets).unwrap_or_default(),
                        loop_idle: false,
                    });
                    self.cast.len() - 1
                }
            };
            let Some(performer) = self.cast.get_mut(index) else {
                continue;
            };
            performer.alive = true;
            if role == Role::Partner {
                performer.slide = slide.then_some((false, 0.0));
                performer.play("idle", true);
            } else {
                performer.play(clip, true);
            }
        }
    }

    /// `setCharacters`: the old pair leaves while the new one comes in.
    fn change_character(
        &mut self,
        old: &str,
        new: &str,
        commands: &mut Commands,
        characters: &PlayableCharacters,
        assets: &SceneAssets,
    ) {
        for performer in self.cast.iter_mut().filter(|p| p.id == old && p.alive) {
            if performer.role == Role::Partner {
                // Moving on before it was all in takes it away at once.
                if performer.slide.take().is_some() {
                    performer.alive = false;
                } else {
                    performer.slide = Some((true, 0.0));
                    performer.play("idle", false);
                }
            } else if performer.actor.is_some() {
                performer.play("slideOut", true);
            } else {
                performer.alive = false;
            }
        }
        self.enter_stage(new, "slideIn", true, characters);
        if new == LOCKED {
            self.start_static(commands, assets);
        } else {
            self.stop_static(commands);
        }
        self.set_nametag(new, true, commands);
    }

    fn start_static(&mut self, commands: &mut Commands, assets: &SceneAssets) {
        if self.static_noise.is_some() {
            return;
        }
        let rel = format!("{DIR}/sounds/static.ogg");
        let path = assets.mods.resolve_asset_server_path(&rel).unwrap_or(rel);
        let sound: Handle<AudioSource> = assets.asset_server.load(path);
        self.static_noise = Some(
            commands
                .spawn((
                    AudioPlayer(sound),
                    PlaybackSettings {
                        mode: PlaybackMode::Loop,
                        volume: Volume::Linear(0.6),
                        ..default()
                    },
                    crate::core::audio::backend::AudioRoute::UI,
                    CharSelectEntity,
                ))
                .id(),
        );
    }

    fn stop_static(&mut self, commands: &mut Commands) {
        if let Some(entity) = self.static_noise.take()
            && let Ok(mut entity) = commands.get_entity(entity)
        {
            entity.despawn();
        }
    }

    fn set_nametag(&mut self, id: &str, effect: bool, commands: &mut Commands) {
        if self.nametag.as_ref().is_some_and(|n| n.id == id) {
            return;
        }
        if let Some(old) = self.nametag.take()
            && let Ok(mut entity) = commands.get_entity(old.entity)
        {
            entity.despawn();
        }
        let Some((image, size)) = self.images.get(&nametag_path(id)) else {
            return;
        };
        let entity = commands
            .spawn((
                Sprite::from_image(image.clone()),
                Transform::from_xyz(0.0, 0.0, Z_NAMETAG).with_scale(Vec3::new(0.77, 0.77, 1.0)),
                Visibility::Hidden,
                MenuSpriteFx::default(),
                StillSprite,
                CharSelectEntity,
            ))
            .id();
        self.nametag = Some(Nametag {
            id: id.to_string(),
            since_s: if effect {
                self.open_s
            } else {
                f32::NEG_INFINITY
            },
            size: *size,
            entity,
        });
    }

    /// Moves the selection, with everything that follows it.
    fn select(
        &mut self,
        slot: usize,
        commands: &mut Commands,
        characters: &PlayableCharacters,
        assets: &mut SceneAssets,
    ) {
        if slot == self.selected {
            return;
        }
        let old = self.shown_id(self.selected).to_string();
        self.play_icon(self.selected, "idle");
        if let Some(icon) = self.icons.iter_mut().find(|i| i.slot == self.selected) {
            icon.bop_s = None;
        }
        if slot / SLOTS_PER_PAGE != self.selected / SLOTS_PER_PAGE {
            self.icons_settled = true;
        }
        self.selected = slot;
        self.denied = false;
        self.load_pages(characters, assets);
        if self.icons.iter().any(|i| i.slot == slot && i.is_lock) {
            self.play_icon(slot, "selected");
        }
        let new = self.shown_id(slot).to_string();
        if new != old {
            self.change_character(&old, &new, commands, characters, assets);
        }
    }

    fn play_icon(&mut self, slot: usize, clip: &str) {
        if let Some(icon) = self.icons.iter_mut().find(|i| i.slot == slot) {
            icon.actor.play(clip);
        }
    }

    fn for_current(&mut self, mut change: impl FnMut(&mut Performer)) {
        let id = self.shown_id(self.selected).to_string();
        for performer in self.cast.iter_mut().filter(|p| p.id == id && p.alive) {
            change(performer);
        }
    }

    /// Spawns the icons near the current page and the performers whose art arrived.
    fn spawn_ready(&mut self, commands: &mut Commands, characters: &PlayableCharacters) {
        for performer in &mut self.cast {
            if performer.actor.is_none()
                && let Some(sheet) = self
                    .sheets
                    .get(&sheet_key(performer.role, &performer.id))
                    .and_then(ActorLoad::ready)
            {
                let look = ActorLook {
                    z: match performer.role {
                        Role::Locked => Z_LOCKED,
                        Role::Player => Z_CAST,
                        Role::Partner => Z_CAST + 0.2,
                    },
                    stage_matrix: true,
                    ..default()
                };
                let mut actor = Actor::spawn(commands, Arc::clone(sheet), look, CharSelectEntity);
                if !actor.play(performer.queued) {
                    actor.play("idle");
                }
                performer.actor = Some(actor);
            }
        }
        // With one page nothing is cut, and the icons need no material.
        let fx = if self.slots.len() > SLOTS_PER_PAGE {
            MenuSpriteFx::default().with(SpriteFilter::ScreenFade {
                top_px: 90.0,
                bottom_px: 520.0,
                spread_px: 43.0,
            })
        } else {
            MenuSpriteFx::default()
        };
        for slot in self.near_slots() {
            let is_lock = self.revealed.get(slot) != Some(&true);
            if self.icons.iter().any(|i| i.slot == slot) {
                continue;
            }
            let id = self.slots.get(slot).and_then(Option::as_deref);
            let key = match id {
                Some(id) if !is_lock => format!("icon:{id}"),
                _ => "lock".to_string(),
            };
            let Some(sheet) = self.sheets.get(&key).and_then(ActorLoad::ready) else {
                continue;
            };
            let look = ActorLook {
                z: Z_ICONS + (slot % 64) as f32 * 0.01,
                tint: lock_tint(slot),
                fx: fx.clone(),
                ..default()
            };
            let mut actor = Actor::spawn(commands, Arc::clone(sheet), look, CharSelectEntity);
            actor.play(if is_lock && slot == self.selected {
                "selected"
            } else {
                "idle"
            });
            self.icons.push(Icon {
                slot,
                actor,
                is_lock,
                offsets: id
                    .and_then(|id| characters.get(id))
                    .and_then(|c| c.data.char_select.as_ref())
                    .and_then(|d| d.pixel_icon_offsets)
                    .unwrap_or_default(),
                bop_s: None,
            });
        }
    }

    /// Outline and shadow of the selected icon: copies of it in one colour, drawn under it.
    fn sync_halo(&mut self, commands: &mut Commands) {
        let shown = self
            .icons
            .iter()
            .find(|i| i.slot == self.selected && !i.is_lock)
            // An icon that is popping in gets its outline halfway (`runAnimation`).
            .filter(|i| i.bop_s.is_none_or(|s| s * 24.0 >= 13.0));
        let slot = shown.map(|i| i.slot);
        if self.halo_slot == slot {
            return;
        }
        let sheet = shown.map(|i| Arc::clone(&i.actor.sheet));
        for (_, actor) in self.halo.drain(..) {
            actor.despawn(commands);
        }
        self.halo_slot = slot;
        let Some(sheet) = sheet else {
            return;
        };
        for (offset, white) in HALO {
            let color = if white {
                [1.0, 1.0, 1.0, 1.0]
            } else {
                [0.0, 0.0, 0.0, 1.0]
            };
            let look = ActorLook {
                z: Z_ICONS - if white { 0.01 } else { 0.02 },
                fx: MenuSpriteFx::default().with(SpriteFilter::PureColor { color }),
                ..default()
            };
            self.halo.push((
                offset,
                Actor::spawn(commands, Arc::clone(&sheet), look, CharSelectEntity),
            ));
        }
    }

    fn draw(&mut self, dt_s: f32, veil: &mut CharSelectVeil, q: &mut SceneQueries) {
        let exit_s = match self.phase {
            Phase::Exiting(s) => Some(s),
            _ => None,
        };
        let pose = pose(self.open_s, exit_s);
        let camera = self.move_camera(&pose, exit_s.is_some(), dt_s);
        *veil = CharSelectVeil {
            covered: false,
            fade: pose.fade,
            gradient: Some((pose.gradient_y, true)),
        };

        self.draw_props(&pose, camera, dt_s, q);
        for performer in &self.cast {
            if let Some(actor) = &performer.actor {
                if performer.alive {
                    actor.draw(&mut q.pieces, performer.pose(camera));
                } else {
                    actor.hide(&mut q.pieces);
                }
            }
        }
        self.draw_icons(&pose, exit_s.is_some(), dt_s, q);

        let Some(tag) = &self.nametag else {
            return;
        };
        if let Ok((_, mut tf, mut vis, fx)) = q.stills.get_mut(tag.entity) {
            tf.translation = flx(1008.0, 100.0 + pose.nametag_y, Z_NAMETAG);
            *vis = Visibility::Visible;
            let block = nametag_mosaic(self.open_s - tag.since_s, tag.size.x, tag.size.y);
            let wanted = block.map_or_else(MenuSpriteFx::default, |block_px| {
                MenuSpriteFx::default().with(SpriteFilter::Mosaic { block_px })
            });
            if let Some(mut fx) = fx
                && *fx != wanted
            {
                *fx = wanted;
            }
        }
    }

    /// Follows the selected slot a little once the intro is over.
    fn move_camera(&mut self, pose: &Pose, leaving: bool, dt_s: f32) -> [f32; 2] {
        if leaving {
            return [self.camera[0], self.camera[1] + pose.camera_y];
        }
        if self.open_s < 1.5 {
            self.camera = [0.0, 0.0];
            return [0.0, pose.camera_y];
        }
        let (col, row) = page_cell(self.selected);
        let target = [(col as f32 - 1.0) * 10.0, (row as f32 - 1.0) * 10.0];
        // `FlxCamera.follow(..., 0.01)` at 60 fps.
        let t = 1.0 - 0.99_f32.powf(dt_s * 60.0);
        for (at, target) in self.camera.iter_mut().zip(target) {
            *at += (target - *at) * t;
        }
        self.camera
    }

    fn draw_props(&mut self, pose: &Pose, camera: [f32; 2], dt_s: f32, q: &mut SceneQueries) {
        let target = self.cursor_target();
        let confirmed = matches!(self.phase, Phase::Confirmed(_))
            || matches!(self.phase, Phase::Exiting(_))
                && self.music.is_some_and(|m| m.pitch_s > 0.0);
        let Some(props) = &mut self.props else {
            return;
        };
        for (entity, [x, y], scroll) in &props.stills {
            if let Ok((_, mut tf, _, _)) = q.stills.get_mut(*entity) {
                let z = tf.translation.z;
                tf.translation = flx(x - camera[0] * scroll, y - camera[1] * scroll, z);
            }
        }
        let scrolled = |x: f32, y: f32, scroll: f32| {
            ActorPose::at(x - camera[0] * scroll, y - camera[1] * scroll)
        };
        let poses = [
            (&mut props.crowd, scrolled(28.0, 0.0, 0.3)),
            (&mut props.stage, scrolled(-2.0, 1.0, 1.0)),
            (
                &mut props.bar,
                ActorPose {
                    scale: [2.5, 1.0],
                    ..ActorPose::at(0.0, pose.bar_y)
                },
            ),
            (
                &mut props.speakers,
                ActorPose {
                    scale: [1.05, 1.05],
                    ..scrolled(-10.0, 0.0, 1.8)
                },
            ),
            (&mut props.text, ActorPose::at(0.0, pose.text_y)),
        ];
        for (actor, pose) in poses {
            let Some(actor) = actor else {
                continue;
            };
            actor.step(dt_s);
            actor.draw(&mut q.pieces, pose);
        }

        // The dark cursor chases the light one, which chases the main one.
        let [main, light, dark] = &mut self.cursor_at;
        for axis in 0..2 {
            main[axis] = smooth_lerp_precision(main[axis], target[axis], dt_s, 0.1);
            if (main[axis] - target[axis]).abs() < 1.0 {
                main[axis] = target[axis];
            }
            light[axis] = smooth_lerp_precision(light[axis], main[axis], dt_s, 0.202);
            dark[axis] = smooth_lerp_precision(dark[axis], target[axis], dt_s, 0.404);
        }
        // `0xFFFF00` to `0xFFCC00` and back, 0.2 s each way.
        let swing = 1.0 - ((self.open_s / 0.2).rem_euclid(2.0) - 1.0).abs();
        let colors = [
            Color::srgb(1.0, 1.0 - 0.2 * swing, 0.0),
            Color::srgb_u8(0x3E, 0xBB, 0xFF),
            Color::srgb_u8(0x3C, 0x74, 0xF7),
        ];
        for ((entity, at), color) in props.cursors.iter().zip(self.cursor_at).zip(colors) {
            if let Ok((mut sprite, mut tf, mut vis, _)) = q.stills.get_mut(*entity) {
                sprite.color = color.with_alpha(pose.cursor_alpha);
                let z = tf.translation.z;
                tf.translation = flx(at[0], at[1], z);
                *vis = if confirmed || pose.cursor_alpha <= 0.0 {
                    Visibility::Hidden
                } else {
                    Visibility::Visible
                };
            }
        }
        let [x, y] = self.cursor_at[0];
        let over = ActorPose {
            alpha: pose.cursor_alpha,
            ..ActorPose::at(x - 2.0, y - 4.0)
        };
        if let Some(actor) = &mut props.confirm {
            actor.step(dt_s);
            if confirmed {
                actor.draw(&mut q.pieces, over);
            } else {
                actor.hide(&mut q.pieces);
            }
        }
        if let Some(actor) = &mut props.denied {
            if self.denied {
                self.denied = !actor.step(dt_s);
                actor.draw(&mut q.pieces, over);
            } else {
                actor.hide(&mut q.pieces);
            }
        }
    }

    fn draw_icons(&mut self, pose: &Pose, leaving: bool, dt_s: f32, q: &mut SceneQueries) {
        let page_y = page_scroll_y(self.selected);
        let settled = self.icons_settled || self.open_s >= 1.0;
        let scroll_y = match self.icons_y {
            Some(y) if settled && !leaving => smooth_lerp_precision(y, page_y, dt_s, 0.1),
            Some(y) if leaving => y,
            _ => page_y,
        };
        self.icons_y = Some(scroll_y);
        let intro_y = if settled && !leaving {
            0.0
        } else {
            pose.icons_y
        };
        let selected = self.selected;
        for icon in &mut self.icons {
            icon.actor.step(dt_s);
            if icon.actor.playback.finished && icon.actor.playback.clip == "confirm" {
                icon.actor.play("confirm-hold");
            }
            let [x, y] = icon_pos(icon.slot);
            let y = y + scroll_y + intro_y;
            let mut at = if icon.is_lock {
                ActorPose::at(x - 230.0, y - 110.0)
            } else {
                // `setGraphicSize(128, 128)` leaves the frame centred on a 128 px box.
                let [w, h] = icon.actor.sheet.size();
                ActorPose {
                    scale: [2.0; 2],
                    ..ActorPose::at(
                        x + 64.0 - w * 0.5 + icon.offsets[0],
                        y + 64.0 - h * 0.5 + icon.offsets[1],
                    )
                }
            };
            at.alpha = icon_alpha(icon.slot, selected);
            if !icon.is_lock && icon.slot == selected {
                at.scale = [2.6; 2];
                if let Some(bop_s) = &mut icon.bop_s {
                    *bop_s += dt_s;
                    let grow = self.icon_bop.get((*bop_s * 24.0) as usize);
                    let [dx, dy] = grow.copied().unwrap_or_default();
                    at.scale = [2.6 + dx, 2.6 + dy];
                }
                for (offset, actor) in &mut self.halo {
                    actor.playback = icon.actor.playback.clone();
                    let mut under = at;
                    under.pos[0] += offset[0];
                    under.pos[1] += offset[1];
                    actor.draw(&mut q.pieces, under);
                }
            }
            icon.actor.draw(&mut q.pieces, at);
        }
    }

    fn close(mut self, commands: &mut Commands, owned: &Query<Entity, With<CharSelectEntity>>) {
        if let Some(video) = self.video.take() {
            video.stop(commands);
        }
        for entity in owned {
            commands.entity(entity).despawn();
        }
    }
}

/// Offsets of the copies around the selected icon (one of its pixels, 2.6 px on screen), and
/// whether they are the white outline or the black shadow (`SELECTED_FILTERS`).
const HALO: [([f32; 2], bool); 12] = {
    const O: f32 = 2.6;
    // `DropShadowFilter(5, 45)` in icon pixels.
    const S: f32 = 3.5 * 2.6 * 0.5;
    [
        ([S - O, S], false),
        ([S + O, S], false),
        ([S, S - O], false),
        ([S, S + O], false),
        ([-O, 0.0], true),
        ([O, 0.0], true),
        ([0.0, -O], true),
        ([0.0, O], true),
        ([-O, -O], true),
        ([O, -O], true),
        ([-O, O], true),
        ([O, O], true),
    ]
};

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

/// Loads, runs and draws the screen.
#[allow(clippy::too_many_arguments)] // Bevy system: one parameter per resource it uses.
fn tick_char_select_system(
    time: Res<Time>,
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    controls: Res<Controls>,
    app_scene: Res<AppScene>,
    mut screen: ResMut<CharSelectScreen>,
    mut veil: ResMut<CharSelectVeil>,
    mut shared: ResMut<MenuSharedState>,
    mut menu: ResMut<MainMenuState>,
    mut model: ResMut<FreeplayModel>,
    mut assets: SceneAssets,
    mut q: SceneQueries,
) {
    let in_menu = app_scene.current == ActiveScene::MainMenu && menu.active;
    let open = in_menu && menu.sub_screen == MainMenuSubScreen::CharacterSelect;
    // Leaving Freeplay any other way drops what it asked to load.
    screen.preload &= in_menu && menu.sub_screen == MainMenuSubScreen::FreeplaySelect;
    if !open && !screen.preload {
        if let Some(scene) = screen.scene.take() {
            let music_playing = shared.current_track == MUSIC_PATH;
            scene.close(&mut commands, &q.owned);
            if music_playing && app_scene.current != ActiveScene::Play {
                shared.stop_menu_music(&mut commands);
            }
        }
        if *veil != CharSelectVeil::default()
            && !(in_menu && menu.sub_screen == MainMenuSubScreen::FreeplaySelect)
        {
            *veil = CharSelectVeil::default();
        }
        return;
    }
    let mut scene = match screen.scene.take() {
        Some(scene) => scene,
        None => {
            if model.characters.is_empty() {
                model.characters = PlayableCharacters::load(&assets.mods);
            }
            Box::new(Scene::new(&model, &mut assets))
        }
    };
    scene.poll_loads(&mut assets);
    if open {
        let input = Input::read(&keys, &controls, shared.pending_scene.is_some());
        let leaving = scene.tick(
            time.delta_secs().min(0.1),
            &input,
            &mut commands,
            &mut veil,
            &mut shared,
            &model.characters,
            &mut assets,
            &mut q,
        );
        if let Some(id) = leaving {
            if let Some(save) = assets.save.as_deref_mut() {
                save.update_characters(|data| data.freeplay_character = Some(id.clone()));
            }
            model.character_id = id;
            model.from_char_select = true;
            veil.covered = true;
            shared.stop_menu_music(&mut commands);
            menu.sub_screen = MainMenuSubScreen::FreeplaySelect;
            menu.overlay_dirty = true;
        }
    }
    screen.scene = Some(scene);
}

/// Keys of one frame.
struct Input {
    /// Up, down, left, right.
    just: [bool; 4],
    held: [bool; 4],
    accept: bool,
    back: bool,
}

impl Input {
    fn read(keys: &ButtonInput<KeyCode>, controls: &Controls, blocked: bool) -> Self {
        if blocked {
            return Self {
                just: [false; 4],
                held: [false; 4],
                accept: false,
                back: false,
            };
        }
        let directions = [
            (Action::UiUp, [KeyCode::ArrowUp, KeyCode::KeyW]),
            (Action::UiDown, [KeyCode::ArrowDown, KeyCode::KeyS]),
            (Action::UiLeft, [KeyCode::ArrowLeft, KeyCode::KeyA]),
            (Action::UiRight, [KeyCode::ArrowRight, KeyCode::KeyD]),
        ];
        Self {
            just: directions
                .map(|(action, k)| controls.just_pressed(keys, action) || keys.any_just_pressed(k)),
            held: directions
                .map(|(action, k)| controls.pressed(keys, action) || keys.any_pressed(k)),
            accept: controls.just_pressed(keys, Action::Accept)
                || keys.any_just_pressed([KeyCode::Enter, KeyCode::Space]),
            back: controls.just_pressed(keys, Action::Back)
                || keys.any_just_pressed([KeyCode::Escape, KeyCode::Backspace]),
        }
    }
}

/// Frames to wait after everything loaded: textures upload and pipelines compile meanwhile.
const SETTLE_FRAMES: u32 = 8;

impl Scene {
    /// One frame. Returns the character to open Freeplay with once the exit is over.
    #[allow(clippy::too_many_arguments)] // The system's resources, borrowed apart.
    fn tick(
        &mut self,
        dt_s: f32,
        input: &Input,
        commands: &mut Commands,
        veil: &mut CharSelectVeil,
        shared: &mut MenuSharedState,
        characters: &PlayableCharacters,
        assets: &mut SceneAssets,
        q: &mut SceneQueries,
    ) -> Option<String> {
        if self.phase == Phase::Loading {
            veil.covered = true;
            if self.loading_frames == 0 {
                shared.stop_menu_music(commands);
            }
            self.loading_frames += 1;
            if self.props.is_none() {
                if self.loaded(&assets.asset_server) {
                    self.show(commands, characters);
                    self.loading_frames = 1;
                }
                return None;
            }
            self.spawn_ready(commands, characters);
            self.draw(0.0, veil, q);
            veil.covered = true;
            if self.loading_frames > SETTLE_FRAMES {
                self.phase = self.start(commands, shared, assets);
                veil.covered = self.phase == Phase::Video;
            }
            return None;
        }

        self.open_s += dt_s;
        let conductor = shared.conductor_update;
        let beat = conductor.beat_changed.then(|| {
            self.beat = self.beat.wrapping_add(1);
            self.beat
        });
        if beat.is_some()
            && let Some(speakers) = self.props.as_mut().and_then(|p| p.speakers.as_mut())
        {
            speakers.play(atlas::WHOLE_TIMELINE);
        }
        self.tick_music(dt_s, shared);

        let mut leaving = None;
        match self.phase {
            Phase::Loading => {}
            Phase::Video => {
                let playing = self
                    .video
                    .as_mut()
                    .is_some_and(|v| v.step(f64::from(dt_s), &mut assets.images));
                if !playing || input.accept {
                    if let Some(video) = self.video.take() {
                        video.stop(commands);
                    }
                    if let Some(save) = assets.save.as_deref_mut() {
                        save.update_characters(|data| data.old_char = true);
                    }
                    shared.trigger_flash([1.0; 3], 1.0);
                    sound(commands, assets, "lights", 1.0);
                    self.phase = self.after_intro(commands, shared, assets);
                }
            }
            Phase::Unlocking(step) => {
                self.phase = self.tick_unlock(step, dt_s, commands, shared, characters, assets);
            }
            Phase::Idle => {
                let step_hit = conductor.step_changed;
                let slot = self
                    .repeat
                    .update(input.just, input.held, dt_s, step_hit)
                    .map(|(dx, dy)| step_slot(self.selected, dx, dy, self.slots.len()));
                if let Some(slot) = slot
                    && slot != self.selected
                {
                    sound(commands, assets, "select", 0.7);
                    self.select(slot, commands, characters, assets);
                }
                if input.accept {
                    self.accept(commands, assets);
                } else if input.back {
                    play_menu_sfx(
                        commands,
                        &assets.mods,
                        &assets.asset_server,
                        CANCEL_SFX,
                        0.7,
                    );
                    self.music = Some(MusicTween {
                        volume: [shared.music_volume, 0.0],
                        volume_s: 0.7,
                        pitch: [shared.music_pitch; 2],
                        pitch_s: 0.0,
                        ease: EaseKind::QuadInOut,
                        elapsed_s: 0.0,
                    });
                    self.phase = Phase::Exiting(0.0);
                }
                self.tick_deselect(dt_s);
            }
            Phase::Confirmed(elapsed_s) => {
                if input.back {
                    self.deselect(shared);
                } else if elapsed_s + dt_s >= CONFIRM_S {
                    self.remembered = self.shown_id(self.selected).to_string();
                    self.phase = Phase::Exiting(0.0);
                } else {
                    self.phase = Phase::Confirmed(elapsed_s + dt_s);
                }
            }
            Phase::Exiting(elapsed_s) => {
                self.phase = Phase::Exiting(elapsed_s + dt_s);
                if elapsed_s + dt_s >= EXIT_S {
                    self.stop_static(commands);
                    leaving = Some(self.remembered.clone());
                }
            }
        }

        self.spawn_ready(commands, characters);
        for performer in &mut self.cast {
            performer.step(dt_s, beat);
        }
        self.sync_halo(commands);
        self.draw(dt_s, veil, q);
        veil.covered = self.phase == Phase::Video;
        leaving
    }

    /// What follows loading: the intro video the first time ever.
    fn start(
        &mut self,
        commands: &mut Commands,
        shared: &mut MenuSharedState,
        assets: &mut SceneAssets,
    ) -> Phase {
        let first_time = assets
            .save
            .as_deref()
            .is_some_and(|s| !s.char_select_intro_seen());
        if first_time {
            self.video = assets.audio.as_deref_mut().and_then(|audio| {
                IntroVideo::start(
                    &format!("{DIR}/intro.mp4"),
                    commands,
                    &assets.mods,
                    &mut assets.images,
                    audio,
                )
            });
            // Without a video this phase ends at once, with its flash and sound.
            return Phase::Video;
        }
        self.after_intro(commands, shared, assets)
    }

    /// `checkForUnlocks`.
    fn after_intro(
        &mut self,
        commands: &mut Commands,
        shared: &mut MenuSharedState,
        assets: &SceneAssets,
    ) -> Phase {
        if self.unlocks.is_empty() {
            if self.shown_id(self.selected) == LOCKED {
                self.start_static(commands, assets);
            }
            start_music(commands, shared, assets);
            return Phase::Idle;
        }
        self.for_current(|p| p.loop_idle = true);
        Phase::Unlocking(Unlock::Waiting(0.0))
    }

    /// `playUnlockAnimation`, one step at a time.
    fn tick_unlock(
        &mut self,
        step: Unlock,
        dt_s: f32,
        commands: &mut Commands,
        shared: &mut MenuSharedState,
        characters: &PlayableCharacters,
        assets: &mut SceneAssets,
    ) -> Phase {
        let slot = self.selected;
        let next = match step {
            Unlock::Waiting(s) if s + dt_s < 2.0 => Unlock::Waiting(s + dt_s),
            Unlock::Waiting(_) => {
                self.for_current(|p| p.loop_idle = false);
                return self.next_unlock(commands, shared, characters, assets);
            }
            Unlock::Selected(s) if s + dt_s < 0.5 => Unlock::Selected(s + dt_s),
            Unlock::Selected(_) => {
                self.play_icon(slot, "unlock");
                Unlock::LockOpens
            }
            Unlock::LockOpens => {
                let lock = self
                    .icons
                    .iter()
                    .find(|i| i.slot == slot)
                    .map(|i| &i.actor.playback);
                if lock.is_some_and(|p| p.crossed("unlock", 2)) {
                    sound(commands, assets, "unlock", 0.7);
                }
                // Without the lock's art its animation is skipped.
                if lock.is_none_or(|p| p.clip != "unlock" || p.finished || p.crossed("unlock", 38))
                {
                    self.for_current(|p| p.play("unlock", true));
                    Unlock::Revealing
                } else {
                    Unlock::LockOpens
                }
            }
            Unlock::Revealing => {
                let figure = self
                    .cast
                    .iter()
                    .find(|p| p.role == Role::Locked && p.alive)
                    .and_then(|p| p.actor.as_ref())
                    .map(|a| &a.playback);
                let revealed = figure.is_none_or(|p| p.clip != "unlock" || p.crossed("unlock", 34));
                if !revealed {
                    return Phase::Unlocking(step);
                }
                self.reveal(slot, commands, shared, characters, assets);
                if self.unlocks.is_empty() {
                    self.stop_static(commands);
                    start_music(commands, shared, assets);
                    return Phase::Idle;
                }
                Unlock::Presenting
            }
            Unlock::Presenting => {
                let id = self.shown_id(slot);
                let busy = self
                    .cast
                    .iter()
                    .any(|p| p.id == id && p.role == Role::Player && p.clip() == "unlock");
                if !busy {
                    return self.next_unlock(commands, shared, characters, assets);
                }
                step
            }
        };
        Phase::Unlocking(next)
    }

    fn next_unlock(
        &mut self,
        commands: &mut Commands,
        shared: &mut MenuSharedState,
        characters: &PlayableCharacters,
        assets: &mut SceneAssets,
    ) -> Phase {
        match self.unlocks.pop_front() {
            Some(slot) => {
                self.select(slot, commands, characters, assets);
                Phase::Unlocking(Unlock::Selected(0.0))
            }
            None => {
                start_music(commands, shared, assets);
                Phase::Idle
            }
        }
    }

    /// The locked figure flashes into the character of `slot`.
    fn reveal(
        &mut self,
        slot: usize,
        commands: &mut Commands,
        shared: &mut MenuSharedState,
        characters: &PlayableCharacters,
        assets: &mut SceneAssets,
    ) {
        shared.trigger_flash([1.0; 3], 0.1);
        if let Some(revealed) = self.revealed.get_mut(slot) {
            *revealed = true;
        }
        let id = self.shown_id(slot).to_string();
        // The figure leaves by itself when its animation ends.
        for performer in self.cast.iter_mut().filter(|p| p.role == Role::Partner) {
            performer.alive = false;
        }
        self.enter_stage(&id, "unlock", false, characters);
        self.set_nametag(&id, true, commands);
        if let Some(index) = self.icons.iter().position(|i| i.slot == slot) {
            self.icons.remove(index).actor.despawn(commands);
        }
        self.spawn_ready(commands, characters);
        if let Some(icon) = self.icons.iter_mut().find(|i| i.slot == slot) {
            icon.bop_s = Some(0.0);
        }
        if let Some(save) = assets.save.as_deref_mut() {
            save.update_characters(|data| data.characters_seen.push(id));
        }
    }

    fn accept(&mut self, commands: &mut Commands, assets: &SceneAssets) {
        if self.shown_id(self.selected) == LOCKED {
            self.for_current(|p| p.play("locked", true));
            self.play_icon(self.selected, "clicked");
            if let Some(denied) = self.props.as_mut().and_then(|p| p.denied.as_mut()) {
                denied.play("play");
                self.denied = true;
            }
            sound(commands, assets, "locked", 0.7);
            return;
        }
        sound(commands, assets, "confirm", 0.7);
        self.for_current(|p| p.play("select", false));
        self.play_icon(self.selected, "confirm");
        if let Some(confirm) = self.props.as_mut().and_then(|p| p.confirm.as_mut()) {
            confirm.play("play");
        }
        self.repeat = DirectionRepeat::default();
        self.deselect_s = None;
        self.music = Some(MusicTween {
            volume: [MUSIC_VOLUME, 0.0],
            volume_s: 1.5,
            pitch: [1.0, 0.1],
            pitch_s: 1.0,
            ease: EaseKind::QuadInOut,
            elapsed_s: 0.0,
        });
        self.phase = Phase::Confirmed(0.0);
    }

    fn deselect(&mut self, shared: &MenuSharedState) {
        self.for_current(|p| p.play("deselect", false));
        self.reverse_icon();
        self.deselect_s = Some(0.0);
        self.music = Some(MusicTween {
            volume: [shared.music_volume, MUSIC_VOLUME],
            volume_s: 1.0,
            pitch: [shared.music_pitch, 1.0],
            pitch_s: 1.0,
            ease: EaseKind::QuartInOut,
            elapsed_s: 0.0,
        });
        self.phase = Phase::Idle;
    }

    /// `confirm-reversed`.
    fn reverse_icon(&mut self) {
        let selected = self.selected;
        if let Some(icon) = self.icons.iter_mut().find(|i| i.slot == selected) {
            icon.actor.play_reversed("confirm");
        }
    }

    /// A second after undoing the choice, the pair goes back to its idle.
    fn tick_deselect(&mut self, dt_s: f32) {
        let Some(elapsed_s) = &mut self.deselect_s else {
            return;
        };
        *elapsed_s += dt_s;
        if *elapsed_s >= 1.0 {
            self.deselect_s = None;
            self.for_current(|p| {
                if p.clip().starts_with("deselect") {
                    p.play("idle", true);
                }
            });
        }
    }

    fn tick_music(&mut self, dt_s: f32, shared: &mut MenuSharedState) {
        let Some(fade) = &mut self.music else {
            return;
        };
        fade.elapsed_s += dt_s;
        let at = |[from, to]: [f32; 2], duration_s: f32| {
            from + (to - from) * tween(fade.elapsed_s, duration_s, fade.ease)
        };
        shared.music_volume = at(fade.volume, fade.volume_s);
        shared.target_volume = shared.music_volume;
        shared.music_pitch = at(fade.pitch, fade.pitch_s).max(0.05);
    }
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
