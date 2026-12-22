//! Genesis Engine-style Freeplay view wrapper. Delegates rendering to [`crate::ui::freeplay_menu`]
//! when a mod requests `freeplay_view = "genesis"`.

use bevy::prelude::*;

pub(crate) struct GenesisFreeplayPlugin;

impl Plugin for GenesisFreeplayPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(crate::ui::freeplay_menu::FreeplayMenuPlugin);
    }
}
