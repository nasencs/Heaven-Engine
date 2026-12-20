//! Hold bodies under an active modchart: a textured triangle strip that follows the note path
//! (drunk, tornado, 3D rotations…) instead of the straight stretched sprites of
//! `render_sync_sustains`.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::render_sync_sustains::hold_z;
use super::visuals::StrumlineSkins;
use crate::play::camera::hud::hud_render_layer;
use crate::play::notes::data::NoteSprite;
use crate::play::notes::modchart::{LaneLayout, LaneMods, ModClock, Modifier, PlaceKind, place};
use crate::play::notes::strum::Strumline;
use crate::play::scene::PlayState;
use crate::utils::constants::{SUSTAIN_MIN_REMAINING_MS, SUSTAIN_MISSED_ALPHA};

/// Scroll pixels between two strip samples: small enough for drunk/tornado curves.
const SAMPLE_STEP_PX: f32 = 8.0;
const MAX_BODY_SAMPLES: usize = 256;
const MAX_CAP_SAMPLES: usize = 16;

/// A pooled hold mesh of one strumline.
#[derive(Component)]
pub struct ModHoldVisual {
    pub is_player: bool,
}

/// Vertex data of one hold strip.
#[derive(Debug, Default, Clone)]
pub struct HoldStrip {
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

impl HoldStrip {
    fn clear(&mut self) {
        self.positions.clear();
        self.uvs.clear();
        self.colors.clear();
        self.indices.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }
}

/// Everything [`build_hold_strip`] needs about one hold.
#[derive(Debug, Clone, Copy)]
pub struct HoldShape<'a> {
    pub layout: LaneLayout,
    pub mods: &'a LaneMods,
    pub clock: ModClock,
    /// Scroll distance of the visible start (0 while it is being held) and of the tail.
    pub head_px: f32,
    pub tail_px: f32,
    /// Length of the end cap, in scroll pixels.
    pub cap_px: f32,
    pub width_px: f32,
    /// Atlas rects in UV space: `[u0, v0, u1, v1]`.
    pub body_uv: [f32; 4],
    pub cap_uv: [f32; 4],
    pub alpha: f32,
}

/// Fills `out` with the strip of one hold: the body stretched from `head_px` to the cap, then
/// the cap. Leaves it empty when nothing of the hold is visible.
pub fn build_hold_strip(shape: &HoldShape<'_>, out: &mut HoldStrip) {
    out.clear();
    let total = shape.tail_px - shape.head_px;
    if total <= 1.0 {
        return;
    }
    let cap = shape.cap_px.min(total).max(0.0);
    let body_end = shape.tail_px - cap;
    if body_end - shape.head_px > 0.5 {
        push_run(
            shape,
            shape.head_px,
            body_end,
            shape.body_uv,
            MAX_BODY_SAMPLES,
            out,
        );
    }
    if cap > 0.5 {
        push_run(
            shape,
            body_end,
            shape.tail_px,
            shape.cap_uv,
            MAX_CAP_SAMPLES,
            out,
        );
    }
}

/// Scroll direction is reversed (notes come from above): the texture is mirrored across the
/// path so the strip matches the plain downscroll sprites.
fn reversed(shape: &HoldShape<'_>) -> bool {
    let r = shape.mods[Modifier::Reverse.index()];
    let rev = if shape.layout.downscroll { 1.0 - r } else { r };
    rev > 0.5
}

