// Tankman Battlefield (Erect) stage script (ported from tankmanBattlefieldErect.hxc to heaven-engine Rhai)

// The bloody mask is passed from the start, as V-Slice's `loadAltMask` does in `addCharacter`:
// it is 8192x4096, and loading it on `EnableMask` stalled the game and hid Tankman until it
// arrived. The engine keeps it switched off until the `EnableMask` event
// (`StageShaderRuntime::tankman_alt_mask`), so the event needs no script work.
fn apply_tankman_shaders() {
    // AdjustColor order in set_drop_shadow is (hue, saturation, brightness, contrast).
    // Original HScript setAdjustColor(-46, -38, -25, -20) is (brightness, hue, contrast, saturation).
    set_drop_shadow("bf", "#DFEF3C", 90.0, 15.0, 1.0, 0.1, -38.0, -20.0, -46.0, -25.0, "", 0.5);

    let gf_id = char_id("gf");
    if gf_id == "gf-tankmen" {
        set_drop_shadow("gf", "#DFEF3C", 90.0, 15.0, 1.0, 0.1, -38.0, -20.0, -46.0, -25.0, "gameplay/stages/tankmanBattlefieldErect/masks/mask-gf-tankmen.png", 0.4);
    } else if gf_id == "nene-tankmen" {
        set_drop_shadow("gf", "#DFEF3C", 90.0, 15.0, 1.0, 0.1, -38.0, -20.0, -46.0, -25.0, "gameplay/stages/tankmanBattlefieldErect/masks/mask-nene-tankmen.png", 0.4);
    } else {
        set_drop_shadow("gf", "#DFEF3C", 90.0, 15.0, 1.0, 0.1, -38.0, -20.0, -46.0, -25.0, "", 0.5);
    }

    let dad_id = char_id("dad");
    if dad_id == "tankman-bloody" {
        set_drop_shadow("dad", "#DFEF3C", 25.0, 15.0, 1.0, 0.3, -38.0, -20.0, -46.0, -25.0, "gameplay/stages/tankmanBattlefieldErect/masks/mask-tankman-bloody.png", 1.0);
    } else {
        set_drop_shadow("dad", "#DFEF3C", 25.0, 15.0, 1.0, 0.3, -38.0, -20.0, -46.0, -25.0, "", 0.5);
    }
}

fn on_create() {
    apply_tankman_shaders();
}

fn on_beat() {
    if rand_int(0, 99) < 2 {
        play_anim("sniper", "sip");
    }
}

fn on_game_over() {
    clear_shader("bf");
}

fn on_retry() {
    apply_tankman_shaders();
}
