//! Album roll: the art, its title and the OST name.

use super::*;

const Z_ALBUM: f32 = 42.5;
/// Side of the album art at rest (`album art placeholder`).
const ALBUM_ART_SIZE: f32 = 262.0;
/// Album art centre on screen (idle frame of `freeplay-album`).
const ALBUM_CENTER: [f32; 2] = [1075.0, 419.0];

#[derive(Component)]
pub(super) struct VSliceOstName;

#[derive(Component)]
pub(crate) struct VSliceAlbumArt;

/// Plays `switch` once, then loops `idle`.
#[derive(Component)]
pub(crate) struct VSliceAlbumTitle {
    pos: [f32; 2],
    geom: FrameGeom,
    switch: Vec<usize>,
    idle: Vec<usize>,
}

/// The OST name in the header: a script's, the album's own (`albumOSTName`), or V-Slice's
/// default for Random and the base game's albums. A song without an album, or with a mod album
/// that does not name its OST, is not from the official one: its header stays empty.
pub(crate) fn ost_name<'a>(
    script: Option<&'a str>,
    album: Option<&'a AlbumData>,
    official: bool,
) -> &'a str {
    script
        .or_else(|| album?.album_ost_name.as_deref())
        .unwrap_or(if official { "OFFICIAL OST" } else { "" })
}

pub(super) fn model_ost_name<'a>(
    look: Option<&'a MenuScriptLook>,
    model: &'a FreeplayModel,
) -> &'a str {
    ost_name(
        look.and_then(|l| l.freeplay_text("ost")),
        model.album.as_ref(),
        model.album_official,
    )
}

/// Spawns the art and title of `model`'s album (none for Random and songs without one).
pub(super) fn spawn_album(
    commands: &mut Commands,
    assets: &mut VSliceAssets,
    model: &FreeplayModel,
) {
    if let Some(album) = &model.album {
        let art_path = format!("{}.png", album.album_art_asset.trim_end_matches(".png"));
        if assets.mods.resolve_file(&art_path).is_some() {
            let art_tex = load_menu_image(&assets.mods, &assets.asset_server, &art_path);
            commands.spawn((
                // The art fills the atlas's placeholder whatever its own size.
                Sprite {
                    custom_size: Some(Vec2::splat(ALBUM_ART_SIZE)),
                    ..Sprite::from_image(art_tex)
                },
                Anchor::CENTER,
                // `animate_vslice_album` poses it; the centre was measured on the original.
                Transform::from_translation(flx(ALBUM_CENTER[0], ALBUM_CENTER[1], Z_ALBUM)),
                VSliceEntity,
                VSliceMover::new(MoverGroup::AlbumArt),
                VSliceAlbumArt,
            ));
        }
        let title_rel = album.album_title_asset.trim_end_matches(".png");
        if let Some(title_sheet) = SparrowSheet::load(
            &assets.mods,
            &assets.asset_server,
            &mut assets.layouts,
            title_rel,
        ) {
            // `AlbumRoll.buildAlbumTitle`: (FlxG.width - 355, 500) plus the album's offsets,
            // playing `idle0`.
            let idle = frames_of(&title_sheet, "idle");
            let switch = frames_of(&title_sheet, "switch");
            let pos = [
                SCREEN_WIDTH - 355.0 + album.album_title_offsets[0],
                500.0 + album.album_title_offsets[1],
            ];
            commands.spawn((
                title_sheet.sprite(),
                Anchor::CENTER,
                // `animate_vslice_album` places the frame it shows.
                Transform::from_xyz(0.0, 0.0, Z_ALBUM + 1.0),
                VSliceEntity,
                VSliceMover::new(MoverGroup::AlbumDetails),
                VSliceAlbumTitle {
                    pos,
                    geom: FrameGeom::of(&title_sheet),
                    switch,
                    idle,
                },
            ));
        }
    }
}

/// Poses the album art (rolling in, or bumped when another album replaces it) and plays its
/// title.
#[allow(clippy::type_complexity)] // Disjoint Bevy queries over the album parts.
pub(crate) fn animate_vslice_album(
    view: Res<VSliceFreeplayView>,
    mut art: Query<&mut Transform, With<VSliceAlbumArt>>,
    mut titles: Query<(&VSliceAlbumTitle, &mut Sprite, &mut Transform), Without<VSliceAlbumArt>>,
) {
    if !view.open {
        return;
    }
    let since_s = view
        .album_switch_s
        .or(view.transition.intro_done_s)
        .map_or(0.0, |start| view.transition.open_s - start);
    let switching = view.album_switch_s.is_some();
    let (offset, clockwise_deg) = album_art_pose(since_s, switching);
    for mut tf in &mut art {
        tf.translation = flx(
            ALBUM_CENTER[0] + offset[0],
            ALBUM_CENTER[1] + offset[1],
            Z_ALBUM,
        );
        tf.rotation = Quat::from_rotation_z(-clockwise_deg.to_radians());
    }
    let title_s = if switching {
        since_s
    } else {
        since_s - ALBUM_TITLE_DELAY_S
    };
    let step = (title_s.max(0.0) * 24.0) as usize;
    for (title, mut sprite, mut tf) in &mut titles {
        let index = title.switch.get(step).or_else(|| {
            let looped = step.saturating_sub(title.switch.len());
            title.idle.get(looped % title.idle.len().max(1))
        });
        let Some(&index) = index else { continue };
        if let Some(atlas) = sprite.texture_atlas.as_mut()
            && atlas.index != index
        {
            atlas.index = index;
        }
        let center = title
            .geom
            .center(index, title.pos, [0.0, 0.0], [1.0, 1.0], Z_ALBUM + 1.0);
        tf.translation = center + flx(0.0, 0.0, 0.0);
        tf.rotation = title.geom.rotation(index);
    }
}
