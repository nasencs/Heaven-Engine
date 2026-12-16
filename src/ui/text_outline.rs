//! Flixel-style text outline (`FlxTextBorderStyle.OUTLINE`) for `Text2d`.
//!
//! Bevy 0.20 only draws a single offset shadow under `Text2d`, so the outline is drawn the way
//! Flixel does it: copies of the text in the border colour, one per direction around the
//! original, rendered just below it. The copies are child entities that follow the parent's
//! string, font, layout, wrap bounds, anchor, render layers and alpha. `TextSpan` children of the
//! text (coloured parts) are mirrored as spans of every copy, so the outline covers them too.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::text::TextBounds;

/// Draws an outline of `width_px` pixels in `color` around a `Text2d`. The outline's alpha is
/// multiplied by the text colour's alpha, so fading the text fades the outline with it.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct TextOutline {
    pub color: Color,
    pub width_px: f32,
}

impl TextOutline {
    /// Black outline, as V-Slice's HUD texts use it.
    pub const fn black(width_px: f32) -> Self {
        Self {
            color: Color::BLACK,
            width_px,
        }
    }
}

/// One outline copy, child of the outlined text; `dir` indexes [`OUTLINE_DIRECTIONS`].
#[derive(Component, Debug, Clone, Copy)]
pub struct TextOutlineCopy {
    pub dir: usize,
}

/// Span of an outline copy, mirroring the span at `index` among the outlined text's spans.
#[derive(Component, Debug, Clone, Copy)]
pub struct TextOutlineSpanCopy {
    pub index: usize,
}

/// Directions of the outline copies, as Flixel draws `OUTLINE` (the eight neighbours).
pub const OUTLINE_DIRECTIONS: [Vec2; 8] = [
    Vec2::new(-1.0, -1.0),
    Vec2::new(0.0, -1.0),
    Vec2::new(1.0, -1.0),
    Vec2::new(-1.0, 0.0),
    Vec2::new(1.0, 0.0),
    Vec2::new(-1.0, 1.0),
    Vec2::new(0.0, 1.0),
    Vec2::new(1.0, 1.0),
];

/// Depth of the copies under their text, in the parent's local space.
const OUTLINE_LOCAL_Z: f32 = -0.001;

/// Colour of an outline copy for a text drawn in `text_color`.
pub fn outline_copy_color(outline: &TextOutline, text_color: Color) -> Color {
    let alpha = outline.color.alpha() * text_color.alpha();
    outline.color.with_alpha(alpha.clamp(0.0, 1.0))
}

pub struct TextOutlinePlugin;

impl Plugin for TextOutlinePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            (
                spawn_text_outline_copies,
                sync_text_outline_copies,
                sync_text_outline_spans,
            )
                .chain()
                .before(TransformSystems::Propagate),
        );
    }
}

type OutlineSource<'a> = (
    &'a Text2d,
    &'a TextFont,
    &'a TextColor,
    Option<&'a TextLayout>,
    Option<&'a Anchor>,
    Option<&'a RenderLayers>,
    Option<&'a TextBounds>,
);

