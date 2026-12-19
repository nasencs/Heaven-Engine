// Pico (Christmas) character script (ported from pico-christmas.hxc)

fn on_create() {
    import "gameplay/characters/pico-playable/CasingSprite" as casing_mod;
    this.casing = casing_mod::new_casing_state();
    set_gameover_suffix("-pico");
    global_set("pause_music_suffix", "-pico");
}

fn on_retry() {
    import "gameplay/characters/pico-playable/CasingSprite" as casing_mod;
    this.casing = casing_mod::clear_casings();
}

fn on_hit(ev) {
    import "gameplay/characters/pico-playable/pico-playable" as pico_base;
    if char_id("bf") == "pico-christmas" {
        if pico_base::handle_pico_note_hit("bf", ev) { this.casing.pending_rolls += 1; }
    }
}

fn on_opp_hit(ev) {
    import "gameplay/characters/pico-playable/pico-playable" as pico_base;
    if char_id("dad") == "pico-christmas" {
        if pico_base::handle_pico_note_hit("dad", ev) { this.casing.pending_rolls += 1; }
    }
}

fn on_miss(ev) {
    import "gameplay/characters/pico-playable/pico-playable" as pico_base;
    if char_id("bf") == "pico-christmas" {
        pico_base::handle_pico_note_miss("bf", ev);
    }
}
