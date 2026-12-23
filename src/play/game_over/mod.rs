//! The Game Over screen: the player's death animations over a plain backdrop, the loss sound,
//! the Game Over music and the retry / exit choice.
//!
//! [`GameOverRun`] is the screen's sequence as plain state: it takes what happened this frame
//! ([`GameOverInput`]) and returns what to do ([`GameOverAction`]). `system` drives it from the
//! ECS. Audio files are found by [`music_candidates`] / [`loss_sfx_candidates`] in the
//! `game-over` folder of the playable character that owns the player.

pub mod system;

/// Folder, under a playable character, holding its Game Over audio.
pub const GAME_OVER_DIR: &str = "game-over";
/// Playable character whose Game Over audio is used when the owner has none.
pub const FALLBACK_PLAYABLE: &str = "bf";
/// Chance of the rare `fakeoutDeath` animation, when the character has one.
pub const FAKEOUT_CHANCE: f64 = 1.0 / 4096.0;
/// Music volume while a death quote plays, and how long it takes to come back up after.
pub const QUOTE_MUSIC_VOLUME: f32 = 0.2;
pub const QUOTE_FADE_IN_S: f64 = 4.0;
/// How long the music takes to lower under a quote that starts after a delay.
pub const QUOTE_FADE_OUT_S: f64 = 0.5;
/// Confirm animation played on retry, unless `on_game_over_confirm` names another.
pub const CONFIRM_ANIM: &str = "deathConfirm";
/// Fade to black after the retry music had time to play, and the fade back in after.
pub const CONFIRM_FADE_S: f64 = 2.0;
pub const RETRY_FADE_IN_S: f64 = 1.0;
/// The retry fade starts after the retry music's length divided by this, so a longer
/// retry jingle gets more time.
pub const CONFIRM_DELAY_DIVISOR: f64 = 7.0;
/// Retry delay when the retry music's length cannot be read.
pub const CONFIRM_DELAY_FALLBACK_S: f64 = 1.0;
/// How long to wait for a Game Over character that is still loading.
pub const CHARACTER_WAIT_S: f64 = 1.0;
/// Camera follow per 60 Hz frame (half the gameplay rate) and zoom easing time.
pub const FOLLOW_LERP_PER_FRAME: f64 = 0.02;
pub const ZOOM_EASE_S: f64 = 0.5;

/// What `on_game_over_confirm` decided about a retry.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfirmReply {
    /// Retry with this confirm animation and, when given, this many seconds to the fade out.
    Confirm { anim: String, delay_s: Option<f64> },
    /// A script canceled it: the screen goes on as if nothing was pressed.
    Cancel,
}

impl ConfirmReply {
    /// Reads the hook's event after the scripts ran: canceled, or its `anim` and `delay`.
    pub fn from_event(ev: &crate::scripting::ScriptEvent) -> Self {
        if ev.canceled {
            return Self::Cancel;
        }
        let anim = ev
            .get_str("anim")
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .unwrap_or(CONFIRM_ANIM)
            .to_string();
        let delay_s = ev.get_f64("delay").filter(|s| s.is_finite() && *s >= 0.0);
        Self::Confirm { anim, delay_s }
    }
}

/// One file of the Game Over music: the optional intro, the loop, the retry jingle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicPart {
    Start,
    Loop,
    End,
}

/// `"-pico-explode"` -> `["-pico-explode", "-pico", ""]`: a suffix, then each shorter one.
pub fn suffix_chain(suffix: &str) -> Vec<String> {
    let mut chain = vec![suffix.to_string()];
    let mut rest = suffix;
    while let Some(cut) = rest.rfind('-') {
        rest = &rest[..cut];
        chain.push(rest.to_string());
    }
    if chain.last().is_some_and(|s| !s.is_empty()) {
        chain.push(String::new());
    }
    chain
}

/// Folders searched, owner first: `gameplay/playable-characters/<id>/game-over`.
pub fn game_over_dirs(owner: &str) -> Vec<String> {
    let mut ids = vec![owner.trim()];
    if !ids[0].eq_ignore_ascii_case(FALLBACK_PLAYABLE) {
        ids.push(FALLBACK_PLAYABLE);
    }
    ids.into_iter()
        .filter(|id| !id.is_empty() && !id.contains(['/', '\\']) && !id.contains(".."))
        .map(|id| format!("gameplay/playable-characters/{id}/{GAME_OVER_DIR}"))
        .collect()
}

