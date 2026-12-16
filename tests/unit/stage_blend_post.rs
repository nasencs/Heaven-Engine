use crate::play::shaders::stage_blend_post::StagePostOverlayKind;

#[test]
fn parses_post_blend_modes_only() {
    assert_eq!(
        StagePostOverlayKind::parse("overlay"),
        Some(StagePostOverlayKind::Overlay)
    );
    assert_eq!(
        StagePostOverlayKind::parse("HardLight"),
        Some(StagePostOverlayKind::HardLight)
    );
    assert_eq!(
        StagePostOverlayKind::parse("hard_light"),
        Some(StagePostOverlayKind::HardLight)
    );
    assert_eq!(
        StagePostOverlayKind::parse("srgb_add"),
        Some(StagePostOverlayKind::SrgbAdd)
    );
    assert_eq!(
        StagePostOverlayKind::parse("srgb-add"),
        Some(StagePostOverlayKind::SrgbAdd)
    );
    assert_eq!(StagePostOverlayKind::parse("add"), None);
    assert_eq!(StagePostOverlayKind::parse("multiply"), None);
    assert_eq!(StagePostOverlayKind::parse("screen"), None);
    assert_eq!(StagePostOverlayKind::parse("normal"), None);
}
