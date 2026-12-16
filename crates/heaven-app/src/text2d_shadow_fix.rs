use bevy::asset::AssetId;
use bevy::math::Vec3A;
use bevy::prelude::*;
use bevy::render::{Extract, ExtractSchedule, RenderApp};
use bevy::sprite::Text2dShadow;
use bevy::sprite_render::{ExtractedSpriteKind, ExtractedSprites, extract_text2d_sprite};
use bevy::text::TextLayoutInfo;

/// Small depth separation applied to extracted `Text2d` shadow and background sprites so they
/// always sort strictly behind foreground glyphs in `Transparent2d`, even when retained `Sprite`
/// removals (`IndexMap::swap_remove`) reorder phase items with equal Z before `PhaseSort`.
const TEXT2D_SHADOW_Z_BIAS: f32 = 0.0002;
const TEXT2D_BACKGROUND_Z_BIAS: f32 = 0.0004;

pub(crate) struct Text2dShadowOrderPlugin;

impl Plugin for Text2dShadowOrderPlugin {
    fn build(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app.add_systems(
            ExtractSchedule,
            bias_text2d_shadow_depth.after(extract_text2d_sprite),
        );
    }
}

#[derive(Default)]
struct EntityShadowCursor {
    entity: Option<Entity>,
    shadow_slices_seen: usize,
    total_glyphs: usize,
    fg_started: bool,
    has_shadow: bool,
}

impl EntityShadowCursor {
    fn reset(&mut self, entity: Entity, total_glyphs: usize, has_shadow: bool) {
        self.entity = Some(entity);
        self.shadow_slices_seen = 0;
        self.total_glyphs = total_glyphs;
        self.fg_started = false;
        self.has_shadow = has_shadow;
    }
}

fn shift_sprite_z(transform: &mut GlobalTransform, delta_z: f32) {
    let mut affine = transform.affine();
    affine.translation += Vec3A::new(0.0, 0.0, delta_z);
    *transform = GlobalTransform::from(affine);
}

fn apply_shadow_depth_bias(
    extracted_sprites: &mut ExtractedSprites,
    lookup_entity: impl Fn(Entity) -> (usize, bool),
) {
    let mut cursor = EntityShadowCursor::default();

    for sprite in &mut extracted_sprites.sprites {
        if cursor.entity != Some(sprite.main_entity) {
            let (total_glyphs, has_shadow) = lookup_entity(sprite.main_entity);
            cursor.reset(sprite.main_entity, total_glyphs, has_shadow);
        }

        if !cursor.has_shadow {
            continue;
        }

        // `extract_text2d_sprite` emits background runs (`AssetId::default()`, `flip_y: true`),
        // then shadow glyphs & decorations, then foreground glyphs & decorations.
        if sprite.image_handle_id == AssetId::default() && sprite.flip_y {
            shift_sprite_z(&mut sprite.transform, -TEXT2D_BACKGROUND_Z_BIAS);
            continue;
        }

        if cursor.fg_started {
            continue;
        }

        match &sprite.kind {
            ExtractedSpriteKind::Slices { indices } => {
                if cursor.shadow_slices_seen < cursor.total_glyphs {
                    cursor.shadow_slices_seen += indices.len();
                    shift_sprite_z(&mut sprite.transform, -TEXT2D_SHADOW_Z_BIAS);
                } else {
                    cursor.fg_started = true;
                }
            }
            ExtractedSpriteKind::Single { .. } => {
                if sprite.image_handle_id == AssetId::default() && !sprite.flip_y {
                    shift_sprite_z(&mut sprite.transform, -TEXT2D_SHADOW_Z_BIAS);
                } else {
                    cursor.fg_started = true;
                }
            }
        }
    }
}

type ShadowedTextItem<'a> = (&'a TextLayoutInfo, Has<Text2dShadow>);

