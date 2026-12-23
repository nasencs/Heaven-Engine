//! Chart-scale benchmark: how parse, note setup and the gameplay loop behave as a chart grows
//! from an osu!mania-like 4K map (a few thousand notes) to meme charts (a million notes).
//!
//! The scenarios build a synthetic `notes.json`, parse it with the real loader, build a
//! `PlayState` (which runs `regen_note_data`), size the render pools and play the whole song in
//! botplay at 60 fps through `PlayState::update`. Rendering (Bevy systems) and script dispatch
//! are not measured; the report prints the peak visible-note window and the hook count so their
//! load can be estimated.
//!
//! Timings are printed, not asserted. Run the large scenarios in release:
//! `cargo test --release --locked chart_scale -- --include-ignored --nocapture --test-threads=1`

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use crate::play::notes::data::{NoteSprite, SongNoteData};
use crate::play::notes::render::visual_pools::warm_pool_counts;
use crate::play::playlist::PlayStatePlaylist;
use crate::play::scene::PlayState;
use crate::play::song::chart_notes_from_json;
use crate::play::types::PlayStateParams;

const FRAME_S: f64 = 1.0 / 60.0;
const KEY_COUNT: usize = 4;

#[derive(Clone, Copy)]
struct Scenario {
    name: &'static str,
    notes_per_side: usize,
    /// Notes per second on each strumline.
    nps_per_side: f64,
    /// Share of notes that become holds, in percent, when the lane has room for one.
    hold_pct: u64,
    /// Share of notes with a note kind (a heap `String` per note), in percent.
    kind_pct: u64,
}

const OSU_HEAVY: Scenario = Scenario {
    name: "osu!mania 4K heavy (5k notes)",
    notes_per_side: 2_500,
    nps_per_side: 12.0,
    hold_pct: 15,
    kind_pct: 0,
};
const DNB_HEAVY: Scenario = Scenario {
    name: "D&B-style heavy (50k notes)",
    notes_per_side: 25_000,
    nps_per_side: 40.0,
    hold_pct: 10,
    kind_pct: 5,
};
const TROLL_200K: Scenario = Scenario {
    name: "troll chart (200k notes)",
    notes_per_side: 100_000,
    nps_per_side: 100.0,
    hold_pct: 5,
    kind_pct: 5,
};
const MEME_1M: Scenario = Scenario {
    name: "meme chart (1M notes)",
    notes_per_side: 500_000,
    nps_per_side: 200.0,
    hold_pct: 0,
    kind_pct: 5,
};

/// Deterministic xorshift so every run plays the same chart.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}

/// Builds a V-Slice style `notes.json` with the selected difficulty `hard` plus a small
/// `easy` list that the loader has to skip.
fn synth_notes_json(sc: Scenario) -> String {
    let mut out = String::with_capacity(sc.notes_per_side * 2 * 40);
    out.push_str("{\"easy\":[{\"t\":1000,\"d\":0,\"p\":\"pl\"}],\"hard\":[");
    let gap_ms = 1000.0 / sc.nps_per_side;
    let mut first = true;
    for (side, seed) in [
        ("pl", 0x9E37_79B9_7F4A_7C15_u64),
        ("op", 0xD1B5_4A32_D192_ED03),
    ] {
        let mut rng = Rng(seed);
        let mut lane_free_at_ms = [0.0_f64; KEY_COUNT];
        let mut pending: Vec<(f64, usize, f64, bool)> = Vec::with_capacity(sc.notes_per_side);
        for i in 0..sc.notes_per_side {
            let t_ms = 2000.0 + (i as f64 * gap_ms * 10.0).round() / 10.0;
            // Pick a lane that is not inside a hold.
            let start = (rng.next() % KEY_COUNT as u64) as usize;
            let lane = (0..KEY_COUNT)
                .map(|o| (start + o) % KEY_COUNT)
                .find(|&l| lane_free_at_ms[l] < t_ms)
                .expect("at most two holds overlap, so a lane is free");
            pending.push((t_ms, lane, 0.0, rng.next() % 100 < sc.kind_pct));
            // At most two holds at once, so a free lane always exists: overlapping notes on
            // one lane would be an unplayable chart.
            let busy_lanes = lane_free_at_ms.iter().filter(|&&f| f >= t_ms).count();
            if busy_lanes < 2 && rng.next() % 100 < sc.hold_pct {
                let len_ms = (gap_ms * 6.0).min(400.0);
                if len_ms >= 60.0 {
                    if let Some(n) = pending.last_mut() {
                        n.2 = len_ms;
                    }
                    lane_free_at_ms[lane] = t_ms + len_ms + 80.0;
                }
            }
        }
        for (t_ms, lane, len_ms, kind) in pending {
            if !first {
                out.push(',');
            }
            first = false;
            let _ = write!(out, "{{\"t\":{t_ms},\"d\":{lane},\"p\":\"{side}\"");
            if len_ms > 0.0 {
                let _ = write!(out, ",\"l\":{len_ms}");
            }
            if kind {
                out.push_str(",\"k\":\"alt\"");
            }
            out.push('}');
        }
    }
    out.push_str("]}");
    out
}

