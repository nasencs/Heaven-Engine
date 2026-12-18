// Public modding SDK API surface exposed for external consumers and script backends.
#![allow(dead_code)]

pub mod android_storage;
pub mod loader;
pub mod manifest;
pub mod scripting;
pub mod store;
pub mod vfs;

// Public modding facade re-exports for external/future consumers.
#[allow(unused_imports)]
pub use android_storage::{
    AndroidModOrigin, AndroidModRootStatus, ModRootAccess, SAF_SOURCE_METADATA_FILE, StagedMod,
    StagedModMetadata, inspect_android_mod_roots, read_staged_mod_metadata, stage_mod_directory,
    stage_mod_from_entries, uninstall_staged_mod,
};
#[allow(unused_imports)]
pub use loader::{DiscoveredScript, ScriptScope};
#[allow(unused_imports)]
pub use manifest::{ModAuthor, ModDependencyEntry, ModError, ModManifest};
pub use store::ModStore;
#[allow(unused_imports)]
pub use vfs::{LoadedMod, ModRegistry};
