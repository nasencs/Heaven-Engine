//! What the scene shows: the characters on the grid, the one on stage, the nametag, the static
//! between them and the halo around the selected icon.

use super::*;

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
const Z_CURSORS: f32 = 27.4;
const Z_ICONS: f32 = 28.0;

impl Scene {
    /// Spawns the scene, once its art is loaded.
    pub(super) fn show(&mut self, commands: &mut Commands, characters: &PlayableCharacters) {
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

    pub(super) fn cursor_target(&self) -> [f32; 2] {
        let size = self
            .images
            .get(&format!("{INTERFACE_DIR}/char-selector.png"))
            .map_or(Vec2::ZERO, |(_, size)| *size);
        cursor_pos(self.selected, size.x, size.y)
    }

    /// Brings a character and its partner on stage; `slide` moves the partner in.
    pub(super) fn enter_stage(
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

    pub(super) fn start_static(&mut self, commands: &mut Commands, assets: &SceneAssets) {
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

    pub(super) fn stop_static(&mut self, commands: &mut Commands) {
        if let Some(entity) = self.static_noise.take()
            && let Ok(mut entity) = commands.get_entity(entity)
        {
            entity.despawn();
        }
    }

    pub(super) fn set_nametag(&mut self, id: &str, effect: bool, commands: &mut Commands) {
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
    pub(super) fn select(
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

    pub(super) fn play_icon(&mut self, slot: usize, clip: &str) {
        if let Some(icon) = self.icons.iter_mut().find(|i| i.slot == slot) {
            icon.actor.play(clip);
        }
    }

    pub(super) fn for_current(&mut self, mut change: impl FnMut(&mut Performer)) {
        let id = self.shown_id(self.selected).to_string();
        for performer in self.cast.iter_mut().filter(|p| p.id == id && p.alive) {
            change(performer);
        }
    }

    /// Spawns the icons near the current page and the performers whose art arrived.
    pub(super) fn spawn_ready(&mut self, commands: &mut Commands, characters: &PlayableCharacters) {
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
    pub(super) fn sync_halo(&mut self, commands: &mut Commands) {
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
