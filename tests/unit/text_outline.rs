use bevy::prelude::*;

use crate::ui::text_outline::{
    OUTLINE_DIRECTIONS, TextOutline, TextOutlineCopy, TextOutlinePlugin, TextOutlineSpanCopy,
    outline_copy_color,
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

/// Coloured parts (`TextSpan` children) and wrap bounds are outlined too: every copy gets the
/// same spans in the outline colour, and follows later changes to them.
#[test]
fn outline_copies_mirror_spans_and_bounds() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin, TextOutlinePlugin));
    let text = app
        .world_mut()
        .spawn((
            Text2d::new("Engine"),
            TextColor(Color::WHITE),
            bevy::text::TextBounds::new_horizontal(300.0),
            TextOutline::black(1.5),
        ))
        .with_children(|spans| {
            spans.spawn((
                TextSpan::new(" (version)"),
                TextColor(Color::srgb(1.0, 1.0, 0.0)),
            ));
            spans.spawn((
                TextSpan::new("\nnotice"),
                TextColor(Color::srgba(0.0, 0.0, 1.0, 0.5)),
            ));
        })
        .id();
    app.update();

    let copy_spans = |app: &mut App| {
        let world = app.world_mut();
        let copies: Vec<Entity> = world
            .query::<(Entity, &ChildOf, &TextOutlineCopy, &bevy::text::TextBounds)>()
            .iter(world)
            .filter(|(_, p, _, bounds)| p.parent() == text && bounds.width == Some(300.0))
            .map(|(e, ..)| e)
            .collect();
        let mut spans = world.query::<(&ChildOf, &TextOutlineSpanCopy, &TextSpan, &TextColor)>();
        let mut per_copy = Vec::new();
        for copy in copies {
            let mut found: Vec<(usize, String, Color)> = spans
                .iter(world)
                .filter(|(p, ..)| p.parent() == copy)
                .map(|(_, i, s, c)| (i.index, s.0.clone(), c.0))
                .collect();
            found.sort_by_key(|(i, ..)| *i);
            per_copy.push(found);
        }
        per_copy
    };
    let per_copy = copy_spans(&mut app);
    assert_eq!(
        per_copy.len(),
        OUTLINE_DIRECTIONS.len(),
        "every copy keeps the bounds"
    );
    for spans in &per_copy {
        assert_eq!(
            spans,
            &vec![
                (0, " (version)".to_string(), Color::BLACK),
                (1, "\nnotice".to_string(), Color::BLACK.with_alpha(0.5)),
            ]
        );
    }

    let first_span = app.world().entity(text).get::<Children>().map(|c| c[0]);
    let first_span = first_span.expect("text has spans");
    app.world_mut()
        .entity_mut(first_span)
        .insert(TextSpan::new(" (changed)"));
    app.update();
    for spans in copy_spans(&mut app) {
        assert_eq!(
            spans.first().map(|(_, t, _)| t.as_str()),
            Some(" (changed)")
        );
    }
}
