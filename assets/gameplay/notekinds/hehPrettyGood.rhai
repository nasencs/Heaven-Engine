// Tankman "Heh Pretty Good" note kind script (ported from hehPrettyGood.hxc to heaven-engine Rhai)

fn on_create() {
    register_notekind("hehPrettyGood", #{
        description: "Tankman Heh Pretty Good (Week 7)",
        no_anim: true
    });
}

fn on_opp_hit(ev) {
    if ev.get("kind") == "hehPrettyGood" {
        ev.set("play_anim", false);
    }
}

fn on_hit(ev) {
    if ev.get("kind") == "hehPrettyGood" {
        ev.set("play_anim", false);
    }
}
