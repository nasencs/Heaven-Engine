// Tankman "Ugh" note kind script (ported from ugh.hxc to heaven-engine Rhai)

fn on_create() {
    register_notekind("ugh", #{
        description: "Tankman Ugh (Week 7)",
        no_anim: true
    });
}

fn on_opp_hit(ev) {
    if ev.get("kind") == "ugh" {
        ev.set("play_anim", false);
    }
}

fn on_hit(ev) {
    if ev.get("kind") == "ugh" {
        ev.set("play_anim", false);
    }
}
