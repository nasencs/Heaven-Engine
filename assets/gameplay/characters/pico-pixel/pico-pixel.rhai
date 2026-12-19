// Pico (Pixel) character script (ported from pico-pixel.hxc)

fn on_create() {
    import "gameplay/characters/pico-playable/CasingSprite" as casing_mod;
    this.casing = casing_mod::new_casing_state();
    this.shader_cleared = false;
    set_gameover_suffix("-pixel-pico");
    global_set("pause_music_suffix", "-pixel");
}

fn on_retry() {
    import "gameplay/characters/pico-playable/CasingSprite" as casing_mod;
    this.casing = casing_mod::clear_casings();
    this.shader_cleared = false;
}

fn on_game_over() {
    if char_id("bf") == "pico-pixel" {
        clear_shader("bf");
        this.shader_cleared = true;
    }
}

fn on_update() {
    if !this.shader_cleared && char_id("bf") == "pico-pixel" && char_anim("bf") == "firstDeath" {
        clear_shader("bf");
        this.shader_cleared = true;
    }
}

fn on_hit(ev) {
    import "gameplay/characters/pico-playable/pico-playable" as pico_base;
    if char_id("bf") == "pico-pixel" {
        if pico_base::handle_pico_note_hit("bf", ev) { this.casing.pending_rolls += 1; }
    }
}

fn on_opp_hit(ev) {
    import "gameplay/characters/pico-playable/pico-playable" as pico_base;
    if char_id("dad") == "pico-pixel" {
        if pico_base::handle_pico_note_hit("dad", ev) { this.casing.pending_rolls += 1; }
    }
}

fn on_miss(ev) {
    import "gameplay/characters/pico-playable/pico-playable" as pico_base;
    if char_id("bf") == "pico-pixel" {
        pico_base::handle_pico_note_miss("bf", ev);
    }
}
