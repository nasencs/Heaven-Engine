//! Return-from-results rank slam: dimming, vignette, sparks, the capsule's trail and the DJ's
//! fist pump.

use super::*;

const SPARKS_SHEET: &str = "ui/freeplay/interface/sparks";
const SPARKS_ADD_SHEET: &str = "ui/freeplay/interface/sparks-add";
const RANK_VIGNETTE_PATH: &str = "ui/freeplay/interface/rank-vignette.png";

/// Progress of V-Slice's new-rank animation (see [`crate::ui::freeplay::rank_anim`]).
#[derive(Debug, Clone)]
pub(super) struct RankState {
    pub(super) song_id: String,
    pub(super) new_rank: ClearRank,
    pub(super) old_rank: Option<ClearRank>,
    /// Seconds into the animation at the last frame (`None` before it started).
    pub(super) last_r: Option<f32>,
    /// Seed of the random shakes and angles.
    pub(super) seed: u32,
    /// The ranked capsule is drawn above the dimming.
    pub(super) raised: bool,
}

#[derive(Debug, Clone)]
pub(super) struct DjFistPump {
    pub(super) pump_label: String,
    pub(super) loss_label: String,
    pub(super) frames: FistPumpFrames,
}

/// Pieces of the new-rank animation.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum VSliceRankPart {
    /// `rankCamera.fade`: black over everything.
    Black,
    /// `rankBg`.
    Dim,
    /// `rankVignette` (on the menu camera, ADD).
    Vignette,
    /// `sparks` / `sparksADD` (on the rank camera, ADD).
    Sparks,
    /// `SongMenuItem.fadeAnim`'s trail: copy `n` of the capsule, flying out.
    Ghost(u8),
}

/// Frames and Flixel position of a sparks sprite.
#[derive(Component, Clone)]
struct VSliceRankSparks {
    frames: Vec<usize>,
    geom: FrameGeom,
    pos: [f32; 2],
    canvas: [f32; 2],
}

fn rank_slam_sound(rank: ClearRank) -> &'static str {
    match rank {
        ClearRank::Marvelous | ClearRank::Perfect => "ui/freeplay/ranks/slam/perfect.ogg",
        ClearRank::Excellent => "ui/freeplay/ranks/slam/excellent.ogg",
        ClearRank::Great => "ui/freeplay/ranks/slam/great.ogg",
        ClearRank::Good => "ui/freeplay/ranks/slam/good.ogg",
        ClearRank::Loss => "ui/freeplay/ranks/slam/loss.ogg",
    }
}

/// Above the menu, below the ranked capsule: `rankBg`.
const Z_RANK_DIM: f32 = 60.0;
/// `rankVignette` (on the menu camera).
const Z_RANK_VIGNETTE: f32 = 56.0;
/// The ranked capsule, on `rankCamera`.
const Z_RANK_CAPSULE: f32 = 61.0;
const Z_RANK_SPARKS: f32 = 66.0;
const Z_RANK_BLACK: f32 = 900.0;
/// Copies in `SongMenuItem.fadeAnim`'s trail.
const RANK_GHOSTS: u8 = 15;
/// Big enough to cover the screen at any zoom of the animation.
const RANK_COVER_PX: f32 = 8000.0;

