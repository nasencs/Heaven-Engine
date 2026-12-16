//! Memory and asset breakdown for profiling (see `docs/PERFORMANCE-PLAN.md`, Phase 0).
//!
//! Enabled with `HEAVEN_MEM_REPORT=1`. It then logs, at `info` level with the `[MemReport]`
//! prefix:
//! - a snapshot every `HEAVEN_MEM_REPORT_INTERVAL` seconds (default 5): process memory split
//!   (resident, private/anonymous, file-backed, shared, driver-mapped), entity count and asset
//!   counters (images and their CPU-side copies, audio sources, song mixes, SFX, atlas layouts),
//!   plus the average FPS over the interval;
//! - a snapshot right after every scene or song change and another one once the change has
//!   settled ([`SETTLE_DELAY_S`] later, after Bevy dropped unused assets);
//! - the duration of every song load, split per observed load step.
//!
//! The same snapshot is available on demand through [`MemCounters`] (used by the editor
//! bridge's `mem_report` request) without the environment variable.

use crate::core::audio::backend::prelude::*;
use std::time::{Duration, Instant};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::time::Real;
use serde::Serialize;

use crate::audio::{PcmSfxAudio, SyncedSongAudio};
use crate::play::scene::PlayState;
use crate::play::types::PlayPhase;
use crate::ui::{ActiveScene, AppScene};

/// Enables the periodic report when set to `1`, `true`, `on` or `yes`.
pub const MEM_REPORT_ENV: &str = "HEAVEN_MEM_REPORT";
/// Report interval in seconds (default [`DEFAULT_INTERVAL_S`]).
pub const MEM_REPORT_INTERVAL_ENV: &str = "HEAVEN_MEM_REPORT_INTERVAL";
pub const DEFAULT_INTERVAL_S: f64 = 5.0;
/// Delay before the "settled" report that follows a scene or song change.
pub const SETTLE_DELAY_S: f64 = 1.5;
/// Number of largest CPU-side image copies listed per snapshot.
pub const TOP_CPU_IMAGES: usize = 5;

const BYTES_PER_MIB: f64 = 1024.0 * 1024.0;

pub struct MemReportPlugin;

impl Plugin for MemReportPlugin {
    fn build(&self, app: &mut App) {
        let enabled = std::env::var(MEM_REPORT_ENV).ok();
        let interval = std::env::var(MEM_REPORT_INTERVAL_ENV).ok();
        let Some(config) =
            MemReportConfig::from_env_values(enabled.as_deref(), interval.as_deref())
        else {
            return;
        };
        app.insert_resource(config)
            .init_resource::<MemReportState>()
            .add_systems(Last, mem_report_system);
    }
}

#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct MemReportConfig {
    pub interval_s: f64,
}

impl MemReportConfig {
    /// Parses the values of [`MEM_REPORT_ENV`] and [`MEM_REPORT_INTERVAL_ENV`]. `None` when the
    /// report is disabled. An invalid or non-positive interval falls back to the default.
    pub fn from_env_values(enabled: Option<&str>, interval: Option<&str>) -> Option<Self> {
        let enabled = enabled.is_some_and(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "on" | "yes"
            )
        });
        if !enabled {
            return None;
        }
        let interval_s = interval
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|s| s.is_finite() && *s > 0.0)
            .unwrap_or(DEFAULT_INTERVAL_S);
        Some(Self { interval_s })
    }
}

/// One CPU-side image copy (an `Image` whose pixel data is still held in main-world memory).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuImageEntry {
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
    pub path: Option<String>,
}

/// Process memory and asset counters at one point in time.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemSnapshot {
    pub resident_bytes: Option<u64>,
    pub private_bytes: Option<u64>,
    pub file_bytes: Option<u64>,
    pub shmem_bytes: Option<u64>,
    /// Resident memory of `/dev/*` mappings (GPU driver), Linux only.
    pub device_mapped_bytes: Option<u64>,
    pub entities: usize,
    pub images: usize,
    pub cpu_images: usize,
    pub cpu_image_bytes: u64,
    pub top_cpu_images: Vec<CpuImageEntry>,
    pub audio_sources: usize,
    pub audio_source_bytes: u64,
    pub synced_songs: usize,
    /// Decoded PCM bytes held across all active [`SyncedSongAudio`] stream rings.
    pub synced_song_pcm_bytes: u64,
    /// Compressed audio bytes kept in memory by active [`SyncedSongAudio`] decode workers.
    pub synced_song_compressed_bytes: u64,
    pub pcm_sfx: usize,
    /// Decoded PCM bytes held across all active [`PcmSfxAudio`] assets.
    pub pcm_sfx_bytes: u64,
    pub atlas_layouts: usize,
}

