//! Unit tests for the memory report (see docs/PERFORMANCE-PLAN.md, Phase 0).

use crate::core::audio::backend::prelude::*;
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, Instant};

use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::audio::mixer::{MixTrackControl, PcmBuffer, PcmSfxAudio, SyncedSongAudio};
use crate::audio::sound::TrackRole;
use crate::audio::stream::StemRing;
use crate::utils::mem_report::{
    CpuImageEntry, DEFAULT_INTERVAL_S, LoadTimeline, MemCounters, MemReportConfig, MemSnapshot,
    TOP_CPU_IMAGES, format_load_timing, format_snapshot, format_top_cpu_images,
};

#[test]
fn config_is_enabled_only_by_explicit_values() {
    assert_eq!(MemReportConfig::from_env_values(None, None), None);
    assert_eq!(MemReportConfig::from_env_values(Some("0"), None), None);
    assert_eq!(MemReportConfig::from_env_values(Some(""), Some("2")), None);
    for on in ["1", "true", "ON", " yes "] {
        assert_eq!(
            MemReportConfig::from_env_values(Some(on), None),
            Some(MemReportConfig {
                interval_s: DEFAULT_INTERVAL_S
            }),
            "{on:?}"
        );
    }
    assert_eq!(
        MemReportConfig::from_env_values(Some("1"), Some("2.5")),
        Some(MemReportConfig { interval_s: 2.5 })
    );
    for bad in ["0", "-1", "NaN", "inf", "soon"] {
        assert_eq!(
            MemReportConfig::from_env_values(Some("1"), Some(bad)),
            Some(MemReportConfig {
                interval_s: DEFAULT_INTERVAL_S
            }),
            "{bad:?}"
        );
    }
}

#[test]
fn load_timeline_splits_steps_and_resets_between_loads() {
    let t0 = Instant::now();
    let ms = |n: u64| t0 + Duration::from_millis(n);
    let mut tl = LoadTimeline::default();

    assert_eq!(tl.observe(None, ms(0)), None, "idle before any load");
    assert_eq!(tl.observe(Some("Hud"), ms(10)), None);
    assert_eq!(tl.observe(Some("Hud"), ms(20)), None, "same step is merged");
    assert_eq!(tl.observe(Some("Stage"), ms(110)), None);
    let timing = tl.observe(None, ms(410)).expect("load finished");
    assert_eq!(timing.total, Duration::from_millis(400));
    assert_eq!(
        timing.steps,
        vec![
            ("Hud".to_string(), Duration::from_millis(100)),
            ("Stage".to_string(), Duration::from_millis(300)),
        ]
    );
    assert_eq!(
        format_load_timing(&timing),
        "total 0.400 s: Hud 0.100 s, Stage 0.300 s"
    );

    assert_eq!(tl.observe(None, ms(500)), None, "no second report");
    tl.observe(Some("Audio"), ms(600));
    assert_eq!(tl.last_step(), None);
    tl.observe(Some("Scripts"), ms(620));
    assert_eq!(tl.last_step(), Some(("Audio", Duration::from_millis(20))));
    let second = tl.observe(None, ms(650)).expect("second load");
    assert_eq!(second.total, Duration::from_millis(50));
    assert_eq!(second.steps.len(), 2);

    // An aborted load is discarded by `reset()` and does not emit a timing later.
    tl.observe(Some("WaitLoadingUi"), ms(700));
    tl.reset();
    assert_eq!(tl.last_step(), None);
    assert_eq!(tl.observe(None, ms(800)), None);
}

#[test]
fn snapshot_formatting_is_stable() {
    let snap = MemSnapshot {
        resident_bytes: Some(330 * 1024 * 1024),
        private_bytes: Some(84 * 1024 * 1024),
        file_bytes: None,
        entities: 878,
        images: 63,
        cpu_images: 2,
        cpu_image_bytes: 3 * 1024 * 1024,
        top_cpu_images: vec![
            CpuImageEntry {
                bytes: 2 * 1024 * 1024,
                width: 1024,
                height: 512,
                path: Some("a.png".to_string()),
            },
            CpuImageEntry {
                bytes: 1024 * 1024,
                width: 512,
                height: 512,
                path: None,
            },
        ],
        synced_songs: 1,
        synced_song_pcm_bytes: 512 * 1024,
        synced_song_compressed_bytes: 2 * 1024 * 1024,
        pcm_sfx: 3,
        pcm_sfx_bytes: 256 * 1024,
        atlas_layouts: 16,
        ..MemSnapshot::default()
    };
    assert_eq!(
        format_snapshot(&snap),
        "rss=330.0 anon=84.0 file=-- shmem=-- dev=-- MiB | entities=878 images=63 \
         (cpu 2: 3.0 MiB) audio=0 (0.0 MiB) songMix=1 (0.50 MiB pcm, 2.0 MiB cmp) sfx=3 (0.25 MiB) layouts=16"
    );
    assert_eq!(
        format_top_cpu_images(&snap).as_deref(),
        Some("2.0 MiB 1024x512 a.png, 1.0 MiB 512x512 <generated>")
    );
    assert_eq!(format_top_cpu_images(&MemSnapshot::default()), None);

    let json = serde_json::to_value(&snap).expect("serializable");
    assert_eq!(json["cpuImageBytes"], 3 * 1024 * 1024);
    assert_eq!(json["syncedSongPcmBytes"], 512 * 1024);
    assert_eq!(json["syncedSongCompressedBytes"], 2 * 1024 * 1024);
    assert_eq!(json["pcmSfxBytes"], 256 * 1024);
    assert_eq!(json["topCpuImages"][0]["path"], "a.png");
}

