// School stage script (ported from school.hxc to heaven-engine Rhai)
//
// V-Slice sets `getNamedProp('freaks').idleSuffix` in buildStage: the background girls dance
// with their scared animations during Roses. The prop's own beat dance then plays
// danceLeft-scared / danceRight-scared, so nothing has to be played by hand every beat.

fn apply_freaks_suffix() {
    prop_idle_suffix("freaks", if song() == "roses" { "-scared" } else { "" });
}

fn on_create() {
    apply_freaks_suffix();
}

// Stage props may still be spawning during onCreate; set it again before the first beat.
fn on_countdown_start(ev) {
    apply_freaks_suffix();
}

fn on_retry() {
    apply_freaks_suffix();
}
