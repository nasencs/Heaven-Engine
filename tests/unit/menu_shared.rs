use crate::ui::menu_shared::*;

#[test]
fn trim_process_heap_is_safe_and_handles_repeated_calls() {
    let big = vec![42_u8; 4 * 1024 * 1024];
    assert_eq!(big.len(), 4 * 1024 * 1024);
    drop(big);
    let first = trim_process_heap();
    let second = trim_process_heap();
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    let _ = (first, second);
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    assert!(!first && !second);
}

#[test]
fn left_play_scene_only_fires_on_the_play_exit_frame() {
    use ActiveScene::{MainMenu, Play, Title};
    assert!(left_play_scene(Some(Play), MainMenu));
    assert!(left_play_scene(Some(Play), Title));
    assert!(!left_play_scene(None, MainMenu));
    assert!(!left_play_scene(Some(Play), Play));
    assert!(!left_play_scene(Some(MainMenu), Play));
    assert!(!left_play_scene(Some(MainMenu), MainMenu));
}

#[test]
fn glyph_atlases_are_dropped_and_text_relaid_out_when_leaving_play() {
    use bevy::prelude::*;
    use bevy::text::{FontAtlas, FontAtlasKey, FontAtlasSet, FontHinting, FontSmoothing};

    let mut world = World::new();
    world.insert_resource(AppScene {
        current: ActiveScene::Play,
        ..AppScene::default()
    });
    let mut images = Assets::<Image>::default();
    let mut atlases = FontAtlasSet::default();
    let key = FontAtlasKey {
        id: 0,
        index: 0,
        font_size_bits: 24.0_f32.to_bits(),
        variations_hash: 0,
        hinting: FontHinting::default(),
        font_smoothing: FontSmoothing::default(),
    };
    atlases.insert(
        key,
        vec![FontAtlas::new(
            &mut images,
            UVec2::splat(64),
            FontSmoothing::default(),
        )],
    );
    world.insert_resource(atlases);
    let text = world.spawn(TextLayout::default()).id();
    let system = world.register_system(clear_glyph_atlases_on_play_exit);

    // Frames inside PlayState keep the atlases.
    world.run_system(system).expect("system runs");
    world.run_system(system).expect("system runs");
    assert_eq!(world.resource::<FontAtlasSet>().len(), 1);

    world.clear_trackers();
    let before = world
        .entity(text)
        .get_ref::<TextLayout>()
        .expect("layout")
        .last_changed();
    world.resource_mut::<AppScene>().current = ActiveScene::MainMenu;
    world.increment_change_tick();
    world.run_system(system).expect("system runs");
    assert!(
        world.resource::<FontAtlasSet>().is_empty(),
        "atlases must be dropped when leaving PlayState"
    );
    let after = world
        .entity(text)
        .get_ref::<TextLayout>()
        .expect("layout")
        .last_changed();
    assert_ne!(before, after, "text must be laid out again");

    // Later menu frames do not clear again.
    world.resource_mut::<FontAtlasSet>().insert(key, Vec::new());
    world.run_system(system).expect("system runs");
    assert_eq!(world.resource::<FontAtlasSet>().len(), 1);
}
