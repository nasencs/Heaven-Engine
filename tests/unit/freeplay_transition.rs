use bevy::prelude::*;

use crate::ui::freeplay::transition::{
    ALBUM_TITLE_DELAY_S, CHAR_SELECT_SWITCH_S, CONFIRM_FLASH_S, EXIT_DURATION_S,
    FreeplayTransition, MoverGroup, album_art_pose, capsule_jump_out_x, capsule_jump_scale,
    capsule_text_appear_scale, capsule_title_clip_px, capsule_title_slide, mover_state,
};

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.01,
        "expected {expected}, got {actual}"
    );
}

fn at(open_s: f32, intro_done_s: Option<f32>, exit_s: Option<f32>) -> FreeplayTransition {
    FreeplayTransition {
        open_s,
        intro_done_s,
        exit_s,
        confirm_s: None,
        skip_intro: false,
        ..Default::default()
    }
}

#[test]
fn intro_slides_the_card_and_waits_for_the_dj() {
    // `pinkBack` starts one card width to the left and is pink until the DJ intro ends.
    let start = mover_state(MoverGroup::Card, &at(0.0, None, None));
    assert_close(start.offset.x, -524.0);
    assert!(start.tint.is_some());
    let rest = mover_state(MoverGroup::Card, &at(0.6, Some(0.5), None));
    assert_close(rest.offset.x, 0.0);
    assert!(rest.tint.is_none());

    // The overhang drops in 0.3 s; the HUD waits for the DJ, the header one more frame.
    assert_close(
        mover_state(MoverGroup::Overhang, &at(0.0, None, None))
            .offset
            .y,
        -64.0,
    );
    assert_close(
        mover_state(MoverGroup::Overhang, &at(0.3, None, None))
            .offset
            .y,
        0.0,
    );
    assert!(!mover_state(MoverGroup::LetterSort, &at(1.0, None, None)).visible);
    assert!(mover_state(MoverGroup::LetterSort, &at(1.0, Some(1.0), None)).visible);
    assert!(!mover_state(MoverGroup::HeaderText, &at(1.0, Some(1.0), None)).visible);
    assert!(mover_state(MoverGroup::HeaderText, &at(1.05, Some(1.0), None)).visible);
    // The album title and stars follow the art 0.75 s later.
    assert!(mover_state(MoverGroup::AlbumArt, &at(1.1, Some(1.0), None)).visible);
    assert!(!mover_state(MoverGroup::AlbumDetails, &at(1.1, Some(1.0), None)).visible);
    assert!(mover_state(MoverGroup::AlbumDetails, &at(1.8, Some(1.0), None)).visible);

    // The black overlay covers the backing image until its fade from black is over.
    assert!(mover_state(MoverGroup::BlackOverlay, &at(0.2, None, None)).visible);
    assert!(!mover_state(MoverGroup::BlackOverlay, &at(1.7, Some(1.0), None)).visible);
    let bg = mover_state(MoverGroup::BgImage, &at(1.0, Some(1.0), None));
    assert_eq!(bg.tint, Some(Color::srgb(0.0, 0.0, 0.0)));
}

#[test]
fn exit_moves_every_group_out_with_expo_in() {
    let done = Some(0.5);
    // Half-way an `expoIn` tween has barely moved; at its end it reached the exit position.
    let half = mover_state(MoverGroup::LetterSort, &at(3.0, done, Some(0.15)));
    assert!(half.offset.y > -175.0 * 0.1);
    let end = mover_state(MoverGroup::LetterSort, &at(3.0, done, Some(0.3)));
    assert_close(end.offset.y, -175.0);
    let score = mover_state(MoverGroup::Score, &at(3.0, done, Some(EXIT_DURATION_S)));
    assert_close(score.offset.x, 353.0);
    // Decorations hide at once; the dots fade out.
    assert!(!mover_state(MoverGroup::CardDecor, &at(3.0, done, Some(0.0))).visible);
    assert_close(
        mover_state(MoverGroup::Dots, &at(3.0, done, Some(0.5))).alpha,
        0.0,
    );
    let t = at(3.0, done, Some(EXIT_DURATION_S));
    assert!(t.exit_finished());
    assert!(t.busy());
    assert!(!at(3.0, done, None).busy());
}

#[test]
fn skipped_intro_shows_everything_at_rest() {
    let t = FreeplayTransition {
        open_s: 0.0,
        intro_done_s: Some(0.0),
        exit_s: None,
        confirm_s: None,
        skip_intro: true,
        ..Default::default()
    };
    for group in [
        MoverGroup::Card,
        MoverGroup::Overhang,
        MoverGroup::DiffSprite,
    ] {
        let s = mover_state(group, &t);
        assert_eq!(s.offset, Vec2::ZERO, "{group:?}");
        assert!(s.visible);
    }
    assert!(!mover_state(MoverGroup::BlackOverlay, &t).visible);
}

