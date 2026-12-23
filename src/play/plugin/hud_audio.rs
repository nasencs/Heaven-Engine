use crate::core::audio::backend::prelude::*;
use crate::core::audio::backend::{
    AudioPlayer, AudioRoute, PlaybackMode, PlaybackSettings, Volume,
};
use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::text::Justify;

use crate::animations::AnimationController;
use crate::audio::{PcmSfxAudio, PcmSfxCache};
use crate::play::stage::DynamicScriptProp;
use crate::ui::SoundTrayState;
use crate::utils::constants::{
    HEALTH_BAR_WIDTH, HEALTH_BAR_Y_RATIO_DOWNSCROLL, HEALTH_BAR_Y_RATIO_UPSCROLL, MS_PER_SEC,
    SCORE_TEXT_X_OFFSET, SCORE_TEXT_Y_OFFSET, SCORE_TEXT_Z, SCREEN_HEIGHT,
};
use crate::utils::ecs::set_atlas_index;

use super::super::scene::PlayState;
use super::{BotplayHudVisual, HudTextVisual};

#[derive(Component, Clone)]
pub(crate) struct TaggedScriptSound {
    pub(crate) tag: String,
    pub(crate) base_volume: f32,
    /// The requested `AudioSource`: until it has a sink the sound counts as playing unless
    /// this load failed.
    pub(crate) source: bevy::asset::UntypedAssetId,
}

/// Whether a script sound counts as playing for `snd_playing`. A sound with no sink yet is
/// still starting (its file is loading), as in V-Slice where a sound plays from the call, unless
/// its file failed to load. With a sink it plays until finished or paused.
pub(crate) fn script_sound_active(sink: Option<(bool, bool)>, load_failed: bool) -> bool {
    match sink {
        Some((paused, empty)) => !paused && !empty,
        None => !load_failed,
    }
}

pub(super) fn prewarm_sfx_handles(
    handles: &[Handle<AudioSource>],
    audio_sources: &Assets<AudioSource>,
    pcm_sfx: &mut Assets<PcmSfxAudio>,
    sfx_cache: &mut PcmSfxCache,
) {
    for handle in handles {
        let _ = sfx_cache.get_or_insert(handle, audio_sources, pcm_sfx);
    }
}

pub(super) fn spawn_one_shot(
    commands: &mut Commands,
    handle: Handle<AudioSource>,
    volume: f32,
    audio_sources: &Assets<AudioSource>,
    pcm_sfx: &mut Assets<PcmSfxAudio>,
    sfx_cache: &mut PcmSfxCache,
) {
    let clamped = Volume::Linear(volume.clamp(0.0, 2.0));
    if let Some(pcm_handle) = sfx_cache.get_or_insert(&handle, audio_sources, pcm_sfx) {
        commands.spawn((
            AudioPlayer(pcm_handle),
            PlaybackSettings {
                mode: PlaybackMode::Despawn,
                volume: clamped,
                ..default()
            },
        ));
        return;
    }
    commands.spawn((
        AudioPlayer(handle),
        PlaybackSettings {
            mode: PlaybackMode::Despawn,
            volume: clamped,
            ..default()
        },
    ));
}

#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_tagged_sound(
    commands: &mut Commands,
    tag: &str,
    handle: Handle<AudioSource>,
    volume: f32,
    looped: bool,
    pitch: f32,
    start_ms: f64,
    route: AudioRoute,
    audio_sources: &Assets<AudioSource>,
    pcm_sfx: &mut Assets<PcmSfxAudio>,
    sfx_cache: &mut PcmSfxCache,
) {
    let clamped_vol = volume.clamp(0.0, 2.0);
    let settings = PlaybackSettings {
        mode: if looped {
            PlaybackMode::Loop
        } else {
            PlaybackMode::Despawn
        },
        volume: Volume::Linear(clamped_vol),
        speed: pitch.max(0.05),
        start_position: (start_ms > 0.0)
            .then(|| std::time::Duration::from_secs_f64(start_ms / MS_PER_SEC)),
        ..default()
    };
    let comp = TaggedScriptSound {
        tag: tag.to_string(),
        base_volume: clamped_vol,
        source: handle.id().untyped(),
    };
    if let Some(pcm_handle) = sfx_cache.get_or_insert(&handle, audio_sources, pcm_sfx) {
        commands.spawn((AudioPlayer(pcm_handle), settings, comp, route));
        return;
    }
    commands.spawn((AudioPlayer(handle), settings, comp, route));
}

