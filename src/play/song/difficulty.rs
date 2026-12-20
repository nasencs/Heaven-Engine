//! The fixed set of difficulties the engine plays.
//!
//! Charts, scripts and the command line can only use these ids. A mod that wants a difficulty
//! of its own gives one of them another look with its image (`set_story_diff_image`), it does
//! not add an id.

use std::cmp::Ordering;

use crate::utils::constants::DEFAULT_VARIATION;

/// Every difficulty the engine plays, easiest first.
pub const DIFFICULTIES: [&str; 5] = ["easy", "normal", "hard", "erect", "nightmare"];

/// Splits a lowercase key into its character-variation prefix (`""` for none) and base id:
/// `pico-hard` is the `hard` difficulty of the `pico` variation.
fn split_variation(key: &str) -> (&str, &str) {
    match key.rsplit_once('-') {
        Some((variation, base)) if !variation.is_empty() => (variation, base),
        _ => ("", key),
    }
}

/// Lowercase id of `key` when it names one of [`DIFFICULTIES`], optionally after a character
/// variation prefix (`pico-hard`, `bf-easy`); `None` for any other name.
pub fn canonical_difficulty(key: &str) -> Option<String> {
    let lower = key.trim().to_ascii_lowercase();
    let (_, base) = split_variation(&lower);
    if DIFFICULTIES.contains(&base) {
        Some(lower)
    } else {
        None
    }
}

/// The difficulty of a canonical id without its character variation: `pico-hard` → `hard`.
pub fn base_difficulty(key: &str) -> &str {
    split_variation(key).1
}

/// Character variation implied by a canonical difficulty id when the caller gives none:
/// `pico-hard` → `pico`, `bf-easy` → `bf`; `erect` and `nightmare` belong to the `erect`
/// variation. Plain `easy` / `normal` / `hard` imply no variation (`None`).
pub fn implied_variation(key: &str) -> Option<String> {
    let lower = key.trim().to_ascii_lowercase();
    let (variation, base) = split_variation(&lower);
    if !variation.is_empty() {
        return Some(variation.to_string());
    }
    matches!(base, "erect" | "nightmare").then(|| "erect".to_string())
}

/// Chart variation to use for `difficulty`: the explicit non-default `variation`, or the one
/// implied by the difficulty (see [`implied_variation`]); `default` when neither says anything.
pub fn resolve_variation(difficulty: &str, variation: &str) -> String {
    let explicit = variation.trim();
    if !explicit.is_empty() && !explicit.eq_ignore_ascii_case(DEFAULT_VARIATION) {
        return explicit.to_string();
    }
    implied_variation(difficulty).unwrap_or_else(|| DEFAULT_VARIATION.to_string())
}

/// Error text for a difficulty outside [`DIFFICULTIES`].
pub fn unsupported_difficulty_message(key: &str) -> String {
    format!(
        "difficulty '{key}' is not supported: use {} (optionally after a character variation, \
         like pico-hard)",
        DIFFICULTIES.join(", ")
    )
}

/// Order for lowercase canonical keys: plain difficulties first, then each variation; easiest
/// first within each group.
pub fn compare_difficulties(a: &str, b: &str) -> Ordering {
    let rank = |key: &str| {
        let (variation, base) = split_variation(key);
        let index = DIFFICULTIES
            .iter()
            .position(|d| *d == base)
            .unwrap_or(DIFFICULTIES.len());
        (variation.to_string(), index)
    };
    rank(a).cmp(&rank(b))
}
