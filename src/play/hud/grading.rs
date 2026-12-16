//! Script-defined grades (`set_grades`) and clear types (`set_clear_types`).
//!
//! Both are ordered rule lists: the first rule that matches names the result. They are
//! evaluated from judgement counts, so they work with V-Slice's four tiers and with any
//! `set_judgements` tiers.

use std::collections::BTreeMap;

/// One `set_clear_types` rule. A rule with no condition always matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClearRule {
    pub name: String,
    /// Matches only when every hit is in one of these judgements, with no misses or combo
    /// breaks (for example `["marvelous"]` for a full-marvelous combo).
    pub only: Vec<String>,
    /// Matches when there were at most this many combo breaks.
    pub max_breaks: Option<u32>,
}

/// One `set_grades` rule. A rule with no condition always matches.
#[derive(Debug, Clone, PartialEq)]
pub struct GradeRule {
    pub name: String,
    /// Minimum accuracy in percent (`0.0..=100.0`).
    pub min_accuracy: Option<f64>,
    /// Matches only with this clear type (for example `SS` only on `MFC`).
    pub clear: Option<String>,
}

/// What the rules are evaluated against.
#[derive(Debug, Clone, Copy)]
pub struct GradeInput<'a> {
    /// Hits per judgement name, including `miss` (see `PlayState::judgement_count_map`).
    pub counts: &'a BTreeMap<String, u32>,
    /// The judgement names in play: the `set_judgements` tiers, or V-Slice's four, plus `miss`.
    pub judgements: &'a [String],
    pub combo_breaks: u32,
    pub accuracy: f64,
}

impl GradeInput<'_> {
    fn judged(&self) -> bool {
        self.judgements
            .iter()
            .any(|name| self.counts.get(name).copied().unwrap_or(0) > 0)
    }
}

/// The clear type, or `none_label` before the first judged note.
pub fn clear_type<'a>(
    rules: &'a [ClearRule],
    none_label: &'a str,
    input: GradeInput<'_>,
) -> &'a str {
    if !input.judged() {
        return none_label;
    }
    rules
        .iter()
        .find(|rule| clear_rule_matches(rule, input))
        .map_or(none_label, |rule| rule.name.as_str())
}

fn clear_rule_matches(rule: &ClearRule, input: GradeInput<'_>) -> bool {
    if !rule.only.is_empty() {
        if input.combo_breaks > 0 {
            return false;
        }
        let outside = input.judgements.iter().any(|name| {
            !rule
                .only
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(name))
                && input.counts.get(name).copied().unwrap_or(0) > 0
        });
        if outside {
            return false;
        }
    }
    rule.max_breaks.is_none_or(|max| input.combo_breaks <= max)
}

/// The grade, or `none_label` before the first judged note.
pub fn grade<'a>(
    rules: &'a [GradeRule],
    none_label: &'a str,
    clear: &str,
    input: GradeInput<'_>,
) -> &'a str {
    if !input.judged() {
        return none_label;
    }
    rules
        .iter()
        .find(|rule| {
            rule.min_accuracy.is_none_or(|min| input.accuracy >= min)
                && rule
                    .clear
                    .as_deref()
                    .is_none_or(|c| c.eq_ignore_ascii_case(clear))
        })
        .map_or(none_label, |rule| rule.name.as_str())
}