#[derive(Default)]
pub(super) struct HudTextSyncCache {
    score_text: String,
    hud_alpha_bits: u32,
    score_alpha_bits: u32,
    score_visible: bool,
    botplay_layout: bool,
    replay_label: Option<String>,
    downscroll: bool,
    centered: bool,
    initialized: bool,
}

/// Text of the botplay label: `REPLAY` (and its speed) while a replay plays.
pub(crate) fn botplay_label_text(state: &PlayState) -> &str {
    state.replay_label.as_deref().unwrap_or(BOTPLAY_TEXT)
}

pub(crate) const BOTPLAY_TEXT: &str = "Bot Play Enabled";

fn compute_hud_text_layout(state: &PlayState) -> (String, Anchor, Justify, Vec3) {
    let bg_y_flx = if state.player_strumline.is_downscroll {
        SCREEN_HEIGHT * HEALTH_BAR_Y_RATIO_DOWNSCROLL
    } else {
        SCREEN_HEIGHT * HEALTH_BAR_Y_RATIO_UPSCROLL
    };
    let by = (SCREEN_HEIGHT * 0.5 - (bg_y_flx + SCORE_TEXT_Y_OFFSET)).round();
    let text = state.score_text.clone();
    if state.score_hud_mode.is_centered() {
        (
            text,
            Anchor::TOP_CENTER,
            Justify::Center,
            Vec3::new(0.0, by, SCORE_TEXT_Z),
        )
    } else {
        let bx = (HEALTH_BAR_WIDTH * 0.5 - SCORE_TEXT_X_OFFSET).round();
        (
            text,
            Anchor::TOP_LEFT,
            Justify::Right,
            Vec3::new(bx, by, SCORE_TEXT_Z),
        )
    }
}

