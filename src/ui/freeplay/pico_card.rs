//! Pico's backing card (V-Slice `backcard-pico`): blueprint strips scrolling behind the DJ, a
//! glow on every beat and the animation that fills the card when a song is confirmed.

use std::sync::Arc;

use bevy::prelude::*;
use bevy::sprite::Anchor;

use crate::mods::ModRegistry;
use crate::play::shaders::defs::{FunkinBlendMode, SpriteFilter};
use crate::ui::char_select::atlas::{
    Actor, ActorLoad, ActorLook, ActorPiece, ActorPose, PieceQuery, SheetSource, WHOLE_TIMELINE,
};
use crate::ui::genesis_style::{flx, load_menu_image, png_size};
use crate::ui::menu_shared::MenuSharedState;
use crate::ui::results::data::SymbolScale;
use crate::ui::results::sprites::SparrowSheet;
use crate::ui::sprite_fx::MenuSpriteFx;
use crate::utils::easing::EaseKind;

use super::transition::{FreeplayTransition, FreeplayTransitionClock, MoverGroup, VSliceMover};
use super::vslice::{VSliceEntity, frames_of};

const DIR: &str = "ui/freeplay/styles/pico/backing-card";
/// `pinkBack.color` once the intro ends.
pub(crate) const CARD_COLOR: Color = Color::srgb(
    0x98 as f32 / 255.0,
    0xA2 as f32 / 255.0,
    0xF3 as f32 / 255.0,
);
/// Over the card's strips and glows, under the DJ and the backing image.
const Z_CONFIRM: f32 = 25.5;
/// Copies of a strip: each is wider than the screen, so two always cover it.
const COPIES: usize = 2;

/// The model id whose card this is (`PicoCard.getCharacterId`).
pub(crate) fn is_used_by(character: &str) -> bool {
    character == "pico"
}

/// The guns `scrollTop` shows, by how far it has scrolled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gun {
    Uzi,
    Sniper,
    Rifle,
    RocketLauncher,
}

impl Gun {
    const ALL: [Self; 4] = [Self::Uzi, Self::Sniper, Self::Rifle, Self::RocketLauncher];

    fn prefix(self) -> &'static str {
        match self {
            Self::Uzi => "uzi info",
            Self::Sniper => "sniper info",
            Self::Rifle => "rifle info",
            Self::RocketLauncher => "rocket launcher info",
        }
    }

    /// Whose information appears at `progress` px into the strip (`PicoCard.update`).
    pub(crate) fn at(progress: f32) -> Option<Self> {
        match progress {
            p if (0.0..=300.0).contains(&p) => Some(Self::Uzi),
            p if (500.0..=700.0).contains(&p) => Some(Self::Sniper),
            p if (700.0..=1300.0).contains(&p) => Some(Self::Rifle),
            p if (1450.0..=2000.0).contains(&p) => Some(Self::RocketLauncher),
            _ => None,
        }
    }
}

/// Beats between two pulses of the glow, so that fast songs do not flash (`beatFreqList`).
pub(crate) fn glow_beats(bpm: f64) -> i32 {
    match bpm {
        b if b < 140.0 => 1,
        b if b < 280.0 => 2,
        b if b < 420.0 => 4,
        _ => 8,
    }
}

/// Alpha of the light and the dark glow `since_s` after a pulse.
pub(crate) fn glow_alphas(since_s: f32) -> [f32; 2] {
    let ease = |duration_s: f32| {
        EaseKind::QuartOut.eval(f64::from((since_s / duration_s).clamp(0.0, 1.0))) as f32
    };
    [1.0 - ease(16.0 / 24.0), ease(18.0 / 24.0)]
}

/// Left edge of `copy` of a strip that repeats every `period` px and has moved `moved` px.
pub(crate) fn strip_x(moved: f32, period: f32, copy: usize) -> f32 {
    let period = period.max(1.0);
    moved.rem_euclid(period) - period + copy as f32 * period
}