fn push_run(
    shape: &HoldShape<'_>,
    from_px: f32,
    to_px: f32,
    uv: [f32; 4],
    max_samples: usize,
    out: &mut HoldStrip,
) {
    let segments = (((to_px - from_px) / SAMPLE_STEP_PX).ceil() as usize).clamp(1, max_samples);
    let mut points: Vec<(Vec2, f32, f32, f32)> = Vec::with_capacity(segments + 1);
    let mut last = None;
    for i in 0..=segments {
        let y = from_px + (to_px - from_px) * i as f32 / segments as f32;
        let p = place(
            &shape.layout,
            shape.mods,
            shape.clock,
            y,
            0.0,
            PlaceKind::Hold,
        );
        if p.visible {
            last = Some(p.pos);
            points.push((p.pos, p.scale.x, p.alpha, p.glow));
        } else {
            // Behind the camera: keep the strip connected but draw nothing there.
            points.push((last.unwrap_or(p.pos), 0.0, 0.0, 0.0));
        }
    }
    let mirror = reversed(shape);
    let (u_left, u_right) = if mirror {
        (uv[2], uv[0])
    } else {
        (uv[0], uv[2])
    };
    let base = out.positions.len() as u32;
    for (i, &(pos, scale_x, alpha, glow)) in points.iter().enumerate() {
        let prev = points[i.saturating_sub(1)].0;
        let next = points[(i + 1).min(points.len() - 1)].0;
        let tangent = (next - prev).try_normalize().unwrap_or(Vec2::NEG_Y);
        let normal = Vec2::new(-tangent.y, tangent.x);
        let half = normal * shape.width_px * scale_x * 0.5;
        let v = uv[1] + (uv[3] - uv[1]) * i as f32 / segments as f32;
        let a = (shape.alpha * alpha).clamp(0.0, 1.0);
        for (p, u) in [(pos - half, u_left), (pos + half, u_right)] {
            out.positions.push([p.x, p.y, 0.0]);
            out.uvs.push([u, v]);
            let g = super::render_sync::glow_gain(glow);
            out.colors.push([g, g, g, a]);
        }
    }
    for i in 0..segments as u32 {
        let a = base + i * 2;
        out.indices
            .extend_from_slice(&[a, a + 1, a + 2, a + 1, a + 3, a + 2]);
    }
}

/// Scroll pixels from the receptors to the visible start and to the tail of a hold, and its
/// opacity; `None` when nothing of it is drawn (same rules as the plain sprites).
pub fn hold_span_px(note: &NoteSprite, strum: &Strumline, vis_pos_ms: f64) -> Option<(f32, f32)> {
    if !note.is_hold_alive() || (note.hold_hit && note.hold_dropped) {
        return None;
    }
    let partly_held = note.hold_dropped && note.hold_remaining_ms < note.data.sustain_length_ms;
    let remaining_ms = if (note.hold_hit && !note.hold_dropped) || partly_held {
        note.hold_remaining_ms
    } else {
        note.data.sustain_length_ms
    };
    if remaining_ms <= SUSTAIN_MIN_REMAINING_MS {
        return None;
    }
    let tail_ms = note.data.time_ms + note.data.sustain_length_ms;
    let head_px = if note.hold_hit && !note.hold_dropped {
        0.0
    } else if partly_held {
        strum.scroll_distance_px(tail_ms - note.hold_remaining_ms, vis_pos_ms)
    } else {
        strum.scroll_distance_px(note.data.time_ms, vis_pos_ms)
    };
    Some((head_px, strum.scroll_distance_px(tail_ms, vis_pos_ms)))
}

fn atlas_uv(layout: &TextureAtlasLayout, index: usize) -> Option<[f32; 4]> {
    let rect = layout.textures.get(index)?;
    let size = layout.size.as_vec2().max(Vec2::ONE);
    Some([
        rect.min.x as f32 / size.x,
        rect.min.y as f32 / size.y,
        rect.max.x as f32 / size.x,
        rect.max.y as f32 / size.y,
    ])
}

fn write_mesh(mesh: &mut Mesh, strip: &HoldStrip) {
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, strip.positions.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, strip.uvs.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, strip.colors.clone());
    mesh.insert_indices(Indices::U32(strip.indices.clone()));
}

fn new_mesh(strip: &HoldStrip) -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    write_mesh(&mut mesh, strip);
    mesh
}

/// Material (texture id, handle) of each side's hold meshes.
#[derive(Default)]
pub struct HoldMaterials {
    sides: [Option<(AssetId<Image>, Handle<ColorMaterial>)>; 2],
}

