use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::mods::ModRegistry;
use crate::utils::constants::SCRIPT_EXT_LUA;

type LookupKey = (Option<String>, String);
type ResolvedModuleTarget = (PathBuf, String);

/// VFS-backed module resolver for Lua `require(...)`.
/// Strictly resolves `.lua` files only (never `.rhai` or other languages), normalizes all
/// paths via `ModRegistry::normalize_rel_path` to block traversal, tracks watched files for
/// hot-reload, and guards against circular `require` chains.
pub(super) struct LuaModuleResolver {
    registry: ModRegistry,
    resolved_paths: Mutex<HashMap<LookupKey, ResolvedModuleTarget>>,
    watched_paths: Mutex<HashSet<PathBuf>>,
    misses: Mutex<HashSet<LookupKey>>,
    loading: Mutex<HashSet<PathBuf>>,
}

pub(super) struct LuaLoadingGuard<'a> {
    loading: &'a Mutex<HashSet<PathBuf>>,
    path: PathBuf,
}

impl Drop for LuaLoadingGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut set) = self.loading.lock() {
            set.remove(&self.path);
        }
    }
}

impl LuaModuleResolver {
    pub(super) fn new(registry: ModRegistry) -> Self {
        Self {
            registry,
            resolved_paths: Mutex::new(HashMap::new()),
            watched_paths: Mutex::new(HashSet::new()),
            misses: Mutex::new(HashSet::new()),
            loading: Mutex::new(HashSet::new()),
        }
    }

    pub(super) fn watched_paths(&self) -> Vec<PathBuf> {
        self.watched_paths
            .lock()
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub(super) fn clear_caches(&self) {
        if let Ok(mut map) = self.resolved_paths.lock() {
            map.clear();
        }
        if let Ok(mut set) = self.watched_paths.lock() {
            set.clear();
        }
        if let Ok(mut set) = self.misses.lock() {
            set.clear();
        }
        self.registry.clear_script_io_memo();
    }

    pub(super) fn begin_loading(&self, path: &Path) -> Result<LuaLoadingGuard<'_>, String> {
        let mut loading = self
            .loading
            .lock()
            .map_err(|_| "lua module loader mutex poisoned".to_string())?;
        if !loading.insert(path.to_path_buf()) {
            return Err(format!(
                "circular Lua require detected for '{}'",
                path.display()
            ));
        }
        Ok(LuaLoadingGuard {
            loading: &self.loading,
            path: path.to_path_buf(),
        })
    }

    pub(super) fn resolve_module(
        &self,
        source_vfs_rel: Option<&str>,
        raw_name: &str,
    ) -> Result<(PathBuf, String, String), String> {
        let lookup_key = (source_vfs_rel.map(str::to_string), raw_name.to_string());
        if self
            .misses
            .lock()
            .ok()
            .is_some_and(|misses| misses.contains(&lookup_key))
        {
            return Err(format!("Lua module not found: '{raw_name}'"));
        }

        let target = if let Some(cached) = self
            .resolved_paths
            .lock()
            .ok()
            .and_then(|map| map.get(&lookup_key).cloned())
        {
            Some(cached)
        } else {
            let found = self.resolve_vfs_target(source_vfs_rel, raw_name);
            if let Some(hit) = &found {
                if let Ok(mut map) = self.resolved_paths.lock() {
                    map.insert(lookup_key.clone(), hit.clone());
                }
                if let Ok(mut watched) = self.watched_paths.lock() {
                    watched.insert(hit.0.clone());
                }
            } else {
                self.remember_miss(lookup_key);
            }
            found
        };

        let Some((disk_path, vfs_rel)) = target else {
            return Err(format!("Lua module not found: '{raw_name}'"));
        };

        // Enforce mod manifest scripting policy for required modules as well.
        let (mod_id, _) = self.registry.mod_id_and_rel_for_path(&disk_path);
        self.registry
            .mod_allows_script_extension(&mod_id, SCRIPT_EXT_LUA)?;

        let code = fs::read_to_string(&disk_path).map_err(|err| {
            format!(
                "failed to read Lua module '{}' ({}): {err}",
                raw_name,
                disk_path.display()
            )
        })?;
        Ok((disk_path, vfs_rel, code))
    }

    fn remember_miss(&self, key: (Option<String>, String)) {
        let Ok(mut misses) = self.misses.lock() else {
            return;
        };
        const MISS_CAP: usize = 256;
        if misses.len() >= MISS_CAP && !misses.contains(&key) {
            return;
        }
        misses.insert(key);
    }

    fn normalize_module_spec(raw: &str) -> String {
        let trimmed = raw.trim().replace('\\', "/");
        if let Some(without_lua) = trimmed
            .strip_suffix(&format!(".{SCRIPT_EXT_LUA}"))
            .or_else(|| trimmed.strip_suffix(".LUA"))
        {
            return format!("{without_lua}.{SCRIPT_EXT_LUA}");
        }
        if trimmed.starts_with("./") || trimmed.starts_with("../") || trimmed.contains('/') {
            trimmed
        } else {
            // Standard Lua `require("foo.bar")` maps dots to path separators.
            trimmed.replace('.', "/")
        }
    }

    fn candidate_paths(source_path: Option<&str>, raw_path: &str) -> Vec<String> {
        let normalized = Self::normalize_module_spec(raw_path);
        let cleaned = normalized.strip_prefix("./").unwrap_or(&normalized);
        let mut candidates = Vec::new();
        if let Some(src) = source_path
            && let Some((parent, _)) = src.rsplit_once('/')
            && !parent.is_empty()
        {
            candidates.push(format!("{parent}/{cleaned}"));
        }
        candidates.push(cleaned.to_string());
        if !cleaned.starts_with("../") && !cleaned.starts_with("modules/") {
            candidates.push(format!("modules/{cleaned}"));
        }
        if !cleaned.starts_with("../") && !cleaned.starts_with("scripts/") {
            candidates.push(format!("scripts/{cleaned}"));
        }
        candidates
    }

    fn resolve_candidate(&self, candidate: &str) -> Option<(PathBuf, String)> {
        let trimmed = candidate.trim();
        if trimmed.is_empty() {
            return None;
        }
        let has_lua_ext = Path::new(trimmed)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case(SCRIPT_EXT_LUA));
        let probes: Vec<String> = if has_lua_ext {
            vec![trimmed.to_string()]
        } else {
            vec![
                format!("{trimmed}.{SCRIPT_EXT_LUA}"),
                format!("{trimmed}/init.{SCRIPT_EXT_LUA}"),
            ]
        };
        for probe in probes {
            if let Ok(norm) = ModRegistry::normalize_rel_path(&probe)
                && let Some(disk_path) = self.registry.resolve_file(&probe)
            {
                let vfs_rel = norm.to_string_lossy().replace('\\', "/");
                return Some((disk_path, vfs_rel));
            }
        }
        None
    }

    fn resolve_vfs_target(
        &self,
        source_path: Option<&str>,
        raw_path: &str,
    ) -> Option<(PathBuf, String)> {
        for cand in Self::candidate_paths(source_path, raw_path) {
            if let Some(hit) = self.resolve_candidate(&cand) {
                return Some(hit);
            }
        }
        None
    }
}
