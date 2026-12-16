use crate::utils::constants::{
    HEALTH_BAD_BONUS, HEALTH_GOOD_BONUS, HEALTH_SHIT_BONUS, HEALTH_SICK_BONUS,
    JUDGEMENT_BAD_COMBO_BREAK, JUDGEMENT_GOOD_COMBO_BREAK, JUDGEMENT_SHIT_COMBO_BREAK,
    JUDGEMENT_SICK_COMBO_BREAK, LAZER_ACCURACY_PORTION, LAZER_COMBO_EXPONENT, LAZER_COMBO_PORTION,
    LAZER_GOOD_WINDOW_MS, LAZER_GREAT_WINDOW_MS, LAZER_MAX_JUDGE_WEIGHT, LAZER_MAX_SCORE_CAP,
    LAZER_MEH_WINDOW_MS, LAZER_OK_WINDOW_MS, LAZER_PERFECT_WINDOW_MS, LAZER_TAIL_RELEASE_LENIENCE,
    PBOT1_BAD_THRESHOLD, PBOT1_GOOD_THRESHOLD, PBOT1_MAX_SCORE, PBOT1_MIN_SCORE, PBOT1_MISS_SCORE,
    PBOT1_PERFECT_THRESHOLD, PBOT1_SCORING_OFFSET, PBOT1_SCORING_SLOPE, PBOT1_SHIT_THRESHOLD,
    PBOT1_SICK_THRESHOLD,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Judgement {
    Sick,
    Good,
    Bad,
    Shit,
    Miss,
}

impl Judgement {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sick => "sick",
            Self::Good => "good",
            Self::Bad => "bad",
            Self::Shit => "shit",
            Self::Miss => "miss",
        }
    }

    pub fn health_change(self) -> f64 {
        match self {
            Self::Sick => HEALTH_SICK_BONUS,
            Self::Good => HEALTH_GOOD_BONUS,
            Self::Bad => HEALTH_BAD_BONUS,
            Self::Shit => HEALTH_SHIT_BONUS,
            Self::Miss => 0.0,
        }
    }

    pub fn is_combo_break(self) -> bool {
        match self {
            Self::Sick => JUDGEMENT_SICK_COMBO_BREAK,
            Self::Good => JUDGEMENT_GOOD_COMBO_BREAK,
            Self::Bad => JUDGEMENT_BAD_COMBO_BREAK,
            Self::Shit => JUDGEMENT_SHIT_COMBO_BREAK,
            Self::Miss => true,
        }
    }

    pub fn record(self, tallies: &mut Tallies) {
        match self {
            Self::Sick => tallies.sick += 1,
            Self::Good => tallies.good += 1,
            Self::Bad => tallies.bad += 1,
            Self::Shit => tallies.shit += 1,
            Self::Miss => tallies.missed += 1,
        }
    }
}

impl Judgement {
    /// The four hit tiers by name (`"sick"`, `"good"`, `"bad"`, `"shit"`), case-insensitive.
    pub fn parse_hit(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "sick" => Some(Self::Sick),
            "good" => Some(Self::Good),
            "bad" => Some(Self::Bad),
            "shit" => Some(Self::Shit),
            _ => None,
        }
    }
}

/// A script-defined hit window (`set_judgements`). Hits inside `window_ms` (absolute timing
/// difference) get this tier; the tightest window that contains the hit wins. `base` is the
/// V-Slice tier it counts as for tallies, accuracy, clear rank and popup fallback; the other
/// fields override that base tier's value when set.
#[derive(Debug, Clone, PartialEq)]
pub struct JudgementTier {
    pub name: String,
    pub window_ms: f64,
    pub base: Judgement,
    pub health: Option<f64>,
    pub score: Option<i32>,
    pub combo_break: Option<bool>,
    pub splash: Option<bool>,
}

impl JudgementTier {
    pub fn health_change(&self) -> f64 {
        self.health.unwrap_or_else(|| self.base.health_change())
    }

    pub fn is_combo_break(&self) -> bool {
        self.combo_break
            .unwrap_or_else(|| self.base.is_combo_break())
    }

