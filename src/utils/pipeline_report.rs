//! First-use render pipeline compilation report (see `docs/PERFORMANCE-PLAN.md`).
//!
//! Enabled with `HEAVEN_PIPELINE_REPORT=1`. Bevy queues a render pipeline the first time an
//! entity needs a new material/shader combination; until it is ready the entity is not drawn.
//! On Linux and Windows Bevy compiles pipelines on background tasks, so a first use shows up as
//! frames where the sprite is missing; on macOS compilation blocks the render frame instead.
//! For every pipeline that leaves the waiting set this logs, at `info` level with the
//! `[PipelineReport]` prefix: how many frames and milliseconds it waited, the longest frame
//! seen meanwhile, its label and shader path, and whether it failed.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::render::render_resource::{
    CachedPipeline, CachedPipelineState, PipelineCache, PipelineDescriptor,
};
use bevy::render::{Render, RenderApp, RenderSystems};

/// Enables the report when set to `1`, `true`, `on` or `yes`.
pub const PIPELINE_REPORT_ENV: &str = "HEAVEN_PIPELINE_REPORT";

/// Whether an environment value switches a report on.
pub fn report_env_enabled(value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "on" | "yes"
        )
    })
}

/// Render pipelines Bevy is still compiling, as of the last render frame.
static WAITING_PIPELINES: AtomicUsize = AtomicUsize::new(0);
/// Render frames counted so far (0: no render app).
static RENDER_FRAMES: AtomicU64 = AtomicU64::new(0);

/// `(render frames so far, pipelines still compiling)`. The loading screen waits for these
/// to settle so stage sprites do not pop in after it (see `PipelineWarmupPlugin`).
pub fn pipeline_warmup_status() -> (u64, usize) {
    (
        RENDER_FRAMES.load(Ordering::Acquire),
        WAITING_PIPELINES.load(Ordering::Acquire),
    )
}

/// Publishes the render world's waiting pipeline count to [`pipeline_warmup_status`].
pub struct PipelineWarmupPlugin;

impl Plugin for PipelineWarmupPlugin {
    fn build(&self, app: &mut App) {
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(
                Render,
                publish_waiting_pipelines.in_set(RenderSystems::Cleanup),
            );
        }
    }
}

fn publish_waiting_pipelines(cache: Res<PipelineCache>) {
    WAITING_PIPELINES.store(cache.waiting_pipelines().count(), Ordering::Release);
    RENDER_FRAMES.fetch_add(1, Ordering::AcqRel);
}

pub struct PipelineReportPlugin;

impl Plugin for PipelineReportPlugin {
    fn build(&self, app: &mut App) {
        let value = std::env::var(PIPELINE_REPORT_ENV).ok();
        if !report_env_enabled(value.as_deref()) {
            return;
        }
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            warn!("[PipelineReport] no render app; report disabled");
            return;
        };
        render_app
            .init_resource::<PipelineReportState>()
            .add_systems(
                Render,
                pipeline_report_system.in_set(RenderSystems::Cleanup),
            );
    }
}

/// One pipeline in Bevy's waiting set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingPipeline {
    pub since: Instant,
    /// Render frames that ended with this pipeline still waiting.
    pub frames: u32,
    /// Longest render frame interval observed while it waited.
    pub longest_frame: Duration,
}

#[derive(Resource, Debug, Default)]
pub struct PipelineReportState {
    pending: HashMap<usize, PendingPipeline>,
    last_frame: Option<Instant>,
}

impl PipelineReportState {
    /// Records one render frame that ended at `now` with `waiting` still compiling, and returns
    /// the pipelines that left the waiting set since the previous frame.
    pub fn advance(
        &mut self,
        now: Instant,
        waiting: &HashSet<usize>,
    ) -> Vec<(usize, PendingPipeline)> {
        let frame = self
            .last_frame
            .replace(now)
            .map_or(Duration::ZERO, |prev| now.saturating_duration_since(prev));
        let finished: Vec<usize> = self
            .pending
            .keys()
            .filter(|id| !waiting.contains(id))
            .copied()
            .collect();
        let mut done = Vec::with_capacity(finished.len());
        for id in finished {
            if let Some(pending) = self.pending.remove(&id) {
                done.push((id, pending));
            }
        }
        for &id in waiting {
            let entry = self.pending.entry(id).or_insert(PendingPipeline {
                since: now,
                frames: 0,
                longest_frame: Duration::ZERO,
            });
            entry.frames = entry.frames.saturating_add(1);
            entry.longest_frame = entry.longest_frame.max(frame);
        }
        done.sort_by_key(|(id, _)| *id);
        done
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
}

fn pipeline_report_system(cache: Res<PipelineCache>, mut state: ResMut<PipelineReportState>) {
    let now = Instant::now();
    let waiting: HashSet<usize> = cache.waiting_pipelines().collect();
    let done = state.advance(now, &waiting);
    if done.is_empty() {
        return;
    }
    let pipelines: Vec<&CachedPipeline> = cache.pipelines().collect();
    for (id, pending) in done {
        let (label, shader, outcome) = describe(pipelines.get(id).copied());
        info!(
            "[PipelineReport] #{id} {outcome} after {} frame(s), {:.1} ms (longest frame {:.1} ms): \
             {label} [{shader}]",
            pending.frames,
            now.saturating_duration_since(pending.since).as_secs_f64() * 1000.0,
            pending.longest_frame.as_secs_f64() * 1000.0,
        );
    }
}

fn describe(pipeline: Option<&CachedPipeline>) -> (String, String, String) {
    let Some(pipeline) = pipeline else {
        return ("?".into(), "?".into(), "gone".into());
    };
    let (label, shader) = match &pipeline.descriptor {
        PipelineDescriptor::RenderPipelineDescriptor(d) => {
            let handle = d
                .fragment
                .as_ref()
                .map_or(&d.vertex.shader, |fragment| &fragment.shader);
            (d.label.clone(), handle.path().map(ToString::to_string))
        }
        PipelineDescriptor::ComputePipelineDescriptor(d) => {
            (d.label.clone(), d.shader.path().map(ToString::to_string))
        }
        PipelineDescriptor::MeshPipelineDescriptor(d) => (d.label.clone(), None),
    };
    let outcome = match &pipeline.state {
        CachedPipelineState::Ok(_) => "ready".to_string(),
        CachedPipelineState::Err(err) => format!("FAILED ({err})"),
        CachedPipelineState::Queued | CachedPipelineState::Creating(_) => "left queue".to_string(),
    };
    (
        label.map_or_else(|| "<unlabeled>".to_string(), |l| l.into_owned()),
        shader.unwrap_or_else(|| "<embedded>".to_string()),
        outcome,
    )
}