/// Music files to try, best first: the exact suffix in every folder, then shorter suffixes.
pub fn music_candidates(dirs: &[String], suffix: &str, part: MusicPart) -> Vec<String> {
    let tail = match part {
        MusicPart::Start => "-start",
        MusicPart::Loop => "",
        MusicPart::End => "-end",
    };
    suffix_chain(suffix)
        .iter()
        .flat_map(|s| {
            dirs.iter()
                .map(move |dir| format!("{dir}/game-over{s}/game-over{s}{tail}.ogg"))
        })
        .collect()
}

/// Loss sound files to try, best first.
pub fn loss_sfx_candidates(dirs: &[String], suffix: &str) -> Vec<String> {
    suffix_chain(suffix)
        .iter()
        .flat_map(|s| dirs.iter().map(move |dir| format!("{dir}/loss-sfx{s}.ogg")))
        .collect()
}

/// What the screen knows when it starts.
#[derive(Clone, Copy, Debug, Default)]
pub struct GameOverSetup {
    /// Wait before the screen shows (`death.preTransitionDelay`).
    pub pre_delay_s: f64,
    /// A `-start` music file exists: it plays once before the loop.
    pub has_start_music: bool,
    /// A death quote was set for this death.
    pub has_quote: bool,
    /// Seconds after the loop starts before the quote plays (0: with the loop, under the
    /// lowered music).
    pub quote_delay_s: f64,
    /// A Game Over character replaces the player: wait for it to be spawned.
    pub waits_for_character: bool,
    /// A uniform roll in `[0, 1)` for the fakeout animation.
    pub fakeout_roll: f64,
}

/// The dying character this frame.
#[derive(Clone, Copy, Debug)]
pub struct DyingCharacter<'a> {
    pub anim: Option<&'a str>,
    pub finished: bool,
    pub has_first_death: bool,
    pub has_fakeout: bool,
}

/// What happened this frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct GameOverInput<'a> {
    pub dt_s: f64,
    /// The player confirmed the retry (after `on_game_over_confirm` allowed it).
    pub accept: bool,
    /// Confirm animation chosen by scripts (default [`CONFIRM_ANIM`]).
    pub confirm_anim: Option<&'a str>,
    /// Seconds from the confirm to the fade out chosen by scripts (default: from the retry
    /// music's length).
    pub confirm_delay_s: Option<f64>,
    pub back: bool,
    pub can_exit: bool,
    /// `None` while the character is missing (not spawned yet, or the stage has none).
    pub character: Option<DyingCharacter<'a>>,
    /// The one-shot `-start` music ended.
    pub start_music_done: bool,
    pub quote_done: bool,
    /// Length of the retry music once known (`Some(0.0)` when there is none).
    pub end_music_len_s: Option<f64>,
}

/// What the driver does.
#[derive(Clone, Debug, PartialEq)]
pub enum GameOverAction {
    /// Hide the stage behind the backdrop, the HUD, and show the dying character.
    Show,
    PlayAnim(String),
    PlayLossSfx,
    /// Replace the playing music with `part` at `volume`.
    StartMusic {
        part: MusicPart,
        volume: f32,
    },
    FadeMusic {
        to: f32,
        duration_s: f64,
    },
    PlayQuote,
    StopQuote,
    StopMusic,
    /// Fade the screen to black.
    FadeOut {
        duration_s: f64,
    },
    /// Restore the stage and restart the song.
    Retry,
    /// Leave to the menu.
    Exit,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    PreDelay { left_s: f64 },
    WaitCharacter { waited_s: f64 },
    Dying,
    Looping,
    Confirming { waited_s: f64 },
    FadingOut { left_s: f64 },
    Done,
}

/// The Game Over sequence.
#[derive(Clone, Debug)]
pub struct GameOverRun {
    setup: GameOverSetup,
    stage: Stage,
    music: Option<MusicPart>,
    quote_playing: bool,
    /// Seconds left before a delayed quote plays.
    quote_wait_s: Option<f64>,
    /// Confirm delay chosen by scripts for the running confirm.
    confirm_delay_s: Option<f64>,
    music_started: bool,
}