/// Colour of the backing image `c` seconds after the confirm: every shot darkens it.
pub(crate) fn confirm_image_color(c: f32) -> Color {
    // `(frame at 24 fps, frames the tween takes, from, to)`.
    const SHOTS: [(f32, f32, u32, u32); 6] = [
        (0.0, 10.0, 0xFFFFFF, 0x8A8A8A),
        (10.0, 3.0, 0x343036, 0x696366),
        (14.0, 3.0, 0x27292D, 0x686A6F),
        (18.0, 3.0, 0x2D282D, 0x676164),
        (21.0, 3.0, 0x29292F, 0x62626B),
        (24.0, 3.0, 0x29232C, 0x808080),
    ];
    let frame = c.max(0.0) * 24.0;
    let Some((at, frames, from, to)) = SHOTS.iter().rev().find(|(at, ..)| frame >= *at) else {
        return Color::WHITE;
    };
    let p = EaseKind::ExpoOut.eval(f64::from(((frame - at) / frames).clamp(0.0, 1.0))) as f32;
    let channel = |shift: u32| {
        let part = |rgb: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
        part(*from) + (part(*to) - part(*from)) * p
    };
    Color::srgb(channel(16), channel(8), channel(0))
}

/// A sprite of the card that scrolls or pulses.
#[derive(Component)]
pub(crate) enum PicoCardPart {
    Strip {
        y: f32,
        z: f32,
        speed_px_s: f32,
        period: f32,
        copy: usize,
        /// The strip whose guns light up.
        guns: Option<Arc<GunFrames>>,
    },
    Glow,
    GlowDark,
}

/// Sheet frames of each gun's animation and of the strip at rest.
pub(crate) struct GunFrames {
    base: usize,
    guns: [Vec<usize>; 4],
}

/// The confirm animation and the clocks of the card.
#[derive(Resource, Default)]
pub(crate) struct PicoCard {
    confirm: Option<ActorLoad>,
    actor: Option<Actor>,
    playing: bool,
    /// Seconds the strips have moved at full speed.
    scroll_s: f32,
    since_beat_s: f32,
    /// The gun lit last and when.
    gun: Option<(Gun, f32)>,
}

/// Entities of the confirm animation.
#[derive(Component, Clone)]
pub(crate) struct PicoConfirmPiece;

/// Alpha that, blended in linear light, looks like `alpha` of `over` on `under` blended the way
/// Flixel does (on sRGB values). All colours are one channel.
fn flixel_alpha(alpha: f32, over: f32, under: f32) -> f32 {
    let linear = |v: f32| Color::srgb(v, v, v).to_linear().red;
    let range = linear(over) - linear(under);
    if range.abs() < 1e-3 {
        return alpha;
    }
    ((linear(under + (over - under) * alpha) - linear(under)) / range).clamp(0.0, 1.0)
}

