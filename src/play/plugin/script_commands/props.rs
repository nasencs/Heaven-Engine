use std::collections::HashMap;

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;

use crate::animations::animate_atlas::AnimateAtlas;
use crate::animations::atlas_composite::{
    build_composite_clip, compute_atlas_whole_bounds, sample_default_composite_clip,
};
use crate::animations::{
    AnimationController, AtlasSettings, BaseAnimationData, Bopper, SparrowAtlas,
    add_sparrow_animations, register_default_sparrow_idle,
};
use crate::core::render::texture_quality::{TextureLoad, load_texture};
use crate::mods::ModRegistry;
use crate::play::camera::hud::{hud_render_layer, overlay_render_layer};
use crate::play::characters::asset_cache::load_gpu_only_texture;
use crate::play::characters::spawn::CompositeAffine2d;
use crate::play::cutscene::video::{
    VIDEO_HEIGHT, VIDEO_WIDTH, blank_video_frame, resolve_video_file,
};
use crate::play::cutscene::video_sprite::VideoSprite;
use crate::play::preload::PlayPreloadTracker;
use crate::play::stage::schema::{StageCoordMode, composite_piece_z};
use crate::play::stage::sync::StageAtlasFrameSizes;
use crate::play::stage::{
    DynamicScriptProp, StageCompositePiece, StageCompositeProp, StagePropVisual,
};
use crate::scripting::{ScriptCommand, ScriptPropAnimKind, TweenProp};

use super::{PropsQuery, TextsQuery};
use crate::play::stage::sync::DynamicScriptText;

#[derive(Component, Clone)]
pub(crate) struct ScriptSparrowData {
    pub(crate) atlas: SparrowAtlas,
    pub(crate) indices: HashMap<String, usize>,
}

/// Spawns a script prop (`spawn_sprite`, `spawn_rect`, `spawn_video` & co.) centred on `pos`.
fn spawn_script_prop(
    commands: &mut Commands,
    sprite: Sprite,
    id: &str,
    pos: [f32; 2],
    z: f32,
    hud: bool,
    raw_size: [f32; 2],
) -> Entity {
    let vis = StagePropVisual {
        name: id.to_string(),
        base_position: pos,
        base_scale: [1.0, 1.0],
        scroll_factor: if hud { [0.0, 0.0] } else { [1.0, 1.0] },
        base_flip: [false, false],
        base_angle_deg: 0.0,
        z_layer: z,
        visible: true,
        coord_mode: StageCoordMode::Center,
        raw_size,
        velocity: [0.0, 0.0],
        acceleration: [0.0, 0.0],
        repeat: [false, false],
        custom_affine: None,
        overlay: false,
    };
    let mut ec = commands.spawn((
        sprite,
        Transform::from_xyz(0.0, 0.0, z),
        Visibility::Visible,
        vis,
        DynamicScriptProp {
            id: id.to_string(),
            hud,
        },
    ));
    if hud {
        ec.insert(hud_render_layer());
    }
    ec.id()
}

pub(super) fn build_prop_index_ci(props: &PropsQuery) -> HashMap<String, Vec<Entity>> {
    let mut map: HashMap<String, Vec<Entity>> = HashMap::new();
    for (ent, vis, _, _, _, _) in props.iter() {
        map.entry(vis.name.to_ascii_lowercase())
            .or_default()
            .push(ent);
    }
    map
}

fn apply_prop_number(vis: &mut StagePropVisual, sprite: &mut Sprite, prop: TweenProp, value: f32) {
    match prop {
        TweenProp::X => vis.base_position[0] = value,
        TweenProp::Y => vis.base_position[1] = value,
        TweenProp::Z => vis.z_layer = value,
        TweenProp::VelX => vis.velocity[0] = value,
        TweenProp::VelY => vis.velocity[1] = value,
        TweenProp::ScaleX => vis.base_scale[0] = value,
        TweenProp::ScaleY => vis.base_scale[1] = value,
        TweenProp::Angle => vis.base_angle_deg = value,
        TweenProp::Alpha => sprite.color = sprite.color.with_alpha(value.clamp(0.0, 1.0)),
        _ => {}
    }
}