fn bias_text2d_shadow_depth(
    mut extracted_sprites: ResMut<ExtractedSprites>,
    shadowed_texts: Extract<Query<ShadowedTextItem<'_>, With<Text2d>>>,
) {
    apply_shadow_depth_bias(&mut extracted_sprites, |entity| {
        shadowed_texts
            .get(entity)
            .map(|(info, shadow)| (info.glyphs.len(), shadow))
            .unwrap_or((0, false))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::core_pipeline::core_2d::Transparent2d;
    use bevy::ecs::system::SystemState;
    use bevy::image::Image;
    use bevy::math::{FloatOrd, Rect};
    use bevy::render::render_phase::{DrawFunctionId, PhaseItemExtraIndex, SortedRenderPhase};
    use bevy::render::render_resource::CachedRenderPipelineId;
    use bevy::render::sync_world::MainEntity;
    use bevy::sprite_render::ExtractedSprite;
    use bevy::text::{GlyphAtlasInfo, PositionedGlyph};

    fn make_glyph(tex: AssetId<Image>) -> PositionedGlyph {
        PositionedGlyph {
            position: Vec2::ZERO,
            atlas_info: GlyphAtlasInfo {
                texture: tex,
                rect: Rect::new(0.0, 0.0, 8.0, 8.0),
                offset: Vec2::ZERO,
                is_alpha_mask: true,
            },
            section_index: 0,
            line_index: 0,
        }
    }

    #[test]
    fn shadow_sorts_strictly_before_foreground_after_swap_remove() {
        let mut world = World::new();
        let tex = AssetId::<Image>::from(bevy::asset::AssetIndex::from_bits(1));
        let mut layout = TextLayoutInfo::default();
        layout.glyphs.push(make_glyph(tex));
        layout.glyphs.push(make_glyph(tex));

        let text_ent = world
            .spawn((
                Text2d::new("Ox"),
                Text2dShadow {
                    offset: Vec2::new(1.0, -1.0),
                    color: Color::BLACK,
                },
                layout,
            ))
            .id();

        let shadow_render = world.spawn_empty().id();
        let fg_render = world.spawn_empty().id();
        let bg_render = world.spawn_empty().id();
        let dummy_tex = AssetId::<Image>::default();

        let mut extracted = ExtractedSprites::default();
        // Background run
        extracted.sprites.push(ExtractedSprite {
            main_entity: text_ent,
            render_entity: bg_render,
            transform: GlobalTransform::from_xyz(0.0, 0.0, 10.0),
            color: LinearRgba::BLUE,
            image_handle_id: dummy_tex,
            flip_y: true,
            kind: ExtractedSpriteKind::Single {
                custom_size: Vec2::splat(16.0),
            },
        });
        // Shadow glyphs (2 slices)
        extracted.sprites.push(ExtractedSprite {
            main_entity: text_ent,
            render_entity: shadow_render,
            transform: GlobalTransform::from_xyz(1.0, -1.0, 10.0),
            color: LinearRgba::BLACK,
            image_handle_id: tex,
            flip_y: true,
            kind: ExtractedSpriteKind::Slices { indices: 0..2 },
        });
        // Foreground glyphs (2 slices)
        extracted.sprites.push(ExtractedSprite {
            main_entity: text_ent,
            render_entity: fg_render,
            transform: GlobalTransform::from_xyz(0.0, 0.0, 10.0),
            color: LinearRgba::WHITE,
            image_handle_id: tex,
            flip_y: true,
            kind: ExtractedSpriteKind::Slices { indices: 2..4 },
        });

        // Run the depth-bias helper directly against the extracted sprites and main-world query.
        let mut qs = SystemState::<Query<(&TextLayoutInfo, Has<Text2dShadow>), With<Text2d>>>::new(
            &mut world,
        );
        let q = qs.get(&world).unwrap();
        apply_shadow_depth_bias(&mut extracted, |entity| {
            q.get(entity)
                .map(|(info, shadow)| (info.glyphs.len(), shadow))
                .unwrap_or((0, false))
        });

        let bg_z = extracted.sprites[0].transform.translation().z;
        let shadow_z = extracted.sprites[1].transform.translation().z;
        let fg_z = extracted.sprites[2].transform.translation().z;
        assert!(bg_z < shadow_z);
        assert!(shadow_z < fg_z);
        assert_eq!(fg_z, 10.0);

        // Simulate `Transparent2d` order corruption caused by `swap_remove` of an earlier sprite.
        let mut phase = SortedRenderPhase::<Transparent2d>::default();
        let retained_sprite = MainEntity::from(Entity::from_raw_u32(99).unwrap());
        phase.add_retained(Transparent2d {
            sort_key: FloatOrd(0.0),
            entity: (Entity::PLACEHOLDER, retained_sprite),
            pipeline: CachedRenderPipelineId::INVALID,
            draw_function: DrawFunctionId(0),
            batch_range: 0..1,
            extra_index: PhaseItemExtraIndex::None,
            extracted_index: usize::MAX,
            indexed: true,
        });
        phase.add_transient(Transparent2d {
            sort_key: FloatOrd(shadow_z),
            entity: (shadow_render, MainEntity::from(text_ent)),
            pipeline: CachedRenderPipelineId::INVALID,
            draw_function: DrawFunctionId(0),
            batch_range: 0..0,
            extra_index: PhaseItemExtraIndex::None,
            extracted_index: 1,
            indexed: true,
        });
        phase.add_transient(Transparent2d {
            sort_key: FloatOrd(fg_z),
            entity: (fg_render, MainEntity::from(text_ent)),
            pipeline: CachedRenderPipelineId::INVALID,
            draw_function: DrawFunctionId(0),
            batch_range: 0..0,
            extra_index: PhaseItemExtraIndex::None,
            extracted_index: 2,
            indexed: true,
        });
        // `swap_remove` swaps `fg_render` ahead of `shadow_render`, just like `queue_material2d_meshes`.
        phase.remove(Entity::PLACEHOLDER, retained_sprite);
        phase.sort();

        let order: Vec<Entity> = phase.iter_entities().collect();
        assert_eq!(order, vec![shadow_render, fg_render]);
    }
}