struct Report {
    json_bytes: usize,
    parse: Duration,
    setup: Duration,
    pool_sizing: Duration,
    pool_caps: (usize, usize),
    frames: usize,
    frame_total: Duration,
    frame_p50: Duration,
    frame_p99: Duration,
    frame_max: Duration,
    peak_window: usize,
    hooks: usize,
    total_notes: u32,
    hit: u32,
    missed: u32,
    dynamic_inserts: usize,
    dynamic_insert_total: Duration,
}

fn run(sc: Scenario) -> Report {
    let json = synth_notes_json(sc);

    let t = Instant::now();
    let notes = chart_notes_from_json(&json, "hard")
        .expect("synthetic chart must parse")
        .expect("difficulty 'hard' must exist");
    let parse = t.elapsed();
    assert_eq!(notes.player_notes.len(), sc.notes_per_side);
    assert_eq!(notes.opponent_notes.len(), sc.notes_per_side);

    let mut params = PlayStateParams {
        bot_play_mode: true,
        ..Default::default()
    };
    params.chart.player_notes = notes.player_notes;
    params.chart.opponent_notes = notes.opponent_notes;
    params.chart.length_ms = notes.length_ms;

    let t = Instant::now();
    let mut state = PlayState::new(params);
    let setup = t.elapsed();

    let t = Instant::now();
    let pool_caps = warm_pool_counts(&state.player_strumline);
    let pool_sizing = t.elapsed();

    state.start_song();
    state.audio_finished = true;
    let mut playlist = PlayStatePlaylist::default();
    let end_ms = state.chart.length_ms;
    let mut frame_times = Vec::with_capacity((end_ms / 1000.0 / FRAME_S) as usize + 1);
    let mut peak_window = 0;
    let mut hooks = 0;
    let mut frame = 0_u64;
    loop {
        let pos_ms = frame as f64 * FRAME_S * 1000.0;
        if pos_ms > end_ms {
            break;
        }
        let t = Instant::now();
        state.update(FRAME_S, Some(pos_ms), &mut playlist);
        frame_times.push(t.elapsed());
        for strum in [&state.player_strumline, &state.opponent_strumline] {
            peak_window = peak_window.max(
                strum
                    .next_note_index
                    .saturating_sub(strum.active_start_index),
            );
        }
        // The Bevy systems drain these every frame in the real game.
        hooks += state.pending_hooks.len();
        state.pending_hooks.clear();
        state.pending_popups.clear();
        state.pending_shader_events.clear();
        state.pending_event_commands.clear();
        for strum in [&mut state.player_strumline, &mut state.opponent_strumline] {
            strum.pending_splashes.clear();
            strum.pending_hold_covers.clear();
            strum.pending_char_events.clear();
        }
        frame += 1;
    }
    let frame_total = frame_times.iter().sum();
    frame_times.sort_unstable();
    let pct = |p: f64| {
        frame_times
            .get(((frame_times.len() as f64 - 1.0) * p) as usize)
            .copied()
            .unwrap_or_default()
    };

    let total_notes = state.tallies.total_notes;
    let hit = state.tallies.total_notes_hit;
    let missed = state.tallies.missed;

    // Scripts that spawn notes at runtime go through `add_dynamic_note`.
    let dynamic_inserts = 200;
    let t = Instant::now();
    for i in 0..dynamic_inserts {
        state.add_dynamic_note(5_000.0 + i as f64 * 7.0, i % KEY_COUNT, 0.0, None, None);
    }
    let dynamic_insert_total = t.elapsed();

    Report {
        json_bytes: json.len(),
        parse,
        setup,
        pool_sizing,
        pool_caps,
        frames: frame_times.len(),
        frame_total,
        frame_p50: pct(0.50),
        frame_p99: pct(0.99),
        frame_max: frame_times.last().copied().unwrap_or_default(),
        peak_window,
        hooks,
        total_notes,
        hit,
        missed,
        dynamic_inserts,
        dynamic_insert_total,
    }
}