impl GameOverRun {
    pub fn new(setup: GameOverSetup) -> Self {
        let stage = if setup.pre_delay_s > 0.0 {
            Stage::PreDelay {
                left_s: setup.pre_delay_s,
            }
        } else {
            Stage::WaitCharacter { waited_s: 0.0 }
        };
        Self {
            setup,
            stage,
            music: None,
            quote_playing: false,
            quote_wait_s: None,
            confirm_delay_s: None,
            music_started: false,
        }
    }

    /// The player may confirm now: the death or its loop is showing.
    pub fn can_confirm(&self) -> bool {
        matches!(self.stage, Stage::Dying | Stage::Looping)
    }

    /// The screen is showing: past the pre-transition delay and the character wait.
    pub fn is_shown(&self) -> bool {
        !matches!(
            self.stage,
            Stage::PreDelay { .. } | Stage::WaitCharacter { .. }
        )
    }

    pub fn music(&self) -> Option<MusicPart> {
        self.music
    }

    /// Advances one frame.
    pub fn tick(&mut self, input: &GameOverInput) -> Vec<GameOverAction> {
        let mut out = Vec::new();
        match self.stage {
            Stage::PreDelay { left_s } => {
                let left_s = left_s - input.dt_s;
                if left_s > 0.0 {
                    self.stage = Stage::PreDelay { left_s };
                } else {
                    self.tick_waiting(input, 0.0, &mut out);
                }
                return out;
            }
            Stage::WaitCharacter { waited_s } => {
                self.tick_waiting(input, waited_s + input.dt_s, &mut out);
                return out;
            }
            Stage::Done => return out,
            _ => {}
        }

        if self.music == Some(MusicPart::Start) && input.start_music_done {
            self.start_music(MusicPart::Loop, 1.0, &mut out);
        }
        if let Some(left_s) = self.quote_wait_s {
            let left_s = left_s - input.dt_s;
            if left_s > 0.0 {
                self.quote_wait_s = Some(left_s);
            } else {
                self.quote_wait_s = None;
                self.quote_playing = true;
                out.push(GameOverAction::PlayQuote);
                out.push(GameOverAction::FadeMusic {
                    to: QUOTE_MUSIC_VOLUME,
                    duration_s: QUOTE_FADE_OUT_S,
                });
            }
        }
        if self.quote_playing && input.quote_done {
            self.quote_playing = false;
            out.push(GameOverAction::FadeMusic {
                to: 1.0,
                duration_s: QUOTE_FADE_IN_S,
            });
        }

        match self.stage {
            Stage::Dying => {
                if input.back && input.can_exit {
                    self.exit(&mut out);
                    return out;
                }
                if input.accept {
                    self.confirm(input, &mut out);
                    return out;
                }
                self.tick_dying(input, &mut out);
            }
            Stage::Looping => {
                if input.back && input.can_exit {
                    self.exit(&mut out);
                } else if input.accept {
                    self.confirm(input, &mut out);
                }
            }
            Stage::Confirming { waited_s } => {
                let waited_s = waited_s + input.dt_s;
                let delay_s = match (self.confirm_delay_s, input.end_music_len_s) {
                    (Some(chosen_s), _) => chosen_s.max(0.0),
                    (None, Some(len_s)) => len_s.max(0.0) / CONFIRM_DELAY_DIVISOR,
                    (None, None) if waited_s >= CONFIRM_DELAY_FALLBACK_S => {
                        CONFIRM_DELAY_FALLBACK_S
                    }
                    (None, None) => f64::INFINITY,
                };
                if waited_s >= delay_s {
                    out.push(GameOverAction::FadeOut {
                        duration_s: CONFIRM_FADE_S,
                    });
                    self.stage = Stage::FadingOut {
                        left_s: CONFIRM_FADE_S,
                    };
                } else {
                    self.stage = Stage::Confirming { waited_s };
                }
            }
            Stage::FadingOut { left_s } => {
                let left_s = left_s - input.dt_s;
                if left_s > 0.0 {
                    self.stage = Stage::FadingOut { left_s };
                } else {
                    out.push(GameOverAction::Retry);
                    self.stage = Stage::Done;
                }
            }
            Stage::PreDelay { .. } | Stage::WaitCharacter { .. } | Stage::Done => {}
        }
        out
    }