fn test_image(size: u32, usage: RenderAssetUsages) -> Image {
    Image::new_fill(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::Rgba8UnormSrgb,
        usage,
    )
}

#[test]
fn counters_report_cpu_side_images_largest_first() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        bevy::image::ImagePlugin::default(),
    ))
    .init_asset::<TextureAtlasLayout>();
    let base = app.world().resource::<Assets<Image>>().len();

    let mut handles = Vec::new();
    {
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        for size in [4u32, 16, 8, 2, 32, 1, 64] {
            handles.push(images.add(test_image(size, RenderAssetUsages::default())));
        }
        // A GPU-only image after upload: the pixel data has been taken.
        let mut uploaded = test_image(128, RenderAssetUsages::RENDER_WORLD);
        uploaded.data = None;
        handles.push(images.add(uploaded));
    }
    app.world_mut().spawn_empty();

    let snap = app
        .world_mut()
        .run_system_once(|counters: MemCounters| counters.snapshot(false))
        .expect("system runs");

    assert_eq!(snap.images, base + 8);
    assert!(snap.cpu_images >= 7);
    let ours: u64 = [4u64, 16, 8, 2, 32, 1, 64].iter().map(|s| s * s * 4).sum();
    assert!(snap.cpu_image_bytes >= ours);
    assert_eq!(snap.top_cpu_images.len(), TOP_CPU_IMAGES);
    assert_eq!(snap.top_cpu_images[0].bytes, 64 * 64 * 4);
    assert_eq!(snap.top_cpu_images[0].width, 64);
    assert_eq!(snap.top_cpu_images[0].path, None);
    assert!(
        snap.top_cpu_images
            .windows(2)
            .all(|w| w[0].bytes >= w[1].bytes)
    );
    assert!(snap.entities >= 1);
    assert_eq!(snap.atlas_layouts, 0);
    assert_eq!(snap.device_mapped_bytes, None);
    drop(handles);
}

#[test]
fn counters_report_audio_sources_synced_song_rings_and_pcm_sfx_bytes() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<AudioSource>()
        .init_asset::<SyncedSongAudio>()
        .init_asset::<PcmSfxAudio>();

    let raw_handle = app
        .world_mut()
        .resource_mut::<Assets<AudioSource>>()
        .add(AudioSource {
            bytes: vec![0u8; 4096].into(),
        });

    let ring_a = Arc::new(StemRing::new(2, 1000));
    let ring_b = Arc::new(StemRing::new(2, 500));
    let expected_mix_bytes = (ring_a.pcm_bytes() + ring_b.pcm_bytes()) as u64;
    let tracks: Arc<[MixTrackControl]> = Arc::from([
        MixTrackControl::new(TrackRole::Instrumental, 1.0, 1.0, 0, 120_000, ring_a),
        MixTrackControl::new(TrackRole::PlayerVocal, 1.0, 1.0, 0, 80_000, ring_b),
    ]);
    let mix_handle = app
        .world_mut()
        .resource_mut::<Assets<SyncedSongAudio>>()
        .add(SyncedSongAudio::new(
            tracks,
            NonZeroU16::new(2).unwrap(),
            NonZeroU32::new(44_100).unwrap(),
            Arc::new(AtomicUsize::new(0)),
        ));

    let sfx_handle = app
        .world_mut()
        .resource_mut::<Assets<PcmSfxAudio>>()
        .add(PcmSfxAudio::new(PcmBuffer {
            samples: Arc::from(vec![0i16; 2048]),
            channels: NonZeroU16::new(2).unwrap(),
            sample_rate: NonZeroU32::new(44_100).unwrap(),
        }));

    let snap = app
        .world_mut()
        .run_system_once(|counters: MemCounters| counters.snapshot(false))
        .expect("system runs");

    assert_eq!(snap.audio_sources, 1);
    assert_eq!(snap.audio_source_bytes, 4096);
    assert_eq!(snap.synced_songs, 1);
    assert_eq!(snap.synced_song_pcm_bytes, expected_mix_bytes);
    assert_eq!(snap.synced_song_pcm_bytes, (1000 + 500) * 2 * 2);
    assert_eq!(snap.synced_song_compressed_bytes, 200_000);
    assert_eq!(snap.pcm_sfx, 1);
    assert_eq!(snap.pcm_sfx_bytes, 2048 * 2);
    drop((raw_handle, mix_handle, sfx_handle));
}