    pub fn spawns_splash(&self) -> bool {
        self.splash.unwrap_or(self.base == Judgement::Sick)
    }
}

/// Orders tiers from the tightest window to the widest (the order `judge_custom` expects) and
/// drops later duplicates of a name.
pub fn normalize_tiers(mut tiers: Vec<JudgementTier>) -> Vec<JudgementTier> {
    let mut seen = std::collections::HashSet::new();
    tiers.retain(|t| seen.insert(t.name.clone()));
    tiers.sort_by(|a, b| a.window_ms.total_cmp(&b.window_ms));
    tiers
}

/// The custom tier for a hit `note_diff_ms` away from the note, or `None` (a miss) when it is
/// outside every window. `tiers` must be sorted by `window_ms` (`normalize_tiers`).
pub fn judge_custom(tiers: &[JudgementTier], note_diff_ms: f64) -> Option<&JudgementTier> {
    let abs_timing = note_diff_ms.abs();
    tiers.iter().find(|t| abs_timing <= t.window_ms)
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Tallies {
    pub sick: u32,
    pub good: u32,
    pub bad: u32,
    pub shit: u32,
    pub missed: u32,
    pub combo: u32,
    pub max_combo: u32,
    pub total_notes_hit: u32,
    pub total_notes: u32,
    /// Times a judgement or hold body reset the combo.
    pub combo_breaks: u32,
}

/// V-Slice clear rank. `Marvelous` is the gold perfect: every judged note is a sick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClearRank {
    Marvelous,
    Perfect,
    Excellent,
    Great,
    Good,
    Loss,
}

impl ClearRank {
    pub const ALL: [Self; 6] = [
        Self::Marvelous,
        Self::Perfect,
        Self::Excellent,
        Self::Great,
        Self::Good,
        Self::Loss,
    ];

    /// Position in `ALL`, for per-rank tables such as custom labels.
    pub fn index(self) -> usize {
        self as usize
    }

    /// A rank by its id (`"marvelous"`, `"perfect"`, `"excellent"`, `"great"`, `"good"`,
    /// `"loss"`), case-insensitive.
    pub fn parse(name: &str) -> Option<Self> {
        let wanted = name.trim().trim_end_matches('!');
        Self::ALL
            .into_iter()
            .find(|r| r.label().trim_end_matches('!').eq_ignore_ascii_case(wanted))
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Marvelous => "Marvelous!",
            Self::Perfect => "Perfect",
            Self::Excellent => "Excellent",
            Self::Great => "Great",
            Self::Good => "Good",
            Self::Loss => "Loss",
        }
    }
}

impl Tallies {
    /// Ported from Funkin's `Scoring.tallyCompletion` (`(sick + good - missed) / judged`),
    /// evaluated against notes judged so far so live accuracy starts at `100.0%` and matches
    /// `Scoring.tallyCompletion` by the end of the song.
    pub fn accuracy_percent(&self) -> f64 {
        let judged = self.sick + self.good + self.bad + self.shit + self.missed;
        if judged == 0 {
            return 100.0;
        }
        let raw = (f64::from(self.sick) + f64::from(self.good) - f64::from(self.missed))
            / f64::from(judged);
        raw.clamp(0.0, 1.0) * 100.0
    }

    /// Live clear rank from notes judged so far.
    /// Gold `Marvelous!` requires every judged note to be a sick (a 100% sick clear).
    /// `Perfect` is a 100% completion that still includes goods.
    /// Thresholds match V-Slice: Excellent 90%, Great 80%, Good 60%, otherwise Loss.
    pub fn clear_rank(&self) -> ClearRank {
        let judged = self.sick + self.good + self.bad + self.shit + self.missed;
        if self.good == 0 && self.bad == 0 && self.shit == 0 && self.missed == 0 {
            return ClearRank::Marvelous;
        }
        let completion = if judged == 0 {
            1.0
        } else {
            self.accuracy_percent() / 100.0
        };
        if completion >= 1.0 {
            ClearRank::Perfect
        } else if completion >= 0.90 {
            ClearRank::Excellent
        } else if completion >= 0.80 {
            ClearRank::Great
        } else if completion >= 0.60 {
            ClearRank::Good
        } else {
            ClearRank::Loss
        }
    }
}

