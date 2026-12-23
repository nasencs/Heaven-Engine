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

mod masks {
    use bevy::prelude::*;

    use crate::play::shaders::stage_blend_mask::{active_overlay_zs, mask_far_plane};
    use crate::play::shaders::stage_blend_post::MAX_STAGE_POST_OVERLAYS;
    use crate::play::stage::StagePropVisual;
    use crate::play::stage::schema::StageCoordMode;

    fn overlay(z_layer: f32, visible: bool) -> StagePropVisual {
        StagePropVisual {
            name: format!("overlay{z_layer}"),
            base_position: [0.0, 0.0],
            base_scale: [1.0, 1.0],
            scroll_factor: [1.0, 1.0],
            base_flip: [false, false],
            base_angle_deg: 0.0,
            z_layer,
            visible,
            coord_mode: StageCoordMode::TopLeft,
            raw_size: [1.0, 1.0],
            velocity: [0.0, 0.0],
            acceleration: [0.0, 0.0],
            repeat: [false, false],
            custom_affine: None,
            overlay: false,
        }
    }

    #[test]
    fn masks_follow_the_overlays_the_post_pass_draws() {
        let shown = Sprite::default();
        let faded = Sprite {
            color: Color::WHITE.with_alpha(0.0),
            ..default()
        };
        let props = [
            (overlay(-450.0, true), shown.clone()),
            (overlay(-460.0, true), shown.clone()),
            (overlay(-470.0, false), shown.clone()),
            (overlay(-480.0, true), faded),
        ];
        let zs = active_overlay_zs(props.iter().map(|(v, s)| (v, s, v.z_layer)));
        // Visible, opaque ones only, in the post pass's slot order (by layer).
        assert_eq!(zs, vec![-460.0, -450.0]);

        let many: Vec<_> = (0..6)
            .map(|i| (overlay(-450.0 - i as f32, true), Sprite::default()))
            .collect();
        let zs = active_overlay_zs(many.iter().map(|(v, s)| (v, s, v.z_layer)));
        assert_eq!(zs.len(), MAX_STAGE_POST_OVERLAYS);
        assert_eq!(zs[0], -455.0);
    }

    #[test]
    fn a_mask_sees_only_what_lies_above_its_overlay() {
        // A 2D camera at z 0 with near -1000 sees world z in [0 - far, 1000].
        let far = mask_far_plane(0.0, -1000.0, -490.0).expect("characters lie above");
        let nearest_hidden_z = 0.0 - far;
        assert!(nearest_hidden_z > -490.0, "the overlay's own z is cut");
        assert!(nearest_hidden_z < -489.99, "what is just above it stays");
        // An overlay above everything in view masks nothing.
        assert_eq!(mask_far_plane(0.0, -1000.0, 1000.5), None);
    }
}

#[test]
fn two_d_cameras_composite_in_srgb() {
    use bevy::camera::CompositingSpace;
    use bevy::prelude::*;

    use crate::core::render::compositing::SrgbCompositingPlugin;

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SrgbCompositingPlugin));
    let camera = app.world_mut().spawn(Camera2d).id();
    app.update();
    assert_eq!(
        app.world().get::<CompositingSpace>(camera),
        Some(&CompositingSpace::Srgb)
    );
}
