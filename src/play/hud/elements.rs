//! Per-element visibility of the gameplay HUD, on top of the whole-HUD fade.
//!
//! Mirrors the separate `visible` flags V-Slice keeps on `healthBar`, `healthBarBG`,
//! `scoreText`, `iconP1`, `iconP2` and the combo popups, so scripts can hide one element
//! (for a custom health bar, for instance) without fading the strumlines.

use serde::Serialize;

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