pub fn judge_note(note_diff_ms: f64) -> Judgement {
    let abs_timing = note_diff_ms.abs();
    if abs_timing <= PBOT1_SICK_THRESHOLD {
        Judgement::Sick
    } else if abs_timing <= PBOT1_GOOD_THRESHOLD {
        Judgement::Good
    } else if abs_timing <= PBOT1_BAD_THRESHOLD {
        Judgement::Bad
    } else if abs_timing <= PBOT1_SHIT_THRESHOLD {
        Judgement::Shit
    } else {
        Judgement::Miss
    }
}

pub fn score_note(note_diff_ms: f64) -> i32 {
    let abs_timing = note_diff_ms.abs();
    if abs_timing > PBOT1_SHIT_THRESHOLD {
        return PBOT1_MISS_SCORE;
    }
    if abs_timing < PBOT1_PERFECT_THRESHOLD {
        return PBOT1_MAX_SCORE;
    }
    let factor =
        1.0 - (1.0 / (1.0 + (-PBOT1_SCORING_SLOPE * (abs_timing - PBOT1_SCORING_OFFSET)).exp()));
    (f64::from(PBOT1_MAX_SCORE) * factor + PBOT1_MIN_SCORE).trunc() as i32
}

pub fn miss_score() -> i32 {
    PBOT1_MISS_SCORE
}

/// Standardized osu!lazer Mania hit judgements (`Perfect` = 305 MAX through `Miss`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LazerJudgement {
    Perfect,
    Great,
    Good,
    Ok,
    Meh,
    Miss,
}

impl LazerJudgement {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Perfect => "perfect",
            Self::Great => "great",
            Self::Good => "good",
            Self::Ok => "ok",
            Self::Meh => "meh",
            Self::Miss => "miss",
        }
    }

    pub fn weight(self) -> f64 {
        match self {
            Self::Perfect => 305.0,
            Self::Great => 300.0,
            Self::Good => 200.0,
            Self::Ok => 100.0,
            Self::Meh => 50.0,
            Self::Miss => 0.0,
        }
    }

    pub fn is_combo_break(self) -> bool {
        matches!(self, Self::Miss)
    }

    pub fn spawns_splash(self) -> bool {
        matches!(self, Self::Perfect | Self::Great)
    }

    pub fn health_change(self) -> f64 {
        match self {
            Self::Perfect | Self::Great => HEALTH_SICK_BONUS,
            Self::Good => HEALTH_GOOD_BONUS,
            Self::Ok => HEALTH_BAD_BONUS,
            Self::Meh => HEALTH_SHIT_BONUS,
            Self::Miss => 0.0,
        }
    }

    pub fn to_popup_judgement(self) -> Judgement {
        match self {
            Self::Perfect | Self::Great => Judgement::Sick,
            Self::Good => Judgement::Good,
            Self::Ok => Judgement::Bad,
            Self::Meh => Judgement::Shit,
            Self::Miss => Judgement::Miss,
        }
    }
}

/// Evaluates an osu!lazer Mania note hit delta (`|release_or_press_ms - target_ms|`).
pub fn judge_lazer_note(note_diff_ms: f64) -> LazerJudgement {
    let abs_timing = note_diff_ms.abs();
    if abs_timing <= LAZER_PERFECT_WINDOW_MS {
        LazerJudgement::Perfect
    } else if abs_timing <= LAZER_GREAT_WINDOW_MS {
        LazerJudgement::Great
    } else if abs_timing <= LAZER_GOOD_WINDOW_MS {
        LazerJudgement::Good
    } else if abs_timing <= LAZER_OK_WINDOW_MS {
        LazerJudgement::Ok
    } else if abs_timing <= LAZER_MEH_WINDOW_MS {
        LazerJudgement::Meh
    } else {
        LazerJudgement::Miss
    }
}

/// Evaluates an osu!lazer Mania long-note tail release delta using the 1.5x release leniency.
pub fn judge_lazer_tail(tail_diff_ms: f64) -> LazerJudgement {
    judge_lazer_note(tail_diff_ms / LAZER_TAIL_RELEASE_LENIENCE)
}