/// Read-only access to everything a [`MemSnapshot`] needs.
#[derive(SystemParam)]
pub struct MemCounters<'w, 's> {
    entities: Query<'w, 's, Entity>,
    asset_server: Option<Res<'w, AssetServer>>,
    images: Option<Res<'w, Assets<Image>>>,
    audio_sources: Option<Res<'w, Assets<AudioSource>>>,
    synced_songs: Option<Res<'w, Assets<SyncedSongAudio>>>,
    pcm_sfx: Option<Res<'w, Assets<PcmSfxAudio>>>,
    layouts: Option<Res<'w, Assets<TextureAtlasLayout>>>,
}

impl MemCounters<'_, '_> {
    /// Collects a snapshot. `include_device_mapped` reads `/proc/self/smaps` (a few ms).
    pub fn snapshot(&self, include_device_mapped: bool) -> MemSnapshot {
        let process = heaven_app::process_memory();
        let mut snap = MemSnapshot {
            resident_bytes: process.map(|m| m.resident_bytes),
            private_bytes: process.and_then(|m| m.private_bytes),
            file_bytes: process.and_then(|m| m.file_bytes),
            shmem_bytes: process.and_then(|m| m.shmem_bytes),
            device_mapped_bytes: if include_device_mapped {
                heaven_app::device_mapped_bytes()
            } else {
                None
            },
            entities: self.entities.iter().count(),
            atlas_layouts: self.layouts.as_ref().map_or(0, |a| a.len()),
            ..MemSnapshot::default()
        };
        if let Some(images) = self.images.as_deref() {
            snap.images = images.len();
            let mut cpu: Vec<(AssetId<Image>, CpuImageEntry)> = Vec::new();
            for (id, image) in images.iter() {
                let Some(data) = image.data.as_ref() else {
                    continue;
                };
                cpu.push((
                    id,
                    CpuImageEntry {
                        bytes: data.len() as u64,
                        width: image.width(),
                        height: image.height(),
                        path: None,
                    },
                ));
            }
            snap.cpu_images = cpu.len();
            snap.cpu_image_bytes = cpu.iter().map(|(_, e)| e.bytes).sum();
            cpu.sort_by_key(|(_, e)| std::cmp::Reverse(e.bytes));
            cpu.truncate(TOP_CPU_IMAGES);
            snap.top_cpu_images = cpu
                .into_iter()
                .map(|(id, mut entry)| {
                    entry.path = self
                        .asset_server
                        .as_ref()
                        .and_then(|srv| srv.get_path(id))
                        .map(|p| p.to_string());
                    entry
                })
                .collect();
        }
        if let Some(audio) = self.audio_sources.as_deref() {
            snap.audio_sources = audio.len();
            snap.audio_source_bytes = audio.iter().map(|(_, a)| a.bytes.len() as u64).sum();
        }
        if let Some(songs) = self.synced_songs.as_deref() {
            snap.synced_songs = songs.len();
            snap.synced_song_pcm_bytes = songs.iter().map(|(_, s)| s.pcm_bytes() as u64).sum();
            snap.synced_song_compressed_bytes =
                songs.iter().map(|(_, s)| s.compressed_bytes() as u64).sum();
        }
        if let Some(sfx) = self.pcm_sfx.as_deref() {
            snap.pcm_sfx = sfx.len();
            snap.pcm_sfx_bytes = sfx
                .iter()
                .map(|(_, s)| (s.buffer.samples.len() * std::mem::size_of::<i16>()) as u64)
                .sum();
        }
        snap
    }
}

fn mib(bytes: u64) -> f64 {
    bytes as f64 / BYTES_PER_MIB
}

fn opt_mib(bytes: Option<u64>) -> String {
    bytes.map_or_else(|| "--".to_string(), |b| format!("{:.1}", mib(b)))
}

