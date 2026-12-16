use crate::animations::{AnimationController, SparrowAtlas};
use crate::mods::ModRegistry;
use crate::play::camera::hud::hud_render_layer;
use crate::play::characters::loader::CharactersResource;
use crate::play::characters::schema::{CharacterData, CharacterRole, HealthIconData};
use crate::utils::constants::{
    DEFAULT_HEALTH_ICON, HEALTH_ICON_ANGLE_HALF_LIFE, HEALTH_ICON_BOP_SCALE,
    HEALTH_ICON_LOSING_THRESHOLD, HEALTH_ICON_POSITION_OFFSET, HEALTH_ICON_SIZE,
    HEALTH_ICON_WINNING_THRESHOLD, HEALTH_MAX, PIXEL_ICON_SIZE, SCREEN_HEIGHT, SCREEN_WIDTH,
    STEPS_PER_BEAT,
};
use crate::utils::ecs::{set_atlas_index, set_sprite_flip, set_transform_full};
use bevy::image::ImageSampler;
use bevy::prelude::*;
use std::f32::consts::FRAC_PI_2;

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::play::hud::health_icon::*;

fn temp_mod_root(suffix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("heaven_icon_test_{suffix}_{nanos}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn apply_icon_char_id_prefers_direct_icon_and_clears_spawn_offsets() {
    let root = temp_mod_root("direct");
    let char_dir = root.join("gameplay/characters/custom-singer");
    fs::create_dir_all(&char_dir).expect("create char dir");
    // Write valid 1x1 PNG header/bytes (only path existence is probed by icon_png_exists)
    fs::write(char_dir.join("icon-custom-singer.png"), b"").expect("write icon");
    fs::write(
        char_dir.join("custom-singer.json"),
        r#"{"assetPath":"gameplay/characters/custom-singer/sheet","healthIcon":{"id":"bf","offsets":[0,5000]}}"#,
    )
    .expect("write json");

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<TextureAtlasLayout>();
    let asset_server = app.world().resource::<AssetServer>().clone();
    let mut layouts = app.world_mut().resource_mut::<Assets<TextureAtlasLayout>>();

    let mut mods = ModRegistry::default();
    mods.assets_dir = root.clone();

    let mut icon = HealthIcon {
        player_id: 1,
        character_id: "dad".to_string(),
        auto_update: true,
        is_pixel: false,
        is_legacy_style: true,
        should_bop: true,
        bop_every: 4,
        bop_angle_deg: 0.0,
        angle_deg: 0.0,
        base_scale: [1.0, 1.0],
        icon_offset: [0.0, 5000.0],
        flip_x: false,
        base_frame_size: [150.0, 150.0],
        current_width: 150.0,
        current_height: 150.0,
        legacy_image: None,
        legacy_layout_ready: false,
        sampler_applied: false,
        base_alpha: 1.0,
        visible: true,
        pending_swap: None,
        bop_active: false,
        bop_elapsed: 0.0,
        bop_duration: 0.0,
        bop_start_w: 0.0,
        bop_target_w: 0.0,
    };
    let mut anim = AnimationController::default();
    let mut sprite = Sprite::default();

    apply_icon_char_id(
        &mut icon,
        &mut anim,
        &mut sprite,
        "custom-singer",
        None,
        &mods,
        &asset_server,
        &mut layouts,
        None,
    );

    assert_eq!(icon.character_id, "custom-singer");
    assert_eq!(icon.icon_offset, [0.0, 0.0]);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn pending_icon_swap_preserves_old_texture_until_new_image_loads() {
    let root = temp_mod_root("pending_swap");
    for id in ["old-singer", "new-singer"] {
        let dir = root.join(format!("gameplay/characters/{id}"));
        fs::create_dir_all(&dir).expect("create char dir");
        fs::write(dir.join(format!("icon-{id}.png")), b"").expect("write icon");
    }

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<TextureAtlasLayout>();
    let asset_server = app.world().resource::<AssetServer>().clone();
    let old_handle = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::default());

    let mut mods = ModRegistry::default();
    mods.assets_dir = root.clone();

    let mut icon = HealthIcon {
        player_id: 1,
        character_id: "old-singer".to_string(),
        auto_update: true,
        is_pixel: false,
        is_legacy_style: true,
        should_bop: true,
        bop_every: 4,
        bop_angle_deg: 0.0,
        angle_deg: 0.0,
        base_scale: [1.0, 1.0],
        icon_offset: [0.0, 0.0],
        flip_x: false,
        base_frame_size: [150.0, 150.0],
        current_width: 150.0,
        current_height: 150.0,
        legacy_image: Some(old_handle.clone()),
        legacy_layout_ready: true,
        sampler_applied: false,
        base_alpha: 1.0,
        visible: true,
        pending_swap: None,
        bop_active: false,
        bop_elapsed: 0.0,
        bop_duration: 0.0,
        bop_start_w: 0.0,
        bop_target_w: 0.0,
    };
    let mut anim = AnimationController::default();
    let mut sprite = Sprite::from_image(old_handle.clone());

    app.world_mut()
        .resource_scope(|world, mut images: Mut<Assets<Image>>| {
            let mut layouts = world.resource_mut::<Assets<TextureAtlasLayout>>();
            apply_icon_char_id(
                &mut icon,
                &mut anim,
                &mut sprite,
                "new-singer",
                None,
                &mods,
                &asset_server,
                &mut layouts,
                Some(&mut images),
            );
        });

    assert_eq!(icon.character_id, "old-singer");
    assert_eq!(sprite.image, old_handle);
    let target_handle = icon
        .pending_swap
        .as_ref()
        .expect("pending swap queued")
        .texture
        .clone();

    app.world_mut()
        .resource_mut::<Assets<Image>>()
        .insert(&target_handle, Image::default())
        .expect("insert loaded image");

    app.world_mut()
        .resource_scope(|world, mut images: Mut<Assets<Image>>| {
            let mut layouts = world.resource_mut::<Assets<TextureAtlasLayout>>();
            if let Some(swap) = icon
                .pending_swap
                .take()
                .filter(|p| images.contains(&p.texture))
            {
                commit_icon_swap(
                    &mut icon,
                    &mut anim,
                    &mut sprite,
                    swap,
                    Some(&mut images),
                    &mut layouts,
                );
            }
        });

    assert_eq!(icon.character_id, "new-singer");
    assert!(icon.pending_swap.is_none());
    assert_eq!(sprite.image, target_handle);

    let _ = fs::remove_dir_all(&root);
}