    /// Shows the screen once the character is there (or the wait ran out).
    fn tick_waiting(
        &mut self,
        input: &GameOverInput,
        waited_s: f64,
        out: &mut Vec<GameOverAction>,
    ) {
        let ready = input.character.is_some()
            || !self.setup.waits_for_character
            || waited_s >= CHARACTER_WAIT_S;
        if !ready {
            self.stage = Stage::WaitCharacter { waited_s };
            return;
        }
        out.push(GameOverAction::Show);
        self.stage = Stage::Dying;
        match input.character {
            Some(c) if c.has_fakeout && self.setup.fakeout_roll < FAKEOUT_CHANCE => {
                // The fakeout's own sound comes from the character's script.
                out.push(GameOverAction::PlayAnim("fakeoutDeath".into()));
            }
            Some(c) if c.has_first_death => {
                out.push(GameOverAction::PlayAnim("firstDeath".into()));
                out.push(GameOverAction::PlayLossSfx);
            }
            _ => {
                // Nothing to wait for: the music starts with the loss sound.
                out.push(GameOverAction::PlayLossSfx);
                self.begin_loop(false, out);
            }
        }
    }

    fn tick_dying(&mut self, input: &GameOverInput, out: &mut Vec<GameOverAction>) {
        let Some(c) = input.character else {
            return;
        };
        let anim = c.anim.unwrap_or_default();
        if anim == "fakeoutDeath" && c.finished && c.has_first_death {
            // Scripts usually chain this themselves; make sure the death goes on without one.
            out.push(GameOverAction::PlayAnim("firstDeath".into()));
        } else if anim.starts_with("firstDeath") && c.finished {
            self.begin_loop(true, out);
        } else if !c.has_first_death && anim != "fakeoutDeath" {
            self.begin_loop(false, out);
        }
    }

    /// The first death animation ended: the loop animation and the music (lowered under the
    /// quote, when there is one).
    fn begin_loop(&mut self, play_loop_anim: bool, out: &mut Vec<GameOverAction>) {
        if self.music_started {
            return;
        }
        self.music_started = true;
        let first = if self.setup.has_start_music {
            MusicPart::Start
        } else {
            MusicPart::Loop
        };
        if self.setup.has_quote && self.setup.quote_delay_s <= 0.0 {
            self.quote_playing = true;
            out.push(GameOverAction::PlayQuote);
            self.start_music(first, QUOTE_MUSIC_VOLUME, out);
        } else {
            if self.setup.has_quote {
                self.quote_wait_s = Some(self.setup.quote_delay_s);
            }
            self.start_music(first, 1.0, out);
        }
        if play_loop_anim {
            out.push(GameOverAction::PlayAnim("deathLoop".into()));
        }
        self.stage = Stage::Looping;
    }

    fn start_music(&mut self, part: MusicPart, volume: f32, out: &mut Vec<GameOverAction>) {
        self.music = Some(part);
        out.push(GameOverAction::StartMusic { part, volume });
    }

    fn confirm(&mut self, input: &GameOverInput, out: &mut Vec<GameOverAction>) {
        self.quote_playing = false;
        self.quote_wait_s = None;
        self.confirm_delay_s = input.confirm_delay_s.filter(|s| s.is_finite());
        out.push(GameOverAction::StopQuote);
        self.music_started = true;
        self.start_music(MusicPart::End, 1.0, out);
        let anim = input
            .confirm_anim
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .unwrap_or(CONFIRM_ANIM);
        out.push(GameOverAction::PlayAnim(anim.to_string()));
        self.stage = Stage::Confirming { waited_s: 0.0 };
    }

    fn exit(&mut self, out: &mut Vec<GameOverAction>) {
        self.quote_wait_s = None;
        out.push(GameOverAction::StopQuote);
        out.push(GameOverAction::StopMusic);
        out.push(GameOverAction::Exit);
        self.music = None;
        self.stage = Stage::Done;
    }
}
