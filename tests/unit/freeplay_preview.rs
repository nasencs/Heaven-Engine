use std::path::Path;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;

use crate::core::audio::LoopingAudio;
use crate::core::audio::backend::{AudioSource, Decodable, Source};
use crate::mods::ModRegistry;
use crate::play::song::resolve_preview_range;
use crate::ui::freeplay::{FreeplayModel, FreeplayViewMode};
use crate::ui::freeplay_preview::{
    FREEPLAY_RANDOM_BPM, FREEPLAY_RANDOM_MUSIC_PATH, FreeplayPreviewState, PREVIEW_VOLUME,
    PreviewRequest, step_preview_loop_fade, tick_freeplay_preview_system,
};
use crate::ui::main_menu::{FreeplaySongEntry, MainMenuState, MainMenuSubScreen};
use crate::ui::menu_shared::{ActiveScene, AppScene, MENU_BPM, MenuSharedState};
use crate::utils::conductor::SongTimeChange;

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn preview_range_defaults_and_valid_fractions() {
    assert_eq!(resolve_preview_range(None, None, 100_000.0), (0.0, 0.2));
    assert_eq!(
        resolve_preview_range(Some(0.25), Some(0.6), 100_000.0),
        (0.25, 0.6)
    );
}

#[test]
fn preview_range_converts_legacy_milliseconds() {
    let (s, e) = resolve_preview_range(Some(15_000.0), Some(45_000.0), 100_000.0);
    assert!(approx(s, 0.15) && approx(e, 0.45), "got ({s}, {e})");
}

#[test]
fn preview_range_applies_vslice_fallback_rules() {
    // start >= end resets both
    assert_eq!(
        resolve_preview_range(Some(0.5), Some(0.3), 100_000.0),
        (0.0, 0.2)
    );
    assert_eq!(
        resolve_preview_range(Some(0.4), Some(0.4), 100_000.0),
        (0.0, 0.2)
    );
    // start > 1 after ms conversion (or with unknown duration) resets start to 0.0
    assert_eq!(resolve_preview_range(Some(2.0), Some(0.5), 0.0), (0.0, 0.2));
    // end > 1 after ms conversion with valid start resets end to 0.2
    let (s, e) = resolve_preview_range(Some(0.1), Some(150_000.0), 100_000.0);
    assert!(approx(s, 0.1) && approx(e, 0.2), "got ({s}, {e})");
    // start = 0.5, end > 1 -> end becomes 0.2 which is <= start, so both fall back to (0.0, 0.2)
    assert_eq!(
        resolve_preview_range(Some(0.5), Some(150_000.0), 100_000.0),
        (0.0, 0.2)
    );
    // non-finite and negative values
    assert_eq!(
        resolve_preview_range(Some(f64::NAN), Some(f64::INFINITY), 100_000.0),
        (0.0, 0.2)
    );
    assert_eq!(
        resolve_preview_range(Some(-0.3), Some(0.4), 100_000.0),
        (0.0, 0.4)
    );
}

#[test]
fn preview_loop_fade_cycle_fades_out_and_back_in() {
    let mut elapsed = 0.0;
    let mut fading_out = false;
    let clip_len = 10.0;

    // Early in the clip: no fade change.
    assert_eq!(
        step_preview_loop_fade(clip_len, &mut elapsed, &mut fading_out, 5.0, PREVIEW_VOLUME),
        None
    );
    assert!(!fading_out);

    // Entering final 2 seconds: trigger fade-out to 0.
    assert_eq!(
        step_preview_loop_fade(clip_len, &mut elapsed, &mut fading_out, 3.5, PREVIEW_VOLUME),
        Some(0.0)
    );
    assert!(fading_out);

    // Staying in final 2 seconds: does not re-trigger.
    assert_eq!(
        step_preview_loop_fade(clip_len, &mut elapsed, &mut fading_out, 0.5, PREVIEW_VOLUME),
        None
    );

    // Wrapping past clip_len: trigger fade-in back to PREVIEW_VOLUME.
    assert_eq!(
        step_preview_loop_fade(clip_len, &mut elapsed, &mut fading_out, 1.5, PREVIEW_VOLUME),
        Some(PREVIEW_VOLUME)
    );
    assert!(!fading_out);
    assert!(approx(elapsed, 0.5));
}

