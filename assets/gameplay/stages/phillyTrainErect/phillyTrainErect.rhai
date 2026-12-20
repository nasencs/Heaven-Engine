// Philly Train (Erect) stage script (ported from phillyTrainErect.hxc to heaven-engine Rhai)

const TRAIN_SOUND = "gameplay/stages/phillyTrain/sounds/train-passes.ogg";
const TRAIN_FRAME_TIME = 0.041666666666666664;
const TRAIN_START_X = 1480.0;

const CUTSCENE_PICO_ASSET = "gameplay/stages/phillyTrainErect/pico-doppelganger";
const CUTSCENE_BLOOD_ASSET = "gameplay/stages/phillyTrainErect/blood-pool";
const CUTSCENE_CIGARETTE_ASSET = "gameplay/stages/phillyTrainErect/cigarette";
const CUTSCENE_SOUND_DIR = "gameplay/stages/phillyTrainErect/cutscene";

fn cleanup_philly_cutscene() {
    for id in [
        "philly_pico_player",
        "philly_pico_opponent",
        "philly_blood_pool",
        "philly_cigarette",
        "philly_skip_txt"
    ] {
        if prop_exists(id) {
            despawn(id);
        }
    }
    stop_snd("philly_cutscene_music");
    char_visible("bf", true);
    char_visible("dad", true);
}

// V-Slice `getBoyfriend().x` / `.y`: the character sprite's position, which Flixel draws at
// `x + offsets * scale`. `char_top_left` is that drawn point; `char_pos` is the stage anchor at
// the feet, which put the doppelgangers, blood pool and cigarette far below the camera.
fn char_sprite_xy(slot) {
    let tl = char_top_left(slot);
    let id = char_id(slot);
    let json = "gameplay/characters/" + id + "/" + id + ".json";
    let off = read_json(json, "offsets");
    if off == () || off.len() < 2 {
        off = [0.0, 0.0];
    }
    let scale = read_json(json, "scale");
    if scale == () {
        scale = 1.0;
    }
    [tl[0] - off[0] * scale, tl[1] - off[1] * scale]
}

fn on_create() {
    this.light_colors = ["#B66F43", "#329A6D", "#932C28", "#2663AC", "#502D64"];
    this.train_enabled = true;
    this.train_moving = false;
    this.train_frame_timing = 0.0;
    this.train_cars = 8;
    this.train_finishing = false;
    this.train_cooldown = 0;
    this.train_sound_ms = 0.0;
    this.started_moving = false;
    this.train_x = TRAIN_START_X;
    this.cur_light = 0;
    this.light_alpha = 1.0;

    this.has_played_cutscene = false;
    this.cutscene_active = false;
    this.cutscene_skipped = false;
    this.skip_locked = false;
    this.can_skip_cutscene = false;
    this.skip_prompt_shown = false;
    this.player_shoots = false;
    this.explode = true;
    this.shooter_pos = [0.0, 0.0];
    this.cigarette_focus = [0.0, 0.0];
    cleanup_philly_cutscene();

    set_prop("train", "x", TRAIN_START_X);

    set_building("lights", 1.0);
    set_adjust_color("train", -26.0, -16.0, -5.0, 0.0);
    set_adjust_color("bf", -26.0, -16.0, -5.0, 0.0);
    set_adjust_color("dad", -26.0, -16.0, -5.0, 0.0);
    set_adjust_color("gf", -26.0, -16.0, -5.0, 0.0);
}

