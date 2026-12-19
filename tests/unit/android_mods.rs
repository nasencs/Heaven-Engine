use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::mods::{
    AndroidModOrigin, ModError, ModRegistry, ModRootAccess, SAF_SOURCE_METADATA_FILE,
    inspect_android_mod_roots, read_staged_mod_metadata, stage_mod_directory,
    stage_mod_from_entries, uninstall_staged_mod,
};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn unique_temp_dir(label: &str) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "heaven_android_mods_{label}_{}_{seq}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn multi_root_mod_registry_loads_primary_and_extra_roots_and_maps_asset_paths() {
    let root = unique_temp_dir("multi_root");
    let assets_dir = root.join("assets");
    let primary_mods = root.join("internal-mods");
    let extra_mods = root.join("external-documents-mods");
    let missing_mods = root.join("does-not-exist");

    fs::create_dir_all(assets_dir.join("gameplay")).unwrap();
    fs::create_dir_all(primary_mods.join("internal-mod/scripts")).unwrap();
    fs::create_dir_all(extra_mods.join("external-mod/gameplay")).unwrap();

    fs::write(
        primary_mods.join("internal-mod/mod.toml"),
        "id = \"internal-mod\"\nname = \"Internal Mod\"\npriority = 10\nscripting = \"rhai\"\n",
    )
    .unwrap();
    fs::write(
        primary_mods.join("internal-mod/scripts/init.rhai"),
        "fn on_create() {}\n",
    )
    .unwrap();

    fs::write(
        extra_mods.join("external-mod/mod.toml"),
        "id = \"external-mod\"\nname = \"External Mod\"\npriority = 20\nscripting = \"rhai\"\n",
    )
    .unwrap();
    fs::write(
        extra_mods.join("external-mod/gameplay/info.txt"),
        "hello from Documents/HeavenEngine/mods",
    )
    .unwrap();

    let reg = ModRegistry::discover_multi(
        assets_dir,
        primary_mods.clone(),
        vec![extra_mods.clone(), missing_mods],
    );

    assert_eq!(reg.mods.len(), 2);
    assert_eq!(reg.mods[0].manifest.id, "internal-mod");
    assert_eq!(reg.mods[1].manifest.id, "external-mod");
    assert_eq!(
        reg.read_to_string("gameplay/info.txt").unwrap(),
        "hello from Documents/HeavenEngine/mods"
    );

    // Primary mod paths map to `mods://`, extra root paths map to `mods-ext-0://`.
    let primary_file = primary_mods.join("internal-mod/scripts/init.rhai");
    assert_eq!(
        reg.to_asset_server_path(&primary_file),
        "mods://internal-mod/scripts/init.rhai"
    );
    let extra_file = extra_mods.join("external-mod/gameplay/info.txt");
    assert_eq!(
        reg.to_asset_server_path(&extra_file),
        "mods-ext-0://external-mod/gameplay/info.txt"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn multi_root_mod_registry_deduplicates_mod_ids_across_roots() {
    let root = unique_temp_dir("dedup");
    let assets_dir = root.join("assets");
    let primary_mods = root.join("internal-mods");
    let extra_mods = root.join("external-mods");

    fs::create_dir_all(&assets_dir).unwrap();
    fs::create_dir_all(primary_mods.join("dup-a")).unwrap();
    fs::create_dir_all(extra_mods.join("dup-b")).unwrap();

    fs::write(
        primary_mods.join("dup-a/mod.toml"),
        "id = \"same-id\"\ntitle = \"Internal Copy\"\n",
    )
    .unwrap();
    fs::write(
        extra_mods.join("dup-b/mod.toml"),
        "id = \"same-id\"\ntitle = \"External Copy\"\n",
    )
    .unwrap();

    let reg = ModRegistry::discover_multi(assets_dir, primary_mods, vec![extra_mods]);
    assert_eq!(reg.mods.len(), 1);
    assert_eq!(reg.mods[0].manifest.title, "Internal Copy");
    assert!(
        reg.load_warnings
            .iter()
            .any(|w| w.contains("duplicate mod id 'same-id'"))
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn saf_stream_import_stages_valid_mod_with_metadata_and_is_discovered() {
    let root = unique_temp_dir("saf_import");
    let assets_dir = root.join("assets");
    let internal_mods = root.join("files/mods");
    fs::create_dir_all(&assets_dir).unwrap();

    let entries = vec![
        (
            "mod.toml",
            b"id = \"saf-cool-mod\"\nname = \"SAF Cool Mod\"\nscripting = \"rhai\"\n".as_slice(),
        ),
        ("scripts/hello.rhai", b"fn on_create() {}\n".as_slice()),
        ("gameplay/note.txt", b"staged via SAF".as_slice()),
    ];

    let staged = stage_mod_from_entries(
        &internal_mods,
        "picked-folder",
        entries,
        AndroidModOrigin::SafTree {
            uri: "content://com.android.externalstorage.documents/tree/primary%3ADocuments%2FMod"
                .to_string(),
        },
    )
    .unwrap();

    assert_eq!(staged.manifest.id, "saf-cool-mod");
    assert_eq!(staged.install_dir, internal_mods.join("saf-cool-mod"));
    assert_eq!(staged.metadata.file_count, 3);
    assert!(staged.install_dir.join(SAF_SOURCE_METADATA_FILE).is_file());

    let meta = read_staged_mod_metadata(&staged.install_dir).unwrap();
    assert_eq!(meta.mod_id, "saf-cool-mod");
    assert!(matches!(meta.origin, AndroidModOrigin::SafTree { .. }));

    // ModRegistry discovers the staged mod and ignores the hidden `.heaven-source.json` sidecar.
    let reg = ModRegistry::discover(assets_dir, internal_mods.clone());
    assert_eq!(reg.mods.len(), 1);
    assert_eq!(reg.mods[0].manifest.id, "saf-cool-mod");
    assert_eq!(reg.mods[0].scripts.len(), 1);
    assert_eq!(
        reg.read_to_string("gameplay/note.txt").unwrap(),
        "staged via SAF"
    );

    // Uninstall removes the staged mod cleanly.
    assert!(uninstall_staged_mod(&internal_mods, "saf-cool-mod").unwrap());
    assert!(!uninstall_staged_mod(&internal_mods, "saf-cool-mod").unwrap());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn saf_stream_import_rejects_path_traversal_and_cleans_up_staging() {
    let root = unique_temp_dir("saf_traversal");
    let internal_mods = root.join("files/mods");

    let err = stage_mod_from_entries(
        &internal_mods,
        "evil",
        vec![("../escape.txt", b"nope".as_slice())],
        AndroidModOrigin::Internal,
    )
    .unwrap_err();
    assert!(matches!(err, ModError::InvalidPath(_)));

    // No leftover `.staging-*` directories remain.
    let leftovers: Vec<_> = fs::read_dir(&internal_mods)
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    assert!(leftovers.is_empty(), "staging dir should be cleaned up");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn stage_mod_directory_copies_unpacked_mod_and_skips_hidden_files() {
    let root = unique_temp_dir("stage_dir");
    let src_mod = root.join("Documents/HeavenEngine/mods/my-pack");
    let internal_mods = root.join("files/mods");
    fs::create_dir_all(src_mod.join("gameplay")).unwrap();
    fs::create_dir_all(src_mod.join(".git")).unwrap();

    fs::write(
        src_mod.join("mod.toml"),
        "id = \"my-pack\"\nname = \"My Pack\"\n",
    )
    .unwrap();
    fs::write(src_mod.join("gameplay/data.txt"), "ok").unwrap();
    fs::write(src_mod.join(".git/HEAD"), "ref: refs/heads/main").unwrap();

    let staged = stage_mod_directory(
        &src_mod,
        &internal_mods,
        AndroidModOrigin::SharedDocuments {
            path: src_mod.display().to_string(),
        },
    )
    .unwrap();

    assert_eq!(staged.manifest.id, "my-pack");
    assert_eq!(staged.metadata.file_count, 2);
    assert!(staged.install_dir.join("gameplay/data.txt").is_file());
    assert!(!staged.install_dir.join(".git").exists());

    let statuses = inspect_android_mod_roots(&root.join("files"));
    assert!(!statuses.is_empty());
    assert!(statuses[0].is_internal);
    assert_eq!(statuses[0].access, ModRootAccess::Readable);

    let _ = fs::remove_dir_all(&root);
}
