//! Building the whole screen: background, backing card, DJ, overhang, HUD and the confirm
//! pieces.

use super::*;

const Z_BACKING: f32 = 25.0;
const Z_BACKING_GLOW: f32 = 25.8;
const Z_BG: f32 = 26.0;
/// `confirmGlow2`, `confirmGlow`, `confirmTextGlow` and `backingTextYeah`, in this order.
const Z_CONFIRM: f32 = 25.5;
/// V-Slice draws the DJ and the difficulty images behind the backing image: a new difficulty
/// slides out from under it, next to the selector's arrow.
const Z_DJ: f32 = 25.91;
/// Over everything that leaves through the top (capsules, letters).
const Z_OVERHANG: f32 = 46.0;
/// Height of the top bar (`overhangStuff`) and how much of it is on screen at rest.
pub(crate) const OVERHANG_H: f32 = 164.0;
pub(crate) const OVERHANG_VISIBLE_H: f32 = 64.0;
const FONT_5BY7_BOLD_PATH: &str = "ui/fonts/5by7-bold.ttf";
/// Width of `back.png`, for the plain card drawn when it is missing.
const BACKING_CARD_W: f32 = 524.0;
/// Text copies per `BGScrollingText` row (enough to cover the screen at the smallest size).
const SCROLL_BANNER_COPIES: usize = 8;
const BACKING_CARD_PATH: &str = "ui/freeplay/interface/back.png";
const BEAT_GLOW_PATH: &str = "ui/freeplay/interface/beat-glow.png";
const DEFAULT_BG_PATH: &str = "ui/freeplay/backgrounds/bf/week1.png";
const HIGHSCORE_SHEET: &str = "ui/freeplay/interface/highscore";
const CLEAR_BOX_PATH: &str = "ui/freeplay/interface/clear-box.png";
const DIFF_SELECTOR_SHEET: &str = "ui/freeplay/interface/difficulty-selector";
const CARD_GLOW_PATH: &str = "ui/freeplay/interface/card-glow.png";
const CONFIRM_GLOW_PATH: &str = "ui/freeplay/interface/confirm-glow-1.png";
const CONFIRM_GLOW_DARK_PATH: &str = "ui/freeplay/interface/confirm-glow-2.png";
const CONFIRM_TEXT_PATH: &str = "ui/freeplay/interface/glowing-text.png";
/// `backingTextYeah`: the phrases that cross the card when a song is confirmed.
const CONFIRM_PHRASES_ATLAS: &str = "ui/freeplay/styles/bf/backing-card";
const STARS_SPRITEMAP_PATH: &str = "ui/freeplay/difficulty/freeplay-stars/spritemap1.png";
const STARS_ANIMATION_PATH: &str = "ui/freeplay/difficulty/freeplay-stars/Animation.json";
const FLAME_SHEET: &str = "ui/freeplay/difficulty/freeplay-flame";
/// The same flames in purple, plus the lit star (`lit star`): the engine's own tier above
/// V-Slice's blue fire.
const PURPLE_FIRE_SHEET: &str = "ui/freeplay/difficulty/freeplay-fire-purple";
/// The exact rating, in the gap between the stars and the album, parallel to both.
const EXACT_RATING_POS: [f32; 2] = [1100.0, 278.0];
/// The `+` after the last star, for ratings the stars cannot show.
const RATING_PLUS_POS: [f32; 2] = [1257.0, 276.0];
const RATING_PLUS_SIZE: f32 = 40.0;
/// The purple lit star's outline: the `+` only shows past a full row of purple fire.
const RATING_PLUS_OUTLINE: Color = Color::srgb(125.0 / 255.0, 84.0 / 255.0, 1.0);
const EXACT_RATING_SIZE: f32 = 16.0;
const EXACT_RATING_ALPHA: f32 = 0.75;
/// Tilt of the star row, shared by the exact rating and the `+` that sit along it.
const STARS_TILT_DEG: f32 = -9.0;

#[derive(Component)]
pub(super) struct VSliceBgImage;

#[derive(Component)]
pub(super) struct VSliceScrollBanner {
    /// Which of the playable character's texts it scrolls (1–3), and that text: a script
    /// replaces it with the `card:<n>` slot.
    pub(super) text_slot: u8,
    pub(super) default_text: String,
    pub(super) y: f32,
    /// Positive scrolls left, negative right.
    pub(super) speed_px_s: f32,
    /// Index of this copy in the row.
    pub(super) copy: usize,
}

#[derive(Component)]
pub(super) struct VSliceBeatGlow;

/// `charSelectHint`, whose opacity swings.
#[derive(Component)]
pub(crate) struct VSliceCharSelectHint;