fn on_countdown_start(ev) {
    if !this.has_played_cutscene && char_id("bf") == "pico-playable" && cutscenes_enabled() {
        this.has_played_cutscene = true;
        ev.cancel();
        hud_visible(false);
        hud_fade(0.0, 0.0);

        this.cutscene_active = true;
        this.cutscene_skipped = false;
        this.skip_locked = false;
        this.can_skip_cutscene = false;
        this.skip_prompt_shown = false;
        this.player_shoots = rand_int(0, 1) == 1;
        this.explode = rand_int(0, 99) < 8;

        set_cutscene(true);
        set_can_pause(false);

        let bf_pos = char_sprite_xy("bf");
        let dad_pos = char_sprite_xy("dad");
        let bf_focus = char_focus("bf");
        let dad_focus = char_focus("dad");
        let bf_z = char_z("bf");
        let dad_z = char_z("dad");

        let player_z = bf_z + 1.0;
        let opponent_z = player_z + 1.0;
        let blood_z = player_z - 1.0;
        let cigarette_z = dad_z - 1.0;
        let cigarette_flip_x = false;
        let blood_pos = [0.0, 0.0];
        let cigarette_sprite_pos = [0.0, 0.0];
        let cigarette_focus = [0.0, 0.0];
        let shooter_pos = [0.0, 0.0];

        if this.player_shoots {
            opponent_z = player_z - 1.0;
            blood_z = opponent_z - 1.0;
            cigarette_z = dad_z - 2.0;
            cigarette_flip_x = true;
            blood_pos = [dad_pos[0] - 30.0, dad_pos[1] + 460.0];
            cigarette_sprite_pos = [bf_pos[0] - 10.0, bf_pos[1] + 260.0];
            shooter_pos = [bf_focus[0], bf_focus[1]];
            cigarette_focus = [dad_focus[0], dad_focus[1]];
        } else {
            blood_pos = [bf_pos[0] + 640.0, bf_pos[1] + 460.0];
            cigarette_sprite_pos = [bf_pos[0] - 350.0, bf_pos[1] + 260.0];
            shooter_pos = [dad_focus[0], dad_focus[1]];
            cigarette_focus = [bf_focus[0], bf_focus[1]];
        }
        this.shooter_pos = shooter_pos;
        this.cigarette_focus = cigarette_focus;
        let mid = [
            (shooter_pos[0] + cigarette_focus[0]) * 0.5,
            (shooter_pos[1] + cigarette_focus[1]) * 0.5
        ];

        spawn_atlas(
            "philly_pico_player",
            CUTSCENE_PICO_ASSET,
            bf_pos[0] - 402.0,
            bf_pos[1] - 144.0,
            player_z,
            [
                #{ name: "shootPlayer", prefix: "shootPlayer", fps: 24.0, looped: false },
                #{ name: "explodePlayer", prefix: "explodePlayer", fps: 24.0, looped: false },
                #{ name: "loopPlayer", prefix: "loopPlayer", fps: 24.0, looped: true },
                #{ name: "cigarettePlayer", prefix: "cigarettePlayer", fps: 24.0, looped: false }
            ]
        );
        spawn_atlas(
            "philly_pico_opponent",
            CUTSCENE_PICO_ASSET,
            dad_pos[0] - 333.0,
            dad_pos[1] - 144.5,
            opponent_z,
            [
                #{ name: "shootOpponent", prefix: "shootOpponent", fps: 24.0, looped: false },
                #{ name: "explodeOpponent", prefix: "explodeOpponent", fps: 24.0, looped: false },
                #{ name: "loopOpponent", prefix: "loopOpponent", fps: 24.0, looped: true },
                #{ name: "cigaretteOpponent", prefix: "cigaretteOpponent", fps: 24.0, looped: false }
            ]
        );
        spawn_atlas(
            "philly_blood_pool",
            CUTSCENE_BLOOD_ASSET,
            blood_pos[0],
            blood_pos[1],
            blood_z,
            [#{ name: "poolAnim", prefix: "poolAnim", fps: 24.0, looped: false }]
        );
        prop_visible("philly_blood_pool", false);
        spawn_sparrow(
            "philly_cigarette",
            CUTSCENE_CIGARETTE_ASSET,
            cigarette_sprite_pos[0],
            cigarette_sprite_pos[1],
            cigarette_z,
            [#{ name: "cigarette spit", prefix: "cigarette spit", fps: 24.0, looped: false }]
        );
        prop_visible("philly_cigarette", false);
        if cigarette_flip_x {
            prop_flip("philly_cigarette", true, false);
        }

        char_visible("bf", false);
        char_visible("dad", false);

        spawn_hud_text(
            "philly_skip_txt",
            "Skip [Enter]",
            1248.0,
            696.0,
            90.0,
            28.0,
            "#FFFFFFFF",
            "br"
        );
        text_font("philly_skip_txt", "VCR OSD Mono.ttf");
        set_prop("philly_skip_txt", "alpha", 0.0);

        let music_path = if this.explode {
            "gameplay/stages/phillyTrainErect/cutscene/cutscene/cutscene2.ogg"
        } else {
            "gameplay/stages/phillyTrainErect/cutscene/cutscene/cutscene.ogg"
        };
        play_snd("philly_cutscene_music", music_path, 1.0, false);

        if this.player_shoots {
            play_anim("philly_pico_player", "shootPlayer");
            if this.explode {
                play_anim("philly_pico_opponent", "explodeOpponent");
                after(268.0 / 24.0, "philly_loop_opponent");
            } else {
                play_anim("philly_pico_opponent", "cigaretteOpponent");
            }
        } else {
            play_anim("philly_pico_opponent", "shootOpponent");
            if this.explode {
                play_anim("philly_pico_player", "explodePlayer");
                after(268.0 / 24.0, "philly_loop_player");
            } else {
                play_anim("philly_pico_player", "cigarettePlayer");
            }
        }

        after(0.3, "philly_cutscene_sound", CUTSCENE_SOUND_DIR + "/pico-gasp.ogg");
        after(6.29, "philly_cutscene_sound", CUTSCENE_SOUND_DIR + "/pico-shoot.ogg");
        after(10.33, "philly_cutscene_sound", CUTSCENE_SOUND_DIR + "/pico-spin.ogg");
        if this.explode {
            after(3.7, "philly_cutscene_sound", CUTSCENE_SOUND_DIR + "/pico-cigarette-2.ogg");
            after(8.75, "philly_cutscene_sound", CUTSCENE_SOUND_DIR + "/pico-explode.ogg");
        } else {
            after(3.7, "philly_cutscene_sound", CUTSCENE_SOUND_DIR + "/pico-cigarette-1.ogg");
        }

        stop_cam();
        set_cam_target_offset(0.0, 0.0);
        set_zoom(stage_zoom());
        set_cam_follow(mid[0], mid[1]);
        after(4.0, "philly_cam_cigarette");
        after(6.3, "philly_cam_shooter");
        after(8.75, "philly_lock_camera_and_skip");
        after(11.2, "philly_blood_pool_anim");
        after(11.5, "philly_cigarette_spit");
        after(13.0, "philly_finish_cutscene");
    } else {
        this.has_played_cutscene = true;
        this.cutscene_active = false;
        this.cutscene_skipped = true;
        this.can_skip_cutscene = false;
    }
}

fn philly_cutscene_sound(path) {
    if !this.cutscene_active || this.cutscene_skipped {
        return;
    }
    sfx(path, 1.0);
}

fn philly_cam_cigarette() {
    if !this.cutscene_active || this.cutscene_skipped {
        return;
    }
    let p = this.cigarette_focus;
    set_cam_follow(p[0], p[1]);
}

fn philly_cam_shooter() {
    if !this.cutscene_active || this.cutscene_skipped {
        return;
    }
    let p = this.shooter_pos;
    set_cam_follow(p[0], p[1]);
}

fn philly_loop_player() {
    if !this.cutscene_active || this.cutscene_skipped {
        return;
    }
    if prop_exists("philly_pico_player") {
        play_anim("philly_pico_player", "loopPlayer");
    }
}

fn philly_loop_opponent() {
    if !this.cutscene_active || this.cutscene_skipped {
        return;
    }
    if prop_exists("philly_pico_opponent") {
        play_anim("philly_pico_opponent", "loopOpponent");
    }
}

fn philly_lock_camera_and_skip() {
    if !this.cutscene_active || this.cutscene_skipped {
        return;
    }
    this.skip_locked = true;
    this.can_skip_cutscene = false;
    if prop_exists("philly_skip_txt") {
        tween("philly_skip_txt", "alpha", 0.0, 0.5, "quadIn");
    }
    let p = this.cigarette_focus;
    set_cam_follow(p[0], p[1]);
    if this.explode {
        play_anim("gf", "drop70", true);
    }
}

fn philly_blood_pool_anim() {
    if !this.cutscene_active || this.cutscene_skipped {
        return;
    }
    if this.explode && prop_exists("philly_blood_pool") {
        prop_visible("philly_blood_pool", true);
        play_anim("philly_blood_pool", "poolAnim");
    }
}

fn philly_cigarette_spit() {
    if !this.cutscene_active || this.cutscene_skipped {
        return;
    }
    if !this.explode && prop_exists("philly_cigarette") {
        prop_visible("philly_cigarette", true);
        play_anim("philly_cigarette", "cigarette spit");
    }
}

fn philly_finish_cutscene() {
    if !this.cutscene_active || this.cutscene_skipped {
        return;
    }
    this.cutscene_active = false;
    this.has_played_cutscene = true;
    stop_snd("philly_cutscene_music");

    if this.explode {
        if this.player_shoots {
            cleanup_philly_cutscene();
            set_cutscene(false);
            set_can_pause(true);
            lock_keys(false);
            hud_visible(true);
            countdown("start");
        } else {
            if prop_exists("philly_pico_opponent") {
                prop_visible("philly_pico_opponent", false);
            }
            lock_keys(true);
            char_visible("dad", true);
            after(1.0, "philly_tragic_fade_out");
            after(2.0, "philly_tragic_finish");
        }
    } else {
        cleanup_philly_cutscene();
        set_cutscene(false);
        set_can_pause(true);
        lock_keys(false);
        hud_visible(true);
        countdown("start");
    }
}

fn philly_tragic_fade_out() {
    if this.cutscene_skipped {
        return;
    }
    fade("#FF000000", 1.0, false, true);
}

fn philly_tragic_finish() {
    if this.cutscene_skipped {
        return;
    }
    fade("#FF000000", 0.5, true, true);
    cleanup_philly_cutscene();
    set_cutscene(false);
    set_can_pause(true);
    lock_keys(false);
    hud_visible(true);
    end_song();
}

fn philly_enable_skip() {
    if this.cutscene_active && !this.cutscene_skipped {
        this.can_skip_cutscene = true;
    }
}

fn philly_finish_skip() {
    if !this.cutscene_skipped {
        return;
    }
    this.cutscene_active = false;
    this.skip_locked = true;
    stop_snd("philly_cutscene_music");
    fade("#FF000000", 0.5, true, true);
    cleanup_philly_cutscene();
    set_cutscene(false);
    set_can_pause(true);
    lock_keys(false);
    hud_visible(true);
    countdown("start");
}

fn on_song_start() {
    if this.explode && this.player_shoots {
        o_vocal_vol(0.0);
    }
}

fn on_opp_hit(ev) {
    if this.explode && this.player_shoots {
        ev.cancel();
        o_vocal_vol(0.0);
    }
}

fn on_update() {
    let elapsed = dt();

    if this.cutscene_active && !this.cutscene_skipped && !this.skip_locked {
        if ctrl_hit("CUTSCENE_ADVANCE") {
            if !this.can_skip_cutscene {
                if !this.skip_prompt_shown {
                    this.skip_prompt_shown = true;
                    tween("philly_skip_txt", "alpha", 1.0, 0.5, "quadOut");
                    after(0.5, "philly_enable_skip");
                }
            } else {
                this.cutscene_skipped = true;
                this.explode = false;
                this.can_skip_cutscene = false;
                fade("#FF000000", 0.5, false, true);
                if prop_exists("philly_skip_txt") {
                    tween("philly_skip_txt", "alpha", 0.0, 0.5, "linear");
                }
                after(0.5, "philly_finish_skip");
            }
        }
    }

    if this.light_alpha > 0.0 {
        this.light_alpha -= (beat_ms() / 1000.0) * elapsed * 1.5;
        if this.light_alpha < 0.0 {
            this.light_alpha = 0.0;
        }
        prop_alpha("lights", this.light_alpha);
    }

    if !this.train_enabled || !this.train_moving {
        return;
    }

    this.train_sound_ms += elapsed * 1000.0;
    this.train_frame_timing += elapsed;
    while this.train_frame_timing >= TRAIN_FRAME_TIME {
        this.train_frame_timing -= TRAIN_FRAME_TIME;
        if this.train_sound_ms < 4700.0 {
            continue;
        }

        if !this.started_moving {
            this.started_moving = true;
            gf_anim("hairBlow");
        }

        this.train_x -= 400.0;
        set_prop("train", "x", this.train_x);

        if this.train_x < -2000.0 && !this.train_finishing {
            this.train_x = -1150.0;
            set_prop("train", "x", this.train_x);
            this.train_cars -= 1;
            if this.train_cars <= 0 {
                this.train_finishing = true;
            }
        }

        if this.train_x < -4000.0 && this.train_finishing {
            if this.started_moving {
                gf_anim("hairFall");
            }
            this.train_x = TRAIN_START_X;
            set_prop("train", "x", this.train_x);
            this.train_moving = false;
            this.train_cars = 8;
            this.train_finishing = false;
            this.started_moving = false;
            this.train_sound_ms = 0.0;
        }
    }
}

fn on_beat() {
    let b = beat();

    if this.train_enabled {
        if !this.train_moving {
            this.train_cooldown += 1;
        }
        if b % 8 == 4 && rand_int(0, 99) < 30 && !this.train_moving && this.train_cooldown > 8 {
            this.train_cooldown = rand_int(-4, 0);
            this.train_moving = true;
            this.train_sound_ms = 0.0;
            sfx(TRAIN_SOUND);
        }
    }

    if b % 4 == 0 {
        this.cur_light = rand_int(0, this.light_colors.len() - 1);
        this.light_alpha = 1.0;
        prop_tint("lights", this.light_colors[this.cur_light]);
        prop_alpha("lights", 1.0);
    }
}

fn on_song_end() {
    this.train_moving = false;
    this.train_enabled = false;
    this.train_frame_timing = 0.0;
    this.train_cars = 8;
    this.train_finishing = false;
    this.train_cooldown = 0;
    this.train_sound_ms = 0.0;
    this.started_moving = false;
    this.train_x = TRAIN_START_X;
    set_prop("train", "x", TRAIN_START_X);
    gf_anim("danceLeft");
}

fn on_retry() {
    this.has_played_cutscene = true;
    this.cutscene_active = false;
    this.cutscene_skipped = true;
    this.skip_locked = true;
    this.can_skip_cutscene = false;
    cleanup_philly_cutscene();
    set_cutscene(false);
    set_can_pause(true);
    lock_keys(false);
    hud_visible(true);

    this.train_enabled = true;
    this.train_moving = false;
    this.train_frame_timing = 0.0;
    this.train_cars = 8;
    this.train_finishing = false;
    this.train_cooldown = 0;
    this.train_sound_ms = 0.0;
    this.started_moving = false;
    this.train_x = TRAIN_START_X;
    this.cur_light = 0;
    this.light_alpha = 1.0;
    set_prop("train", "x", TRAIN_START_X);
    prop_alpha("lights", 1.0);
    gf_anim("danceLeft");
}
