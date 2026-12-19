// Boyfriend (Pixel) character script (ported from bf-pixel.hxc)

fn on_create() {
    this.shader_cleared = false;
    set_gameover_suffix("-pixel");
    global_set("pause_music_suffix", "-pixel");
}

fn on_retry() {
    this.shader_cleared = false;
}

fn on_game_over() {
    if char_id("bf") == "bf-pixel" {
        clear_shader("bf");
        this.shader_cleared = true;
    }
}

fn on_update() {
    if !this.shader_cleared && char_id("bf") == "bf-pixel" && char_anim("bf") == "firstDeath" {
        clear_shader("bf");
        this.shader_cleared = true;
    }
}