fn print_report(sc: Scenario, r: &Report) {
    let total = sc.notes_per_side * 2;
    let sprite_mib = (total * size_of::<NoteSprite>()) as f64 / (1024.0 * 1024.0);
    let data_mib = (total * size_of::<SongNoteData>()) as f64 / (1024.0 * 1024.0);
    println!("== {} ==", sc.name);
    println!(
        "  notes: {total} ({} nps/side), notes.json: {:.1} MiB",
        sc.nps_per_side,
        r.json_bytes as f64 / (1024.0 * 1024.0)
    );
    println!("  parse (chart_notes_from_json): {:?}", r.parse);
    println!("  PlayState::new (regen_note_data): {:?}", r.setup);
    println!(
        "  memory: chart Vec<SongNoteData> {data_mib:.1} MiB + strumline Vec<NoteSprite> \
         {sprite_mib:.1} MiB (+ kind strings); SongNoteData {} B, NoteSprite {} B",
        size_of::<SongNoteData>(),
        size_of::<NoteSprite>()
    );
    println!(
        "  warm_pool_counts: {:?} -> pools (notes {}, holds {}); peak visible window {} notes",
        r.pool_sizing, r.pool_caps.0, r.pool_caps.1, r.peak_window
    );
    println!(
        "  gameplay: {} frames, total {:?}, mean {:?}, p50 {:?}, p99 {:?}, max {:?}",
        r.frames,
        r.frame_total,
        r.frame_total / r.frames.max(1) as u32,
        r.frame_p50,
        r.frame_p99,
        r.frame_max
    );
    println!(
        "  botplay: {} scoreable, {} hit, {} missed; {} script hooks queued ({:.0}/s)",
        r.total_notes,
        r.hit,
        r.missed,
        r.hooks,
        r.hooks as f64 / (r.frames as f64 * FRAME_S)
    );
    println!(
        "  add_dynamic_note: {} inserts in {:?} ({:?} each)",
        r.dynamic_inserts,
        r.dynamic_insert_total,
        r.dynamic_insert_total / r.dynamic_inserts.max(1) as u32
    );
}

fn check(sc: Scenario, r: &Report) {
    print_report(sc, r);
    assert_eq!(r.total_notes as usize, sc.notes_per_side, "{}", sc.name);
    assert_eq!(
        r.hit + r.missed,
        r.total_notes,
        "{}: every note must be judged by the end of the song",
        sc.name
    );
    // Retired notes must leave the active window: it covers the render distance (1.6 s),
    // the hit window and hold tails, not the whole song.
    let window_cap = (sc.nps_per_side * 3.0).ceil() as usize + 16;
    assert!(
        r.peak_window <= window_cap,
        "{}: active window grew to {} notes (cap {window_cap})",
        sc.name,
        r.peak_window
    );
}

#[test]
fn chart_scale_osu_heavy_is_fully_judged() {
    check(OSU_HEAVY, &run(OSU_HEAVY));
}

#[test]
#[ignore = "slow benchmark; run in release with `--include-ignored --nocapture`"]
fn chart_scale_dnb_heavy() {
    check(DNB_HEAVY, &run(DNB_HEAVY));
}

#[test]
#[ignore = "slow benchmark; run in release with `--include-ignored --nocapture`"]
fn chart_scale_troll_200k() {
    check(TROLL_200K, &run(TROLL_200K));
}

#[test]
#[ignore = "slow benchmark; run in release with `--include-ignored --nocapture`"]
fn chart_scale_meme_1m() {
    check(MEME_1M, &run(MEME_1M));
}
