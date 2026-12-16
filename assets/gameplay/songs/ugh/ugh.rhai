// Ugh song script (ported from ugh.hxc to heaven-engine Rhai)

fn onCreate() {
    this.has_played_cutscene = false;
}

fn onSongRetry() {
    this.has_played_cutscene = true;
}

fn onCountdownStart(ev) {
    if !story_mode() { return; }
    if !this.has_played_cutscene {
        this.has_played_cutscene = true;
        ev.cancel();
        play_video("gameplay/songs/ugh/cutscene.mkv", "starting");
    }
}
