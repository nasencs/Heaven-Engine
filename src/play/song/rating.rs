//! Difficulty rating the engine computes from a chart, on V-Slice's scale (the number on the
//! Freeplay capsule). Modders cannot lower it: a difficulty's `ratingBonus` in `meta.json`
//! only adds to it, for what the notes do not show (modcharts, mechanics).
//!
//! The model is a strain model in the spirit of osu!mania's and Quaver's (written from the
//! idea, not their code): each note adds strain to its lane and to the whole hand, strain
//! fades with time, and the hardest stretches of the song weigh the most. It reads only the
//! player's note times, lanes and holds, so BPM, scroll speed and where the song starts do not
//! change it.

// Only Freeplay's V-Slice view, not written yet, shows ratings. `expect` fails the build once
// it does.
#![cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "shown by the V-Slice Freeplay view, not written yet"
    )
)]

use crate::play::notes::SongNoteData;

/// Length of the stretches whose peak strain is kept.
const SECTION_MS: f64 = 400.0;
/// Half-life of one lane's strain: repeated notes on a lane (jacks) build it up.
const LANE_HALF_LIFE_MS: f64 = 140.0;
/// Half-life of the whole chart's strain: note density and chords build it up.
const OVERALL_HALF_LIFE_MS: f64 = 1000.0;
/// Extra strain of a note pressed while another lane is held.
const HOLD_FACTOR: f64 = 1.25;
/// A hold shorter than this is a tap with a tail; it does not count as held.
const MIN_HOLD_MS: f64 = 100.0;
/// Weight of each next-hardest section relative to the previous one.
const SECTION_DECAY: f64 = 0.95;

/// Weight of a lane's strain against the whole chart's in a note's strain.
const LANE_WEIGHT: f64 = 2.0;

/// Calibration to V-Slice's scale, `SCALE * strain ^ EXPONENT`: a least-squares fit (in log
/// space) to V-Slice's hand-made ratings of the base game charts (see `song_rating` tests).
const SCALE: f64 = 1.53e-4;
const EXPONENT: f64 = 1.873;

/// The chart's raw strain: the section peaks, hardest first, each weighted
/// [`SECTION_DECAY`] times the previous. `0` for a chart without player notes.
pub fn chart_strain(notes: &[SongNoteData]) -> f64 {
    let mut notes: Vec<&SongNoteData> = notes
        .iter()
        .filter(|n| n.time_ms.is_finite() && n.sustain_length_ms.is_finite())
        .collect();
    notes.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));

    let mut lane_strain: Vec<f64> = Vec::new();
    let mut lane_last_ms: Vec<Option<f64>> = Vec::new();
    let mut hold_end_ms: Vec<f64> = Vec::new();
    let mut overall = 0.0;
    let mut previous_ms: Option<f64> = None;
    let mut peaks: Vec<f64> = Vec::new();
    // Sections count from the first note, so moving the whole chart changes nothing.
    let first_ms = notes.first().map_or(0.0, |n| n.time_ms);
    let mut section: Option<i64> = None;

    for note in notes {
        let lane = note.direction;
        if lane >= lane_strain.len() {
            lane_strain.resize(lane + 1, 0.0);
            lane_last_ms.resize(lane + 1, None);
            hold_end_ms.resize(lane + 1, f64::NEG_INFINITY);
        }
        let t = note.time_ms;
        let held_elsewhere = hold_end_ms
            .iter()
            .enumerate()
            .any(|(other, end)| other != lane && *end > t);
        let added = if held_elsewhere { HOLD_FACTOR } else { 1.0 };

        let lane_gap = lane_last_ms[lane].map_or(f64::INFINITY, |last| t - last);
        lane_strain[lane] = lane_strain[lane] * decay(lane_gap, LANE_HALF_LIFE_MS) + added;
        lane_last_ms[lane] = Some(t);

        let gap = previous_ms.map_or(f64::INFINITY, |last| t - last);
        overall = overall * decay(gap, OVERALL_HALF_LIFE_MS) + added;
        previous_ms = Some(t);

        if note.sustain_length_ms >= MIN_HOLD_MS {
            hold_end_ms[lane] = t + note.sustain_length_ms;
        }

        let strain = overall + LANE_WEIGHT * lane_strain[lane];
        // Truncation is the intent: the index of the section the note falls in.
        let index = ((t - first_ms) / SECTION_MS).floor() as i64;
        match peaks.last_mut() {
            Some(peak) if section == Some(index) => *peak = peak.max(strain),
            _ => {
                section = Some(index);
                peaks.push(strain);
            }
        }
    }

    peaks.sort_by(|a, b| b.total_cmp(a));
    let mut weight = 1.0;
    let mut total = 0.0;
    for peak in peaks {
        total += peak * weight;
        weight *= SECTION_DECAY;
    }
    total
}

/// How much of a strain is left after `gap_ms`.
fn decay(gap_ms: f64, half_life_ms: f64) -> f64 {
    if gap_ms.is_finite() {
        0.5_f64.powf(gap_ms.max(0.0) / half_life_ms)
    } else {
        0.0
    }
}

/// The computed rating of a chart on V-Slice's scale, before any `ratingBonus`.
pub fn chart_rating(notes: &[SongNoteData]) -> f64 {
    let strain = chart_strain(notes);
    if strain <= 0.0 {
        0.0
    } else {
        SCALE * strain.powf(EXPONENT)
    }
}

/// The number shown for a rating: ordinary rounding (`.5` goes up), never below zero.
pub fn display_rating(rating: f64) -> u32 {
    if rating.is_finite() && rating > 0.0 {
        rating.round() as u32
    } else {
        0
    }
}

/// A difficulty's `ratingBonus`: a finite number >= 0, or the reason it is not one.
pub fn rating_bonus(value: &serde_json::Value) -> Result<f64, String> {
    match value.as_f64() {
        Some(bonus) if bonus.is_finite() && bonus >= 0.0 => Ok(bonus),
        Some(bonus) => Err(format!(
            "ratingBonus must be 0 or more (it can only raise the rating), got {bonus}"
        )),
        None => Err(format!("ratingBonus must be a number, got {value}")),
    }
}

/// The rating Freeplay shows: the computed one plus the modder's bonus.
pub fn final_rating(notes: &[SongNoteData], bonus: f64) -> f64 {
    chart_rating(notes) + bonus.max(0.0)
}
