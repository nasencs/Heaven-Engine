use crate::mods::ModRegistry;
use crate::play::camera::hud::{hud_render_layer, overlay_render_layer};
use crate::play::plugin::script_commands::TextsQuery;
use crate::play::stage::sync::DynamicScriptText;
use crate::scripting::ScriptCommand;
use crate::utils::constants::FONT_VCR_OSD_MONO;
use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::text::FontSource;
use std::collections::HashMap;

use crate::play::camera::hud::OVERLAY_RENDER_LAYER;
use crate::play::plugin::script_commands::text::*;
use bevy::camera::visibility::RenderLayers;

#[test]
fn same_batch_overlay_and_style_apply_to_newly_spawned_text() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Font>();
    let cmds = vec![
        ScriptCommand::SpawnText {
            id: "skipText".to_string(),
            text: "Skip [ Z ]".to_string(),
            pos: [936.0, 618.0],
            z: 950.0,
            size: 40.0,
            color: [1.0, 1.0, 1.0, 0.0],
            font: Some("vcr.ttf".to_string()),
            align: "top_left".to_string(),
            hud: true,
        },
        ScriptCommand::SetPropOverlay {
            id: "skipText".to_string(),
            overlay: true,
        },
        ScriptCommand::SetTextStyle {
            id: "skipText".to_string(),
            size: Some(40.0),
            color: Some([1.0, 1.0, 1.0, 1.0]),
            align: Some("top_left".to_string()),
        },
    ];

    app.world_mut().insert_resource(ModRegistry::default());
    let asset_server = app.world().resource::<AssetServer>().clone();
    app.add_systems(
        Update,
        move |mut commands: Commands, mut texts: TextsQuery, mods: Res<ModRegistry>| {
            let mut pending = HashMap::new();
            for cmd in &cmds {
                handle_text_cmd(
                    cmd,
                    &mut commands,
                    &asset_server,
                    &mods,
                    &mut texts,
                    &mut pending,
                );
            }
        },
    );
    app.update();

    let mut q = app.world_mut().query::<(
        &DynamicScriptText,
        &Text2d,
        &TextColor,
        &bevy::sprite::Text2dShadow,
        &RenderLayers,
    )>();
    let results: Vec<_> = q.iter(app.world()).collect();
    assert_eq!(results.len(), 1);
    let (txt, t2d, tc, shadow, layers) = results[0];
    assert_eq!(txt.id, "skipText");
    assert!(txt.overlay);
    assert_eq!(**t2d, "Skip [ Z ]");
    assert!((tc.0.alpha() - 1.0).abs() < 1e-5);
    assert!((shadow.color.alpha() - 1.0).abs() < 1e-5);
    assert_eq!(*layers, RenderLayers::layer(OVERLAY_RENDER_LAYER));
}

#[test]
fn same_batch_set_prop_alpha_applies_to_newly_spawned_text() {
    use crate::play::plugin::script_commands::{PropsQuery, ScriptSparrowData, handle_prop_cmd};
    use crate::scripting::api::TweenProp;

    // `spawn_hud_text(...)` then `set_prop(id, "alpha", 0.0)` in one hook: the skip prompts of
    // the eggnog and Pico-doppelganger cutscenes must start hidden.
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Font>()
        .init_asset::<Image>()
        .init_asset::<TextureAtlasLayout>();
    let cmds = vec![
        ScriptCommand::SpawnText {
            id: "skipText".to_string(),
            text: "Skip [Enter]".to_string(),
            pos: [1248.0, 696.0],
            z: 90.0,
            size: 28.0,
            color: [1.0, 1.0, 1.0, 1.0],
            font: None,
            align: "br".to_string(),
            hud: true,
        },
        ScriptCommand::SetPropNumber {
            id: "skipText".to_string(),
            prop: TweenProp::Alpha,
            value: 0.0,
        },
    ];

    app.world_mut().insert_resource(ModRegistry::default());
    let asset_server = app.world().resource::<AssetServer>().clone();
    app.add_systems(
        Update,
        move |mut commands: Commands,
              mut texts: TextsQuery,
              mut props: PropsQuery,
              sparrows: Query<&ScriptSparrowData>,
              mut layouts: ResMut<Assets<TextureAtlasLayout>>,
              mut images: ResMut<Assets<Image>>,
              mods: Res<ModRegistry>| {
            let mut pending_texts = HashMap::new();
            let mut pending_spawned = HashMap::new();
            let mut prop_index = None;
            for cmd in &cmds {
                if matches!(cmd, ScriptCommand::SpawnText { .. }) {
                    handle_text_cmd(
                        cmd,
                        &mut commands,
                        &asset_server,
                        &mods,
                        &mut texts,
                        &mut pending_texts,
                    );
                } else {
                    handle_prop_cmd(
                        cmd,
                        &mut commands,
                        &asset_server,
                        &mut layouts,
                        &mut images,
                        &mods,
                        None,
                        &mut props,
                        &sparrows,
                        &mut texts,
                        &mut prop_index,
                        &mut pending_spawned,
                        &pending_texts,
                    );
                }
            }
        },
    );
    app.update();

    let mut q = app
        .world_mut()
        .query::<(&DynamicScriptText, &TextColor, &bevy::sprite::Text2dShadow)>();
    let results: Vec<_> = q.iter(app.world()).collect();
    assert_eq!(results.len(), 1);
    let (txt, tc, shadow) = results[0];
    assert_eq!(txt.id, "skipText");
    assert!(tc.0.alpha().abs() < 1e-5, "text alpha {}", tc.0.alpha());
    assert!(shadow.color.alpha().abs() < 1e-5);
}
