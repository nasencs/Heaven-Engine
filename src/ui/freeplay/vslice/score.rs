//! The digital-number score and the `freeplay-clear` completion percentage.

use super::*;

/// `ScoreNum`: a digit of the score, which flashes whenever it changes.
#[derive(Component)]
pub(super) struct VSliceScoreDigit {
    pub(super) place: usize,
    pub(super) digit: char,
    /// `transition.open_s` when `digit` was set.
    pub(super) since_s: f32,
    pub(super) geom: FrameGeom,
}

/// Frame of a score digit `elapsed_s` after it changed: its 24 fps flash plays once.
pub(crate) fn score_digit_frame(frames: &[usize], elapsed_s: f32) -> Option<usize> {
    let step = (elapsed_s.max(0.0) * 24.0) as usize;
    frames.get(step).or_else(|| frames.last()).copied()
}

/// Centre of a score digit in the world: `FreeplayScore(FlxG.width - 353, 60)`, `ScoreNum`s
/// 45 px apart at 0.4 scale. The group sits at y 60 and adds its digits at y 60 too, so Flixel
/// puts them at y 120. `1` is nudged 15 px right.
pub(super) fn score_digit_center(
    geom: &FrameGeom,
    frame: usize,
    place: usize,
    digit: char,
) -> Vec3 {
    let nudge = if digit == '1' { 15.0 } else { 0.0 };
    let x = SCREEN_WIDTH - 353.0 + place as f32 * 45.0 + nudge;
    let center = geom.center(frame, [x, 120.0], [0.0, 0.0], [0.4, 0.4], Z_HUD);
    flx(center.x, -center.y, Z_HUD)
}

#[derive(Component)]
pub(super) struct VSliceCompletionText;

/// Maps a digit character `'0'..='9'` to a Sparrow atlas frame index inside `digital-numbers`.
pub(super) fn build_digit_frame_map(sheet: &SparrowSheet) -> HashMap<char, Vec<usize>> {
    let names = [
        ('0', "ZERO DIGITAL"),
        ('1', "ONE DIGITAL"),
        ('2', "TWO DIGITAL"),
        ('3', "THREE DIGITAL"),
        ('4', "FOUR DIGITAL"),
        ('5', "FIVE DIGITAL"),
        ('6', "SIX DIGITAL"),
        ('7', "SEVEN DIGITAL"),
        ('8', "EIGHT DIGITAL"),
        ('9', "NINE DIGITAL"),
    ];
    names
        .into_iter()
        .map(|(ch, prefix)| (ch, frames_of(sheet, prefix)))
        .collect()
}

/// Left edge of the clear percentage: V-Slice shifts it by its digit count so that the last
/// digit always ends next to the box's `%`.
pub(crate) fn completion_text_x(text: &str) -> f32 {
    let offset = match text.len() {
        3 => 10.0,
        1 => -24.0,
        _ => 0.0,
    };
    SCREEN_WIDTH - 95.0 - offset
}

/// One step of the shown clear percentage towards `target`; it lands on the target when close,
/// so the floored text reaches it.
pub(crate) fn step_completion(current: f32, target: f32, t: f32) -> f32 {
    let next = current + (target - current) * t;
    if (next - target).abs() < 1.0 {
        target
    } else {
        next
    }
}

pub(super) fn spawn_completion_text(
    commands: &mut Commands,
    assets: &mut VSliceAssets,
    percent_str: &str,
) -> Option<Entity> {
    let font_data = assets.font_cache.get_or_load(
        AtlasFont::FreeplayClear,
        Some(&assets.mods),
        &assets.asset_server,
        &mut assets.layouts,
    )?;
    let ent = spawn_alphabet_text(
        commands,
        AtlasFont::FreeplayClear,
        font_data,
        percent_str,
        flx(completion_text_x(percent_str), 87.0, Z_HUD_TEXT + 1.0),
        1.0,
        1.0,
        None,
    );
    commands.entity(ent).insert((
        VSliceEntity,
        VSliceCompletionText,
        VSliceMover::new(MoverGroup::Completion),
    ));
    Some(ent)
}
