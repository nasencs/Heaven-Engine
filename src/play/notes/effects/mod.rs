pub(crate) mod blend_alpha;
pub mod effect_pools;
// Historical file layout (`effects/effects.rs`); renaming is deferred to the module split.
#[allow(clippy::module_inception)]
pub mod effects;

pub use effect_pools::spawn_effect_pools;
pub use effects::{HoldCoverVisual, NoteSplashVisual, sync_note_effects};
