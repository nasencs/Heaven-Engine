//! Freeplay screen split into a shared data model ([`model`]) and two interchangeable views:
//! - [`vslice`] (default): V-Slice `preview/public-playtest` Freeplay sub-screen.
//! - [`genesis`]: Genesis Engine-style Freeplay screen.
//!
//! The player picks one with the `freeplayMenu` preference; a mod (`freeplay_view` in `mod.toml`)
//! or a script (`set_freeplay_view`) can require one.

pub(crate) mod genesis;
pub(crate) mod inst_select;
pub(crate) mod model;
pub(crate) mod pico_card;
pub(crate) mod rank_anim;
pub(crate) mod transition;
pub(crate) mod vslice;

use bevy::prelude::*;

pub(crate) use model::{FreeplayModel, FreeplayReturnParams, FreeplayViewMode};

/// Registers both Freeplay views and their shared model.
pub struct FreeplayPlugin;

impl Plugin for FreeplayPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FreeplayModel>()
            .init_resource::<vslice::VSliceFreeplayView>()
            .init_resource::<transition::FreeplayTransitionClock>()
            .init_resource::<pico_card::PicoCard>()
            .add_plugins(genesis::GenesisFreeplayPlugin)
            .add_systems(
                Update,
                model::resolve_freeplay_view_system
                    .run_if(resource_exists::<crate::mods::ModRegistry>)
                    .before(crate::ui::main_menu::tick_main_menu_system),
            )
            .add_systems(
                Update,
                (
                    transition::restore_vslice_movers,
                    model::poll_freeplay_ratings_system,
                    vslice::draw_vslice_freeplay_system,
                    vslice::animate_vslice_capsules,
                    vslice::animate_vslice_titles,
                    vslice::animate_vslice_capsule_icons,
                    vslice::animate_vslice_album,
                    vslice::animate_vslice_difficulty,
                    vslice::animate_vslice_rank,
                    vslice::animate_vslice_stars,
                    vslice::animate_vslice_letters,
                    vslice::sync_vslice_transition,
                    pico_card::animate_pico_card,
                    transition::apply_vslice_movers,
                    inst_select::draw_instrumental_select,
                )
                    .chain()
                    .after(crate::ui::main_menu::tick_main_menu_system),
            )
            // The DJ's atlas pieces: a `Transform` alone would lose their rotation and skew.
            .add_systems(
                PostUpdate,
                crate::play::characters::spawn::apply_composite_affine_transforms
                    .after(bevy::transform::TransformSystems::Propagate)
                    .run_if(|scene: Res<crate::ui::AppScene>| {
                        scene.current == crate::ui::ActiveScene::MainMenu
                    }),
            );
    }
}