#[test]
fn short_preview_clip_skips_fade_out() {
    let mut elapsed = 0.0;
    let mut fading_out = false;
    assert_eq!(
        step_preview_loop_fade(3.0, &mut elapsed, &mut fading_out, 2.5, PREVIEW_VOLUME),
        None
    );
    assert!(!fading_out);
}

#[test]
fn random_music_asset_exists_and_range_loops() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mods = ModRegistry::discover(manifest_dir.join("assets"), manifest_dir.join("no-mods"));
    let path = mods
        .resolve_file(FREEPLAY_RANDOM_MUSIC_PATH)
        .expect("freeplay-random.ogg must exist in base assets");
    let bytes = std::fs::read(&path).expect("read freeplay-random.ogg");
    let src = AudioSource {
        bytes: bytes.into(),
    };
    let dur_ms = LoopingAudio::source_duration_ms(&src).expect("duration reported for ogg");
    assert!(dur_ms > 1000.0, "expected real duration, got {dur_ms} ms");

    let ranged =
        LoopingAudio::from_audio_source_range(src, 0.1, 0.15).expect("build ranged looping audio");
    let mut dec = ranged.decoder();
    // Should wrap cleanly without returning None even after consuming samples and seeking past the slice.
    for _ in 0..1024 {
        assert!(dec.next().is_some());
    }
    assert!(dec.try_seek(Duration::from_secs(60)).is_ok());
    assert!(dec.next().is_some());
}

#[test]
fn menu_conductor_follows_preview_bpm_and_time_changes() {
    let mut shared = MenuSharedState::default();
    assert!(approx(shared.conductor.bpm(), MENU_BPM));

    shared.set_menu_bpm(FREEPLAY_RANDOM_BPM);
    assert!(approx(shared.conductor.bpm(), FREEPLAY_RANDOM_BPM));

    shared.elapsed_s = 12.0;
    shared.set_menu_time_changes(vec![
        SongTimeChange::new(0.0, 120.0),
        SongTimeChange::new(10_000.0, 180.0),
    ]);
    assert!(approx(shared.conductor.bpm(), 180.0));
}

/// Freeplay open on `view_mode`, with a song selected, and no music playing.
fn preview_app(view_mode: FreeplayViewMode) -> App {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mods = ModRegistry::discover(manifest_dir.join("assets"), manifest_dir.join("no-mods"));
    let mut model = FreeplayModel::default();
    model.view_mode = view_mode;
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<LoopingAudio>()
        .init_asset::<AudioSource>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            16,
        )))
        .insert_resource(mods)
        .insert_resource(AppScene {
            current: ActiveScene::MainMenu,
            ..Default::default()
        })
        .insert_resource(MainMenuState {
            sub_screen: MainMenuSubScreen::FreeplaySelect,
            songs: vec![FreeplaySongEntry {
                id: "bopeebo".to_string(),
                name: "Bopeebo".to_string(),
                difficulties: vec!["normal".to_string()],
                variation: "default".to_string(),
                color: String::new(),
                week_label: Default::default(),
                charts: Vec::new(),
                level_id: None,
            }],
            ..Default::default()
        })
        .insert_resource(model)
        .init_resource::<MenuSharedState>()
        .init_resource::<FreeplayPreviewState>()
        .add_systems(Update, tick_freeplay_preview_system);
    app
}

#[test]
fn the_vslice_view_previews_only_what_it_asks_for() {
    let song = |app: &App| {
        app.world()
            .resource::<FreeplayPreviewState>()
            .desired
            .clone()
    };
    // While a new rank plays, the view asks for nothing: no song may start under it.
    let mut app = preview_app(FreeplayViewMode::VSlice);
    app.update();
    assert_eq!(song(&app), PreviewRequest::None);
    // The Genesis view leaves the choice to the selected song.
    let mut app = preview_app(FreeplayViewMode::Genesis);
    app.update();
    assert!(matches!(song(&app), PreviewRequest::Song { .. }));
}

#[test]
fn leaving_freeplay_always_brings_the_menu_music_back() {
    // Freeplay opened after a song: silent, and closed before any preview started.
    let mut app = preview_app(FreeplayViewMode::VSlice);
    app.update();
    assert!(
        app.world()
            .resource::<MenuSharedState>()
            .music_entity
            .is_none()
    );
    app.world_mut().resource_mut::<MainMenuState>().sub_screen = MainMenuSubScreen::Root;
    app.update();
    let shared = app.world().resource::<MenuSharedState>();
    assert!(shared.music_entity.is_some());
    assert!(shared.current_track.contains("freaky-menu"));
}
