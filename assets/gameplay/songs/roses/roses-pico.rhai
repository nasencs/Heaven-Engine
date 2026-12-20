// Roses (Pico mix) song script (ported from roses-pico.hxc to heaven-engine Rhai)

fn on_create() {
    this.has_played_cutscene = false;
}

fn on_retry() {
    this.has_played_cutscene = true;
}

fn on_countdown_start(ev) {
    if !this.has_played_cutscene && cutscenes_enabled() {
        this.has_played_cutscene = true;
        ev.cancel();
        set_cutscene(true);
        hud_visible(false);
        sfx("gameplay/dialogue/boxes/roses/angry-appear.ogg", 1.0);
        start_dialogue("roses-pico");
    }
}
