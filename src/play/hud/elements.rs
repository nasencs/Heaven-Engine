//! Per-element visibility of the gameplay HUD, on top of the whole-HUD fade.
//!
//! Mirrors the separate `visible` flags V-Slice keeps on `healthBar`, `healthBarBG`,
//! `scoreText`, `iconP1`, `iconP2` and the combo popups, so scripts can hide one element
//! (for a custom health bar, for instance) without fading the strumlines.

use serde::Serialize;

use crate::play::types::LinearTween;
use crate::utils::easing::EaseKind;

/// One individually hideable HUD element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudElement {
    HealthBar,
    HealthBarBg,
    ScoreText,
    IconPlayer,
    IconOpponent,
    Popups,
}

impl HudElement {
    /// Every element, in a stable order.
    pub const ALL: [Self; 6] = [
        Self::HealthBar,
        Self::HealthBarBg,
        Self::ScoreText,
        Self::IconPlayer,
        Self::IconOpponent,
        Self::Popups,
    ];

    /// Parses a script-facing element name: the V-Slice field name (`healthBar`,
    /// `healthBarBG`, `scoreText`, `iconP1`, `iconP2`, `comboPopUps`) or its snake_case form.
    /// Case, `_`, `-` and spaces are ignored.
    pub fn parse(name: &str) -> Option<Self> {
        let key: String = name
            .chars()
            .filter(|c| !matches!(c, '_' | '-' | ' '))
            .map(|c| c.to_ascii_lowercase())
            .collect();
        match key.as_str() {
            "healthbar" | "bar" => Some(Self::HealthBar),
            "healthbarbg" | "barbg" => Some(Self::HealthBarBg),
            "scoretext" | "score" => Some(Self::ScoreText),
            "iconp1" | "playericon" | "iconplayer" | "bficon" => Some(Self::IconPlayer),
            "iconp2" | "opponenticon" | "iconopponent" | "dadicon" => Some(Self::IconOpponent),
            "combopopups" | "popups" | "popup" | "combo" => Some(Self::Popups),
            _ => None,
        }
    }

    /// Canonical snake_case name.
    pub fn key(self) -> &'static str {
        match self {
            Self::HealthBar => "health_bar",
            Self::HealthBarBg => "health_bar_bg",
            Self::ScoreText => "score_text",
            Self::IconPlayer => "icon_p1",
            Self::IconOpponent => "icon_p2",
            Self::Popups => "popups",
        }
    }
}

/// Whether a health icon with `player_id` (0 = player, 1 = opponent) matches a script `side`
/// name (`p1`/`bf`/`player`/`0`, `p2`/`dad`/`opponent`/`1`, `both`/`all`).
pub fn icon_side_matches(player_id: u8, side: &str) -> bool {
    match side.trim().to_ascii_lowercase().as_str() {
        "p1" | "bf" | "boyfriend" | "player" | "0" => player_id == 0,
        "p2" | "dad" | "opponent" | "1" => player_id == 1,
        "both" | "all" => true,
        _ => false,
    }
}

/// Visibility of each HUD element. Survives retries (V-Slice keeps these flags on the
/// sprites across `needsReset`) and resets when a new song loads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct HudElementVisibility {
    pub health_bar: bool,
    pub health_bar_bg: bool,
    pub score_text: bool,
    pub icon_p1: bool,
    pub icon_p2: bool,
}

impl Default for HudElementVisibility {
    fn default() -> Self {
        Self {
            health_bar: true,
            health_bar_bg: true,
            score_text: true,
            icon_p1: true,
            icon_p2: true,
        }
    }
}

impl HudElementVisibility {
    /// Visibility of `element`; popups are tracked by `PlayState::popups_visible` instead.
    pub fn get(&self, element: HudElement) -> Option<bool> {
        match element {
            HudElement::HealthBar => Some(self.health_bar),
            HudElement::HealthBarBg => Some(self.health_bar_bg),
            HudElement::ScoreText => Some(self.score_text),
            HudElement::IconPlayer => Some(self.icon_p1),
            HudElement::IconOpponent => Some(self.icon_p2),
            HudElement::Popups => None,
        }
    }

    /// Sets `element`; returns `false` for elements tracked elsewhere (popups).
    pub fn set(&mut self, element: HudElement, visible: bool) -> bool {
        let slot = match element {
            HudElement::HealthBar => &mut self.health_bar,
            HudElement::HealthBarBg => &mut self.health_bar_bg,
            HudElement::ScoreText => &mut self.score_text,
            HudElement::IconPlayer => &mut self.icon_p1,
            HudElement::IconOpponent => &mut self.icon_p2,
            HudElement::Popups => return false,
        };
        *slot = visible;
        true
    }
}

/// Script opacity of each HUD element except the popups (`set_hud_element_alpha`), multiplied
/// with the whole-HUD fade. Like [`HudElementVisibility`] it survives retries and resets when a
/// new song loads.
#[derive(Debug, Clone, Copy, Default)]
pub struct HudElementAlpha {
    /// Opacity, 0..1, in [`HudElement::ALL`] order; `None` means 1.
    alpha: [Option<f32>; 5],
    tweens: [Option<LinearTween>; 5],
}

impl HudElementAlpha {
    fn slot(element: HudElement) -> Option<usize> {
        HudElement::ALL[..5].iter().position(|e| *e == element)
    }

    /// Current opacity of `element`; `None` for the popups.
    pub fn get(&self, element: HudElement) -> Option<f32> {
        Self::slot(element).map(|i| self.alpha[i].unwrap_or(1.0))
    }

    /// Fades `element` to `alpha` over `duration_s` with `ease` (at once when `duration_s` is 0).
    /// Returns `false` for the popups or a non-finite value.
    pub fn set(
        &mut self,
        element: HudElement,
        alpha: f32,
        duration_s: f64,
        ease: EaseKind,
    ) -> bool {
        let Some(i) = Self::slot(element) else {
            return false;
        };
        if !alpha.is_finite() || !duration_s.is_finite() {
            return false;
        }
        let target = alpha.clamp(0.0, 1.0);
        let current = self.alpha[i].unwrap_or(1.0);
        if duration_s <= 0.0 || (current - target).abs() <= f32::EPSILON {
            self.alpha[i] = Some(target);
            self.tweens[i] = None;
        } else {
            self.tweens[i] = Some(LinearTween::eased(
                f64::from(current),
                f64::from(target),
                duration_s,
                ease,
            ));
        }
        true
    }

    /// Advances running fades by `elapsed_s` seconds.
    pub fn update(&mut self, elapsed_s: f64) {
        for (alpha, slot) in self.alpha.iter_mut().zip(&mut self.tweens) {
            if let Some(tween) = slot {
                tween.elapsed_s += elapsed_s;
                *alpha = Some(tween.value().clamp(0.0, 1.0) as f32);
                if tween.finished() {
                    *slot = None;
                }
            }
        }
    }

    /// Opacity of every element in [`HudElement::ALL`] order (popups excluded), for snapshots.
    pub fn values(&self) -> [f32; 5] {
        self.alpha.map(|a| a.unwrap_or(1.0))
    }
}