/// Spans of an outlined text: `(text, font, colour)` in child order.
type SourceSpans<'w, 's> = Query<
    'w,
    's,
    (&'static TextSpan, &'static TextFont, &'static TextColor),
    Without<TextOutlineSpanCopy>,
>;

fn source_spans(
    children: Option<&Children>,
    spans: &SourceSpans,
) -> Vec<(String, TextFont, Color)> {
    children
        .into_iter()
        .flat_map(|c| c.iter())
        .filter_map(|child| spans.get(child).ok())
        .map(|(span, font, color)| (span.0.clone(), font.clone(), color.0))
        .collect()
}

/// Spawns the copies for texts that just got a [`TextOutline`].
pub fn spawn_text_outline_copies(
    mut commands: Commands,
    added: Query<(Entity, &TextOutline, OutlineSource, Option<&Children>), Added<TextOutline>>,
    spans: SourceSpans,
) {
    for (entity, outline, (text, font, color, layout, anchor, layers, bounds), children) in &added {
        let copy_color = outline_copy_color(outline, color.0);
        let source_spans = source_spans(children, &spans);
        for (dir, offset) in OUTLINE_DIRECTIONS.iter().enumerate() {
            let mut copy = commands.spawn((
                Text2d::new(text.0.clone()),
                font.clone(),
                TextColor(copy_color),
                layout.copied().unwrap_or_default(),
                anchor.copied().unwrap_or_default(),
                bounds.copied().unwrap_or_default(),
                Transform::from_translation((*offset * outline.width_px).extend(OUTLINE_LOCAL_Z)),
                Visibility::Inherited,
                TextOutlineCopy { dir },
                ChildOf(entity),
            ));
            if let Some(layers) = layers {
                copy.insert(layers.clone());
            }
            copy.with_children(|copy_spans| {
                for (index, (span_text, span_font, span_color)) in source_spans.iter().enumerate() {
                    copy_spans.spawn((
                        TextSpan::new(span_text.clone()),
                        span_font.clone(),
                        TextColor(outline_copy_color(outline, *span_color)),
                        TextOutlineSpanCopy { index },
                    ));
                }
            });
        }
    }
}

/// Keeps the copies in step with their text.
#[allow(clippy::type_complexity)] // Bevy query tuples; splitting them adds no clarity.
pub fn sync_text_outline_copies(
    sources: Query<
        (&TextOutline, OutlineSource, &Children),
        Or<(
            Changed<Text2d>,
            Changed<TextFont>,
            Changed<TextColor>,
            Changed<TextOutline>,
            Changed<Anchor>,
            Changed<TextLayout>,
            Changed<TextBounds>,
        )>,
    >,
    mut copies: Query<
        (
            &TextOutlineCopy,
            &mut Text2d,
            &mut TextFont,
            &mut TextColor,
            &mut TextLayout,
            &mut Anchor,
            &mut TextBounds,
            &mut Transform,
        ),
        Without<TextOutline>,
    >,
) {
    for (outline, (text, font, color, layout, anchor, _, bounds), children) in &sources {
        let copy_color = outline_copy_color(outline, color.0);
        for child in children.iter() {
            let Ok((
                copy,
                mut c_text,
                mut c_font,
                mut c_color,
                mut c_layout,
                mut c_anchor,
                mut c_bounds,
                mut tf,
            )) = copies.get_mut(child)
            else {
                continue;
            };
            if c_text.0 != text.0 {
                c_text.0.clone_from(&text.0);
            }
            if *c_font != *font {
                *c_font = font.clone();
            }
            if c_color.0 != copy_color {
                c_color.0 = copy_color;
            }
            let want_layout = layout.copied().unwrap_or_default();
            if c_layout.justify != want_layout.justify
                || c_layout.linebreak != want_layout.linebreak
            {
                *c_layout = want_layout;
            }
            let want_anchor = anchor.copied().unwrap_or_default();
            if *c_anchor != want_anchor {
                *c_anchor = want_anchor;
            }
            let want_bounds = bounds.copied().unwrap_or_default();
            if c_bounds.width != want_bounds.width || c_bounds.height != want_bounds.height {
                *c_bounds = want_bounds;
            }
            let offset = OUTLINE_DIRECTIONS
                .get(copy.dir)
                .copied()
                .unwrap_or(Vec2::ZERO)
                * outline.width_px;
            let want = offset.extend(OUTLINE_LOCAL_Z);
            if tf.translation != want {
                tf.translation = want;
            }
        }
    }
}

/// Keeps the copies' spans in step with the outlined text's spans (text, font and alpha).
#[allow(clippy::type_complexity)] // Bevy query tuples; splitting them adds no clarity.
pub fn sync_text_outline_spans(
    changed: Query<
        &ChildOf,
        (
            Without<TextOutlineSpanCopy>,
            Or<(Changed<TextSpan>, Changed<TextFont>, Changed<TextColor>)>,
            With<TextSpan>,
        ),
    >,
    sources: Query<(&TextOutline, &Children)>,
    spans: SourceSpans,
    copies: Query<&Children, With<TextOutlineCopy>>,
    mut copy_spans: Query<
        (
            &TextOutlineSpanCopy,
            &mut TextSpan,
            &mut TextFont,
            &mut TextColor,
        ),
        Without<TextOutline>,
    >,
) {
    let mut done = Vec::new();
    for parent in &changed {
        let source = parent.parent();
        if done.contains(&source) {
            continue;
        }
        done.push(source);
        let Ok((outline, children)) = sources.get(source) else {
            continue;
        };
        let wanted = source_spans(Some(children), &spans);
        for copy in children.iter() {
            let Ok(copy_children) = copies.get(copy) else {
                continue;
            };
            for span in copy_children.iter() {
                let Ok((index, mut c_text, mut c_font, mut c_color)) = copy_spans.get_mut(span)
                else {
                    continue;
                };
                let Some((text, font, color)) = wanted.get(index.index) else {
                    continue;
                };
                if c_text.0 != *text {
                    c_text.0.clone_from(text);
                }
                if *c_font != *font {
                    *c_font = font.clone();
                }
                let want_color = outline_copy_color(outline, *color);
                if c_color.0 != want_color {
                    c_color.0 = want_color;
                }
            }
        }
    }
}