/// Formats a snapshot as one log line (sizes in MiB).
pub fn format_snapshot(snap: &MemSnapshot) -> String {
    format!(
        "rss={} anon={} file={} shmem={} dev={} MiB | entities={} images={} \
         (cpu {}: {:.1} MiB) audio={} ({:.1} MiB) songMix={} ({:.2} MiB pcm, {:.1} MiB cmp) sfx={} ({:.2} MiB) layouts={}",
        opt_mib(snap.resident_bytes),
        opt_mib(snap.private_bytes),
        opt_mib(snap.file_bytes),
        opt_mib(snap.shmem_bytes),
        opt_mib(snap.device_mapped_bytes),
        snap.entities,
        snap.images,
        snap.cpu_images,
        mib(snap.cpu_image_bytes),
        snap.audio_sources,
        mib(snap.audio_source_bytes),
        snap.synced_songs,
        mib(snap.synced_song_pcm_bytes),
        mib(snap.synced_song_compressed_bytes),
        snap.pcm_sfx,
        mib(snap.pcm_sfx_bytes),
        snap.atlas_layouts,
    )
}

/// Formats the largest CPU-side image copies, or `None` when there are none.
pub fn format_top_cpu_images(snap: &MemSnapshot) -> Option<String> {
    if snap.top_cpu_images.is_empty() {
        return None;
    }
    let items: Vec<String> = snap
        .top_cpu_images
        .iter()
        .map(|e| {
            format!(
                "{:.1} MiB {}x{} {}",
                mib(e.bytes),
                e.width,
                e.height,
                e.path.as_deref().unwrap_or("<generated>")
            )
        })
        .collect();
    Some(items.join(", "))
}

/// Times one song load as a sequence of labelled steps.
#[derive(Debug, Default)]
pub struct LoadTimeline {
    started: Option<Instant>,
    current: Option<(String, Instant)>,
    steps: Vec<(String, Duration)>,
}

/// A finished load: total duration and per-step durations, in order.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadTiming {
    pub total: Duration,
    pub steps: Vec<(String, Duration)>,
}

impl LoadTimeline {
    /// Records the step observed at `now`. `None` means "not loading": an active load then
    /// finishes and its timing is returned. Repeated observations of the same step are merged.
    pub fn observe(&mut self, step: Option<&str>, now: Instant) -> Option<LoadTiming> {
        match step {
            Some(label) => {
                if self.started.is_none() {
                    self.started = Some(now);
                }
                if self.current.as_ref().is_some_and(|(cur, _)| cur == label) {
                    return None;
                }
                self.close_current(now);
                self.current = Some((label.to_string(), now));
                None
            }
            None => {
                let started = self.started.take()?;
                self.close_current(now);
                Some(LoadTiming {
                    total: now.saturating_duration_since(started),
                    steps: std::mem::take(&mut self.steps),
                })
            }
        }
    }

    /// Discards any in-progress load (for example when exiting to the menu mid-load).
    pub fn reset(&mut self) {
        self.started = None;
        self.current = None;
        self.steps.clear();
    }

    /// The most recently completed step of the current in-progress load, if any.
    pub fn last_step(&self) -> Option<(&str, Duration)> {
        self.steps.last().map(|(label, dur)| (label.as_str(), *dur))
    }

    fn close_current(&mut self, now: Instant) {
        if let Some((label, since)) = self.current.take() {
            self.steps
                .push((label, now.saturating_duration_since(since)));
        }
    }
}

/// Detailed per-step load timing published by `play::plugin::load_pipeline` on completion so
/// [`MemReportPlugin`] can include the exact pipeline breakdown without crossing module privacy.
#[derive(Resource, Debug, Default)]
pub struct LastLoadTiming {
    pub song_id: String,
    pub timing: Option<LoadTiming>,
}

/// Formats a load timing as `total 2.130 s: StepA 0.100 s, StepB 2.030 s`.
pub fn format_load_timing(timing: &LoadTiming) -> String {
    let steps: Vec<String> = timing
        .steps
        .iter()
        .map(|(label, d)| format!("{label} {:.3} s", d.as_secs_f64()))
        .collect();
    format!(
        "total {:.3} s: {}",
        timing.total.as_secs_f64(),
        steps.join(", ")
    )
}