#[test]
fn capsules_jump_like_song_menu_item() {
    assert_eq!(capsule_jump_scale(0.0), [1.7, 1.0 / 1.7]);
    assert_eq!(capsule_jump_scale(2.5 / 24.0), [0.85, 1.0 / 0.85]);
    assert_eq!(capsule_jump_scale(1.0), [1.0, 1.0]);
    assert_close(capsule_jump_out_x(0.0), 1280.0 * 0.245);
    assert_close(capsule_jump_out_x(10.0), 1280.0 * 1.2);
    assert_eq!(capsule_text_appear_scale(0.0), [1.7, 0.2]);
    assert_eq!(capsule_text_appear_scale(2.0 / 24.0), [0.4, 1.4]);
    assert_eq!(capsule_text_appear_scale(0.2), [1.0, 1.0]);
}

#[test]
fn album_details_enter_as_the_art_lands() {
    let details = |since_done: f32| {
        mover_state(
            MoverGroup::AlbumDetails,
            &at(2.0 + since_done, Some(2.0), None),
        )
        .visible
    };
    assert!(!details(ALBUM_TITLE_DELAY_S * 0.5));
    assert!(details(ALBUM_TITLE_DELAY_S + 0.01));
    // By then the art is within a few pixels of its place.
    let ([dx, dy], _) = album_art_pose(ALBUM_TITLE_DELAY_S, false);
    assert!(dx.abs() < 12.0 && dy.abs() < 12.0);
    assert!(album_art_pose(0.0, false).0[0] > 200.0);
    assert_eq!(album_art_pose(1.0, false), ([0.0, 0.0], 10.28));
    // Another album only bumps it.
    assert_eq!(album_art_pose(0.0, true).0, [0.0, 8.0]);
    assert_eq!(album_art_pose(0.1, true).0, [0.0, 0.0]);
}

#[test]
fn long_titles_slide_to_their_end_and_back() {
    assert_close(capsule_title_slide(0.5, 100.0), 0.0);
    assert_close(capsule_title_slide(1.6, 100.0), 50.0);
    assert_close(capsule_title_slide(2.75, 100.0), 100.0);
    assert_close(capsule_title_slide(3.9, 100.0), 50.0);
    assert_close(capsule_title_slide(5.05, 100.0), 0.0);
    // And again.
    assert_close(capsule_title_slide(6.2, 100.0), 50.0);
    assert_close(capsule_title_slide(2.75, 0.0), 0.0);

    assert_close(capsule_title_clip_px(false, false), 290.0);
    assert_close(capsule_title_clip_px(true, false), 245.0);
    assert_close(capsule_title_clip_px(false, true), 245.0);
    assert_close(capsule_title_clip_px(true, true), 210.0);
}

#[test]
fn confirming_a_song_darkens_the_screen_and_flashes_the_card() {
    let confirmed = |confirm_s: f32| FreeplayTransition {
        confirm_s: Some(confirm_s),
        ..at(5.0, Some(1.0), None)
    };
    let lightness = |group, confirm_s| {
        let tint = mover_state(group, &confirmed(confirm_s)).tint.unwrap();
        tint.to_srgba().green
    };
    // `FlxTween.color(pinkBack, 0.33, 0xFFFFD0D5, 0xFF171831)`.
    assert_close(lightness(MoverGroup::Card, 0.0), 208.0 / 255.0);
    assert_close(lightness(MoverGroup::Card, 1.0), 24.0 / 255.0);
    // The backing image: 0xA8 down, back to 0xCD with the flash, then down to 0x55.
    assert_close(lightness(MoverGroup::BgImage, 0.0), 168.0 / 255.0);
    assert_close(
        lightness(MoverGroup::BgImage, CONFIRM_FLASH_S),
        205.0 / 255.0,
    );
    assert_close(lightness(MoverGroup::BgImage, 3.0), 85.0 / 255.0);
    // The scrolling texts give way to the confirm phrases; the dots fade out.
    assert!(!mover_state(MoverGroup::CardDecor, &confirmed(0.0)).visible);
    assert!(!mover_state(MoverGroup::CardBand, &confirmed(0.0)).visible);
    assert_close(mover_state(MoverGroup::Dots, &confirmed(0.5)).alpha, 0.0);

    let glow = |group, confirm_s| {
        let s = mover_state(group, &confirmed(confirm_s));
        if s.visible { s.alpha } else { 0.0 }
    };
    assert_close(glow(MoverGroup::ConfirmGlow, 0.2), 0.0);
    assert_close(glow(MoverGroup::ConfirmText, 0.2), 0.0);
    assert_close(glow(MoverGroup::ConfirmGlow, CONFIRM_FLASH_S), 1.0);
    assert_close(glow(MoverGroup::ConfirmGlow, CONFIRM_FLASH_S + 0.5), 0.0);
    assert_close(glow(MoverGroup::ConfirmText, CONFIRM_FLASH_S + 0.5), 0.4);
    assert_close(glow(MoverGroup::ConfirmGlowDark, 1.0), 0.6);

    // Nothing of it without a confirmed song.
    let idle = at(5.0, Some(1.0), None);
    for group in [
        MoverGroup::ConfirmGlow,
        MoverGroup::ConfirmGlowDark,
        MoverGroup::ConfirmText,
    ] {
        assert!(!mover_state(group, &idle).visible);
    }
    assert!(mover_state(MoverGroup::Card, &idle).tint.is_none());
}

