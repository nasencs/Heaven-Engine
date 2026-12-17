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