pub(crate) fn spawn(
    commands: &mut Commands,
    mods: &ModRegistry,
    asset_server: &AssetServer,
    layouts: &mut Assets<TextureAtlasLayout>,
) {
    let mut strip = |sprite: Sprite,
                     width: f32,
                     [y, z]: [f32; 2],
                     gap: f32,
                     speed_px_s: f32,
                     group: MoverGroup,
                     guns: Option<Arc<GunFrames>>| {
        for copy in 0..COPIES {
            commands.spawn((
                sprite.clone(),
                Anchor::TOP_LEFT,
                Transform::from_translation(flx(0.0, y, z)),
                PicoCardPart::Strip {
                    y,
                    z,
                    speed_px_s,
                    period: width + gap,
                    copy,
                    guns: guns.clone(),
                },
                VSliceEntity,
                VSliceMover::new(group),
            ));
        }
    };
    let image = |name: &str| {
        let path = format!("{DIR}/{name}.png");
        let size = png_size(mods, &path)?;
        Some((load_menu_image(mods, asset_server, &path), size))
    };
    if let Some((texture, size)) = image("lower-loop") {
        let lower = Sprite::from_image(texture);
        let back = Sprite {
            flip_x: true,
            color: Color::WHITE.with_alpha(flixel_alpha(0.39, 0.84, 0.6)),
            ..lower.clone()
        };
        let group = MoverGroup::PicoBack;
        strip(back, size.x, [200.0, 25.1], 20.0, 110.0, group, None);
        let group = MoverGroup::PicoLower;
        strip(lower, size.x, [406.0, 25.12], 20.0, -110.0, group, None);
    }
    if let Some(sheet) = SparrowSheet::load(mods, asset_server, layouts, &format!("{DIR}/top-loop"))
        && let Some(&base) = frames_of(&sheet, "base").first()
        && let Some(width) = sheet.atlas.frames.first().map(|f| f.width as f32)
    {
        let guns = GunFrames {
            base,
            guns: Gun::ALL.map(|gun| frames_of(&sheet, gun.prefix())),
        };
        let sprite = Sprite::from_atlas_image(
            sheet.texture.clone(),
            TextureAtlas {
                layout: sheet.layout.clone(),
                index: base,
            },
        );
        let group = MoverGroup::PicoTop;
        let guns = Some(Arc::new(guns));
        strip(sprite, width, [80.0, 25.16], 20.0, -220.0, group, guns);
    }
    if let Some((texture, size)) = image("middle-loop") {
        let group = MoverGroup::PicoMiddle;
        let sprite = Sprite::from_image(texture);
        strip(sprite, size.x, [346.0, 25.18], 15.0, 220.0, group, None);
    }
    if let Some((texture, _)) = image("blue-bar") {
        commands.spawn((
            Sprite {
                image: texture,
                color: Color::WHITE.with_alpha(flixel_alpha(0.4, 0.3, 1.0)),
                ..default()
            },
            Anchor::TOP_LEFT,
            Transform::from_translation(flx(0.0, 239.0, 25.14)),
            MenuSpriteFx::blend(FunkinBlendMode::Multiply),
            VSliceEntity,
            VSliceMover::new(MoverGroup::PicoBar),
        ));
    }
    if let Some((texture, _)) = image("glow") {
        for (part, blend, z) in [
            (PicoCardPart::GlowDark, FunkinBlendMode::Multiply, 25.2),
            (PicoCardPart::Glow, FunkinBlendMode::AddSrgb, 25.22),
        ] {
            commands.spawn((
                Sprite::from_image(texture.clone()),
                Anchor::TOP_LEFT,
                Transform::from_translation(flx(-300.0, 330.0, z)),
                MenuSpriteFx::blend(blend).with(SpriteFilter::AddBackdrop {
                    color: CARD_COLOR.to_srgba().to_f32_array_no_alpha(),
                }),
                part,
                VSliceEntity,
                VSliceMover::new(MoverGroup::PicoGlow),
            ));
        }
    }
}

fn confirm_source() -> SheetSource {
    let mut source = SheetSource::whole(&format!("{DIR}/pico-confirm"));
    // `scaleElement(..., 2, 100)`: the full-screen flashes also cover wide screens.
    source.symbol_scales = [
        "backplate flat blue",
        "pink back",
        "black flash",
        "white flash",
        "blue flash",
        "blue flash 2",
        "pink flash",
    ]
    .map(|symbol| SymbolScale {
        symbol: symbol.to_string(),
        scale: 2.0,
        offset: 100.0,
    })
    .to_vec();
    source
}

type PartQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static PicoCardPart,
        &'static mut Sprite,
        &'static mut Transform,
    ),
    Without<ActorPiece>,
>;

