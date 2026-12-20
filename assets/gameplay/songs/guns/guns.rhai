// Guns song script (ported from guns.hxc to heaven-engine Rhai)

fn on_create() {
    this.has_played_cutscene = false;
}

fn on_retry() {
    this.has_played_cutscene = true;
}

fn on_countdown_start(ev) {
    if !story_mode() { return; }
    if !this.has_played_cutscene && cutscenes_enabled() {
        this.has_played_cutscene = true;
        ev.cancel();
        play_video("gameplay/songs/guns/cutscene.mkv", "starting");
    }
}