/// Tracks standardized osu!lazer Mania scoring state (1,000,000 max score).
#[derive(Debug, Clone, Default)]
pub struct LazerScoreState {
    pub perfect: u32,
    pub great: u32,
    pub good: u32,
    pub ok: u32,
    pub meh: u32,
    pub miss: u32,
    pub body_breaks: u32,
    pub total_judgements: u32,
    pub acc_base_score: f64,
    pub combo_score: f64,
    pub max_combo_score: f64,
}

impl LazerScoreState {
    pub fn reset(&mut self, total_judgements: u32) {
        *self = Self::default();
        self.configure_total_judgements(total_judgements);
    }

    pub fn configure_total_judgements(&mut self, total_judgements: u32) {
        self.total_judgements = total_judgements;
        self.max_combo_score = (1..=total_judgements)
            .map(|k| LAZER_MAX_JUDGE_WEIGHT * f64::from(k).powf(LAZER_COMBO_EXPONENT))
            .sum();
    }

    pub fn add_total_judgements(&mut self, delta: u32) {
        if delta == 0 {
            return;
        }
        let prev = self.total_judgements;
        let next = prev.saturating_add(delta);
        for k in (prev + 1)..=next {
            self.max_combo_score +=
                LAZER_MAX_JUDGE_WEIGHT * f64::from(k).powf(LAZER_COMBO_EXPONENT);
        }
        self.total_judgements = next;
    }

    pub fn judged_accuracy_count(&self) -> u32 {
        self.perfect + self.great + self.good + self.ok + self.meh + self.miss
    }

    pub fn accuracy_ratio(&self) -> f64 {
        let judged = self.judged_accuracy_count();
        if judged == 0 {
            return 1.0;
        }
        (self.acc_base_score / (LAZER_MAX_JUDGE_WEIGHT * f64::from(judged))).clamp(0.0, 1.0)
    }

    pub fn accuracy_percent(&self) -> f64 {
        self.accuracy_ratio() * 100.0
    }

    /// Applies one scored judgement (`HeadNote`, `TailNote`, or tap `Note`).
    pub fn record_judgement(&mut self, judgement: LazerJudgement, combo_after: u32) {
        match judgement {
            LazerJudgement::Perfect => self.perfect += 1,
            LazerJudgement::Great => self.great += 1,
            LazerJudgement::Good => self.good += 1,
            LazerJudgement::Ok => self.ok += 1,
            LazerJudgement::Meh => self.meh += 1,
            LazerJudgement::Miss => self.miss += 1,
        }
        self.acc_base_score += judgement.weight();
        if !judgement.is_combo_break() && combo_after > 0 {
            self.combo_score +=
                LAZER_MAX_JUDGE_WEIGHT * f64::from(combo_after).powf(LAZER_COMBO_EXPONENT);
        }
        let judged = self.judged_accuracy_count();
        if judged > self.total_judgements {
            self.add_total_judgements(judged - self.total_judgements);
        }
    }

    /// Applies a `HoldNoteBody` `ComboBreak` (resets combo without changing accuracy ratio).
    pub fn record_body_break(&mut self) {
        self.body_breaks += 1;
    }

    /// Computes standardized osu!lazer score in `[0.0, 1_000_000.0]`.
    pub fn total_score(&self) -> f64 {
        if self.total_judgements == 0 || self.max_combo_score <= 0.0 {
            return 0.0;
        }
        let acc = self.accuracy_ratio();
        let combo_progress = (self.combo_score / self.max_combo_score).clamp(0.0, 1.0);
        let max_acc = LAZER_MAX_JUDGE_WEIGHT * f64::from(self.total_judgements);
        let acc_progress = (self.acc_base_score / max_acc).clamp(0.0, 1.0);
        let raw = LAZER_COMBO_PORTION * combo_progress
            + LAZER_ACCURACY_PORTION * acc.powf(2.0 + 2.0 * acc) * acc_progress;
        raw.round().clamp(0.0, LAZER_MAX_SCORE_CAP)
    }
}