#[test]
fn freeplay_leaves_for_the_character_select_and_comes_back() {
    let gone = FreeplayTransition {
        to_char_select_s: Some(CHAR_SELECT_SWITCH_S),
        ..at(10.0, Some(1.0), None)
    };
    assert!(gone.busy());
    // `exitMoversCharSel`: everything ends higher, each group by its own distance.
    assert_close(mover_state(MoverGroup::Overhang, &gone).offset.y, -300.0);
    assert_close(mover_state(MoverGroup::DiffSprite, &gone).offset.y, -270.0);
    let (fade, gradient_y) = gone.char_select_veil().unwrap();
    assert_close(fade, 0.0);
    assert_close(gradient_y, 0.0);

    // Back: it waits where it left, then settles.
    let waiting = FreeplayTransition {
        skip_intro: true,
        from_char_select_s: Some(0.0),
        ..at(0.0, Some(0.0), None)
    };
    assert!(waiting.busy());
    assert_close(mover_state(MoverGroup::Overhang, &waiting).offset.y, -300.0);
    assert_eq!(waiting.char_select_veil(), Some((0.0, 0.0)));
    let back = FreeplayTransition {
        from_char_select_s: Some(5.0),
        ..waiting
    };
    assert!(!back.busy());
    assert_close(mover_state(MoverGroup::Overhang, &back).offset.y, 0.0);
    assert_eq!(back.char_select_veil(), None);
}

#[test]
fn picos_card_shows_after_the_intro_and_keeps_its_colours() {
    let card = |t: FreeplayTransition| FreeplayTransition {
        pico_card: true,
        ..t
    };
    assert!(!mover_state(MoverGroup::PicoTop, &card(at(0.5, None, None))).visible);
    assert!(mover_state(MoverGroup::PicoTop, &card(at(2.0, Some(1.0), None))).visible);
    assert!(!mover_state(MoverGroup::PicoGlow, &card(at(2.0, Some(1.0), Some(0.1)))).visible);

    // It leaves from its own blue, not from Boyfriend's yellow.
    let leaving = mover_state(MoverGroup::Card, &card(at(2.0, Some(1.0), Some(0.0))));
    let tint = leaving.tint.expect("tinted while leaving").to_srgba();
    assert_close(tint.blue, 243.0 / 255.0);

    // Its confirm animation covers the card, which is not tinted.
    let mut confirm = card(at(2.0, Some(1.0), None));
    confirm.confirm_s = Some(0.2);
    assert_eq!(mover_state(MoverGroup::Card, &confirm).tint, None);
}

#[test]
fn the_exit_uncovers_every_main_menu_item() {
    use crate::ui::main_menu::shown_behind_freeplay;
    // Sliding in: only the item that was chosen.
    assert!(shown_behind_freeplay(true, false, true));
    assert!(!shown_behind_freeplay(true, false, false));
    // Sliding out: all of them, not only once the exit is over.
    assert!(shown_behind_freeplay(true, true, true));
    assert!(shown_behind_freeplay(true, true, false));
    // Freeplay covers the menu.
    assert!(!shown_behind_freeplay(false, false, true));
}

#[test]
fn the_top_bar_covers_the_dip_before_the_character_select() {
    use crate::ui::freeplay::vslice::{OVERHANG_H, OVERHANG_VISIBLE_H};
    let mut t = at(3.0, Some(1.0), None);
    let mut lowest = 0.0_f32;
    for i in 0..=80 {
        t.to_char_select_s = Some(i as f32 / 100.0);
        lowest = lowest.max(mover_state(MoverGroup::Overhang, &t).offset.y);
        assert!(t.covers_main_menu());
    }
    // It moves down first (`backIn`), by less than what it hides above the screen.
    assert!(lowest > 10.0);
    assert!(lowest < OVERHANG_H - OVERHANG_VISIBLE_H);
}

#[test]
fn the_main_menu_is_drawn_only_during_the_intro_and_the_exit() {
    assert!(!at(0.3, None, None).covers_main_menu());
    assert!(at(2.0, Some(1.0), None).covers_main_menu());
    assert!(!at(2.0, Some(1.0), Some(0.0)).covers_main_menu());
    let mut back = at(0.0, None, None);
    back.from_char_select_s = Some(0.0);
    assert!(back.covers_main_menu());
}