#[allow(clippy::type_complexity)]
pub(super) fn sync_hud_text(
    state: Res<PlayState>,
    mut cache: Local<HudTextSyncCache>,
    mut hud_text: Query<
        (
            &mut Text2d,
            &mut TextColor,
            Option<&mut bevy::sprite::Text2dShadow>,
            &mut TextLayout,
            &mut Anchor,
            &mut Transform,
            &mut Visibility,
        ),
        (With<HudTextVisual>, Without<BotplayHudVisual>),
    >,
    mut botplay_text: Query<
        (
            &mut Text2d,
            &mut TextColor,
            Option<&mut bevy::sprite::Text2dShadow>,
            &mut Visibility,
            &mut Anchor,
            &mut Transform,
        ),
        (With<BotplayHudVisual>, Without<HudTextVisual>),
    >,
) {
    let botplay_layout = state.is_bot_play_mode;
    let downscroll = state.player_strumline.is_downscroll;
    let centered = state.score_hud_mode.is_centered();
    let hud_alpha = state.hud_alpha.clamp(0.0, 1.0);
    let hud_alpha_bits = hud_alpha.to_bits();
    let score_visible = state.hud_elements.score_text;
    let score_alpha = hud_alpha
        * state
            .hud_element_alpha
            .get(crate::play::hud::elements::HudElement::ScoreText)
            .unwrap_or(1.0);
    let score_alpha_bits = score_alpha.to_bits();
    if cache.initialized
        && cache.score_text == state.score_text
        && cache.hud_alpha_bits == hud_alpha_bits
        && cache.score_alpha_bits == score_alpha_bits
        && cache.score_visible == score_visible
        && cache.botplay_layout == botplay_layout
        && cache.replay_label == state.replay_label
        && cache.downscroll == downscroll
        && cache.centered == centered
    {
        return;
    }
    cache.initialized = true;
    cache.score_text.clone_from(&state.score_text);
    cache.hud_alpha_bits = hud_alpha_bits;
    cache.score_alpha_bits = score_alpha_bits;
    cache.score_visible = score_visible;
    cache.botplay_layout = botplay_layout;
    cache.replay_label.clone_from(&state.replay_label);
    cache.downscroll = downscroll;
    cache.centered = centered;

    let (display_text, target_anchor, target_justify, target_pos) = compute_hud_text_layout(&state);
    let vis = if hud_alpha > 0.001 {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    let score_vis = if score_visible {
        vis
    } else {
        Visibility::Hidden
    };
    for (
        mut text,
        mut text_color,
        shadow_opt,
        mut layout,
        mut anchor,
        mut transform,
        mut visibility,
    ) in &mut hud_text
    {
        **text = display_text.clone();
        text_color.0 = text_color.0.with_alpha(score_alpha);
        if let Some(mut shadow) = shadow_opt {
            shadow.color = shadow.color.with_alpha(score_alpha);
        }
        if layout.justify != target_justify {
            layout.justify = target_justify;
        }
        if *anchor != target_anchor {
            *anchor = target_anchor;
        }
        if transform.translation != target_pos {
            transform.translation = target_pos;
        }
        if *visibility != score_vis {
            *visibility = score_vis;
        }
    }

    let label_shown = botplay_layout || state.replay_label.is_some();
    let botplay_vis = if label_shown && hud_alpha > 0.001 {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    let (botplay_xy, botplay_anchor) = botplay_text_layout(state.botplay_text_place);
    let label = botplay_label_text(&state);
    for (mut text, mut text_color, shadow_opt, mut visibility, mut anchor, mut tf) in
        &mut botplay_text
    {
        if text.as_str() != label {
            **text = label.to_string();
        }
        if *anchor != botplay_anchor {
            *anchor = botplay_anchor;
        }
        if tf.translation.x != botplay_xy[0] || tf.translation.y != botplay_xy[1] {
            tf.translation.x = botplay_xy[0];
            tf.translation.y = botplay_xy[1];
        }
        text_color.0 = text_color.0.with_alpha(hud_alpha);
        if let Some(mut shadow) = shadow_opt {
            shadow.color = shadow.color.with_alpha(hud_alpha);
        }
        if *visibility != botplay_vis {
            *visibility = botplay_vis;
        }
    }
}

/// HUD position and anchor of the botplay text: the script's `botplay_text_pos`, or the
/// bottom-left corner.
pub(crate) fn botplay_text_layout(
    place: Option<crate::play::scene::BotplayTextPlace>,
) -> ([f32; 2], Anchor) {
    use crate::play::scene::TextAlignX;
    use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};
    let Some(place) = place else {
        return (
            [
                (-SCREEN_WIDTH * 0.5 + 18.0).round(),
                (-SCREEN_HEIGHT * 0.5 + 14.0).round(),
            ],
            Anchor::BOTTOM_LEFT,
        );
    };
    let anchor = match place.align {
        TextAlignX::Left => Anchor::BOTTOM_LEFT,
        TextAlignX::Center => Anchor::BOTTOM_CENTER,
        TextAlignX::Right => Anchor::BOTTOM_RIGHT,
    };
    (
        [
            place.pos[0] - SCREEN_WIDTH * 0.5,
            SCREEN_HEIGHT * 0.5 - place.pos[1],
        ],
        anchor,
    )
}

pub(super) fn sync_abot_visualizer_audio(
    sound_tray: Option<Res<SoundTrayState>>,
    mut last_vol: Local<Option<f32>>,
    mut viz_props: Query<(
        &DynamicScriptProp,
        &mut AnimationController,
        &mut Sprite,
        &mut Visibility,
    )>,
) {
    let vol = sound_tray
        .as_deref()
        .map_or(1.0, SoundTrayState::effective_volume);
    let prev = last_vol.replace(vol).unwrap_or(vol);

    if vol <= 0.0001 {
        for (prop, _, _, mut vis) in &mut viz_props {
            if prop.id.starts_with("abot_viz_") && *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
        }
        return;
    }

    if (vol - prev).abs() > 1e-4 && prev > 0.0001 {
        let ratio = vol / prev;
        for (prop, mut anim, mut sprite, mut vis) in &mut viz_props {
            if !prop.id.starts_with("abot_viz_") || *vis == Visibility::Hidden {
                continue;
            }
            let cur_level = 6_i32.saturating_sub(anim.frame_cursor as i32).clamp(1, 6);
            let scaled = ((cur_level as f32) * ratio).round() as i32;
            if scaled <= 0 {
                *vis = Visibility::Hidden;
            } else {
                let target_frame = (6 - scaled.clamp(1, 6)) as usize;
                anim.play("idle", true, false, target_frame);
                if let Some(idx) = anim.current_atlas_index() {
                    set_atlas_index(&mut sprite, idx);
                }
            }
        }
    }
}