/// The load step label observed from `PlayState`.
///
/// `PlayLoadPipeline` (private to `play::plugin`) has finer steps; until it is visible here
/// the load is observed as the `Loading` phase plus the loading screen state.
fn observed_load_step(state: &PlayState, loading_screen_active: bool) -> Option<&'static str> {
    if state.phase != PlayPhase::Loading {
        return None;
    }
    Some(if loading_screen_active {
        "Loading(screen)"
    } else {
        "Loading"
    })
}

#[derive(Resource, Default)]
struct MemReportState {
    elapsed_s: f64,
    frames: u32,
    last_scene: Option<ActiveScene>,
    last_song: Option<String>,
    settle_in_s: Option<f64>,
    load: LoadTimeline,
}

fn mem_report_system(
    time: Res<Time<Real>>,
    config: Res<MemReportConfig>,
    mut report: ResMut<MemReportState>,
    app_scene: Option<Res<AppScene>>,
    play_state: Option<Res<PlayState>>,
    loading_screen: Option<Res<crate::ui::LoadingScreenState>>,
    mut last_load_timing: Option<ResMut<LastLoadTiming>>,
    counters: MemCounters,
) {
    let dt = time.delta_secs_f64();
    report.elapsed_s += dt;
    report.frames = report.frames.saturating_add(1);

    let scene = app_scene.as_deref().map(|s| s.current);
    let in_play = scene == Some(ActiveScene::Play);
    let song = play_state
        .as_deref()
        .filter(|_| in_play)
        .map(|s| s.chart.song_id.clone());

    let mut reasons: Vec<String> = Vec::new();
    if scene != report.last_scene {
        if let (Some(prev), Some(curr)) = (report.last_scene, scene) {
            reasons.push(format!("scene {prev:?} -> {curr:?}"));
        }
        report.last_scene = scene;
    }
    if song != report.last_song {
        if let Some(id) = song.as_deref().filter(|id| !id.is_empty()) {
            reasons.push(format!("song {id}"));
        }
        report.last_song = song.clone();
    }
    if !reasons.is_empty() {
        report.settle_in_s = Some(SETTLE_DELAY_S);
    }

    if in_play {
        let step = play_state.as_deref().and_then(|s| {
            observed_load_step(s, loading_screen.as_deref().is_some_and(|l| l.is_active()))
        });
        let coarse = report.load.observe(step, Instant::now());
        let detailed = last_load_timing
            .as_deref_mut()
            .and_then(|res| res.timing.take().map(|t| (res.song_id.clone(), t)));
        if let Some((loaded_song, timing)) = detailed
            .or_else(|| coarse.map(|t| (song.clone().unwrap_or_else(|| "?".to_string()), t)))
        {
            info!(
                "[MemReport] load song={} {}",
                loaded_song,
                format_load_timing(&timing)
            );
            reasons.push("loaded".to_string());
            report.settle_in_s = Some(SETTLE_DELAY_S);
        }
    } else {
        report.load.reset();
        if let Some(res) = last_load_timing.as_deref_mut() {
            res.timing = None;
        }
    }

    if let Some(left) = report.settle_in_s.as_mut() {
        *left -= dt;
        if *left <= 0.0 {
            report.settle_in_s = None;
            reasons.push("settled".to_string());
        }
    }
    let periodic = report.elapsed_s >= config.interval_s;
    if reasons.is_empty() && !periodic {
        return;
    }

    let fps = if periodic && report.elapsed_s > 0.0 {
        f64::from(report.frames) / report.elapsed_s
    } else {
        f64::NAN
    };
    if periodic {
        report.elapsed_s = 0.0;
        report.frames = 0;
        reasons.push("interval".to_string());
    }

    let snap = counters.snapshot(true);
    let fps_label = if fps.is_finite() {
        format!(" fps={fps:.1}")
    } else {
        String::new()
    };
    let scene_label = scene.map_or_else(|| "-".to_string(), |s| format!("{s:?}"));
    info!(
        "[MemReport] {} scene={scene_label} song={}{fps_label} {}",
        reasons.join("+"),
        song.as_deref().unwrap_or("-"),
        format_snapshot(&snap)
    );
    if let Some(top) = format_top_cpu_images(&snap) {
        info!("[MemReport] top cpu images: {top}");
    }
}
