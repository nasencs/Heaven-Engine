use bevy::prelude::*;

use crate::ui::text_outline::{
    OUTLINE_DIRECTIONS, TextOutline, TextOutlineCopy, TextOutlinePlugin, outline_copy_color,
};

#[test]
fn outline_copies_follow_the_text_and_its_alpha() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin, TextOutlinePlugin));
    let text = app
        .world_mut()
        .spawn((
            Text2d::new("Score: 0"),
            TextColor(Color::WHITE),
            TextOutline::black(1.25),
        ))
        .id();
    app.update();

    let world = app.world_mut();
    let mut copies = world.query::<(&ChildOf, &TextOutlineCopy, &Text2d, &TextColor, &Transform)>();
    let found: Vec<_> = copies
        .iter(world)
        .filter(|(p, ..)| p.parent() == text)
        .map(|(_, c, t, col, tf)| (c.dir, t.0.clone(), col.0, tf.translation))
        .collect();
    assert_eq!(found.len(), OUTLINE_DIRECTIONS.len());
    for (dir, t, color, pos) in &found {
        assert_eq!(t, "Score: 0");
        assert_eq!(*color, Color::BLACK);
        let want = OUTLINE_DIRECTIONS[*dir] * 1.25;
        assert_eq!(pos.truncate(), want);
        assert!(pos.z < 0.0, "copies are drawn under the text");
    }

    app.world_mut().get_mut::<Text2d>(text).unwrap().0 = "Score: 10".into();
    app.world_mut().get_mut::<TextColor>(text).unwrap().0 = Color::srgba(1.0, 1.0, 1.0, 0.5);
    app.update();
    let world = app.world_mut();
    let mut copies = world.query::<(&ChildOf, &Text2d, &TextColor)>();
    for (_, t, color) in copies.iter(world).filter(|(p, ..)| p.parent() == text) {
        assert_eq!(t.0, "Score: 10");
        assert!((color.0.alpha() - 0.5).abs() < 1e-6);
    }
}

#[test]
fn outline_alpha_is_the_product_of_both_alphas() {
    let outline = TextOutline {
        color: Color::srgba(0.0, 0.0, 0.0, 0.5),
        width_px: 2.0,
    };
    let c = outline_copy_color(&outline, Color::srgba(1.0, 1.0, 1.0, 0.4));
    assert!((c.alpha() - 0.2).abs() < 1e-6);
}