/// Moves the card. Runs before the transition's movers, which add their offsets.
#[allow(clippy::too_many_arguments)] // Bevy system: one parameter per resource it uses.
pub(crate) fn animate_pico_card(
    mut commands: Commands,
    time: Res<Time>,
    clock: Res<FreeplayTransitionClock>,
    shared: Res<MenuSharedState>,
    mods: Option<Res<ModRegistry>>,
    asset_server: Res<AssetServer>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
    mut images: ResMut<Assets<Image>>,
    mut card: ResMut<PicoCard>,
    mut parts: PartQuery,
    mut pieces: PieceQuery,
) {
    if parts.is_empty() {
        if card.confirm.is_some() {
            if let Some(actor) = card.actor.take() {
                actor.despawn(&mut commands);
            }
            *card = PicoCard::default();
        }
        return;
    }
    let Some(mods) = mods else {
        return;
    };
    let dt = time.delta_secs().min(0.1);
    let card = &mut *card;
    let transition: FreeplayTransition = clock.0;

    // `enterCharSel`: the strips stop in 0.8 s (`sineIn`).
    let stopping = transition.to_char_select_s.map_or(0.0, |s| {
        EaseKind::SineIn.eval(f64::from((s / 0.8).clamp(0.0, 1.0))) as f32
    });
    card.scroll_s += dt * (1.0 - stopping);
    card.since_beat_s += dt;
    if shared.conductor_update.beat_changed
        && shared.conductor.current_beat % glow_beats(shared.conductor.bpm()) == 0
    {
        card.since_beat_s = 0.0;
    }
    let [glow, dark] = glow_alphas(card.since_beat_s);
    for (part, mut sprite, mut tf) in &mut parts {
        match part {
            PicoCardPart::Strip {
                y,
                z,
                speed_px_s,
                period,
                copy,
                guns,
            } => {
                let moved = card.scroll_s * speed_px_s;
                tf.translation = flx(strip_x(moved, *period, *copy), *y, *z);
                let Some(guns) = guns else {
                    continue;
                };
                let here = Gun::at(moved.abs() % period);
                let lit = card.gun.map(|(gun, since_s)| {
                    let frames = &guns.guns[gun as usize];
                    let at = ((card.scroll_s - since_s) * 24.0) as usize;
                    (gun, frames.get(at).or(frames.last()), at >= frames.len())
                });
                // The next gun waits until the last one's animation ends.
                if let Some(here) = here
                    && lit.is_none_or(|(gun, _, over)| over && gun != here)
                {
                    card.gun = Some((here, card.scroll_s));
                }
                let index = lit.and_then(|(_, frame, _)| frame).unwrap_or(&guns.base);
                if let Some(atlas) = sprite.texture_atlas.as_mut()
                    && atlas.index != *index
                {
                    atlas.index = *index;
                }
            }
            PicoCardPart::Glow => sprite.color = Color::WHITE.with_alpha(glow),
            PicoCardPart::GlowDark => sprite.color = Color::WHITE.with_alpha(dark),
        }
    }

    let load = card.confirm.get_or_insert_with(|| {
        ActorLoad::start(confirm_source(), &mods, &asset_server, &mut layouts)
    });
    load.poll(&mods, &asset_server, &mut layouts, &mut images);
    if card.actor.is_none()
        && let Some(sheet) = load.ready()
    {
        let look = ActorLook {
            z: Z_CONFIRM,
            ..default()
        };
        card.actor = Some(Actor::spawn(
            &mut commands,
            Arc::clone(sheet),
            look,
            PicoConfirmPiece,
        ));
        return;
    }
    let Some(actor) = &mut card.actor else {
        return;
    };
    if transition.confirm_s.is_none() {
        if std::mem::replace(&mut card.playing, false) {
            actor.hide(&mut pieces);
        }
        return;
    }
    if !std::mem::replace(&mut card.playing, true) {
        actor.play(WHOLE_TIMELINE);
        actor.playback.looped = false;
    } else {
        actor.step(dt);
    }
    actor.draw(&mut pieces, ActorPose::at(-120.0, 55.0));
}

#[cfg(test)]
#[path = "../../../tests/unit/freeplay_pico_card.rs"]
mod tests;