/// Spawns the pieces of the new-rank animation; the sparks only when there was an old rank.
pub(super) fn spawn_rank_parts(
    commands: &mut Commands,
    assets: &mut VSliceAssets,
    old_rank: Option<ClearRank>,
) {
    let cover = |color: Color, z: f32, part: VSliceRankPart| {
        (
            Sprite {
                color,
                custom_size: Some(Vec2::splat(RANK_COVER_PX)),
                ..default()
            },
            Transform::from_xyz(0.0, 0.0, z),
            part,
            VSliceEntity,
        )
    };
    commands.spawn(cover(Color::BLACK, Z_RANK_BLACK, VSliceRankPart::Black));
    commands.spawn(cover(
        Color::srgba_u8(0, 0, 0, 0xD3),
        Z_RANK_DIM,
        VSliceRankPart::Dim,
    ));
    if let Some(size) = png_size(&assets.mods, RANK_VIGNETTE_PATH) {
        // `scale.set(2, 2)` + `updateHitbox()` at (0, 0): the image covers the screen.
        let tex = load_menu_image(&assets.mods, &assets.asset_server, RANK_VIGNETTE_PATH);
        commands.spawn((
            Sprite {
                image: tex,
                color: Color::WHITE.with_alpha(0.0),
                custom_size: Some(size * 2.0),
                ..default()
            },
            Anchor::TOP_LEFT,
            Transform::from_translation(flx(0.0, 0.0, Z_RANK_VIGNETTE)),
            MenuSpriteFx::blend(FunkinBlendMode::Add),
            VSliceRankPart::Vignette,
            VSliceEntity,
        ));
    }
    let Some(old_rank) = old_rank else {
        return;
    };
    // `sparks` at (517, 134) and `sparksADD` at (498, 116), tinted with the old rank's colour.
    for (sheet_rel, prefix, pos, color) in [
        (SPARKS_SHEET, "sparks", [517.0, 134.0], Color::WHITE),
        (
            SPARKS_ADD_SHEET,
            "sparks add",
            [498.0, 116.0],
            crate::ui::freeplay::rank_anim::rank_freeplay_color(old_rank),
        ),
    ] {
        let Some(sheet) = SparrowSheet::load(
            &assets.mods,
            &assets.asset_server,
            &mut assets.layouts,
            sheet_rel,
        ) else {
            continue;
        };
        let frames = frames_of(&sheet, prefix);
        if frames.is_empty() {
            continue;
        }
        let mut sprite = sheet.sprite();
        sprite.color = color;
        commands.spawn((
            sprite,
            Anchor::CENTER,
            Transform::default(),
            Visibility::Hidden,
            MenuSpriteFx::blend(FunkinBlendMode::Add),
            VSliceRankPart::Sparks,
            VSliceRankSparks {
                frames,
                geom: FrameGeom::of(&sheet),
                pos,
                canvas: sheet.canvas,
            },
            VSliceEntity,
        ));
    }
}

/// Where Flixel screen point `p` (y down) of a camera zoomed by `zoom` around the screen centre
/// lands on screen.
pub(super) fn zoomed(p: Vec2, zoom: f32) -> Vec2 {
    let centre = Vec2::new(SCREEN_WIDTH, SCREEN_HEIGHT) * 0.5;
    centre + (p - centre) * zoom
}

/// Converts a Flixel screen point to world space under the menu camera (`zoom`, `cam`).
fn screen_to_world(p: Vec2, z: f32, cam: Vec2, zoom: f32) -> Vec3 {
    let bevy = flx(p.x, p.y, z);
    (cam + bevy.truncate() / zoom).extend(z)
}

#[allow(clippy::type_complexity)]
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct RankQueries<'w, 's> {
    roots: Query<
        'w,
        's,
        (Entity, &'static mut VSliceCapsule, &'static mut Transform),
        (
            Without<VSliceCapsuleRank>,
            Without<VSliceRankPart>,
            Without<Camera>,
        ),
    >,
    bgs: Query<
        'w,
        's,
        (&'static VSliceCapsuleBg, &'static Sprite),
        (Without<VSliceRankPart>, Without<VSliceCapsuleRank>),
    >,
    badges: Query<
        'w,
        's,
        (
            &'static VSliceCapsuleRank,
            &'static mut Sprite,
            &'static mut Transform,
            &'static mut Visibility,
        ),
        (
            Without<VSliceCapsule>,
            Without<VSliceRankPart>,
            Without<Camera>,
        ),
    >,
    parts: Query<
        'w,
        's,
        (
            &'static VSliceRankPart,
            &'static mut Sprite,
            &'static mut Transform,
            &'static mut Visibility,
            Option<&'static VSliceRankSparks>,
        ),
        (
            Without<VSliceCapsule>,
            Without<VSliceCapsuleRank>,
            Without<VSliceCapsuleBg>,
            Without<Camera>,
        ),
    >,
    children: Query<'w, 's, &'static Children>,
    meshes: Query<'w, 's, &'static mut Mesh2d>,
    glow: Query<
        'w,
        's,
        &'static mut Visibility,
        (
            With<VSliceCapsuleGlowSprite>,
            Without<VSliceCapsuleRank>,
            Without<VSliceRankPart>,
        ),
    >,
    camera: Query<
        'w,
        's,
        (&'static mut Transform, &'static mut Projection),
        (
            With<Camera2d>,
            With<IsDefaultUiCamera>,
            Without<VSliceCapsule>,
            Without<VSliceCapsuleRank>,
            Without<VSliceRankPart>,
        ),
    >,
}

