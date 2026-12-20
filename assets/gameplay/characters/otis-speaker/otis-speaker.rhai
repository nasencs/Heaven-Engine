// Otis (Speaker) character script (ported from otis-speaker.hxc)

fn find_slot(id) {
    if char_id("gf") == id { return "gf"; }
    if char_id("dad") == id { return "dad"; }
    if char_id("bf") == id { return "bf"; }
    ""
}

fn sort_notes(list) {
    let i = 1;
    while i < list.len() {
        let cur = list[i];
        let j = i - 1;
        while j >= 0 && list[j].t > cur.t {
            list[j + 1] = list[j];
            j -= 1;
        }
        list[j + 1] = cur;
        i += 1;
    }
    list
}

fn load_otis_timings() {
    let empty = [];
    let s = song();
    if s == "" { return empty; }
    let v = variation();
    let candidates = [];
    let keys = [];
    if v != "" && v != "default" {
        candidates.push("gameplay/songs/" + s + "/chart-" + v + "/notes.json");
        candidates.push("gameplay/songs/" + s + "/" + v + "/notes.json");
        keys.push(v + "-picospeaker");
    }
    candidates.push("gameplay/songs/" + s + "/chart/notes.json");
    keys.push("picospeaker");

    let notes = ();
    for path in candidates {
        if file_exists(path) {
            for k in keys {
                notes = read_json(path, k);
                if notes != () { break; }
            }
            if notes != () { break; }
        }
    }
    if notes == () { return empty; }

    let list = [];
    for item in notes {
        let t = item["t"];
        if t == () { t = item["time"]; }
        let d = item["d"];
        if d == () { d = item["data"]; }
        if t != () && d != () {
            list.push(#{ t: t * 1.0, d: d });
        }
    }
    sort_notes(list)
}

// otis-speaker.json `offsets`: V-Slice places the muzzle flash from the character's `x`, which
// is the drawn top-left minus these offsets.
// (Rhai functions cannot read top-level constants, hence the helper functions.)
fn otis_offsets() { [-13.0, -132.0] }
fn muzzle_id() { "otis_muzzle_flash" }
// Frames 0-1 of each flash are additive (`blend = 0`), as in `updateMuzzle()`.
fn muzzle_add_s() { 2.0 / 24.0 }

fn spawn_muzzle_flash(target) {
    spawn_sparrow(
        muzzle_id(),
        "gameplay/characters/otis-speaker/otis-flashes",
        0.0,
        0.0,
        char_z(target) - 0.01,
        [
            #{ name: "shoot1", prefix: "shoot back0", fps: 24.0, looped: false },
            #{ name: "shoot2", prefix: "shoot back low0", fps: 24.0, looped: false },
            #{ name: "shoot3", prefix: "shoot forward0", fps: 24.0, looped: false },
            #{ name: "shoot4", prefix: "shoot forward low0", fps: 24.0, looped: false }
        ]
    );
    prop_visible(muzzle_id(), false);
}

// `playPicoAnimation` in otis-speaker.hxc: the flash position per direction, from Otis's `x`/`y`.
fn fire_muzzle_flash(target, dir) {
    let tl = char_top_left(target);
    let off = otis_offsets();
    let x = tl[0] - off[0];
    let y = tl[1] - off[1];
    let pos = if dir == 0 {
        [x + 950.0, y]
    } else if dir == 1 {
        [x + 950.0, y - 50.0]
    } else if dir == 2 {
        [x - 350.0, y - 50.0]
    } else {
        [x - 350.0, y - 100.0]
    };
    prop_pos(muzzle_id(), pos[0], pos[1]);
    set_blend(muzzle_id(), "add");
    prop_visible(muzzle_id(), true);
    play_anim(muzzle_id(), "shoot" + (dir + 1), true);
}

fn on_create() {
    import "gameplay/characters/nene/ABotAtlasSprite" as abot_mod;
    import "gameplay/characters/nene/ABotVisualizer" as viz_mod;
    this.shoot_notes = load_otis_timings();
    this.shoot_idx = 0;
    this.last_now_ms = 0.0;
    this.muzzle_s = -1.0;
    this.abot = abot_mod::new_abot_state("otis-speaker");
    this.viz = viz_mod::new_viz_state(false);
    let target = find_slot("otis-speaker");
    if target != "" {
        let ab = abot_mod::spawn_abot(target, 170.0, 455.0);
        viz_mod::spawn_viz(ab[0], ab[1], ab[2], false);
        spawn_muzzle_flash(target);
    }
}

fn on_song_start() {
    import "gameplay/characters/nene/ABotVisualizer" as viz_mod;
    this.viz = viz_mod::start_viz(this.viz);
}

fn on_retry() {
    import "gameplay/characters/nene/ABotVisualizer" as viz_mod;
    this.shoot_idx = 0;
    this.last_now_ms = 0.0;
    this.muzzle_s = -1.0;
    if prop_exists(muzzle_id()) {
        prop_visible(muzzle_id(), false);
    }
    this.viz = viz_mod::reset_viz(this.viz);
}

fn on_song_end() {
    import "gameplay/characters/nene/ABotVisualizer" as viz_mod;
    this.viz = viz_mod::reset_viz(this.viz);
}

fn on_update() {
    import "gameplay/characters/nene/ABotVisualizer" as viz_mod;
    viz_mod::pulse_viz(this.viz);
    let target = find_slot("otis-speaker");
    if target == "" { return; }
    let now_ms = time();
    if now_ms < this.last_now_ms - 50.0 {
        this.shoot_idx = 0;
    }
    this.last_now_ms = now_ms;

    let latest_dir = ();
    while this.shoot_idx < this.shoot_notes.len() {
        let note = this.shoot_notes[this.shoot_idx];
        if note.t > now_ms { break; }
        this.shoot_idx += 1;
        latest_dir = note.d;
    }
    if latest_dir != () {
        let dir = latest_dir;
        if dir < 0 { dir = 0; }
        if dir > 3 { dir = 3; }
        play_anim(target, "shoot" + (dir + 1));
        if prop_exists(muzzle_id()) {
            fire_muzzle_flash(target, dir);
            this.muzzle_s = 0.0;
        }
    }

    if this.muzzle_s >= 0.0 && prop_exists(muzzle_id()) {
        let was_add = this.muzzle_s < muzzle_add_s();
        this.muzzle_s += dt();
        if was_add && this.muzzle_s >= muzzle_add_s() {
            set_blend(muzzle_id(), "normal");
        }
        if prop_anim_done(muzzle_id()) && this.muzzle_s > muzzle_add_s() {
            prop_visible(muzzle_id(), false);
            this.muzzle_s = -1.0;
        }
    }
}

fn on_beat() {
    import "gameplay/characters/nene/ABotAtlasSprite" as abot_mod;
    import "gameplay/characters/nene/ABotVisualizer" as viz_mod;
    abot_mod::dance_abot();
    viz_mod::pulse_viz(this.viz);
}

fn on_event(ev) {
    import "gameplay/characters/nene/ABotAtlasSprite" as abot_mod;
    this.abot = abot_mod::on_FocusCamera(this.abot, ev);
}

fn on_hit(ev) {
    import "gameplay/characters/nene/ABotVisualizer" as viz_mod;
    viz_mod::pulse_viz(this.viz);
}
