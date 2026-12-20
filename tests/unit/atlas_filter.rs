use crate::core::render::animations::animate_atlas::{AnimateAtlas, AnimateTimelineLayer};

const PICO_LOSS: &str = "assets/gameplay/playable-characters/pico/results/graphics/results-shit";

fn filtered_elements(layers: &[AnimateTimelineLayer]) -> usize {
    layers
        .iter()
        .flat_map(|l| &l.frames)
        .flat_map(|f| &f.elements)
        .filter(|e| e.filters.is_some())
        .count()
}

/// Pico's loss animation blurs its glow symbols (`"F": {"BLF": …, "ACF": …}`): they are baked
/// into blurred sprites at load time instead of drawing as hard-edged shapes.
#[test]
fn blurred_symbols_are_baked_into_soft_sprites() {
    let atlas = AnimateAtlas::from_dir(PICO_LOSS).expect("load pico loss atlas");

    let remaining = filtered_elements(&atlas.main_layers)
        + atlas
            .symbols
            .values()
            .map(|l| filtered_elements(l))
            .sum::<usize>();
    assert_eq!(remaining, 0, "filtered instances left unbaked");

    let baked: Vec<_> = atlas
        .sprites
        .iter()
        .filter(|s| s.name.starts_with("__baked_filter_"))
        .collect();
    assert!(!baked.is_empty(), "no filtered sprite was baked");
    assert!(!atlas.baked_sheets.is_empty());

    // The glow blurred 25 px: most of its visible pixels are partly transparent.
    let disk = atlas.spritemap_count.max(1);
    let (partial, visible) = baked
        .iter()
        .filter_map(|s| {
            let sheet = atlas.baked_sheets.get(s.spritemap_idx - disk)?;
            Some((s, sheet))
        })
        .flat_map(|(s, sheet)| {
            (s.y..s.y + s.h).flat_map(move |y| {
                (s.x..s.x + s.w).map(move |x| sheet.rgba[((y * sheet.width + x) * 4 + 3) as usize])
            })
        })
        .fold((0usize, 0usize), |(p, v), a| {
            (p + usize::from(a > 0 && a < 250), v + usize::from(a > 0))
        });
    assert!(visible > 0);
    assert!(
        partial * 2 > visible,
        "baked glow is not soft: {partial} of {visible} pixels partly transparent"
    );
}

/// Better TA Extension exports symbol filters as an array (`"F": [{"N": "BLF", …}, …]`) instead
/// of a keyed object. Atlases like 2hot's spraycan and Blazin's Pico/Darnell must parse cleanly
/// and bake their static filtered symbols instead of failing to load.
#[test]
fn bta_array_filters_parse_and_bake_for_weekend1_atlases() {
    for dir in [
        "assets/gameplay/songs/2hot/spraycan",
        "assets/gameplay/characters/pico-blazin/pico-blazin",
        "assets/gameplay/characters/darnell-blazin/darnell-blazin",
    ] {
        let atlas = AnimateAtlas::from_dir(dir).unwrap_or_else(|e| panic!("load {dir}: {e}"));
        assert!(!atlas.sprites.is_empty(), "{dir}: empty sprites");
        assert!(!atlas.main_layers.is_empty(), "{dir}: empty main_layers");
        assert!(
            atlas
                .sprites
                .iter()
                .any(|s| s.name.starts_with("__baked_filter_")),
            "{dir}: expected baked filter sprites"
        );
    }

    // Frame label lookup falls back to ASCII case-insensitive matching so `"can shot"` resolves
    // to the `"Can Shot"` label (frames 26..43) instead of falling back to the full timeline.
    let can = AnimateAtlas::from_dir("assets/gameplay/songs/2hot/spraycan")
        .expect("load 2hot spraycan atlas");
    assert_eq!(
        can.find_frame_label_indices("Can Shot"),
        (26..43).collect::<Vec<_>>()
    );
    assert_eq!(
        can.find_frame_label_indices("can shot"),
        (26..43).collect::<Vec<_>>()
    );
}
