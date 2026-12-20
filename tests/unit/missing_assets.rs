//! Missing game files: the session list, owners, the error panel text and keys, the
//! missing-files crash report, and the chart loader reporting what it could not read.

use std::fs;
use std::path::Path;

use bevy::asset::io::AssetReaderError;
use bevy::asset::{AssetLoadError, AssetPath, UntypedAssetId, UntypedAssetLoadFailedEvent};
use bevy::prelude::*;

use crate::core::missing_assets::{
    MissingAssets, MissingAssetsPlugin, UNRESOLVED_OWNER, asset_owner, display_path_in,
    format_missing_banner, format_missing_log, missing_base_dirs, report_missing,
    report_unresolved,
};
use crate::crash_handler::MissingFileLine;
use crate::crash_handler::report::format_missing_files_report;
use crate::mods::ModRegistry;
use crate::play::song::load_song_chart_in;
use crate::ui::script_errors::{
    ScriptErrorOverlay, error_panel_text, step_missing_assets_view, update_script_error_overlay,
};

#[test]
fn owners_come_from_the_asset_source() {
    assert_eq!(asset_owner("ui/title/logo.png"), "base");
    assert_eq!(asset_owner("mods://my-mod/images/a.png"), "my-mod");
    assert_eq!(asset_owner("mods-ext-1://other/images/a.png"), "other");
    assert_eq!(asset_owner("mods:///nested//images/a.png"), "nested");
}

#[test]
fn the_list_counts_repeats_and_keeps_the_newest_reason() {
    let mut missing = MissingAssets::default();
    assert_eq!(missing.latest_seq(), 0);
    missing.record("mods://m/images/a.png", "not found");
    missing.record("mods://m/images/b.png", "cannot decode: bad png");
    missing.record("mods://m/images/a.png", "not found again");
    assert_eq!(missing.entries().len(), 2);
    assert_eq!(missing.latest_seq(), 3);
    let a = &missing.entries()[0];
    assert_eq!(a.owner, "m");
    assert_eq!(a.count, 2);
    assert_eq!(a.reason, "not found again");
    assert_eq!(a.seq, 3);
}

#[test]
fn an_absent_base_path_belongs_to_no_layer_but_a_broken_one_to_the_base_game() {
    let mut missing = MissingAssets::default();
    // Mods override the base game, so a base path that is not found exists nowhere.
    missing.record("images/nope.png", "not found");
    missing.record("ui/broken.png", "cannot decode: truncated");
    missing.record("mods://m/x.png", "not found");
    let owners: Vec<&str> = missing.entries().iter().map(|e| e.owner.as_str()).collect();
    assert_eq!(owners, [UNRESOLVED_OWNER, "base", "m"]);
}

#[test]
fn the_list_is_capped_and_drops_the_oldest() {
    let mut missing = MissingAssets::default();
    for i in 0..70 {
        missing.record(&format!("mods://m/{i}.png"), "not found");
    }
    assert_eq!(missing.entries().len(), 64);
    assert_eq!(missing.entries()[0].path, "mods://m/6.png");
}

#[test]
fn disk_paths_are_shown_relative_to_their_layer() {
    let assets = Path::new("/game/assets");
    let mods = Path::new("/game/mods");
    assert_eq!(
        display_path_in(Path::new("/game/assets/ui/a.png"), assets, mods),
        "ui/a.png"
    );
    assert_eq!(
        display_path_in(Path::new("/game/mods/m/images/a.png"), assets, mods),
        "mods://m/images/a.png"
    );
    assert_eq!(
        display_path_in(Path::new("/elsewhere/a.png"), assets, mods),
        "/elsewhere/a.png"
    );
}