/// Draws hold bodies as path-following meshes while a modchart is active.
#[allow(clippy::too_many_arguments)] // A Bevy system: one parameter per resource/query.
pub fn sync_modchart_holds(
    mut commands: Commands,
    state: Res<PlayState>,
    skins: Option<Res<StrumlineSkins>>,
    // Optional: headless test apps run the play plugin without the 2D render assets.
    layouts: Option<Res<Assets<TextureAtlasLayout>>>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<ColorMaterial>>>,
    mut pool: Query<(
        Entity,
        &ModHoldVisual,
        &Mesh2d,
        &mut MeshMaterial2d<ColorMaterial>,
        &mut Visibility,
        &mut Transform,
    )>,
    mut hold_materials: Local<HoldMaterials>,
    mut strip: Local<HoldStrip>,
) {
    let hud_alpha = state.hud_alpha.clamp(0.0, 1.0);
    let drawable = state.modchart.is_active() && hud_alpha > 0.001;
    let (Some(skins), Some(layouts), Some(mut meshes), Some(mut materials)) =
        (skins.filter(|_| drawable), layouts, meshes, materials)
    else {
        for (_, _, _, _, mut vis, _) in &mut pool {
            *vis = Visibility::Hidden;
        }
        return;
    };

    for is_player in [false, true] {
        let side = usize::from(is_player);
        let assets = skins.side(is_player);
        let strum = if is_player {
            &state.player_strumline
        } else {
            &state.opponent_strumline
        };
        let mut free: Vec<(Entity, Handle<Mesh>)> = pool
            .iter()
            .filter(|(_, v, ..)| v.is_player == is_player)
            .map(|(e, _, mesh, ..)| (e, mesh.0.clone()))
            .collect();
        free.reverse();

        let ready = match (&assets.sustain_texture, &assets.sustain_layout) {
            (Some(tex), Some(layout)) => layouts.get(layout).map(|l| (tex, l)),
            _ => None,
        };
        if let Some((tex, atlas)) = ready {
            let material = match &hold_materials.sides[side] {
                Some((id, handle)) if *id == tex.id() => handle.clone(),
                _ => {
                    let handle = materials.add(ColorMaterial {
                        texture: Some(tex.clone()),
                        ..default()
                    });
                    hold_materials.sides[side] = Some((tex.id(), handle.clone()));
                    handle
                }
            };
            let style = &assets.style;
            let vis_pos = strum.visual_song_position;
            let start = strum.active_start_index;
            let end = strum.next_note_index.min(strum.notes.len());
            for note in strum.notes.get(start..end).unwrap_or_default() {
                let Some((head_px, tail_px)) = hold_span_px(note, strum, vis_pos) else {
                    continue;
                };
                let lane = note.lane.index();
                let (body_idx, end_idx, raw_w, end_h) = assets.sustain_indices[lane];
                let (Some(body_uv), Some(cap_uv)) =
                    (atlas_uv(atlas, body_idx), atlas_uv(atlas, end_idx))
                else {
                    continue;
                };
                let rec = &strum.receptors[lane];
                let mut layout = strum.mod_layout(lane);
                layout.base_x += if note.hold_hit {
                    style.sustains_offset_hit[0]
                } else {
                    style.sustains_offset[0]
                };
                let missed = note.has_missed || note.hold_dropped;
                let alpha = style.sustains_alpha
                    * note.script_alpha
                    * if missed { SUSTAIN_MISSED_ALPHA } else { 1.0 }
                    * rec.mod_alpha
                    * strum.middlescroll_alpha()
                    * hud_alpha;
                build_hold_strip(
                    &HoldShape {
                        layout,
                        mods: state.modchart.lane(is_player, lane),
                        clock: state.modchart.clock,
                        head_px,
                        tail_px,
                        cap_px: end_h * style.sustains_scale,
                        width_px: raw_w
                            * style.sustains_scale
                            * strum.middlescroll_scale()
                            * rec.mod_scale[0],
                        body_uv,
                        cap_uv,
                        alpha,
                    },
                    &mut strip,
                );
                if strip.is_empty() {
                    continue;
                }
                let z = hold_z(strum.holds_behind_strums);
                if let Some((entity, mesh_handle)) = free.pop() {
                    if let Some(mut mesh) = meshes.get_mut(&mesh_handle) {
                        write_mesh(&mut mesh, &strip);
                    }
                    if let Ok((_, _, _, mut mat, mut vis, mut transform)) = pool.get_mut(entity) {
                        if mat.0 != material {
                            mat.0 = material.clone();
                        }
                        *vis = Visibility::Visible;
                        transform.translation = Vec3::new(0.0, 0.0, z);
                    }
                } else {
                    commands.spawn((
                        ModHoldVisual { is_player },
                        Mesh2d(meshes.add(new_mesh(&strip))),
                        MeshMaterial2d(material.clone()),
                        Transform::from_xyz(0.0, 0.0, z),
                        Visibility::Visible,
                        hud_render_layer(),
                    ));
                }
            }
        }
        for (entity, _) in free {
            if let Ok((_, _, _, _, mut vis, _)) = pool.get_mut(entity) {
                *vis = Visibility::Hidden;
            }
        }
    }
}