#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_vslice_screen(
    commands: &mut Commands,
    menu: &MainMenuState,
    model: &mut FreeplayModel,
    look: Option<&MenuScriptLook>,
    view: &mut VSliceFreeplayView,
    assets: &mut VSliceAssets,
) {
    model.start_background_ratings(&assets.mods, &menu.songs);
    // A script changing the look rebuilds the open screen: no intro, the DJ keeps going.
    let reopening = view.open;
    if !reopening {
        // A new rank plays the normal intro under a black screen (`rankCamera.fade`), then
        // `rankAnimStart` when the DJ intro ends (see `rank_anim`).
        view.transition = FreeplayTransition::default();
        if std::mem::take(&mut model.from_char_select) {
            view.transition.skip_intro = true;
            view.transition.intro_done_s = Some(0.0);
            view.transition.from_char_select_s = Some(0.0);
            view.char_select_wait_frames = 0;
            view.char_select_wait_s = 0.0;
        }
        view.rank = None;
        view.album_switch_s = None;
    }

    let style = model.style.clone();
    let style = style.as_ref();
    let bg_path = look
        .and_then(|l| l.freeplay_bg.as_deref())
        .filter(|p| !p.is_empty() && assets.mods.resolve_file(p).is_some())
        .map(ToString::to_string)
        .or_else(|| {
            style
                .map(|s| format!("{}.png", s.bg_asset.trim_end_matches(".png")))
                .filter(|p| assets.mods.resolve_file(p).is_some())
        })
        .unwrap_or_else(|| DEFAULT_BG_PATH.to_string());
    let vcr = vcr_font(&assets.mods, &assets.asset_server);
    let font_5by7: Handle<Font> = {
        let srv = assets
            .mods
            .resolve_asset_server_path(FONT_5BY7_PATH)
            .unwrap_or_else(|| FONT_5BY7_PATH.to_string());
        assets.asset_server.load(srv)
    };

    // Backing card (`back.png`, unscaled): BF's `backcard-bf` turns it `#FFD863` once the DJ
    // intro ends, and Pico's `#98A2F3`; a script may pick another colour.
    let pico_card = crate::ui::freeplay::pico_card::is_used_by(&model.character_id);
    let default_card = if pico_card {
        crate::ui::freeplay::pico_card::CARD_COLOR
    } else {
        Color::srgb_u8(0xFF, 0xD8, 0x63)
    };
    let card_color = look
        .and_then(|l| l.freeplay_backing_color.as_deref())
        .map_or(default_card, |hex| parse_hex_color(hex, default_card));
    let back_size = png_size(&assets.mods, BACKING_CARD_PATH);
    let back_tex = back_size
        .is_some()
        .then(|| load_menu_image(&assets.mods, &assets.asset_server, BACKING_CARD_PATH));
    if let Some(back_tex) = &back_tex {
        commands.spawn((
            Sprite {
                image: back_tex.clone(),
                color: card_color,
                ..default()
            },
            Anchor::TOP_LEFT,
            Transform::from_translation(flx(0.0, 0.0, Z_BACKING)),
            VSliceEntity,
            VSliceMover::new(MoverGroup::Card),
        ));
    } else {
        commands.spawn((
            rect_tl(
                0.0,
                0.0,
                BACKING_CARD_W,
                SCREEN_HEIGHT,
                Z_BACKING,
                card_color,
            ),
            VSliceEntity,
            VSliceMover::new(MoverGroup::Card),
        ));
    }

    // `orangeBackShit` (84, 440): a 75 px band alpha-masked by the card's top rows, plus
    // `alsoOrangeLOL` (0, 440, 100 x 75).
    if !pico_card
        && look
            .and_then(|l| l.freeplay_backing_color.as_deref())
            .is_none()
    {
        let band_w = back_size.map_or(BACKING_CARD_W, |s| s.x);
        let band = Color::srgb_u8(0xFE, 0xDA, 0x00);
        match &back_tex {
            Some(tex) => commands.spawn((
                Sprite {
                    image: tex.clone(),
                    color: band,
                    rect: Some(Rect::new(0.0, 0.0, band_w, 75.0)),
                    ..default()
                },
                Anchor::TOP_LEFT,
                Transform::from_translation(flx(84.0, 440.0, Z_BACKING + 0.1)),
                VSliceEntity,
                VSliceMover::new(MoverGroup::CardBand),
            )),
            None => commands.spawn((
                rect_tl(84.0, 440.0, band_w, 75.0, Z_BACKING + 0.1, band),
                VSliceEntity,
                VSliceMover::new(MoverGroup::CardBand),
            )),
        };
        commands.spawn((
            rect_tl(
                0.0,
                440.0,
                100.0,
                75.0,
                Z_BACKING + 0.15,
                Color::srgb_u8(0xFF, 0xD4, 0x00),
            ),
            VSliceEntity,
            VSliceMover::new(MoverGroup::CardBand),
        ));
    }
    let dj_data = model
        .characters
        .get(&model.character_id)
        .and_then(|p| p.data.freeplay_dj.as_ref());
    let txt1 = dj_data
        .and_then(|d| d.text1.as_deref())
        .unwrap_or("BOYFRIEND");
    let txt2 = dj_data
        .and_then(|d| d.text2.as_deref())
        .unwrap_or("HOT BLOODED IN MORE WAYS THAN ONE");
    let txt3 = dj_data
        .and_then(|d| d.text3.as_deref())
        .unwrap_or("PROTECT YO NUTS");
    let font_5by7_bold: Handle<Font> = {
        let srv = assets
            .mods
            .resolve_asset_server_path(FONT_5BY7_BOLD_PATH)
            .unwrap_or_else(|| FONT_5BY7_BOLD_PATH.to_string());
        assets.asset_server.load(srv)
    };
    // `backcard-bf`'s `BGScrollingText`s: (text, y, size, bold, px per 60 fps frame, colour).
    let banner_specs: [(u8, &str, f32, f32, bool, f32, Color); 6] = [
        (
            2,
            txt2,
            160.0,
            43.0,
            true,
            6.8,
            Color::srgb_u8(0xFF, 0xF3, 0x83),
        ),
        (
            1,
            txt1,
            220.0,
            60.0,
            false,
            -3.8,
            Color::srgb_u8(0xFF, 0x99, 0x63),
        ),
        (3, txt3, 285.0, 43.0, true, 3.5, Color::WHITE),
        (
            1,
            txt1,
            335.0,
            60.0,
            false,
            -3.8,
            Color::srgb_u8(0xFF, 0x99, 0x63),
        ),
        (
            2,
            txt2,
            397.0,
            43.0,
            true,
            6.8,
            Color::srgb_u8(0xFF, 0xF3, 0x83),
        ),
        (
            1,
            txt1,
            450.0,
            60.0,
            false,
            -3.8,
            Color::srgb_u8(0xFE, 0xA4, 0x00),
        ),
    ];
    if pico_card {
        crate::ui::freeplay::pico_card::spawn(
            commands,
            &assets.mods,
            &assets.asset_server,
            &mut assets.layouts,
        );
    }
    for (text_slot, msg, y, size, bold, speed, color) in
        banner_specs.into_iter().filter(|_| !pico_card)
    {
        let font = if bold { &font_5by7_bold } else { &font_5by7 };
        let shown = look
            .and_then(|l| l.freeplay_text(&format!("card:{text_slot}")))
            .unwrap_or(msg);
        for copy in 0..SCROLL_BANNER_COPIES {
            commands.spawn((
                vcr_text(
                    font,
                    shown,
                    size,
                    color,
                    Anchor::TOP_LEFT,
                    Justify::Left,
                    flx(-SCREEN_WIDTH, y, Z_BACKING_TEXT),
                ),
                VSliceEntity,
                VSliceMover::new(MoverGroup::CardDecor),
                VSliceScrollBanner {
                    text_slot,
                    default_text: msg.to_string(),
                    y,
                    speed_px_s: speed * 60.0,
                    copy,
                },
            ));
        }
    }

    // Beat glow pulsing over the backing card (`beat-glow.png`).
    if !pico_card && assets.mods.resolve_file(BEAT_GLOW_PATH).is_some() {
        let glow_tex = load_menu_image(&assets.mods, &assets.asset_server, BEAT_GLOW_PATH);
        commands.spawn((
            Sprite {
                image: glow_tex,
                color: Color::WHITE.with_alpha(0.0),
                ..default()
            },
            Anchor::CENTER_LEFT,
            Transform::from_translation(flx(-120.0, 480.0, Z_BACKING_GLOW)),
            VSliceEntity,
            VSliceMover::new(MoverGroup::CardDecor),
            VSliceBeatGlow,
        ));
    }

    // `backingImage`: x = card width * 0.74, `setGraphicSize(0, FlxG.height + 1)`, AngleMask
    // with its default `endPosition` x of 90 texture pixels.
    let bg_tex = load_menu_image(&assets.mods, &assets.asset_server, &bg_path);
    let bg_size =
        png_size(&assets.mods, &bg_path).unwrap_or(Vec2::new(SCREEN_WIDTH, SCREEN_HEIGHT));
    let bg_scale = (SCREEN_HEIGHT + 1.0) / bg_size.y.max(1.0);
    let bg_x = back_size.map_or(BACKING_CARD_W, |s| s.x) * 0.74;
    commands.spawn((
        Sprite::from_image(bg_tex),
        Anchor::TOP_LEFT,
        Transform::from_translation(flx(bg_x, 0.0, Z_BG)).with_scale(Vec3::splat(bg_scale)),
        MenuSpriteFx::default().with(SpriteFilter::AngleMask {
            end_x_px: 90.0,
            tint: [1.0, 1.0, 1.0],
        }),
        VSliceEntity,
        VSliceMover::new(MoverGroup::BgImage),
        VSliceBgImage,
    ));
    // `blackOverlayBullshitLOLXD`: a black copy of the backing image under the same mask that
    // slides in from the right while the DJ intro plays (drawn below the backing image).
    commands.spawn((
        Sprite {
            image: load_menu_image(&assets.mods, &assets.asset_server, &bg_path),
            color: Color::BLACK,
            ..default()
        },
        Anchor::TOP_LEFT,
        Transform::from_translation(flx(bg_x, 0.0, Z_BG - 0.01)).with_scale(Vec3::splat(bg_scale)),
        MenuSpriteFx::default().with(SpriteFilter::AngleMask {
            end_x_px: 90.0,
            tint: [0.0, 0.0, 0.0],
        }),
        VSliceEntity,
        VSliceMover::new(MoverGroup::BlackOverlay),
    ));
    // `cardGlow` (-30, -30), `ADD`: flashes when the DJ intro ends and when Freeplay closes.
    if let Some(glow_size) = png_size(&assets.mods, CARD_GLOW_PATH) {
        commands.spawn((
            Sprite::from_image(load_menu_image(
                &assets.mods,
                &assets.asset_server,
                CARD_GLOW_PATH,
            )),
            Anchor::CENTER,
            Transform::from_translation(flx(
                -30.0 + glow_size.x / 2.0,
                -30.0 + glow_size.y / 2.0,
                Z_BACKING_TEXT + 0.5,
            )),
            MenuSpriteFx::blend(FunkinBlendMode::Add),
            VSliceEntity,
            VSliceMover::new(MoverGroup::CardGlow),
        ));
    }

    // What a confirmed song lights up on the card; `mover_state` fades them.
    if !pico_card {
        let add = MenuSpriteFx::blend(FunkinBlendMode::Add);
        for (path, pos, z, fx, group) in [
            (
                CONFIRM_GLOW_DARK_PATH,
                [-30.0, 240.0],
                0.0,
                MenuSpriteFx::default(),
                MoverGroup::ConfirmGlowDark,
            ),
            (
                CONFIRM_GLOW_PATH,
                [-30.0, 240.0],
                0.02,
                add.clone(),
                MoverGroup::ConfirmGlow,
            ),
            (
                CONFIRM_TEXT_PATH,
                [-8.0, 115.0],
                0.04,
                add,
                MoverGroup::ConfirmText,
            ),
        ] {
            if assets.mods.resolve_file(path).is_some() {
                commands.spawn((
                    Sprite::from_image(load_menu_image(&assets.mods, &assets.asset_server, path)),
                    Anchor::TOP_LEFT,
                    Transform::from_translation(flx(pos[0], pos[1], Z_CONFIRM + z)),
                    fx,
                    VSliceEntity,
                    VSliceMover::new(group),
                ));
            }
        }
    }

    // Top overhang black bar + FREEPLAY title + OST name + V-Slice LetterSort strip.
    commands.spawn((
        // `overhangStuff`: 164 px tall, resting at y = -100. The part above the screen shows when
        // the bar dips before leaving for the character select.
        rect_tl(
            0.0,
            OVERHANG_VISIBLE_H - OVERHANG_H,
            SCREEN_WIDTH,
            OVERHANG_H,
            Z_OVERHANG,
            Color::BLACK,
        ),
        VSliceEntity,
        VSliceMover::new(MoverGroup::Overhang),
    ));
    let title_header = look
        .and_then(|l| l.freeplay_text("title"))
        .unwrap_or("FREEPLAY");
    commands.spawn((
        vcr_text(
            &vcr,
            title_header,
            48.0,
            Color::WHITE,
            Anchor::TOP_LEFT,
            Justify::Left,
            flx(8.0, 8.0, Z_OVERHANG + 1.0),
        ),
        VSliceEntity,
        VSliceMover::new(MoverGroup::HeaderText),
    ));

    spawn_letter_strip(commands, assets, model.letter_sort, &font_5by7);

    let ost_header = model_ost_name(look, model).to_string();
    commands.spawn((
        vcr_text(
            &vcr,
            ost_header,
            48.0,
            Color::WHITE,
            Anchor::TOP_RIGHT,
            Justify::Right,
            flx(SCREEN_WIDTH - 8.0, 8.0, Z_OVERHANG + 1.0),
        ),
        VSliceOstName,
        VSliceEntity,
        VSliceMover::new(MoverGroup::HeaderText),
    ));
    commands.spawn((
        vcr_text(
            &font_5by7,
            "Press [ TAB ] to change characters",
            32.0,
            Color::srgb_u8(0x5F, 0x5F, 0x5F),
            Anchor::TOP_CENTER,
            Justify::Center,
            flx(592.0, 18.0, Z_OVERHANG + 0.9),
        ),
        VSliceCharSelectHint,
        VSliceEntity,
        VSliceMover::new(MoverGroup::HeaderText),
    ));
    // V-Slice shows no other control hints; a menu script can still set one (`"hint"` slot).
    if let Some(hint_text) = look
        .and_then(|l| l.freeplay_text("hint"))
        .filter(|t| !t.is_empty())
    {
        commands.spawn((
            vcr_text(
                &vcr,
                hint_text,
                18.0,
                Color::srgba(0.0, 0.0, 0.0, 0.72),
                Anchor::BOTTOM_LEFT,
                Justify::Left,
                flx(22.0, SCREEN_HEIGHT - 12.0, Z_HUD_TEXT - 0.1),
            ),
            VSliceEntity,
            VSliceMover::new(MoverGroup::HeaderText),
        ));
        commands.spawn((
            vcr_text(
                &vcr,
                hint_text,
                18.0,
                Color::srgba(1.0, 1.0, 1.0, 0.92),
                Anchor::BOTTOM_LEFT,
                Justify::Left,
                flx(20.0, SCREEN_HEIGHT - 14.0, Z_HUD_TEXT),
            ),
            VSliceEntity,
            VSliceMover::new(MoverGroup::HeaderText),
        ));
    }

    // Script-spawned custom sprites (`spawn_freeplay_sprite`).
    if let Some(look) = look {
        for spr in look.freeplay_sprites.values() {
            if assets.mods.resolve_file(&spr.path).is_none() {
                continue;
            }
            let tex = load_menu_image(&assets.mods, &assets.asset_server, &spr.path);
            commands.spawn((
                Sprite::from_image(tex),
                Anchor::TOP_LEFT,
                Transform::from_translation(flx(spr.x, spr.y, spr.z))
                    .with_scale(Vec3::splat(spr.scale.max(0.01))),
                VSliceEntity,
            ));
        }
    }

    // DJ Animate atlas (reads freeplayDJ from PlayableCharacterData). A rebuild keeps it unless
    // the look (and so maybe the character) changed.
    let keep_dj = reopening && view.last_look_gen == look.map_or(0, |l| l.generation);
    if !keep_dj {
        view.despawn_anims(commands);
        // Pico's card has its own confirm animation (`pico_card`).
        if !pico_card && assets.mods.resolve_dir(CONFIRM_PHRASES_ATLAS).is_some() {
            view.confirm_phrases = Some(CharacterAnim::new(
                commands,
                &assets.mods,
                &assets.asset_server,
                &mut assets.layouts,
                ResultsAnimationData {
                    render_type: "animateatlas".to_string(),
                    asset_path: Some(CONFIRM_PHRASES_ATLAS.to_string()),
                    start_frame_label: StartFrameLabel::One(MAIN_CLIP.to_string()),
                    filter: None,
                    z_index: None,
                    offsets: Some([-320.0, 120.0]),
                    delay: None,
                    scale: None,
                    looped: Some(false),
                    loop_frame: None,
                    loop_frame_label: None,
                    sound: None,
                    apply_stage_matrix: None,
                    symbol_scales: Vec::new(),
                },
                MAIN_CLIP.to_string(),
                // Loaded now, played on confirm.
                f32::INFINITY,
                Z_CONFIRM + 0.06,
            ));
        }
    }
    if !keep_dj
        && let Some(player) = model.characters.get(&model.character_id)
        && let Some(dj) = &player.data.freeplay_dj
        && let Some(asset_path) = dj.asset_path.as_deref()
    {
        // Back from the character select there is no intro either.
        let is_intro = !reopening && view.transition.from_char_select_s.is_none();
        let start_label = if !is_intro {
            dj.animation_prefix("idle").unwrap_or("Idle")
        } else {
            // `FreeplayDJ` starts in `Intro`; `onIntroDone` opens the menu.
            dj.animation_prefix("intro").unwrap_or("Intro")
        };
        view.dj_intro_label = is_intro.then(|| start_label.to_string());
        let loop_label = if is_intro {
            dj.animation_prefix("idle").unwrap_or("Idle")
        } else {
            start_label
        };
        let anim_data = ResultsAnimationData {
            render_type: "animateatlas".to_string(),
            asset_path: Some(asset_path.to_string()),
            start_frame_label: StartFrameLabel::One(start_label.to_string()),
            filter: None,
            z_index: Some(Z_DJ as i32),
            offsets: Some([0.0, 0.0]),
            delay: Some(0.0),
            scale: Some(1.0),
            looped: Some(true),
            loop_frame: None,
            loop_frame_label: Some(loop_label.to_string()),
            sound: None,
            apply_stage_matrix: Some(true),
            symbol_scales: Vec::new(),
        };
        let fist = DjFistPump {
            pump_label: dj
                .animation_prefix("fistPump")
                .unwrap_or("Fist Pump")
                .to_string(),
            loss_label: dj
                .animation_prefix("loss")
                .unwrap_or("Fist Pump Loss")
                .to_string(),
            frames: dj.fist_pump,
        };
        view.dj_confirm_label = dj
            .animation_prefix("confirm")
            .unwrap_or("Confirm")
            .to_string();
        let dj_anim = CharacterAnim::with_labels(
            commands,
            &assets.mods,
            &assets.asset_server,
            &mut assets.layouts,
            anim_data,
            start_label.to_string(),
            vec![
                fist.pump_label.clone(),
                fist.loss_label.clone(),
                view.dj_confirm_label.clone(),
                dj.animation_prefix("charSelect")
                    .unwrap_or_default()
                    .to_string(),
            ],
            0.0,
            Z_DJ,
        );
        view.dj_anim = Some(dj_anim);
        view.dj_fist = Some(fist);
    }

    // Score display with digital numbers (Sparrow sheet from FreeplayStyleData).
    let numbers_rel = style
        .map(|s| s.numbers_asset.as_str())
        .unwrap_or("ui/freeplay/styles/bf/digital-numbers");
    if let Some(num_sheet) = SparrowSheet::load(
        &assets.mods,
        &assets.asset_server,
        &mut assets.layouts,
        numbers_rel,
    ) {
        view.digit_frames = build_digit_frame_map(&num_sheet);
        let zero_idx = view
            .digit_frames
            .get(&'0')
            .and_then(|f| f.last().copied())
            .unwrap_or(0);
        let geom = FrameGeom::of(&num_sheet);
        for place in 0..7 {
            commands.spawn((
                Sprite::from_atlas_image(
                    num_sheet.texture.clone(),
                    TextureAtlas {
                        layout: num_sheet.layout.clone(),
                        index: zero_idx,
                    },
                ),
                Anchor::CENTER,
                Transform::from_translation(score_digit_center(&geom, zero_idx, place, '0'))
                    .with_scale(Vec3::splat(0.4)),
                VSliceEntity,
                VSliceMover::new(MoverGroup::Score),
                VSliceScoreDigit {
                    place,
                    digit: '0',
                    since_s: f32::NEG_INFINITY,
                    geom: geom.clone(),
                },
            ));
        }
    }
    // `fnfHighscoreSpr` (FlxG.width - 420, 70).
    if let Some(sheet) = SparrowSheet::load(
        &assets.mods,
        &assets.asset_server,
        &mut assets.layouts,
        HIGHSCORE_SHEET,
    ) {
        let idx = sheet
            .atlas
            .frames
            .iter()
            .filter(|f| f.name.starts_with("highscore small instance 1"))
            .min_by(|a, b| a.name.cmp(&b.name))
            .and_then(|f| sheet.indices.get(&f.name).copied())
            .unwrap_or(0);
        let center = FrameGeom::of(&sheet).center(
            idx,
            [SCREEN_WIDTH - 420.0, 70.0],
            [0.0, 0.0],
            [1.0, 1.0],
            0.0,
        );
        commands.spawn((
            Sprite::from_atlas_image(
                sheet.texture,
                TextureAtlas {
                    layout: sheet.layout,
                    index: idx,
                },
            ),
            Anchor::CENTER,
            Transform::from_xyz(
                center.x - SCREEN_WIDTH * 0.5,
                SCREEN_HEIGHT * 0.5 + center.y,
                Z_HUD,
            ),
            VSliceEntity,
            VSliceMover::new(MoverGroup::Highscore),
        ));
    }

    // Clear box + freeplay-clear bitmap font completion percentage.
    if assets.mods.resolve_file(CLEAR_BOX_PATH).is_some() {
        let tex = load_menu_image(&assets.mods, &assets.asset_server, CLEAR_BOX_PATH);
        commands.spawn((
            Sprite::from_image(tex),
            Anchor::TOP_LEFT,
            Transform::from_translation(flx(SCREEN_WIDTH - 115.0, 65.0, Z_HUD)),
            VSliceEntity,
            VSliceMover::new(MoverGroup::ClearBox),
        ));
    }
    let _ = spawn_completion_text(commands, assets, "0");

    // Rating stars (`freeplay-stars/spritemap1.png` + dot/star rects) and `freeplay-flame` Sparrow.
    let stars_tex = assets
        .mods
        .resolve_file(STARS_SPRITEMAP_PATH)
        .map(|_| load_menu_image(&assets.mods, &assets.asset_server, STARS_SPRITEMAP_PATH));
    let flame_sheet = SparrowSheet::load(
        &assets.mods,
        &assets.asset_server,
        &mut assets.layouts,
        FLAME_SHEET,
    );
    let purple_sheet = SparrowSheet::load(
        &assets.mods,
        &assets.asset_server,
        &mut assets.layouts,
        PURPLE_FIRE_SHEET,
    );
    let purple_star = purple_sheet.as_ref().and_then(|sheet| {
        let star = sheet
            .atlas
            .frames
            .iter()
            .find(|f| f.name == "lit star0000")?;
        let min = Vec2::new(star.x as f32, star.y as f32);
        let size = Vec2::new(star.width as f32, star.height as f32);
        Some((sheet.texture.clone(), Rect::from_corners(min, min + size)))
    });
    // `DifficultyStars` at (FlxG.width - 330, 209): the `diff stars` atlas timeline, one
    // 100-frame block per difficulty; a pool of sprites shows the current block's stars/dots.
    let stars_raw = assets
        .mods
        .resolve_file(STARS_ANIMATION_PATH)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    view.stars_layout = parse_stars_layout(&stars_raw);
    view.star_frames = parse_star_frames(&stars_raw);
    let star_slots = view.stars_layout.iter().map(Vec::len).max().unwrap_or(0);
    if let Some(tex) = &stars_tex {
        for i in 0..star_slots {
            commands.spawn((
                Sprite {
                    image: tex.clone(),
                    rect: Some(STAR_DOT_RECT),
                    ..default()
                },
                Anchor::TOP_LEFT,
                Transform::from_translation(flx(0.0, 0.0, Z_HUD)),
                Visibility::Hidden,
                VSliceEntity,
                VSliceMover::new(MoverGroup::AlbumDetails),
                VSliceRatingStar {
                    index: i,
                    blue: tex.clone(),
                    purple: purple_star.clone(),
                },
            ));
        }
    }
    // `FreeplayFlames`: one flame per rating point above 10, behind the stars.
    if let Some(sheet) = &flame_sheet {
        let blue = FlameLook::of(sheet);
        let purple = purple_sheet
            .as_ref()
            .map_or_else(|| Arc::clone(&blue), FlameLook::of);
        for index in 0..FLAME_COUNT {
            commands.spawn((
                sheet.sprite(),
                Anchor::CENTER,
                Transform::from_xyz(0.0, 0.0, Z_HUD - 0.5 + index as f32 * 0.01),
                Visibility::Hidden,
                VSliceEntity,
                VSliceMover::new(MoverGroup::AlbumDetails),
                VSliceRatingFlame {
                    index,
                    blue: Arc::clone(&blue),
                    purple: Arc::clone(&purple),
                },
            ));
        }
    }

    commands
        .spawn((
            vcr_text(
                &vcr,
                "",
                EXACT_RATING_SIZE,
                Color::WHITE.with_alpha(EXACT_RATING_ALPHA),
                Anchor::CENTER,
                Justify::Center,
                Vec3::ZERO,
            ),
            // White album covers would hide it.
            crate::ui::text_outline::TextOutline::black(1.5),
            VSliceExactRating,
            VSliceEntity,
            VSliceMover::new(MoverGroup::AlbumDetails),
        ))
        .insert(
            Transform::from_translation(flx(EXACT_RATING_POS[0], EXACT_RATING_POS[1], Z_HUD + 0.5))
                .with_rotation(Quat::from_rotation_z(STARS_TILT_DEG.to_radians())),
        );

    commands
        .spawn((
            vcr_text(
                &vcr,
                "",
                RATING_PLUS_SIZE,
                Color::WHITE,
                Anchor::CENTER,
                Justify::Center,
                flx(RATING_PLUS_POS[0], RATING_PLUS_POS[1], Z_HUD + 0.5),
            ),
            crate::ui::text_outline::TextOutline {
                color: RATING_PLUS_OUTLINE,
                width_px: 3.0,
            },
            VSliceRatingPlus,
            VSliceEntity,
            VSliceMover::new(MoverGroup::AlbumDetails),
        ))
        .insert(
            Transform::from_translation(flx(RATING_PLUS_POS[0], RATING_PLUS_POS[1], Z_HUD + 0.5))
                .with_rotation(Quat::from_rotation_z(STARS_TILT_DEG.to_radians())),
        );

    // Difficulty selector arrows (each style has its own) + difficulty image + dots.
    let selector_sheet = style
        .map(|s| s.selector_asset.trim_end_matches(".png"))
        .filter(|p| assets.mods.resolve_file(&format!("{p}.png")).is_some())
        .unwrap_or(DIFF_SELECTOR_SHEET)
        .to_string();
    if let Some(sel_sheet) = SparrowSheet::load(
        &assets.mods,
        &assets.asset_server,
        &mut assets.layouts,
        &selector_sheet,
    ) {
        let arrow = |right| VSliceDiffArrow {
            right,
            frames: frames_of(&sel_sheet, "arrow pointer loop"),
            geom: FrameGeom::of(&sel_sheet),
            canvas: sel_sheet.canvas,
        };
        commands.spawn((
            Sprite {
                image: sel_sheet.texture.clone(),
                texture_atlas: Some(TextureAtlas {
                    layout: sel_sheet.layout.clone(),
                    index: 0,
                }),
                flip_x: false,
                ..default()
            },
            // `animate_vslice_difficulty` places them.
            Anchor::CENTER,
            Transform::from_xyz(0.0, 0.0, Z_HUD),
            MenuSpriteFx::default(),
            arrow(false),
            VSliceEntity,
            VSliceMover::new(MoverGroup::DiffArrows),
        ));
        commands.spawn((
            Sprite {
                image: sel_sheet.texture.clone(),
                texture_atlas: Some(TextureAtlas {
                    layout: sel_sheet.layout.clone(),
                    index: 0,
                }),
                flip_x: true,
                ..default()
            },
            Anchor::CENTER,
            Transform::from_xyz(0.0, 0.0, Z_HUD),
            MenuSpriteFx::default(),
            arrow(true),
            VSliceEntity,
            VSliceMover::new(MoverGroup::DiffArrows),
        ));
    }
    let diff = menu.freeplay_diff();
    let (diff_sprite, diff_anim) = difficulty_sprite(
        &assets.mods,
        &assets.asset_server,
        &mut assets.layouts,
        diff,
    );
    // `grpDifficulties` rests at (90, 80); the sprite is unscaled.
    commands.spawn((
        diff_sprite,
        Anchor::TOP_LEFT,
        Transform::from_translation(flx(DIFF_SPRITE_POS[0], DIFF_SPRITE_POS[1], Z_DIFF)),
        VSliceEntity,
        VSliceMover::new(MoverGroup::DiffSprite),
        diff_anim,
    ));
    // `DifficultyDot`s (the `separator` image), laid out by `FreeplayState.refreshDots`.
    let dot_tex = assets
        .mods
        .resolve_file(SEPARATOR_PATH)
        .map(|_| load_menu_image(&assets.mods, &assets.asset_server, SEPARATOR_PATH));
    let dot_count = menu.freeplay_diffs.len();
    for i in 0..dot_count {
        let [x, y] = difficulty_dot_pos(i, dot_count);
        let sprite = match &dot_tex {
            Some(tex) => Sprite::from_image(tex.clone()),
            None => Sprite::from_color(Color::WHITE, Vec2::new(12.0, 12.0)),
        };
        commands.spawn((
            sprite,
            Anchor::TOP_LEFT,
            Transform::from_translation(flx(x, y, Z_DIFF + 0.01)),
            VSliceEntity,
            VSliceMover::new(MoverGroup::Dots),
            VSliceDiffDot(i),
        ));
    }

    // Album roll cover art + title.
    let cur_song = menu
        .songs
        .get(menu.song_idx)
        .filter(|_| !model.random_selected);
    model.refresh_album(&assets.mods, cur_song, diff);
    spawn_album(commands, assets, model);

    // The song whose new rank is about to play (or playing, on a rebuild).
    let ranked_song = model
        .pending_return
        .as_ref()
        .filter(|r| r.play_rank_anim && !reopening)
        .map(|r| (r.song_id.clone(), r.rank))
        .or_else(|| view.rank.as_ref().map(|r| (r.song_id.clone(), r.new_rank)));
    spawn_capsules(
        commands,
        menu,
        model,
        look,
        view,
        assets,
        ranked_song.as_ref(),
    );

    // New-rank animation pieces (`rankBg`, `rankCamera.fade`, `rankVignette`, sparks).
    if let Some(ret) = model.pending_return.take()
        && ret.play_rank_anim
        && !reopening
    {
        view.rank = Some(RankState {
            new_rank: ret.rank,
            old_rank: ret.old_rank,
            song_id: ret.song_id.clone(),
            last_r: None,
            raised: false,
            seed: (ret.song_id.len() as u32).wrapping_mul(2_654_435_761) ^ 0x5bd1_e995,
        });
    }
    // A rebuild (filter, album, look) despawns everything: respawn the pieces while it runs.
    if let Some(old_rank) = view.rank.as_ref().map(|r| r.old_rank) {
        spawn_rank_parts(commands, assets, old_rank);
    }

    view.open = true;
    view.kept_images = selector_images(menu, assets);
    if !reopening {
        view.screen_time_s = 0.0;
        view.preview_due = true;
    }
    view.shown_rating = None;
    view.flames_at = [None; FLAME_COUNT];
    view.last_look_gen = look.map_or(0, |l| l.generation);
    view.last_sort = model.letter_sort;
    view.last_album_id = model.album_id.clone();
    view.last_diff = diff.to_string();
    view.last_song_id = cur_song.map_or_else(String::new, |s| s.id.clone());
}