/// Plays V-Slice's new-rank animation once the DJ intro is over (`rankAnimStart`): runs after
/// the capsules are placed and overrides the ranked capsule, its badge and the menu camera.
#[allow(clippy::too_many_arguments)] // Audio, music and the DJ all react to the animation.
pub(crate) fn animate_vslice_rank(
    mut commands: Commands,
    time: Res<Time>,
    mut view: ResMut<VSliceFreeplayView>,
    mods: Option<Res<ModRegistry>>,
    asset_server: Option<Res<AssetServer>>,
    mut shared: ResMut<MenuSharedState>,
    mut q: RankQueries,
) {
    use crate::ui::freeplay::rank_anim::{
        CAPSULE_SIZE, DISPLAY_S, RankEvent, camera_shake, covering_zoom, events_between,
        neighbour_wobble, rank_frame, rank_freeplay_color, rank_in_sound, selected_capsule_shake,
    };

    let active = view.open && view.rank.is_some();
    if !active {
        if view.menu_cam_touched {
            view.menu_cam_touched = false;
            for (mut tf, mut proj) in &mut q.camera {
                tf.translation = Vec3::ZERO;
                if let Projection::Orthographic(ref mut ortho) = *proj {
                    ortho.scale = 1.0;
                }
            }
            for (_, _, mut tf) in &mut q.roots {
                tf.rotation = Quat::IDENTITY;
                tf.scale = Vec3::ONE;
            }
        }
        return;
    }
    let r = view.transition.since_intro_done().unwrap_or(-1.0);
    let Some(mut rank) = view.rank.clone() else {
        return;
    };
    let frame = rank_frame(r);
    let selected_slot = view.selected_slot;
    let loss = rank.new_rank == ClearRank::Loss;

    // One-off moments.
    if r >= 0.0 {
        for event in events_between(rank.last_r, r) {
            let sfx = |commands: &mut Commands, path: &str| {
                if let (Some(mods), Some(server)) = (mods.as_deref(), asset_server.as_deref()) {
                    play_menu_sfx(commands, mods, server, path, 1.0);
                }
            };
            match event {
                RankEvent::Start => {
                    shared.fade_menu_music(0.0, 0.05);
                    if let (Some(fist), Some(dj)) = (view.dj_fist.clone(), view.dj_anim.as_mut()) {
                        let label = if loss {
                            &fist.loss_label
                        } else {
                            &fist.pump_label
                        };
                        let (start, segment) = fist.frames.intro(loss);
                        dj.play(label, start, segment);
                    }
                }
                RankEvent::RankIn => sfx(&mut commands, rank_in_sound(rank.new_rank)),
                RankEvent::Slam => sfx(&mut commands, rank_slam_sound(rank.new_rank)),
                RankEvent::Impact => {
                    if let (Some(fist), Some(dj)) = (view.dj_fist.clone(), view.dj_anim.as_mut()) {
                        let label = if loss {
                            &fist.loss_label
                        } else {
                            &fist.pump_label
                        };
                        let (start, segment) = fist.frames.after_slam(loss);
                        dj.play(label, start, segment);
                    }
                    // `fadeAnim`: copies of the capsule fly out, tinted with the new rank.
                    if let Some((_, sprite)) = q.bgs.iter().find(|(bg, _)| bg.slot == selected_slot)
                    {
                        for n in 0..RANK_GHOSTS {
                            let mut ghost = sprite.clone();
                            ghost.color = rank_freeplay_color(rank.new_rank).with_alpha(0.0);
                            commands.spawn((
                                ghost,
                                Anchor::CENTER,
                                Transform::default(),
                                MenuSpriteFx::blend(FunkinBlendMode::Add),
                                VSliceRankPart::Ghost(n),
                                VSliceEntity,
                            ));
                        }
                    }
                }
                RankEvent::End => {}
            }
        }
        rank.last_r = Some(r);
    }
    let ended = r >= crate::ui::freeplay::rank_anim::END_S;

    // `funnyCam`: zoom and the impact shake.
    let shake = camera_shake(r, (time.elapsed_secs() * 60.0) as u32);
    let menu_zoom = covering_zoom(frame.menu_zoom, shake);
    let cam = Vec2::new(shake.x, -shake.y);
    for (mut tf, mut proj) in &mut q.camera {
        tf.translation = cam.extend(tf.translation.z);
        if let Projection::Orthographic(ref mut ortho) = *proj {
            ortho.scale = 1.0 / menu_zoom;
        }
    }
    view.menu_cam_touched = true;

    // The capsules.
    let rank_zoom = frame.rank_zoom;
    let half = Vec2::new(CAPSULE_SIZE.x * 0.5, -CAPSULE_SIZE.y * 0.5);
    let raised = frame.capsule_on_rank_camera && r >= 0.0;
    let mut requeue = None;
    for (entity, mut cap, mut tf) in &mut q.roots {
        if cap.slot == selected_slot && raised != rank.raised {
            requeue = Some(entity);
        }
        if cap.slot == selected_slot && raised {
            let pos = frame.capsule_pos + selected_capsule_shake(r, rank.seed);
            cap.pos = frame.capsule_pos;
            let centre = zoomed(pos + CAPSULE_SIZE * 0.5, rank_zoom);
            let k = rank_zoom / menu_zoom;
            let rot = Quat::from_rotation_z(-frame.capsule_angle_deg.to_radians());
            let world = screen_to_world(centre, Z_RANK_CAPSULE, cam, menu_zoom);
            tf.translation = world - rot * (half * k).extend(0.0);
            tf.rotation = rot;
            tf.scale = Vec3::new(k, k, 1.0);
            continue;
        }
        tf.scale = Vec3::ONE;
        tf.rotation = Quat::IDENTITY;
        let distance = cap.slot.abs_diff(selected_slot).saturating_sub(1);
        if cap.slot != selected_slot
            && let Some((offset, angle)) =
                neighbour_wobble(r, distance, rank.seed ^ cap.slot as u32)
        {
            let rot = Quat::from_rotation_z(-angle.to_radians());
            tf.translation += Vec3::new(offset.x, -offset.y, 0.0)
                + (half - (rot * half.extend(0.0)).truncate()).extend(0.0);
            tf.rotation = rot;
        }
    }
    // Bevy sorts a 2D mesh by the z it had when queued, and queues it again only when its
    // mesh or material changes: touch the capsule's meshes when it changes layer.
    rank.raised = raised;
    if let Some(root) = requeue {
        for entity in q.children.iter_descendants(root) {
            if let Ok(mut mesh) = q.meshes.get_mut(entity) {
                mesh.set_changed();
            }
        }
    }
    for mut vis in &mut q.glow {
        if frame.capsule_on_rank_camera && *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
        }
    }

    // The badge: the old rank, then the new one landing from scale 20.
    if let Some(badges) = view.rank_badges.clone() {
        for (badge, mut sprite, mut tf, mut vis) in &mut q.badges {
            if badge.slot != selected_slot || r < 0.0 {
                continue;
            }
            let shown = match frame.rank_scale {
                Some(scale) => {
                    let frames = badges.of(rank.new_rank);
                    let step = ((r - DISPLAY_S) * 24.0) as usize;
                    frames
                        .get(step.min(frames.len().saturating_sub(1)))
                        .map(|&i| (i, scale, rank.new_rank))
                }
                None if frame.old_rank_visible => rank
                    .old_rank
                    .and_then(|old| badges.of(old).last().map(|&i| (i, 0.9, old))),
                None => None,
            };
            let Some((index, scale, shown_rank)) = shown else {
                *vis = Visibility::Hidden;
                continue;
            };
            *vis = Visibility::Inherited;
            if let Some(atlas) = sprite.texture_atlas.as_mut() {
                atlas.index = index;
            }
            let dy = if matches!(shown_rank, ClearRank::Good | ClearRank::Great) {
                8.0
            } else {
                0.0
            };
            // Scaled around the centre of its 0.9 hitbox (`updateHitbox` at 0.9).
            let c = badges.canvas;
            let pos = [
                420.0 + 0.9 * c[0] * 0.5 - c[0] * 0.5,
                41.0 + dy + 0.9 * c[1] * 0.5 - c[1] * 0.5,
            ];
            tf.translation = badges.geom.center(
                index,
                pos,
                [c[0] * 0.5, c[1] * 0.5],
                [scale, scale],
                badge.z,
            );
            tf.scale = Vec3::new(scale, scale, 1.0);
        }
    }

    // Black, dim, vignette, sparks and the capsule trail.
    let ghost_origin = frame.capsule_pos;
    // `new FlxTrail(impactThing, null, 15, 0.03, 0.01, 0.069)`: all but the newest are opaque.
    let ghost_alphas = flx_trail_alphas(usize::from(RANK_GHOSTS), 0.01, 0.069);
    let new_color = rank_freeplay_color(rank.new_rank);
    for (part, mut sprite, mut tf, mut vis, sparks) in &mut q.parts {
        match *part {
            VSliceRankPart::Black => {
                sprite.color = Color::BLACK.with_alpha(frame.black_alpha);
                tf.translation = cam.extend(Z_RANK_BLACK);
            }
            VSliceRankPart::Dim => {
                sprite.color = Color::srgba_u8(0, 0, 0, 0xD3)
                    .with_alpha(0xD3 as f32 / 255.0 * frame.dim_alpha);
                tf.translation = cam.extend(Z_RANK_DIM);
            }
            VSliceRankPart::Vignette => {
                sprite.color = new_color.with_alpha(frame.vignette_alpha);
            }
            VSliceRankPart::Sparks => {
                let Some(sparks) = sparks else { continue };
                let step = ((r - crate::ui::freeplay::rank_anim::RANK_IN_S) * 24.0).floor();
                let index = (step >= 0.0)
                    .then(|| sparks.frames.get(step as usize))
                    .flatten();
                let Some(&index) = index else {
                    *vis = Visibility::Hidden;
                    continue;
                };
                *vis = Visibility::Inherited;
                if let Some(atlas) = sprite.texture_atlas.as_mut() {
                    atlas.index = index;
                }
                let c = sparks.canvas;
                let local = sparks.geom.center(
                    index,
                    sparks.pos,
                    [c[0] * 0.5, c[1] * 0.5],
                    [0.5, 0.5],
                    0.0,
                );
                let screen = zoomed(Vec2::new(local.x, -local.y), rank_zoom);
                tf.translation = screen_to_world(screen, Z_RANK_SPARKS, cam, menu_zoom);
                let s = 0.5 * rank_zoom / menu_zoom;
                tf.scale = Vec3::new(s, s, 1.0);
            }
            VSliceRankPart::Ghost(n) => {
                // `impactThing` grows 1 -> 2.5 over 0.5 s around its centre; the trail lags
                // 0.03 s per copy and fades over 0.6 s (`quadOut`).
                let t = r - crate::ui::freeplay::rank_anim::IMPACT_S - 0.03 * f32::from(n);
                if t < 0.0 {
                    *vis = Visibility::Hidden;
                    continue;
                }
                *vis = Visibility::Inherited;
                let grow = 1.0 + 1.5 * (t / 0.5).clamp(0.0, 1.0);
                let fade = 1.0
                    - crate::utils::easing::EaseKind::QuadOut.eval(f64::from(
                        ((r - crate::ui::freeplay::rank_anim::IMPACT_S) / 0.6).clamp(0.0, 1.0),
                    )) as f32;
                let alpha = ghost_alphas.get(usize::from(n)).copied().unwrap_or(0.0) * fade;
                sprite.color = new_color.with_alpha(alpha);
                let centre = ghost_origin + CAPSULE_SIZE / 0.8 * 0.5;
                tf.translation = flx(
                    centre.x,
                    centre.y,
                    Z_RANK_VIGNETTE - 1.0 + f32::from(n) * 0.01,
                );
                tf.scale = Vec3::new(grow, grow, 1.0);
            }
        }
    }

    if ended {
        // `uiStateMachine.transition(Idle)` and `playCurSongPreview`.
        view.rank = None;
        for (_, _, _, mut vis, _) in &mut q.parts {
            *vis = Visibility::Hidden;
        }
    } else {
        view.rank = Some(rank);
    }
}
