//! Per-frame logic: input, the intro, unlock reveals, selecting and deselecting, and the music.

use super::*;

const MUSIC_VOLUME: f32 = 0.8;
const CANCEL_SFX: &str = "ui/main-menu/cancel-menu.ogg";

/// Loads, runs and draws the screen.
#[allow(clippy::too_many_arguments)] // Bevy system: one parameter per resource it uses.
pub(super) fn tick_char_select_system(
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
