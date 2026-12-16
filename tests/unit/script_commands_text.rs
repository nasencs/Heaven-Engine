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