fn patch_pending_prop(
    commands: &mut Commands,
    pending_spawned: &HashMap<String, Entity>,
    id: &str,
    patch: impl FnOnce(&mut StagePropVisual, &mut Sprite) + Send + Sync + 'static,
) {
    if let Some(&ent) = pending_spawned.get(id) {
        commands.queue(move |world: &mut World| {
            let mut q = world.query::<(&mut StagePropVisual, &mut Sprite)>();
            if let Ok((mut vis, mut sprite)) = q.get_mut(world, ent) {
                patch(&mut vis, &mut sprite);
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
/// `set_prop` / `prop_pos` on a script text: position, layer and alpha (shadow included).
fn apply_text_number(
    txt: &mut DynamicScriptText,
    color: &mut TextColor,
    shadow: Option<&mut bevy::sprite::Text2dShadow>,
    prop: TweenProp,
    value: f32,
) {
    match prop {
        TweenProp::X => txt.base_position[0] = value,
        TweenProp::Y => txt.base_position[1] = value,
        TweenProp::Z => txt.z_layer = value,
        TweenProp::Alpha => {
            let a = value.clamp(0.0, 1.0);
            color.0 = color.0.with_alpha(a);
            if let Some(shadow) = shadow {
                shadow.color = shadow.color.with_alpha(a);
            }
        }
        _ => {}
    }
}

pub(crate) fn handle_prop_cmd(
    cmd: &ScriptCommand,
    commands: &mut Commands,
    asset_server: &AssetServer,
    layouts: &mut Assets<TextureAtlasLayout>,
    images: &mut Assets<Image>,
    mods: &ModRegistry,
    mut preload: Option<&mut PlayPreloadTracker>,
    props: &mut PropsQuery,
    sparrows: &Query<&ScriptSparrowData>,
    texts: &mut TextsQuery,
    prop_index: &mut Option<HashMap<String, Vec<Entity>>>,
    pending_spawned: &mut HashMap<String, Entity>,
    pending_texts: &HashMap<String, Entity>,
) {
    match cmd {
        ScriptCommand::SpawnProp {
            id,
            image_path,
            color,
            size,
            pos,
            z,
            hud,
        } => {
            *prop_index = None;
            despawn_prop_by_id(commands, props, id, true, pending_spawned);
            let mut sprite = match image_path {
                Some(rel) => {
                    let resolved = mods
                        .resolve_asset_server_path(rel)
                        .unwrap_or_else(|| rel.clone());
                    let tex: Handle<Image> = load_texture(
                        asset_server,
                        resolved,
                        TextureLoad {
                            keep_uncompressed: rel.to_ascii_lowercase().contains("pixel"),
                            ..TextureLoad::PLAIN
                        },
                    );
                    if let Some(tr) = preload.as_deref_mut() {
                        tr.register_handle(tex.clone());
                    }
                    let mut spr = Sprite::from_image(tex);
                    spr.color = Color::srgba(color[0], color[1], color[2], color[3]);
                    if size[0] > 0.0 && size[1] > 0.0 {
                        spr.custom_size = Some(Vec2::new(size[0], size[1]));
                    }
                    spr
                }
                None => Sprite::from_color(
                    Color::srgba(color[0], color[1], color[2], color[3]),
                    Vec2::new(size[0].max(1.0), size[1].max(1.0)),
                ),
            };
            sprite.color = Color::srgba(color[0], color[1], color[2], color[3]);
            let ent = spawn_script_prop(commands, sprite, id, *pos, *z, *hud, *size);
            pending_spawned.insert(id.clone(), ent);
        }
        ScriptCommand::SpawnVideo {
            id,
            path,
            pos,
            z,
            hud,
        } => {
            *prop_index = None;
            despawn_prop_by_id(commands, props, id, true, pending_spawned);
            let file = resolve_video_file(mods, path);
            if file.is_none() {
                warn!("spawn_video('{id}'): video '{path}' not found");
                crate::core::missing_assets::report_unresolved(path.clone(), "video not found");
            }
            let texture = images.add(blank_video_frame());
            let size = [VIDEO_WIDTH as f32, VIDEO_HEIGHT as f32];
            let ent = spawn_script_prop(
                commands,
                Sprite::from_image(texture.clone()),
                id,
                *pos,
                *z,
                *hud,
                size,
            );
            commands
                .entity(ent)
                .insert(VideoSprite::new(id.clone(), file, texture));
            pending_spawned.insert(id.clone(), ent);
        }
        ScriptCommand::ControlVideo { id, control } => {
            let control = *control;
            let targets = props
                .iter()
                .filter(|(_, vis, ..)| vis.name == *id)
                .map(|(ent, ..)| ent)
                .chain(pending_spawned.get(id).copied());
            for ent in targets {
                commands.queue(move |world: &mut World| {
                    if let Some(mut video) = world.get_mut::<VideoSprite>(ent) {
                        video.queue(control);
                    }
                });
            }
        }
        ScriptCommand::SpawnAnimatedProp {
            id,
            path,
            kind,
            anims,
            color,
            size,
            pos,
            z,
            hud,
            top_left,
            pixel,
        } => {
            *prop_index = None;
            despawn_prop_by_id(commands, props, id, true, pending_spawned);
            let coord_mode = if *top_left {
                StageCoordMode::TopLeft
            } else {
                StageCoordMode::Center
            };
            if let Some(ent) = spawn_animated_script_prop(
                commands,
                asset_server,
                layouts,
                images,
                mods,
                preload,
                id,
                path,
                *kind,
                anims,
                *color,
                *size,
                *pos,
                *z,
                *hud,
                coord_mode,
                *pixel,
            ) {
                pending_spawned.insert(id.clone(), ent);
            }
        }
        ScriptCommand::DespawnProp(id) => {
            *prop_index = None;
            despawn_prop_by_id(commands, props, id, false, pending_spawned);
            for (ent, txt, _, _, _, _, _) in texts.iter() {
                if txt.id == *id {
                    commands.entity(ent).despawn();
                }
            }
        }
        ScriptCommand::SetPropNumber { id, prop, value } => {
            let mut matched_prop = false;
            if let Some(index) = prop_index.as_ref() {
                if let Some(entities) = index.get(&id.to_ascii_lowercase()) {
                    for &ent in entities {
                        if let Ok((_, mut vis, mut sprite, _, _, _)) = props.get_mut(ent)
                            && vis.name == *id
                        {
                            apply_prop_number(&mut vis, &mut sprite, *prop, *value);
                            matched_prop = true;
                        }
                    }
                }
            } else {
                for (_, mut vis, mut sprite, _, _, _) in props.iter_mut() {
                    if vis.name == *id {
                        apply_prop_number(&mut vis, &mut sprite, *prop, *value);
                        matched_prop = true;
                    }
                }
            }
            if !matched_prop {
                let p = *prop;
                let v = *value;
                patch_pending_prop(commands, pending_spawned, id, move |vis, sprite| {
                    apply_prop_number(vis, sprite, p, v);
                });
                if !pending_spawned.contains_key(id) {
                    let mut matched_text = false;
                    for (_, mut txt, _, _, mut color, _, shadow_opt) in texts.iter_mut() {
                        if txt.id == *id {
                            apply_text_number(
                                &mut txt,
                                &mut color,
                                shadow_opt.map(Mut::into_inner),
                                *prop,
                                *value,
                            );
                            matched_text = true;
                        }
                    }
                    // A text spawned earlier in this batch (`spawn_hud_text` then
                    // `set_prop(id, "alpha", 0)`) is not in the query yet.
                    if !matched_text && let Some(&ent) = pending_texts.get(id) {
                        let (p, v) = (*prop, *value);
                        commands.queue(move |world: &mut World| {
                            let Ok(mut e) = world.get_entity_mut(ent) else {
                                return;
                            };
                            let Ok((mut txt, mut color, shadow)) = e.get_components_mut::<(
                                &mut DynamicScriptText,
                                &mut TextColor,
                                Option<&mut bevy::sprite::Text2dShadow>,
                            )>(
                            ) else {
                                return;
                            };
                            apply_text_number(
                                &mut txt,
                                &mut color,
                                shadow.map(Mut::into_inner),
                                p,
                                v,
                            );
                        });
                    }
                }
            }
        }
        ScriptCommand::SetPropTint { id, color } => {
            let mut matched_prop = false;
            for (_, vis, mut sprite, _, _, _) in props.iter_mut() {
                if vis.name == *id {
                    sprite.color = Color::srgba(color[0], color[1], color[2], color[3]);
                    matched_prop = true;
                }
            }
            if !matched_prop {
                let c = *color;
                patch_pending_prop(commands, pending_spawned, id, move |_, sprite| {
                    sprite.color = Color::srgba(c[0], c[1], c[2], c[3]);
                });
            }
            for (_, txt, _, _, mut tc, _, shadow_opt) in texts.iter_mut() {
                if txt.id == *id {
                    tc.0 = Color::srgba(color[0], color[1], color[2], color[3]);
                    if let Some(mut shadow) = shadow_opt {
                        shadow.color = shadow.color.with_alpha(color[3]);
                    }
                }
            }
        }
        ScriptCommand::SetPropVisible { id, visible } => {
            let mut matched_prop = false;
            for (_, mut vis, _, _, _, _) in props.iter_mut() {
                if vis.name == *id {
                    vis.visible = *visible;
                    matched_prop = true;
                }
            }
            if !matched_prop {
                let v = *visible;
                patch_pending_prop(commands, pending_spawned, id, move |vis, _| {
                    vis.visible = v;
                });
            }
            for (_, mut txt, _, _, _, _, _) in texts.iter_mut() {
                if txt.id == *id {
                    txt.visible = *visible;
                }
            }
        }
        ScriptCommand::SetPropFlip { id, flip_x, flip_y } => {
            let mut matched_prop = false;
            for (_, mut vis, _, _, _, _) in props.iter_mut() {
                if vis.name == *id {
                    vis.base_flip = [*flip_x, *flip_y];
                    matched_prop = true;
                }
            }
            if !matched_prop {
                let fl = [*flip_x, *flip_y];
                patch_pending_prop(commands, pending_spawned, id, move |vis, _| {
                    vis.base_flip = fl;
                });
            }
        }
        ScriptCommand::SetPropScroll { id, sx, sy } => {
            let mut matched_prop = false;
            for (_, mut vis, _, _, _, _) in props.iter_mut() {
                if vis.name == *id {
                    vis.scroll_factor = [*sx, *sy];
                    matched_prop = true;
                }
            }
            if !matched_prop {
                let sc = [*sx, *sy];
                patch_pending_prop(commands, pending_spawned, id, move |vis, _| {
                    vis.scroll_factor = sc;
                });
            }
            for (_, mut txt, _, _, _, _, _) in texts.iter_mut() {
                if txt.id == *id {
                    txt.scroll_factor = [*sx, *sy];
                }
            }
        }
        ScriptCommand::SetPropZ { id, z } => {
            let mut matched_prop = false;
            for (_, mut vis, _, _, _, _) in props.iter_mut() {
                if vis.name == *id {
                    vis.z_layer = *z;
                    matched_prop = true;
                }
            }
            if !matched_prop {
                let zv = *z;
                patch_pending_prop(commands, pending_spawned, id, move |vis, _| {
                    vis.z_layer = zv;
                });
            }
            for (_, mut txt, _, _, _, _, _) in texts.iter_mut() {
                if txt.id == *id {
                    txt.z_layer = *z;
                }
            }
        }
        ScriptCommand::SetPropSize { id, w, h } => {
            let mut matched_prop = false;
            for (_, mut vis, mut sprite, _, _, _) in props.iter_mut() {
                if vis.name == *id {
                    vis.raw_size = [*w, *h];
                    sprite.custom_size = Some(Vec2::new(w.max(1.0), h.max(1.0)));
                    matched_prop = true;
                }
            }
            if !matched_prop {
                let (wv, hv) = (*w, *h);
                patch_pending_prop(commands, pending_spawned, id, move |vis, sprite| {
                    vis.raw_size = [wv, hv];
                    sprite.custom_size = Some(Vec2::new(wv.max(1.0), hv.max(1.0)));
                });
            }
        }
        ScriptCommand::SetPropClip { id, rect } => {
            let mut matched_prop = false;
            let bevy_rect =
                rect.map(|[x, y, w, h]| Rect::new(x, y, x + w.max(0.0), y + h.max(0.0)));
            for (_, mut vis, mut sprite, _, _, _) in props.iter_mut() {
                if vis.name == *id {
                    sprite.rect = bevy_rect;
                    if let Some([_, _, w, h]) = *rect {
                        sprite.custom_size = None;
                        vis.raw_size = [w.max(0.0), h.max(0.0)];
                    } else {
                        sprite.custom_size = None;
                        vis.raw_size = [0.0, 0.0];
                    }
                    matched_prop = true;
                }
            }
            if !matched_prop {
                let r = *rect;
                patch_pending_prop(commands, pending_spawned, id, move |vis, sprite| {
                    sprite.rect =
                        r.map(|[x, y, w, h]| Rect::new(x, y, x + w.max(0.0), y + h.max(0.0)));
                    sprite.custom_size = None;
                    if let Some([_, _, w, h]) = r {
                        vis.raw_size = [w.max(0.0), h.max(0.0)];
                    } else {
                        vis.raw_size = [0.0, 0.0];
                    }
                });
            }
        }
        ScriptCommand::SetPropVelocity { id, vx, vy, ax, ay } => {
            let mut matched_prop = false;
            for (_, mut vis, _, _, _, _) in props.iter_mut() {
                if vis.name == *id {
                    vis.velocity = [*vx, *vy];
                    vis.acceleration = [*ax, *ay];
                    matched_prop = true;
                }
            }
            if !matched_prop {
                let (vel, acc) = ([*vx, *vy], [*ax, *ay]);
                patch_pending_prop(commands, pending_spawned, id, move |vis, _| {
                    vis.velocity = vel;
                    vis.acceleration = acc;
                });
            }
        }
        ScriptCommand::SetPropIdleSuffix { id, suffix } => {
            for (ent, vis, _, ctrl_opt, _, _) in props.iter_mut() {
                if !vis.name.eq_ignore_ascii_case(id) {
                    continue;
                }
                // Switch a dance already playing to its suffixed version, so the prop does not
                // wait a beat (V-Slice sets the suffix before the stage starts dancing).
                if let Some(mut ctrl) = ctrl_opt
                    && let Some(next) = suffixed_dance_anim(&ctrl, suffix)
                {
                    let frame = ctrl.frame_cursor;
                    ctrl.play(&next, true, false, frame);
                }
                let suffix = suffix.clone();
                commands.queue(move |world: &mut World| {
                    if let Some(mut bopper) = world.get_mut::<Bopper>(ent) {
                        bopper.idle_suffix = suffix;
                    }
                });
            }
        }
        ScriptCommand::AddPropAnim { id, anim } => {
            let mut matched = false;
            for (ent, vis, _, ctrl_opt, dyn_opt, mut comp_opt) in props.iter_mut() {
                if vis.name == *id
                    && let Some(mut ctrl) = ctrl_opt
                {
                    matched = true;
                    let is_hud = dyn_opt.is_some_and(|d| d.hud) || vis.overlay;
                    let layer = if vis.overlay {
                        Some(overlay_render_layer())
                    } else if is_hud {
                        Some(hud_render_layer())
                    } else {
                        None
                    };
                    add_anim_to_prop_or_composite(
                        commands,
                        sparrows.get(ent).ok(),
                        vis.z_layer,
                        layer,
                        &mut ctrl,
                        comp_opt.as_deref_mut(),
                        anim,
                    );
                }
            }
            if !matched && let Some(&ent) = pending_spawned.get(id) {
                let anim_c = anim.clone();
                commands.queue(move |world: &mut World| {
                    let sparrow_data = world.get::<ScriptSparrowData>(ent).cloned();
                    let atlas_dir = world
                        .get::<StageCompositeProp>(ent)
                        .and_then(|c| c.atlas_dir.clone());
                    let is_hud = world.get::<DynamicScriptProp>(ent).is_some_and(|d| d.hud);
                    let is_overlay = world.get::<StagePropVisual>(ent).is_some_and(|v| v.overlay);
                    let z_layer = world.get::<StagePropVisual>(ent).map_or(0.0, |v| v.z_layer);
                    if !anim_c.frame_indices.is_empty() && atlas_dir.is_none() {
                        if let Some(mut ctrl) = world.get_mut::<AnimationController>(ent) {
                            ctrl.add_anim(
                                &anim_c.name,
                                anim_c.frame_indices.clone(),
                                anim_c.frame_rate.max(1.0),
                                anim_c.looped,
                            );
                            ctrl.set_offset(&anim_c.name, anim_c.offsets);
                        }
                    } else if let Some(sparrow) = sparrow_data {
                        if let Some(mut ctrl) = world.get_mut::<AnimationController>(ent) {
                            add_sparrow_animations(
                                &sparrow.atlas,
                                &sparrow.indices,
                                &mut ctrl,
                                std::slice::from_ref(&anim_c),
                            );
                        }
                    } else if let Some(dir) = atlas_dir
                        && let Ok(atlas) = AnimateAtlas::from_dir(&dir)
                    {
                        let (_, indices) = atlas.build_layouts();
                        if let Some(clip) = build_composite_clip(&atlas, &indices, &anim_c) {
                            let frame_ids: Vec<usize> = (0..clip.frames.len()).collect();
                            let needed = clip.frames.iter().map(Vec::len).max().unwrap_or(0);
                            if let Some(mut ctrl) = world.get_mut::<AnimationController>(ent) {
                                ctrl.add_anim(&anim_c.name, frame_ids, clip.fps, clip.looped);
                                ctrl.set_offset(&anim_c.name, clip.offset);
                                ctrl.set_flip(&anim_c.name, clip.flip);
                            }
                            let (base_pair, existing_len) = world
                                .get::<StageCompositeProp>(ent)
                                .map(|c| (c.textures.first().cloned(), c.piece_entities.len()))
                                .unwrap_or((None, 0));
                            let mut extra_pieces = Vec::new();
                            if needed > existing_len
                                && let Some((tex, lay)) = base_pair
                            {
                                for i in existing_len..needed {
                                    let mut pe = world.spawn((
                                        Sprite::from_atlas_image(
                                            tex.clone(),
                                            TextureAtlas {
                                                layout: lay.clone(),
                                                index: 0,
                                            },
                                        ),
                                        Transform::from_xyz(
                                            0.0,
                                            0.0,
                                            composite_piece_z(z_layer, i),
                                        ),
                                        Visibility::Hidden,
                                        StageCompositePiece,
                                        CompositeAffine2d::default(),
                                    ));
                                    if is_overlay {
                                        pe.insert(overlay_render_layer());
                                    } else if is_hud {
                                        pe.insert(hud_render_layer());
                                    }
                                    extra_pieces.push(pe.id());
                                }
                            }
                            if let Some(mut comp) = world.get_mut::<StageCompositeProp>(ent) {
                                comp.piece_entities.extend(extra_pieces);
                                comp.clips.insert(anim_c.name.clone(), clip);
                            }
                        }
                    }
                });
            }
        }
        ScriptCommand::SetPropRepeat {
            id,
            repeat_x,
            repeat_y,
        } => {
            let mut matched = false;
            for (_, mut vis, _, _, _, _) in props.iter_mut() {
                if vis.name == *id {
                    vis.repeat = [*repeat_x, *repeat_y];
                    matched = true;
                }
            }
            if !matched {
                let rep = [*repeat_x, *repeat_y];
                patch_pending_prop(commands, pending_spawned, id, move |vis, _| {
                    vis.repeat = rep;
                });
            }
        }
        ScriptCommand::SetPropAffine { id, matrix } => {
            let mut matched = false;
            for (ent, mut vis, _, _, _, _) in props.iter_mut() {
                if vis.name == *id {
                    vis.custom_affine = *matrix;
                    if matrix.is_some() {
                        commands.entity(ent).insert(CompositeAffine2d::default());
                    }
                    matched = true;
                }
            }
            if !matched && let Some(&ent) = pending_spawned.get(id) {
                let m = *matrix;
                commands.queue(move |world: &mut World| {
                    if let Some(mut vis) = world.get_mut::<StagePropVisual>(ent) {
                        vis.custom_affine = m;
                    }
                    if m.is_some() && world.get::<CompositeAffine2d>(ent).is_none() {
                        world.entity_mut(ent).insert(CompositeAffine2d::default());
                    }
                });
            }
        }
        ScriptCommand::SetPropTexture { id, path } => {
            let resolved_file = mods
                .resolve_file(path)
                .or_else(|| mods.resolve_file(&format!("{path}.png")));
            let new_size = resolved_file
                .as_deref()
                .and_then(super::super::super::stage::paths::read_image_dimensions);
            let srv = resolved_file
                .as_deref()
                .map(|p| mods.to_asset_server_path(p))
                .unwrap_or_else(|| path.to_string());
            // Swapped image of an existing prop: keeps the default sampler as before, but
            // pixel-art sheets are never compressed.
            let tex: Handle<Image> = load_texture(
                asset_server,
                srv,
                TextureLoad {
                    keep_uncompressed: path.to_ascii_lowercase().contains("pixel"),
                    ..TextureLoad::PLAIN
                },
            );
            if let Some(tr) = preload {
                tr.register_handle(tex.clone());
            }
            let mut matched = false;
            for (_, mut vis, mut sprite, _, _, _) in props.iter_mut() {
                if vis.name == *id {
                    if let Some(sz) = new_size {
                        vis.raw_size = sz;
                    }
                    sprite.image = tex.clone();
                    matched = true;
                }
            }
            if !matched {
                let tex_c = tex.clone();
                patch_pending_prop(commands, pending_spawned, id, move |vis, sprite| {
                    if let Some(sz) = new_size {
                        vis.raw_size = sz;
                    }
                    sprite.image = tex_c;
                });
            }
        }
        ScriptCommand::SetPropOverlay { id, overlay } => {
            let ov = *overlay;
            let mut matched = false;
            for (ent, mut vis, _, _, dyn_opt, comp_opt) in props.iter_mut() {
                if vis.name == *id {
                    vis.overlay = ov;
                    let layer = if ov {
                        overlay_render_layer()
                    } else if dyn_opt.is_some_and(|d| d.hud) {
                        hud_render_layer()
                    } else {
                        RenderLayers::layer(0)
                    };
                    commands.entity(ent).insert(layer.clone());
                    if let Some(comp) = comp_opt {
                        for &piece in &comp.piece_entities {
                            commands.entity(piece).insert(layer.clone());
                        }
                    }
                    matched = true;
                }
            }
            if !matched && let Some(&ent) = pending_spawned.get(id) {
                commands.queue(move |world: &mut World| {
                    let is_hud = world.get::<DynamicScriptProp>(ent).is_some_and(|d| d.hud);
                    if let Some(mut vis) = world.get_mut::<StagePropVisual>(ent) {
                        vis.overlay = ov;
                    }
                    let layer = if ov {
                        overlay_render_layer()
                    } else if is_hud {
                        hud_render_layer()
                    } else {
                        RenderLayers::layer(0)
                    };
                    let pieces = world
                        .get::<StageCompositeProp>(ent)
                        .map(|c| c.piece_entities.clone())
                        .unwrap_or_default();
                    world.entity_mut(ent).insert(layer.clone());
                    for piece in pieces {
                        world.entity_mut(piece).insert(layer.clone());
                    }
                });
            }
        }
        _ => {}
    }
}

/// The suffixed dance to switch to when a prop's idle suffix changes mid-dance: `danceLeft`,
/// `danceRight` or `idle` (with any previous suffix) becomes `<base><suffix>`, if that
/// animation exists and differs from the current one.
pub(crate) fn suffixed_dance_anim(ctrl: &AnimationController, suffix: &str) -> Option<String> {
    let current = ctrl.current_name()?;
    let base = ["danceLeft", "danceRight", "idle"]
        .into_iter()
        .find(|base| current.starts_with(base))?;
    let next = format!("{base}{suffix}");
    (next != current && ctrl.has_animation(&next)).then_some(next)
}

pub(crate) fn despawn_prop_by_id(
    commands: &mut Commands,
    props: &PropsQuery,
    id: &str,
    only_dynamic: bool,
    pending_spawned: &mut HashMap<String, Entity>,
) {
    if let Some(pending_ent) = pending_spawned.remove(id) {
        commands.queue(move |world: &mut World| {
            let (pieces, rt) = world
                .get::<StageCompositeProp>(pending_ent)
                .map(|c| (c.piece_entities.clone(), c.composite_rt.clone()))
                .unwrap_or_default();
            for p in pieces {
                if world.get_entity(p).is_ok() {
                    world.despawn(p);
                }
            }
            if let Some(rt) = rt {
                if rt.camera_entity != Entity::PLACEHOLDER
                    && world.get_entity(rt.camera_entity).is_ok()
                {
                    world.despawn(rt.camera_entity);
                }
                if rt.quad_entity != Entity::PLACEHOLDER && world.get_entity(rt.quad_entity).is_ok()
                {
                    world.despawn(rt.quad_entity);
                }
            }
            if world.get_entity(pending_ent).is_ok() {
                world.despawn(pending_ent);
            }
        });
    }
    for (entity, vis, _, _, dyn_opt, comp_opt) in props.iter() {
        let matched = if only_dynamic {
            dyn_opt.is_some_and(|d| d.id == id)
        } else {
            dyn_opt.is_some_and(|d| d.id == id) || vis.name == id
        };
        if matched {
            if let Some(comp) = comp_opt {
                for &piece in &comp.piece_entities {
                    commands.entity(piece).despawn();
                }
                comp.despawn_composite_rt(commands);
            }
            commands.entity(entity).despawn();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn add_anim_to_prop_or_composite(
    commands: &mut Commands,
    sparrow: Option<&ScriptSparrowData>,
    z_layer: f32,
    render_layer: Option<RenderLayers>,
    ctrl: &mut AnimationController,
    comp_opt: Option<&mut StageCompositeProp>,
    anim: &BaseAnimationData,
) {
    if let Some(comp) = comp_opt {
        let Some(ref dir) = comp.atlas_dir else {
            return;
        };
        let Ok(atlas) = AnimateAtlas::from_dir(dir) else {
            return;
        };
        let (_, indices) = atlas.build_layouts();
        if let Some(clip) = build_composite_clip(&atlas, &indices, anim) {
            let frame_ids: Vec<usize> = (0..clip.frames.len()).collect();
            ctrl.add_anim(&anim.name, frame_ids, clip.fps, clip.looped);
            ctrl.set_offset(&anim.name, clip.offset);
            ctrl.set_flip(&anim.name, clip.flip);
            let needed = clip.frames.iter().map(Vec::len).max().unwrap_or(0);
            if needed > comp.piece_entities.len()
                && let Some((base_tex, base_layout)) = comp.textures.first().cloned()
            {
                for i in comp.piece_entities.len()..needed {
                    let mut pe = commands.spawn((
                        Sprite::from_atlas_image(
                            base_tex.clone(),
                            TextureAtlas {
                                layout: base_layout.clone(),
                                index: 0,
                            },
                        ),
                        Transform::from_xyz(0.0, 0.0, composite_piece_z(z_layer, i)),
                        Visibility::Hidden,
                        StageCompositePiece,
                        CompositeAffine2d::default(),
                    ));
                    if let Some(ref rl) = render_layer {
                        pe.insert(rl.clone());
                    }
                    comp.piece_entities.push(pe.id());
                }
            }
            comp.clips.insert(anim.name.clone(), clip);
        }
        return;
    }
    if !anim.frame_indices.is_empty() {
        ctrl.add_anim(
            &anim.name,
            anim.frame_indices.clone(),
            anim.frame_rate.max(1.0),
            anim.looped,
        );
        ctrl.set_offset(&anim.name, anim.offsets);
    } else if let Some(sp) = sparrow {
        add_sparrow_animations(&sp.atlas, &sp.indices, ctrl, std::slice::from_ref(anim));
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_animated_script_prop(
    commands: &mut Commands,
    asset_server: &AssetServer,
    layouts: &mut Assets<TextureAtlasLayout>,
    images: &mut Assets<Image>,
    mods: &ModRegistry,
    mut preload: Option<&mut PlayPreloadTracker>,
    id: &str,
    path: &str,
    kind: ScriptPropAnimKind,
    anims: &[BaseAnimationData],
    color: [f32; 4],
    size: [f32; 2],
    pos: [f32; 2],
    z: f32,
    hud: bool,
    coord_mode: StageCoordMode,
    force_pixel: bool,
) -> Option<Entity> {
    let tint = Color::srgba(color[0], color[1], color[2], color[3]);
    let scroll_factor = if hud { [0.0, 0.0] } else { [1.0, 1.0] };
    let make_vis = |raw_size: [f32; 2]| StagePropVisual {
        name: id.to_string(),
        base_position: pos,
        base_scale: [1.0, 1.0],
        scroll_factor,
        base_flip: [false, false],
        base_angle_deg: 0.0,
        z_layer: z,
        visible: true,
        coord_mode,
        raw_size,
        velocity: [0.0, 0.0],
        acceleration: [0.0, 0.0],
        repeat: [false, false],
        custom_affine: None,
        overlay: false,
    };

    match kind {
        ScriptPropAnimKind::Static => {
            let resolved_file = mods
                .resolve_file(path)
                .or_else(|| mods.resolve_file(&format!("{path}.png")));
            let raw_size = resolved_file
                .as_deref()
                .and_then(super::super::super::stage::paths::read_image_dimensions)
                .unwrap_or(size);
            let srv = resolved_file
                .as_deref()
                .map(|p| mods.to_asset_server_path(p))
                .unwrap_or_else(|| path.to_string());
            let is_pixel = force_pixel || path.to_ascii_lowercase().contains("pixel");
            let tex: Handle<Image> = load_gpu_only_texture(asset_server, srv, is_pixel);
            if let Some(tr) = preload.as_deref_mut() {
                tr.register_handle(tex.clone());
            }
            let mut spr = Sprite::from_image(tex);
            spr.color = tint;
            let mut ec = commands.spawn((
                spr,
                Transform::from_xyz(0.0, 0.0, z),
                Visibility::Visible,
                make_vis(raw_size),
                DynamicScriptProp {
                    id: id.to_string(),
                    hud,
                },
            ));
            if is_pixel {
                ec.insert(crate::play::stage::sync::StagePropPixelSampler {
                    is_pixel: true,
                    sampler_applied: false,
                });
            }
            if hud {
                ec.insert(hud_render_layer());
            }
            Some(ec.id())
        }
        ScriptPropAnimKind::Rect => {
            let spr = Sprite::from_color(tint, Vec2::new(size[0].max(1.0), size[1].max(1.0)));
            let mut ec = commands.spawn((
                spr,
                Transform::from_xyz(0.0, 0.0, z),
                Visibility::Visible,
                make_vis(size),
                DynamicScriptProp {
                    id: id.to_string(),
                    hud,
                },
            ));
            if hud {
                ec.insert(hud_render_layer());
            }
            Some(ec.id())
        }
        ScriptPropAnimKind::Sparrow => {
            let Some(img_path) = mods
                .resolve_file(path)
                .or_else(|| mods.resolve_file(&format!("{path}.png")))
            else {
                warn!("spawn_sparrow({id}): missing image for '{path}'");
                crate::core::missing_assets::report_unresolved(path, "image not found");
                return None;
            };
            let xml_path = img_path.with_extension("xml");
            let Ok(atlas) = SparrowAtlas::from_file(&xml_path) else {
                warn!(
                    "spawn_sparrow({id}): failed to parse '{}'",
                    xml_path.display()
                );
                return None;
            };
            let (layout, indices) = atlas.build_layout();
            let mut controller = AnimationController::default();
            if anims.is_empty() {
                register_default_sparrow_idle(&atlas, &indices, &mut controller);
            } else {
                add_sparrow_animations(&atlas, &indices, &mut controller, anims);
            }
            if let Some(first_name) = anims.first().map(|a| a.name.as_str()).or(Some("idle"))
                && controller.has_animation(first_name)
            {
                controller.play(first_name, true, false, 0);
            }
            let frame_sizes: HashMap<usize, [f32; 2]> = atlas
                .frames
                .iter()
                .filter_map(|f| {
                    let (uw, uh) = if f.rotated {
                        (f.height, f.width)
                    } else {
                        (f.width, f.height)
                    };
                    indices.get(&f.name).copied().map(|idx| {
                        (
                            idx,
                            [f.frame_width.max(uw) as f32, f.frame_height.max(uh) as f32],
                        )
                    })
                })
                .collect();
            let frame_size = controller
                .current_atlas_index()
                .and_then(|idx| frame_sizes.get(&idx).copied())
                .unwrap_or([0.0, 0.0]);
            let initial_idx = controller.current_atlas_index().unwrap_or(0);
            let is_pixel = force_pixel || path.to_ascii_lowercase().contains("pixel");
            let tex: Handle<Image> = load_texture(
                asset_server,
                mods.to_asset_server_path(&img_path),
                TextureLoad::atlas(is_pixel),
            );
            if let Some(tr) = preload.as_deref_mut() {
                tr.register_handle(tex.clone());
            }
            let mut spr = Sprite::from_atlas_image(
                tex,
                TextureAtlas {
                    layout: layouts.add(layout),
                    index: initial_idx,
                },
            );
            spr.color = tint;
            let mut ec = commands.spawn((
                spr,
                Transform::from_xyz(0.0, 0.0, z),
                Visibility::Visible,
                controller,
                make_vis(frame_size),
                StageAtlasFrameSizes(frame_sizes),
                ScriptSparrowData { atlas, indices },
                DynamicScriptProp {
                    id: id.to_string(),
                    hud,
                },
            ));
            if is_pixel {
                ec.insert(crate::play::stage::sync::StagePropPixelSampler {
                    is_pixel: true,
                    sampler_applied: false,
                });
            }
            if hud {
                ec.insert(hud_render_layer());
            }
            Some(ec.id())
        }
        ScriptPropAnimKind::Atlas => {
            let Some(dir) = mods.resolve_dir(path) else {
                warn!("spawn_atlas({id}): missing atlas directory '{path}'");
                crate::core::missing_assets::report_unresolved(path, "atlas not found");
                return None;
            };
            let Ok(mut atlas) = AnimateAtlas::from_dir(&dir) else {
                warn!("spawn_atlas({id}): failed to parse '{}'", dir.display());
                return None;
            };
            let is_pixel = force_pixel || path.to_ascii_lowercase().contains("pixel");
            let (textures, indices) =
                crate::play::characters::asset_cache::load_animate_textures_taking(
                    &dir,
                    &mut atlas,
                    is_pixel,
                    mods,
                    asset_server,
                    layouts,
                    images,
                    preload,
                );
            let (base_tex, base_layout) = textures.first()?;
            let mut controller = AnimationController::default();
            let mut clips = HashMap::new();
            if anims.is_empty() {
                if let Some(clip) = sample_default_composite_clip(&atlas, &indices) {
                    let frame_ids: Vec<usize> = (0..clip.frames.len()).collect();
                    controller.add_anim("idle", frame_ids, clip.fps, clip.looped);
                    clips.insert("idle".to_string(), clip);
                }
            } else {
                for anim in anims {
                    if let Some(clip) = build_composite_clip(&atlas, &indices, anim) {
                        let frame_ids: Vec<usize> = (0..clip.frames.len()).collect();
                        controller.add_anim(&anim.name, frame_ids, clip.fps, clip.looped);
                        controller.set_offset(&anim.name, clip.offset);
                        controller.set_flip(&anim.name, clip.flip);
                        clips.insert(anim.name.clone(), clip);
                    }
                }
            }
            if let Some(first_name) = anims.first().map(|a| a.name.as_str()).or(Some("idle"))
                && controller.has_animation(first_name)
            {
                controller.play(first_name, true, false, 0);
            }
            let max_pieces = clips
                .values()
                .flat_map(|c| c.frames.iter())
                .map(Vec::len)
                .max()
                .unwrap_or(1)
                .max(1);
            let (bounds_min, bounds_size) = clips
                .values()
                .next()
                .map(|c| (c.bounds_min, c.bounds_size))
                .unwrap_or_else(|| compute_atlas_whole_bounds(&atlas, &indices));
            let mut piece_entities = Vec::with_capacity(max_pieces);
            for i in 0..max_pieces {
                let mut pe = commands.spawn((
                    Sprite::from_atlas_image(
                        base_tex.clone(),
                        TextureAtlas {
                            layout: base_layout.clone(),
                            index: 0,
                        },
                    ),
                    Transform::from_xyz(0.0, 0.0, composite_piece_z(z, i)),
                    Visibility::Hidden,
                    StageCompositePiece,
                    super::super::super::characters::spawn::CompositeAffine2d::default(),
                ));
                if hud {
                    pe.insert(hud_render_layer());
                }
                piece_entities.push(pe.id());
            }
            let placeholder = Sprite {
                color: tint,
                ..Default::default()
            };
            let composite = StageCompositeProp {
                atlas_dir: Some(dir),
                textures,
                clips,
                bounds_min,
                bounds_size,
                atlas_settings: AtlasSettings::default(),
                stage_matrix: atlas.stage_matrix,
                piece_entities,
                composite_rt: None,
            };
            let mut ec = commands.spawn((
                placeholder,
                Transform::from_xyz(0.0, 0.0, z),
                Visibility::Hidden,
                controller,
                make_vis(bounds_size),
                composite,
                DynamicScriptProp {
                    id: id.to_string(),
                    hud,
                },
            ));
            if hud {
                ec.insert(hud_render_layer());
            }
            Some(ec.id())
        }
    }
}