#[test]
fn base_assets_need_ui_and_gameplay_folders() {
    let root = std::env::temp_dir().join(format!("heaven-base-assets-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let missing = missing_base_dirs(&root);
    assert_eq!(missing, [root.join("ui"), root.join("gameplay")]);
    fs::create_dir_all(root.join("ui")).unwrap();
    assert_eq!(missing_base_dirs(&root), [root.join("gameplay")]);
    fs::create_dir_all(root.join("gameplay")).unwrap();
    assert!(missing_base_dirs(&root).is_empty());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn panel_text_names_the_newest_files_and_their_owner() {
    let mut missing = MissingAssets::default();
    missing.record("mods://m/a.png", "not found");
    missing.record("ui/b.png", "cannot decode: x");
    missing.record("gameplay/c.json", "not found");
    missing.record("mods://m/d.png", "not found");
    missing.record("mods://m/d.png", "not found");

    let banner = format_missing_banner(missing.entries());
    assert!(banner.starts_with("4 missing or broken files. Latest:"));
    // Newest first, three of them, then a pointer to the full log.
    let d = banner.find("mods://m/d.png  (mod 'm')").unwrap();
    let c = banner
        .find("gameplay/c.json  (not in the game or any mod)")
        .unwrap();
    let b = banner.find("ui/b.png  (base game)").unwrap();
    assert!(d < c && c < b);
    assert!(banner.contains("(x2)"));
    assert!(!banner.contains("mods://m/a.png"));
    assert!(banner.contains("...and 1 more (Shift+S)"));

    let log = format_missing_log(missing.entries());
    assert!(log.starts_with("missing files"));
    assert!(log.contains("mods://m/a.png"));
    assert_eq!(format_missing_log(&[]), "missing files\nNo missing files.");
    assert_eq!(format_missing_banner(&[]), "");
}

#[test]
fn panel_shows_scripts_only_when_asked_and_both_lists_in_the_log() {
    let mut missing = MissingAssets::default();
    missing.record("mods://m/a.png", "not found");
    let text = error_panel_text(false, false, &[], true, missing.entries());
    assert!(text.contains("1 missing or broken file:"));
    assert!(!text.contains("script log"));
    let log = error_panel_text(true, false, &[], false, missing.entries());
    assert!(log.contains("script log"));
    assert!(log.contains("missing files"));
    assert!(log.contains("mods://m/a.png"));
}

#[test]
fn new_missing_files_open_the_panel_until_dismissed() {
    let mut overlay = ScriptErrorOverlay::default();
    assert!(!step_missing_assets_view(&mut overlay, 0, false));
    assert!(step_missing_assets_view(&mut overlay, 2, false));
    assert!(!step_missing_assets_view(&mut overlay, 2, true));
    // Same failures: stays closed.
    assert!(!step_missing_assets_view(&mut overlay, 2, false));
    // A new one reopens it.
    assert!(step_missing_assets_view(&mut overlay, 3, false));
}

fn overlay_app(missing: MissingAssets) -> App {
    let mut app = App::new();
    app.insert_resource(ButtonInput::<KeyCode>::default())
        .insert_resource(missing)
        .init_resource::<ScriptErrorOverlay>()
        .add_systems(Update, update_script_error_overlay);
    app
}

#[test]
fn backspace_dismisses_the_panel_and_menus_do_not_see_it() {
    let mut missing = MissingAssets::default();
    missing.record("mods://m/a.png", "not found");
    let mut app = overlay_app(missing);
    app.update();
    assert!(app.world().resource::<ScriptErrorOverlay>().assets_banner);

    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Backspace);
    app.update();
    let overlay = app.world().resource::<ScriptErrorOverlay>();
    assert!(!overlay.assets_banner);
    assert!(overlay.swallow_backspace);
    // Cleared from `ButtonInput`, so a menu's BACK action does not fire this frame.
    let keys = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(!keys.just_pressed(KeyCode::Backspace));
}

#[test]
fn backspace_is_left_alone_when_the_panel_is_closed() {
    let mut app = overlay_app(MissingAssets::default());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Backspace);
    app.update();
    let keys = app.world().resource::<ButtonInput<KeyCode>>();
    assert!(keys.just_pressed(KeyCode::Backspace));
    assert!(
        !app.world()
            .resource::<ScriptErrorOverlay>()
            .swallow_backspace
    );
}

fn failed(path: &str) -> UntypedAssetLoadFailedEvent {
    UntypedAssetLoadFailedEvent {
        id: UntypedAssetId::Uuid {
            type_id: std::any::TypeId::of::<Image>(),
            uuid: Default::default(),
        },
        path: AssetPath::parse(path).into_owned(),
        error: AssetLoadError::AssetReaderError(AssetReaderError::NotFound(path.into())),
    }
}

/// Bevy load failures, `report_missing` and the chart loader all land in `MissingAssets`.
/// One test, because the queue behind `report_missing` is shared by the whole process.
#[test]
fn load_failures_and_reports_reach_the_list() {
    let mut app = App::new();
    app.add_plugins(MissingAssetsPlugin)
        .add_message::<UntypedAssetLoadFailedEvent>();
    app.world_mut()
        .write_message(failed("mods://m/images/bevy-failed.png"));
    // `add_async` assets have no path: their loader reports them instead.
    app.world_mut().write_message(failed(""));
    report_missing("mods://m/data/reported.json", "invalid JSON: x");
    report_unresolved("images/nowhere.png", "image not found");

    let root = std::env::temp_dir().join(format!("heaven-missing-chart-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("gameplay/songs/broken/chart")).unwrap();
    fs::write(root.join("gameplay/songs/broken/chart/meta.json"), "{ nope").unwrap();
    let mods = ModRegistry::discover(root.clone(), root.join("__no_mods__"));
    assert!(load_song_chart_in(&mods, "absent", "normal", "default").is_err());
    assert!(load_song_chart_in(&mods, "broken", "normal", "default").is_err());

    app.update();
    let missing = app.world().resource::<MissingAssets>();
    let find = |path: &str| {
        missing
            .entries()
            .iter()
            .find(|e| e.path == path)
            .unwrap_or_else(|| panic!("{path} not recorded: {:?}", missing.entries()))
    };
    assert_eq!(find("mods://m/images/bevy-failed.png").reason, "not found");
    assert_eq!(find("mods://m/data/reported.json").owner, "m");
    assert_eq!(find("images/nowhere.png").owner, UNRESOLVED_OWNER);
    let absent = find("gameplay/songs/absent/chart/meta.json");
    assert_eq!(absent.reason, "not found");
    assert_eq!(absent.owner, UNRESOLVED_OWNER);
    let broken = find("gameplay/songs/broken/chart/meta.json");
    assert!(broken.reason.starts_with("invalid JSON"));
    assert_eq!(broken.owner, "base");
    assert!(missing.entries().iter().all(|e| !e.path.is_empty()));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn the_missing_files_report_groups_files_by_owner_base_first() {
    let line = |path: &str, owner: &str, reason: &str| MissingFileLine {
        path: path.to_string(),
        owner: owner.to_string(),
        reason: reason.to_string(),
    };
    let report = format_missing_files_report(
        "00000000-0000-4000-8000-000000000000",
        std::time::Duration::from_secs(61),
        "The song could not be loaded.\nfailed to read meta.json",
        &[
            line("mods://zeta/a.png", "zeta", "not found"),
            line("gameplay/songs/x/chart/meta.json", "*", "not found"),
            line("ui/b.png", "base", "cannot decode: x"),
            line("mods://alpha/c.json", "alpha", "invalid JSON: y"),
        ],
    );
    assert!(report.contains("MISSING GAME FILES"));
    assert!(report.contains("Uptime:       00h 01m 01s"));
    assert!(report.contains("WHAT STOPPED THE GAME\n----------------------------------------\nThe song could not be loaded.\nfailed to read meta.json\n"));
    let base = report
        .find("Base game:\n  - ui/b.png (cannot decode: x)")
        .unwrap();
    let nowhere = report
        .find("Not in the game or any mod:\n  - gameplay/songs/x/chart/meta.json (not found)")
        .unwrap();
    let alpha = report.find("Mod 'alpha':").unwrap();
    let zeta = report.find("Mod 'zeta':").unwrap();
    assert!(base < nowhere && nowhere < alpha && alpha < zeta);
    let empty = format_missing_files_report("id", std::time::Duration::ZERO, "stopped", &[]);
    assert!(empty.contains("(no file was recorded)"));
}

#[test]
fn texture_errors_give_short_panel_reasons() {
    use crate::core::render::texture_quality::TextureError;
    assert_eq!(
        TextureError::NotFound("images/a.png".into()).reason(),
        "not found"
    );
    assert_eq!(
        TextureError::Decode {
            path: "images/a.png".into(),
            message: "bad header".into(),
        }
        .reason(),
        "cannot decode: bad header"
    );
}
