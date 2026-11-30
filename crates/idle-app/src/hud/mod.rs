//! The run's HUD: party frames on the left, enemy frames on the right (spec 10 §3.6, `[PRES-040]`), in
//! the HUD style of issue #6's design A (`[PRES-047]`): a flat frame per unit with a class-coloured (or,
//! for an enemy, hostile red) health bar carrying level, name and `4.2K | 87%`, a resource bar and a party
//! frame's XP strip; a detached cast bar under it; aura icons beside it on the screen's inner side.
//!
//! In the Native theme (issue #36, `[PRES-128]`) the party frames, every cast bar and every aura icon
//! are the client's instead ([`native`]), laid out by [`metrics::HudMetrics`]. Which theme is drawn is
//! [`ActiveTheme`]; when it changes, every frame and the party buff row are made again on that frame.
//!
//! [`model`] says what each frame shows, from [`Frames::shown`], the sim's own view of the tick on
//! screen, and between fights the party's from [`Frames::walk`] (D10 of Phase 5). An aura icon carries
//! a `Tooltip` that is `aura_tooltip` of its aura as of that tick (`[PRES-063]`). This draws it: a frame per unit in the fight, made when the fight's units change and moved in
//! place each frame after, touching a node only when what it shows has moved (`[PRES-100]`). The speed,
//! skip and abandon bar is [`crate::player::controls`]'s.

pub mod flash;
pub mod floating;
pub mod hotbar;
pub mod meter;
pub mod metrics;
pub mod model;
pub mod nameplates;
pub mod native;

use std::collections::BTreeMap;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use idle_content::ContentDb;
use idle_content::abilities::AuraKind;
use idle_content::common::Resource;
use idle_render::IconRef;
use idle_sim::snapshot::{AuraView, UnitStatus, aura_lines};
use idle_sim::state::{Team, Tick, UnitId};
use metrics::HudMetrics;
use model::{
    AuraFrame, HudFrames, HudModel, SpecMark, UnitFrame, aura_secs_text, cast_time_text, fraction,
    hp_text, native_bar_text, party_portraits, party_specs, walk_frames,
};

use crate::player::Player;
use crate::player::frames::Frames;
use crate::session::{Content, Session};
use crate::states::{AppState, RunState};
use crate::tooltips::{aura_tooltip, resource_amount};
use crate::ui::{
    ActiveTheme, Bar, BarFill, Portrait, PortraitSource, Theme, TipLine, TipTone, Tooltip, UiFonts,
    empty_portrait, hud_frame, hud_text, portrait, smooth_bar, theme, tint_fill,
};

/// The frames as last drawn, and what the model keeps between frames.
#[derive(Resource, Debug, Default)]
pub struct Hud {
    model: HudModel,
    shown: Option<HudFrames>,
    /// The fight's start (or the walk) and the units with a frame, in order, for the frames that stand
    /// now.
    layout: Option<(u64, bool, Vec<UnitId>, Vec<UnitId>)>,
    parts: BTreeMap<UnitId, Parts>,
    /// Each aura's modifier lines, by id: content's, so worked out once.
    aura_lines: BTreeMap<String, Vec<String>>,
    /// What the party buff row was built for: each aura's id and stacks, in order (issue #13).
    party_key: Vec<(String, u8)>,
    /// The party buff row's icons, in the order shown.
    party_icons: Vec<AuraParts>,
    /// The theme the frames and the party buff row stand in; `None` before the first draw.
    built: Option<Theme>,
    /// The sizes the frames stand at (issue #36 rev 2): the theme's, with the Native party column
    /// fitted to the party's size and the window. A change rebuilds every frame, as a theme change does.
    metrics: Option<HudMetrics>,
    /// How many party frames the last fight or walk showed, so the fitted scale holds between them.
    party_seen: usize,
    /// Each party member's race portrait by unit id: from the run's party when the run's screen opens,
    /// and from each fight's units, for the walk's frames, whose vitals carry no look (issue #36).
    portraits: BTreeMap<UnitId, String>,
    /// Each party member's spec mark by unit id, filled as `portraits` is, for the walk's frames, whose
    /// vitals carry no spec (issue #41).
    specs: BTreeMap<UnitId, SpecMark>,
    /// The party's cooldowns from `CooldownStarted`, for the hotbar (issue #68, `[PRES-140]`).
    cooldowns: hotbar::Cooldowns,
    /// The hotbar buttons popping from their heroes' uses, in real seconds (issue #70, `[PRES-141]`).
    pops: hotbar::Pops,
    /// How far into the next tick the screen was at the last update, for the hotbar's sweeps.
    into: f32,
}

impl Hud {
    /// What the frames show now; `None` with no fight on screen.
    pub fn shown(&self) -> Option<&HudFrames> {
        self.shown.as_ref()
    }

    /// Forget the run's frames.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
}

/// One frame's nodes. A Native frame has no level, XP strip, cast icon or cast seconds (issue #36 D3
/// (a)), and its resource bar has its own words.
#[derive(Clone, Debug)]
struct Parts {
    /// Built by a Native builder: its words and colours are the client's.
    native: bool,
    /// The sizes it was built at (a fitted Native party frame's are smaller), which its aura icons keep.
    metrics: HudMetrics,
    frame: Entity,
    name: Entity,
    level: Option<Entity>,
    hp: Entity,
    hp_text: Entity,
    resource: Option<Entity>,
    resource_text: Option<Entity>,
    /// A party frame's XP strip; an enemy frame has none.
    xp: Option<Entity>,
    /// The cast bar's nodes; none on a Native party frame (issue #36 round 3).
    cast: Option<CastParts>,
    auras: Entity,
    /// What the aura area was built for: each aura's id and stacks, in the order shown.
    aura_key: Vec<(String, u8)>,
    /// Each aura icon's nodes, in the order shown.
    icons: Vec<AuraParts>,
}

/// A cast bar's nodes: the Flat one's icon and seconds, or the Native one's spark.
#[derive(Clone, Copy, Debug)]
struct CastParts {
    /// The cast bar's frame, hidden between casts; its slot keeps its room.
    frame: Entity,
    icon: Option<Entity>,
    bar: Entity,
    text: Entity,
    time: Option<Entity>,
    spark: Option<Entity>,
}

/// One aura icon's nodes. A Native icon has no sweep.
#[derive(Clone, Copy, Debug)]
struct AuraParts {
    icon: Entity,
    sweep: Option<Entity>,
    secs: Entity,
}

/// A column of frames, by side.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HudColumn(pub Team);

/// A unit's frame, with what it shows, for a test or a tooltip to read.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct UnitFrameNode(pub UnitFrame);

/// What a frame's bar measures.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameBar {
    Hp,
    Resource,
    Xp,
    Cast,
}

/// An aura icon's sweep.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuraSweep;

/// The last icon of an aura area that has more auras than fit: `+N`, its tooltip naming the auras it hides.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuraMore;

/// The party buff row under the party frames: the party's shared untimed buffs, shown once (issue #13,
/// `[PRES-117]`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartyAuraRow;

/// The party buff row's frame: its heading, "Party Buffs", over the row (issue #13 round 2,
/// `[PRES-117]`). It shows and hides as one, so the heading never stands alone.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartyBuffFrame;

/// The party buff row's heading (issue #13 round 2, the owner's wording).
pub const PARTY_BUFFS_LABEL: &str = "Party Buffs";

/// An aura icon: whose (`None` for the party buff row's), and which aura, for a test to read its
/// `Tooltip` against the sim.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct AuraIcon {
    pub unit: Option<UnitId>,
    pub aura: String,
}

/// An aura icon's tooltip: `aura_tooltip` of the aura as the frame has it, its time left as of its
/// clock, which stands still while its holder is down as the sweep does (`[PRES-063]`, ADR-0034).
pub fn aura_tip(aura: &AuraFrame, lines: &[String]) -> Vec<TipLine> {
    let view = AuraView {
        aura: aura.aura.clone(),
        name: aura.name.clone(),
        icon: aura.icon.clone(),
        kind: aura.kind,
        stacks: aura.stacks,
        until: aura.until.map(Tick),
    };
    aura_tooltip(&view, lines, Tick(aura.clock))
}

pub(crate) fn spawn_hud(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    session: Option<Res<Session>>,
    mut hud: ResMut<Hud>,
) {
    hud.clear();
    // Once, as the run's screen opens: the party does not change within a run.
    if let Some(run) = session.and_then(|session| session.snapshot().run) {
        hud.portraits = party_portraits(&run.party, &content.0);
        hud.specs = party_specs(&run.party, &content.0);
    }
    let column = || Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(theme::HUD_FRAME_GAP),
        ..default()
    };
    // The party's side: its frames, and under them the party buff row headed "Party Buffs" (issue
    // #13). Over the other HUD
    // roots: at the smallest window and largest UI scale the row reaches into the top edge of the
    // ticker panel and is drawn over it (owner's answer C on issue #13).
    let party = commands
        .spawn((
            DespawnOnExit(AppState::Run),
            ZIndex(1),
            Node {
                position_type: PositionType::Absolute,
                top: px(theme::SPACE_XL),
                left: px(theme::SPACE_XL),
                align_items: AlignItems::FlexStart,
                ..column()
            },
            Pickable::IGNORE,
        ))
        .id();
    child(
        &mut commands,
        party,
        (
            HudColumn(Team::Party),
            Node {
                align_items: AlignItems::FlexStart,
                ..column()
            },
            Visibility::Hidden,
            Pickable::IGNORE,
        ),
    );
    let buffs = child(
        &mut commands,
        party,
        (
            PartyBuffFrame,
            Node {
                display: Display::None,
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::HUD_AURA_GAP),
                align_items: AlignItems::FlexStart,
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    child(
        &mut commands,
        buffs,
        hud_text(
            &fonts,
            PARTY_BUFFS_LABEL,
            theme::FONT_HUD_SMALL,
            theme::HUD_TEXT_DIM,
        ),
    );
    child(
        &mut commands,
        buffs,
        (PartyAuraRow, party_row_node(Theme::Flat), Pickable::IGNORE),
    );
    commands.spawn((
        DespawnOnExit(AppState::Run),
        HudColumn(Team::Enemy),
        Node {
            position_type: PositionType::Absolute,
            right: px(theme::SPACE_XL),
            // Under the speed and skip bar.
            top: px(metrics::ENEMY_COLUMN_TOP),
            align_items: AlignItems::FlexEnd,
            ..column()
        },
        Visibility::Hidden,
        Pickable::IGNORE,
    ));
}

/// The resource bar's colour.
fn resource_colour(resource: Resource) -> Color {
    theme::hud_fill(match resource {
        Resource::Mana => theme::BAR_MANA,
        Resource::Rage => theme::BAR_RAGE,
        Resource::Energy => theme::BAR_ENERGY,
    })
}

/// The sizes `theme` lays the HUD out to, the party column fitted for `party` frames in `party_room`
/// ([`metrics::party_column_height`]; in Flat too since issue #69 D1 (b)) and in Native the enemy column
/// for `enemies` frames in `enemy_room` ([`metrics::enemy_column_height`]), issue #36 D1 (a) and rev 2.
fn metrics_for(
    theme: Theme,
    (party, party_room): (usize, f32),
    (enemies, enemy_room): (usize, f32),
) -> HudMetrics {
    match theme {
        Theme::Flat => HudMetrics::flat(party, party_room),
        Theme::Native => HudMetrics::native(party, party_room, enemies, enemy_room),
    }
}

/// The sizes a frame of `team` is built at: its side's fitted ones ([`HudMetrics::party_frame`],
/// [`HudMetrics::enemy_frame`]); in Flat, the theme's own.
fn frame_metrics(metrics: &HudMetrics, team: Team) -> HudMetrics {
    match team {
        Team::Party => metrics.party_frame(),
        Team::Enemy => metrics.enemy_frame(),
    }
}

/// The party buff row's node in `theme`: [`theme::HUD_PARTY_AURAS_PER_ROW`] icons a row in two rows,
/// the Flat row as wide as a Flat party frame (issue #13).
fn party_row_node(look: Theme) -> Node {
    let metrics = metrics_for(look, (0, 0.0), (0, 0.0));
    let width = match look {
        Theme::Flat => theme::HUD_FRAME_WIDTH,
        Theme::Native => icons_across(&metrics, theme::HUD_PARTY_AURAS_PER_ROW),
    };
    Node {
        flex_direction: FlexDirection::Row,
        flex_wrap: FlexWrap::Wrap,
        column_gap: px(metrics.aura_gap),
        row_gap: px(metrics.aura_gap),
        width: px(width),
        max_height: px(aura_area_height(&metrics)),
        overflow: Overflow::clip(),
        flex_shrink: 0.0,
        ..default()
    }
}

/// A health bar's words: Flat's `4.2K | 87%`, Native's `cur / max`.
fn hp_words(frame: &UnitFrame, native: bool) -> String {
    if native {
        native_bar_text(frame, frame.hp.to_string(), frame.hp_max.to_string())
    } else {
        hp_text(frame)
    }
}

/// A Native power bar's words: `cur / max`, rage and energy on the client's 0 to 100
/// (`resource_amount`).
fn resource_words(frame: &UnitFrame, db: &ContentDb) -> String {
    let amount = |value: u32| resource_amount(db, frame.resource, i64::from(value));
    format!(
        "{} / {}",
        amount(frame.resource_now),
        amount(frame.resource_max)
    )
}

fn gone(frame: &UnitFrame) -> bool {
    matches!(frame.status, UnitStatus::Dead | UnitStatus::Fled)
}

/// The health bar's fill: a hero's class colour, an enemy's hostile red, grey once down; on a Native
/// frame the client's green.
fn health_colour(frame: &UnitFrame, native: bool) -> Color {
    if native {
        return native::health_colour(frame);
    }
    theme::hud_fill(if gone(frame) {
        theme::HUD_GONE
    } else {
        match frame.team {
            Team::Party => frame
                .class
                .as_deref()
                .map_or(theme::HUD_TEXT, theme::class_colour),
            Team::Enemy => theme::HUD_HOSTILE,
        }
    })
}

fn name_colour(frame: &UnitFrame, native: bool) -> Color {
    if native {
        native::name_colour(frame)
    } else if gone(frame) {
        theme::HUD_TEXT_DIM
    } else {
        theme::HUD_TEXT
    }
}

/// A row that reads from the frame's outer edge in: left to right on the party's side, right to left on
/// the enemies'.
fn inward(team: Team) -> FlexDirection {
    match team {
        Team::Party => FlexDirection::Row,
        Team::Enemy => FlexDirection::RowReverse,
    }
}

/// A bar's words: a row over the whole bar, inset from its ends, its two ends' text apart.
fn bar_words(direction: FlexDirection) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            right: px(0),
            top: px(0),
            bottom: px(0),
            padding: UiRect::horizontal(px(theme::HUD_TEXT_INSET)),
            flex_direction: direction,
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            column_gap: px(theme::HUD_TEXT_INSET),
            ..default()
        },
        Pickable::IGNORE,
    )
}

/// Room for text that gives way: it shrinks, and clips what does not fit, so a long name never wraps.
fn clipping(direction: FlexDirection) -> impl Bundle {
    (
        Node {
            flex_direction: direction,
            align_items: AlignItems::Center,
            column_gap: px(theme::HUD_TEXT_INSET),
            flex_shrink: 1.0,
            min_width: px(0),
            overflow: Overflow::clip(),
            ..default()
        },
        Pickable::IGNORE,
    )
}

/// Text that keeps its size.
fn fixed() -> Node {
    Node {
        flex_shrink: 0.0,
        ..default()
    }
}

/// `icons` aura icons side by side and the gaps between.
fn icons_across(metrics: &HudMetrics, icons: usize) -> f32 {
    let icons = icons as f32;
    icons * metrics.aura_icon + (icons - 1.0) * metrics.aura_gap
}

/// The aura area's width: [`HudMetrics::auras_per_row`] icons and the gaps between.
fn aura_area_width(metrics: &HudMetrics) -> f32 {
    icons_across(metrics, metrics.auras_per_row())
}

/// The order a frame's auras show in: debuffs first, then the rest, each as the view has them.
fn aura_order(frame: &UnitFrame) -> Vec<&AuraFrame> {
    let (debuffs, rest): (Vec<_>, Vec<_>) = frame
        .auras
        .iter()
        .partition(|aura| aura.kind == AuraKind::Debuff);
    debuffs.into_iter().chain(rest).collect()
}

/// The auras a frame shows as icons and the ones folded into its `+N` icon, in [`aura_order`]: all of
/// them while they fit in [`theme::HUD_AURA_ROWS`] rows, otherwise one slot fewer, the last slot the `+N`.
fn shown_auras(frame: &UnitFrame) -> (Vec<&AuraFrame>, Vec<&AuraFrame>) {
    fold(
        aura_order(frame),
        theme::HUD_AURAS_PER_ROW * theme::HUD_AURA_ROWS,
    )
}

/// The party buff row's icons and its `+N`'s auras: [`theme::HUD_AURA_ROWS`] rows of
/// [`theme::HUD_PARTY_AURAS_PER_ROW`], folded as a frame's aura area is (issue #13).
fn shown_party_auras(row: &[AuraFrame]) -> (Vec<&AuraFrame>, Vec<&AuraFrame>) {
    fold(
        row.iter().collect(),
        theme::HUD_PARTY_AURAS_PER_ROW * theme::HUD_AURA_ROWS,
    )
}

/// `auras` while there are `cap` or fewer; otherwise the first `cap - 1` and, for the `+N`, the rest.
fn fold(mut auras: Vec<&AuraFrame>, cap: usize) -> (Vec<&AuraFrame>, Vec<&AuraFrame>) {
    if auras.len() <= cap {
        return (auras, Vec::new());
    }
    let folded = auras.split_off(cap - 1);
    (auras, folded)
}

/// What an aura area was built for: each aura's id and stacks, folded ones too, so a change to a folded
/// aura rebuilds the `+N`.
fn aura_key<'a>(auras: impl IntoIterator<Item = &'a AuraFrame>) -> Vec<(String, u8)> {
    auras
        .into_iter()
        .map(|aura| (aura.aura.clone(), aura.stacks))
        .collect()
}

/// Makes an aura area's icons again in `look` at `metrics`' icon size: `shown`'s, then the `+N` for
/// `folded`.
#[allow(clippy::too_many_arguments, reason = "what an aura area is built from")]
fn build_auras(
    commands: &mut Commands,
    fonts: &UiFonts,
    look: Theme,
    metrics: &HudMetrics,
    area: Entity,
    unit: Option<UnitId>,
    (shown, folded): (&[&AuraFrame], &[&AuraFrame]),
    tip: &mut impl FnMut(&AuraFrame) -> Vec<TipLine>,
) -> Vec<AuraParts> {
    commands.entity(area).despawn_related::<Children>();
    let icons = shown
        .iter()
        .map(|aura| {
            let lines = tip(aura);
            match look {
                Theme::Flat => spawn_aura(commands, fonts, area, unit, aura, lines),
                Theme::Native => {
                    native::spawn_aura(commands, fonts, area, unit, aura, lines, metrics.aura_icon)
                }
            }
        })
        .collect();
    if !folded.is_empty() {
        spawn_more(commands, fonts, area, folded, metrics.aura_icon);
    }
    icons
}

/// The aura area's height at most ([`HudMetrics::aura_height`]).
fn aura_area_height(metrics: &HudMetrics) -> f32 {
    metrics.aura_height()
}

/// A frame's aura area, on the screen's inner side of its block; laid out to nothing on the walk.
fn spawn_aura_area(
    commands: &mut Commands,
    root: Entity,
    direction: FlexDirection,
    walk: bool,
    metrics: &HudMetrics,
) -> Entity {
    child(
        commands,
        root,
        (
            Node {
                display: if walk { Display::None } else { Display::Flex },
                flex_direction: direction,
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(metrics.aura_gap),
                row_gap: px(metrics.aura_gap),
                width: px(aura_area_width(metrics)),
                max_height: px(aura_area_height(metrics)),
                overflow: Overflow::clip(),
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
        ),
    )
}

/// Spawns `child` under `parent` and hands back its id.
fn child(commands: &mut Commands, parent: Entity, bundle: impl Bundle) -> Entity {
    let id = commands.spawn(bundle).id();
    commands.entity(parent).add_child(id);
    id
}

/// One frame's nodes in `look` at `metrics` (the HUD's; a frame takes its side's fitted share): a
/// Native party frame ([`native::spawn_party_frame`]), a Native enemy frame
/// ([`native::spawn_enemy_frame`]), or a Flat one.
#[allow(clippy::too_many_arguments, reason = "what a frame is built from")]
fn spawn_frame(
    commands: &mut Commands,
    fonts: &UiFonts,
    column: Entity,
    frame: &UnitFrame,
    walk: bool,
    look: Theme,
    metrics: &HudMetrics,
    db: &ContentDb,
) -> Parts {
    let metrics = frame_metrics(metrics, frame.team);
    match (look, frame.team) {
        (Theme::Native, Team::Party) => {
            native::spawn_party_frame(commands, fonts, column, frame, walk, &metrics, db)
        }
        (Theme::Native, Team::Enemy) => {
            native::spawn_enemy_frame(commands, fonts, column, frame, walk, &metrics, db)
        }
        (Theme::Flat, _) => spawn_flat_frame(commands, fonts, column, frame, walk, &metrics),
    }
}

/// One Flat frame's nodes (design A): a row of the frame block and, on the screen's inner side, its
/// auras. The block is the flat frame (health with its words, resource, a party frame's XP strip) over
/// the detached cast bar's slot, which keeps its room between casts so frames never jump, and on a party
/// frame over the hero's hotbar row (issue #69 D1 (b)). A party frame's sizes are the fitted ones
/// (`metrics.party_scale`; its edges and text keep their size); an enemy's are full size. A walk frame
/// has no aura area (`display: none`); frames are made again when the walk gives way to a fight.
fn spawn_flat_frame(
    commands: &mut Commands,
    fonts: &UiFonts,
    column: Entity,
    frame: &UnitFrame,
    walk: bool,
    metrics: &HudMetrics,
) -> Parts {
    let direction = inward(frame.team);
    let party = frame.team == Team::Party;
    let (k, width) = if party {
        (metrics.party_scale, metrics.party_width)
    } else {
        (1.0, metrics.enemy_width)
    };
    let sized = |full: f32| (full * k).round().max(1.0);
    let root = child(
        commands,
        column,
        (
            UnitFrameNode(frame.clone()),
            Node {
                flex_direction: direction,
                align_items: AlignItems::FlexStart,
                column_gap: px(metrics.aura_gap),
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    let block = child(
        commands,
        root,
        (
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(metrics.cast_gap),
                width: px(width),
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    let body = child(
        commands,
        block,
        hud_frame(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::HUD_EDGE_WIDTH),
            width: percent(100),
            ..default()
        }),
    );
    let hp = child(
        commands,
        body,
        (
            FrameBar::Hp,
            smooth_bar(
                health_colour(frame, false),
                fraction(frame.hp as f32, frame.hp_max),
                sized(theme::HUD_HEALTH_HEIGHT),
            ),
        ),
    );
    let words = child(commands, hp, bar_words(direction));
    let label = child(commands, words, clipping(direction));
    let level = child(
        commands,
        label,
        (
            hud_text(
                fonts,
                frame.level.to_string(),
                theme::FONT_SMALL,
                name_colour(frame, false),
            ),
            fixed(),
        ),
    );
    let name = child(
        commands,
        label,
        hud_text(
            fonts,
            frame.name.clone(),
            theme::FONT_SMALL,
            name_colour(frame, false),
        ),
    );
    let hp_text = child(
        commands,
        words,
        (
            hud_text(fonts, hp_text(frame), theme::FONT_SMALL, theme::HUD_TEXT),
            fixed(),
        ),
    );
    let resource = frame.resource.map(|resource| {
        child(
            commands,
            body,
            (
                FrameBar::Resource,
                smooth_bar(
                    resource_colour(resource),
                    fraction(frame.resource_now as f32, frame.resource_max),
                    sized(theme::HUD_POWER_HEIGHT),
                ),
            ),
        )
    });
    let xp = (frame.team == Team::Party).then(|| {
        child(
            commands,
            body,
            (
                FrameBar::Xp,
                smooth_bar(
                    theme::hud_fill(theme::BAR_XP),
                    frame.xp.unwrap_or(0.0),
                    sized(theme::HUD_XP_HEIGHT),
                ),
                if frame.xp.is_some() {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                },
            ),
        )
    });
    let cast = spawn_flat_cast(
        commands,
        fonts,
        block,
        direction,
        metrics.cast_height.round(),
    );
    if party {
        // Under the cast slot; the block's row gap stands between them, the rest of the hotbar's gap
        // above is the row's margin.
        child(
            commands,
            block,
            hotbar::row(
                frame.unit,
                false,
                hotbar::side(metrics),
                (
                    hotbar::gap(metrics),
                    0.0,
                    (hotbar::above(metrics) - metrics.cast_gap).max(0.0),
                ),
            ),
        );
    }
    let auras = spawn_aura_area(commands, root, direction, walk, metrics);
    Parts {
        native: false,
        metrics: *metrics,
        frame: root,
        name,
        level: Some(level),
        hp,
        hp_text,
        resource,
        resource_text: None,
        xp,
        cast: Some(cast),
        auras,
        aura_key: Vec::new(),
        icons: Vec::new(),
    }
}

/// The Flat cast bar in its slot, `height` tall: always its height, the bar in it only while the unit
/// casts, with the spell's icon, name and seconds, across the frame's width (the hotbar, which shared
/// the slot in issue #68, has a row of its own since issue #69).
fn spawn_flat_cast(
    commands: &mut Commands,
    fonts: &UiFonts,
    block: Entity,
    direction: FlexDirection,
    height: f32,
) -> CastParts {
    let slot = child(
        commands,
        block,
        (
            Node {
                height: px(height),
                width: percent(100),
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    let cast_frame = child(
        commands,
        slot,
        (
            hud_frame(Node {
                flex_direction: direction,
                column_gap: px(theme::HUD_EDGE_WIDTH),
                flex_grow: 1.0,
                min_width: px(0),
                height: percent(100),
                ..default()
            }),
            Visibility::Hidden,
        ),
    );
    let inner = height - 2.0 * theme::HUD_EDGE_WIDTH;
    let cast_icon = child(commands, cast_frame, empty_portrait(inner));
    let track = child(
        commands,
        cast_frame,
        (
            Node {
                flex_grow: 1.0,
                min_width: px(0),
                height: percent(100),
                ..default()
            },
            Pickable::IGNORE,
        ),
    );
    let cast = child(
        commands,
        track,
        (
            FrameBar::Cast,
            smooth_bar(theme::hud_fill(theme::BAR_CAST), 0.0, inner),
        ),
    );
    let cast_words = child(commands, cast, bar_words(direction));
    let cast_label = child(commands, cast_words, clipping(direction));
    let cast_text = child(
        commands,
        cast_label,
        hud_text(fonts, "", theme::FONT_SMALL, theme::HUD_TEXT),
    );
    let cast_time = child(
        commands,
        cast_words,
        (
            hud_text(fonts, "", theme::FONT_SMALL, theme::HUD_TEXT),
            fixed(),
        ),
    );
    CastParts {
        frame: cast_frame,
        icon: Some(cast_icon),
        bar: cast,
        text: cast_text,
        time: Some(cast_time),
        spark: None,
    }
}

/// One aura's icon (design A): a 1 px edge, red for a debuff and black for a buff, the picture zoomed past
/// the edge to hide its baked border, the sweep, its seconds at its foot under a minute, its stacks at
/// the top right, and its tooltip.
fn spawn_aura(
    commands: &mut Commands,
    fonts: &UiFonts,
    row: Entity,
    unit: Option<UnitId>,
    aura: &AuraFrame,
    tip: Vec<TipLine>,
) -> AuraParts {
    let edge = match aura.kind {
        AuraKind::Debuff => theme::HUD_AURA_DEBUFF_EDGE,
        AuraKind::Buff | AuraKind::Hidden => theme::HUD_AURA_BUFF_EDGE,
    };
    let icon = child(
        commands,
        row,
        (
            Node {
                width: px(theme::HUD_AURA_ICON),
                height: px(theme::HUD_AURA_ICON),
                border: UiRect::all(px(theme::HUD_EDGE_WIDTH)),
                overflow: Overflow::clip(),
                flex_shrink: 0.0,
                ..default()
            },
            BorderColor::all(edge),
            BackgroundColor(theme::SLOT),
            AuraIcon {
                unit,
                aura: aura.aura.clone(),
            },
            Tooltip(tip),
        ),
    );
    if let Some(name) = &aura.icon {
        let zoom = child(
            commands,
            icon,
            Node {
                position_type: PositionType::Absolute,
                left: px(-theme::HUD_AURA_ZOOM),
                top: px(-theme::HUD_AURA_ZOOM),
                ..default()
            },
        );
        child(
            commands,
            zoom,
            portrait(
                PortraitSource::Icon(IconRef(name.clone())),
                theme::HUD_AURA_ICON - 2.0 * theme::HUD_EDGE_WIDTH + 2.0 * theme::HUD_AURA_ZOOM,
            ),
        );
    }
    let sweep = child(
        commands,
        icon,
        (
            AuraSweep,
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                width: percent(100),
                height: percent(sweep_percent(aura)),
                ..default()
            },
            BackgroundColor(theme::AURA_SWEEP),
        ),
    );
    let foot = child(
        commands,
        icon,
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            right: px(0),
            bottom: px(0),
            justify_content: JustifyContent::Center,
            ..default()
        },
    );
    let secs = child(
        commands,
        foot,
        hud_text(
            fonts,
            aura_secs_text(aura).unwrap_or_default(),
            theme::FONT_HUD_SMALL,
            theme::HUD_TEXT,
        ),
    );
    if aura.stacks > 1 {
        child(
            commands,
            icon,
            (
                hud_text(
                    fonts,
                    aura.stacks.to_string(),
                    theme::FONT_HUD_SMALL,
                    theme::HUD_TEXT,
                ),
                Node {
                    position_type: PositionType::Absolute,
                    right: px(0),
                    top: px(0),
                    ..default()
                },
            ),
        );
    }
    AuraParts {
        icon,
        sweep: Some(sweep),
        secs,
    }
}

/// The `+N` icon after the shown auras: an aura icon's `size` and edge, `+N` in its middle, and a tooltip
/// naming the folded auras, debuffs (first, as [`aura_order`] has them) in red.
fn spawn_more(
    commands: &mut Commands,
    fonts: &UiFonts,
    row: Entity,
    folded: &[&AuraFrame],
    size: f32,
) {
    let mut tip = vec![TipLine::new(
        format!("{} more", folded.len()),
        TipTone::Title(theme::HUD_TEXT),
    )];
    tip.extend(folded.iter().map(|aura| {
        let tone = match aura.kind {
            AuraKind::Debuff => TipTone::Bad,
            AuraKind::Buff | AuraKind::Hidden => TipTone::Body,
        };
        TipLine::new(aura.name.clone(), tone)
    }));
    let icon = child(
        commands,
        row,
        (
            Node {
                width: px(size),
                height: px(size),
                border: UiRect::all(px(theme::HUD_EDGE_WIDTH)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                overflow: Overflow::clip(),
                flex_shrink: 0.0,
                ..default()
            },
            BorderColor::all(theme::HUD_AURA_BUFF_EDGE),
            BackgroundColor(theme::SLOT),
            AuraMore,
            Tooltip(tip),
        ),
    );
    child(
        commands,
        icon,
        hud_text(
            fonts,
            format!("+{}", folded.len()),
            theme::FONT_HUD_SMALL,
            theme::HUD_TEXT,
        ),
    );
}

/// How much of the icon is covered: the time gone.
fn sweep_percent(aura: &AuraFrame) -> f32 {
    aura.remaining.map_or(0.0, |left| (1.0 - left) * 100.0)
}

/// How far into the next tick the screen is, for the cast bars and aura sweeps. A frame held behind the clock for a
/// beat stays on its tick.
fn into_tick(player: &Player) -> f32 {
    let pacer = &player.0;
    if pacer.frame_tick() == pacer.presented_tick() {
        pacer.into_tick()
    } else {
        0.0
    }
}

/// Whether the party's frames stand between fights in `run`: on the walk, and through a choice or a
/// fight's last beats, not while loading or on the summary.
fn walk_shows(run: Option<RunState>) -> bool {
    matches!(
        run,
        Some(RunState::Walk | RunState::Combat | RunState::Choice)
    )
}

/// Works out the frames for the tick on screen. After the player, before the ticker takes its events.
pub(crate) fn update_hud(
    content: Res<Content>,
    frames: Res<Frames>,
    player: Res<Player>,
    run: Option<Res<State<RunState>>>,
    mut hud: ResMut<Hud>,
) {
    let tick = player.0.frame_tick();
    let into = into_tick(&player);
    let hud = hud.as_mut();
    let shown = hud.model.update(frames.shown(), tick, into, &content.0);
    hud.into = into;
    let run = run.map(|state| *state.get());
    hud.shown = shown.or_else(|| {
        frames
            .walk()
            .filter(|_| walk_shows(run))
            .map(|vitals| walk_frames(vitals, tick))
    });
    // A fight's units say each hero's portrait; the walk's frames take what the HUD knows.
    if let Some(shown) = &mut hud.shown {
        for frame in &mut shown.party {
            match &frame.portrait {
                Some(path) => {
                    if hud.portraits.get(&frame.unit) != Some(path) {
                        hud.portraits.insert(frame.unit, path.clone());
                    }
                }
                None => frame.portrait = hud.portraits.get(&frame.unit).cloned(),
            }
            // The spec mark likewise (issue #41).
            match &frame.spec {
                Some(mark) => {
                    if hud.specs.get(&frame.unit) != Some(mark) {
                        hud.specs.insert(frame.unit, mark.clone());
                    }
                }
                None => frame.spec = hud.specs.get(&frame.unit).cloned(),
            }
        }
    }
}

/// What `draw_hud` reads of the theme and the window, kept apart so the system stays within Bevy's
/// parameter count.
#[derive(SystemParam)]
pub(crate) struct HudLook<'w, 's> {
    theme: Res<'w, ActiveTheme>,
    content: Res<'w, Content>,
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    ui_scale: Res<'w, UiScale>,
    /// The two columns' nodes, whose gap between frames is the theme's (each side's fitted).
    #[allow(clippy::type_complexity, reason = "a system's query")]
    column_nodes: Query<
        'w,
        's,
        (&'static HudColumn, &'static mut Node),
        (
            Without<native::CastSparkNode>,
            Without<AuraSweep>,
            Without<PartyBuffFrame>,
        ),
    >,
    #[allow(clippy::type_complexity, reason = "a system's query")]
    sparks: Query<
        'w,
        's,
        &'static mut Node,
        (
            With<native::CastSparkNode>,
            Without<AuraSweep>,
            Without<PartyBuffFrame>,
        ),
    >,
}

#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
#[allow(clippy::type_complexity, reason = "a system's queries")]
pub(crate) fn draw_hud(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    mut look: HudLook,
    mut hud: ResMut<Hud>,
    mut columns: Query<(Entity, &HudColumn, &mut Visibility), Without<UnitFrameNode>>,
    mut nodes: Query<&mut UnitFrameNode>,
    mut bars: Query<(&mut Bar, &Children)>,
    mut fills: Query<(Option<&mut ImageNode>, &mut BackgroundColor), With<BarFill>>,
    mut texts: Query<(&mut Text, &mut TextColor)>,
    mut visibility: Query<&mut Visibility, (Without<HudColumn>, Without<UnitFrameNode>)>,
    mut sweeps: Query<&mut Node, With<AuraSweep>>,
    mut tips: Query<&mut Tooltip, With<AuraIcon>>,
    mut portraits: Query<&mut Portrait>,
    party_row: Query<Entity, With<PartyAuraRow>>,
    mut party_frame: Query<&mut Node, (With<PartyBuffFrame>, Without<AuraSweep>)>,
) {
    let hud = hud.as_mut();
    let theme_now = look.theme.0;
    let content = &look.content.0;
    // The sizes the frames stand at: in Native the party column fitted to the party's size and the
    // window (issue #36 rev 2). Only the party's size and the window move it, never the fight, so the
    // frames hold between the walk and a fight; between the two the last party's size holds.
    if let Some(shown) = &hud.shown {
        hud.party_seen = shown.party.len();
    }
    let (party_room, enemy_room) =
        look.windows
            .single()
            .map_or((f32::INFINITY, f32::INFINITY), |window| {
                let (height, scale) = (window.height(), look.ui_scale.0);
                (
                    metrics::party_column_height(height, scale),
                    metrics::enemy_column_height(height, scale),
                )
            });
    // The enemy column is fitted to the fight's pack (D1 (a)); a new pack or a reinforcement remakes
    // the frames anyway, as their unit ids change.
    let enemies = hud.shown.as_ref().map_or(0, |shown| shown.enemies.len());
    let metrics_now = metrics_for(
        theme_now,
        (hud.party_seen, party_room),
        (enemies, enemy_room),
    );
    // The theme changed, the sizes did (a resize, a new UI scale, another party size), or this is the
    // first draw: every frame and the party buff row are made again, on this frame (`[PRES-128]`).
    if hud.built != Some(theme_now) || hud.metrics != Some(metrics_now) {
        for (column, mut node) in &mut look.column_nodes {
            let gap = px(frame_metrics(&metrics_now, column.0).frame_gap);
            if node.row_gap != gap {
                node.row_gap = gap;
            }
        }
        for parts in hud.parts.values() {
            commands.entity(parts.frame).try_despawn();
        }
        hud.parts.clear();
        hud.layout = None;
        if let Ok(area) = party_row.single() {
            commands
                .entity(area)
                .despawn_related::<Children>()
                .insert(party_row_node(theme_now));
        }
        hud.party_icons.clear();
        hud.party_key.clear();
        hud.built = Some(theme_now);
        hud.metrics = Some(metrics_now);
    }
    let layout = hud.shown.as_ref().map(|shown| {
        let ids = |side: &[UnitFrame]| side.iter().map(|frame| frame.unit).collect::<Vec<_>>();
        (
            shown.started,
            shown.walk,
            ids(&shown.party),
            ids(&shown.enemies),
        )
    });
    for (_, _, mut shown) in &mut columns {
        shown.set_if_neq(if layout.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    // A new fight, or a unit come in or gone: the frames are made again.
    if layout != hud.layout {
        for parts in hud.parts.values() {
            commands.entity(parts.frame).try_despawn();
        }
        hud.parts.clear();
        if let Some(shown) = &hud.shown {
            for (column, side, _) in &columns {
                let frames = match side.0 {
                    Team::Party => &shown.party,
                    Team::Enemy => &shown.enemies,
                };
                for frame in frames {
                    let parts = spawn_frame(
                        &mut commands,
                        &fonts,
                        column,
                        frame,
                        shown.walk,
                        theme_now,
                        &metrics_now,
                        content,
                    );
                    hud.parts.insert(frame.unit, parts);
                }
            }
        }
        hud.layout = layout;
    }
    let row = hud
        .shown
        .as_ref()
        .map_or(&[][..], |shown| &shown.party_auras[..]);
    // Heading and row show and hide together (issue #13 round 2).
    for mut node in &mut party_frame {
        let display = if row.is_empty() {
            Display::None
        } else {
            Display::Flex
        };
        if node.display != display {
            node.display = display;
        }
    }
    let Some(shown) = &hud.shown else {
        return;
    };
    let lines_of = &mut hud.aura_lines;
    let mut tip = |aura: &AuraFrame| {
        let lines = lines_of
            .entry(aura.aura.clone())
            .or_insert_with(|| aura_lines(content, &aura.aura));
        aura_tip(aura, lines)
    };
    for frame in shown.all() {
        let Some(parts) = hud.parts.get_mut(&frame.unit) else {
            continue;
        };
        let native = parts.native;
        if let Ok(mut node) = nodes.get_mut(parts.frame)
            && node.0 != *frame
        {
            node.0 = frame.clone();
        }
        let mut say = |entity: Entity, words: String, colour: Option<Color>| {
            if let Ok((mut text, mut tint)) = texts.get_mut(entity) {
                if text.0 != words {
                    text.0 = words;
                }
                if let Some(colour) = colour {
                    tint.set_if_neq(TextColor(colour));
                }
            }
        };
        say(
            parts.name,
            frame.name.clone(),
            Some(name_colour(frame, native)),
        );
        if let Some(level) = parts.level {
            say(
                level,
                frame.level.to_string(),
                Some(name_colour(frame, native)),
            );
        }
        say(parts.hp_text, hp_words(frame, native), None);
        if let Some(resource_text) = parts.resource_text {
            say(resource_text, resource_words(frame, content), None);
        }
        let (cast_name, cast_time) = frame.cast.as_ref().map_or_else(
            || (String::new(), String::new()),
            |cast| (cast.name.clone(), cast_time_text(cast.secs_left)),
        );
        if let Some(cast) = parts.cast {
            say(cast.text, cast_name, None);
            if let Some(time) = cast.time {
                say(time, cast_time, None);
            }
        }

        let mut move_bar = |entity: Entity, to: f32, snap: bool, colour: Option<Color>| {
            let Ok((mut bar, children)) = bars.get_mut(entity) else {
                return;
            };
            if bar.target() != to {
                if snap {
                    bar.snap(to);
                } else {
                    bar.set(to);
                }
            }
            if let Some(colour) = colour {
                for child in children {
                    if let Ok((image, fill)) = fills.get_mut(*child) {
                        tint_fill(image, fill, colour);
                    }
                }
            }
        };
        move_bar(
            parts.hp,
            fraction(frame.hp as f32, frame.hp_max),
            false,
            Some(health_colour(frame, native)),
        );
        if let Some(resource) = parts.resource {
            move_bar(
                resource,
                fraction(frame.resource_now as f32, frame.resource_max),
                false,
                None,
            );
        }
        // XP jumps after a fight: the tween shows it fill.
        if let Some(xp) = parts.xp {
            move_bar(xp, frame.xp.unwrap_or(0.0), false, None);
            if let Ok(mut shown) = visibility.get_mut(xp) {
                shown.set_if_neq(if frame.xp.is_some() {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
        }
        // The cast moves on its own clock already, so a tween would only lag it.
        if let Some(cast_parts) = parts.cast {
            let filled = frame.cast.as_ref().map_or(0.0, |cast| cast.fraction);
            move_bar(cast_parts.bar, filled, true, None);
            if let Some(spark) = cast_parts.spark
                && let Ok(mut node) = look.sparks.get_mut(spark)
            {
                let at = percent(filled.clamp(0.0, 1.0) * 100.0);
                if node.left != at {
                    node.left = at;
                }
            }
            if let Ok(mut slot) = visibility.get_mut(cast_parts.frame) {
                slot.set_if_neq(if frame.cast.is_some() {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
            if let Some(cast) = &frame.cast
                && let Some(icon) = cast_parts.icon
                && let Ok(mut icon) = portraits.get_mut(icon)
            {
                icon.set_source(PortraitSource::Icon(IconRef(cast.icon.clone())));
            }
        }

        let key = aura_key(aura_order(frame));
        let (shown, folded) = shown_auras(frame);
        if key != parts.aura_key {
            parts.icons = build_auras(
                &mut commands,
                &fonts,
                theme_now,
                &parts.metrics,
                parts.auras,
                Some(frame.unit),
                (&shown, &folded),
                &mut tip,
            );
            parts.aura_key = key;
        } else {
            refresh_auras(
                theme_now,
                &parts.icons,
                &shown,
                &mut sweeps,
                &mut texts,
                &mut tips,
                &mut tip,
            );
        }
    }

    // The party buff row (issue #13): built and refreshed as a frame's aura area is.
    let Ok(area) = party_row.single() else {
        return;
    };
    let key = aura_key(&shown.party_auras);
    let (row_shown, row_folded) = shown_party_auras(&shown.party_auras);
    if key != hud.party_key {
        hud.party_icons = build_auras(
            &mut commands,
            &fonts,
            theme_now,
            &metrics_for(theme_now, (0, 0.0), (0, 0.0)),
            area,
            None,
            (&row_shown, &row_folded),
            &mut tip,
        );
        hud.party_key = key;
    } else {
        refresh_auras(
            theme_now,
            &hud.party_icons,
            &row_shown,
            &mut sweeps,
            &mut texts,
            &mut tips,
            &mut tip,
        );
    }
}

/// Moves an aura area's icons on in place: each one's sweep, time left and tooltip, in `look`'s words.
/// The icons are the shown auras alone: zip them, not the whole order.
fn refresh_auras(
    look: Theme,
    icons: &[AuraParts],
    shown: &[&AuraFrame],
    sweeps: &mut Query<&mut Node, With<AuraSweep>>,
    texts: &mut Query<(&mut Text, &mut TextColor)>,
    tips: &mut Query<&mut Tooltip, With<AuraIcon>>,
    tip: &mut impl FnMut(&AuraFrame) -> Vec<TipLine>,
) {
    for (icon, aura) in icons.iter().zip(shown) {
        let height = percent(sweep_percent(aura));
        if let Some(sweep) = icon.sweep
            && let Ok(mut node) = sweeps.get_mut(sweep)
            && node.height != height
        {
            node.height = height;
        }
        let (secs, colour) = match look {
            Theme::Flat => (aura_secs_text(aura).unwrap_or_default(), None),
            Theme::Native => {
                let (words, colour) = native::aura_time(aura);
                (words, Some(colour))
            }
        };
        if let Ok((mut text, mut tint)) = texts.get_mut(icon.secs) {
            if text.0 != secs {
                text.0 = secs;
            }
            if let Some(colour) = colour {
                tint.set_if_neq(TextColor(colour));
            }
        }
        let lines = tip(aura);
        if let Ok(mut on) = tips.get_mut(icon.icon)
            && on.0 != lines
        {
            on.0 = lines;
        }
    }
}

/// `AppState::Run` ended.
pub(crate) fn forget_hud(mut hud: ResMut<Hud>) {
    hud.clear();
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use idle_content::ContentDb;
    use idle_sim::{Command, EventKind, Phase};

    use super::*;
    use crate::player::Frame;
    use crate::player::pacing::Pacer;
    use crate::player::skip::Control;
    use crate::player::{Dispatch, Moves};
    use crate::session::Session;
    use crate::states::RunState;

    fn content() -> Arc<ContentDb> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        Arc::new(idle_content::load_dir(path).expect("the base pack"))
    }

    fn command(text: &str) -> Command {
        serde_json::from_str(text).expect("the command parses")
    }

    /// A Ragefire Chasm run with a priest in the party, so casts, heals and auras show.
    fn started(content: &Arc<ContentDb>) -> Session {
        let mut session = Session::new(content.clone(), 1);
        session
            .apply(command(
                r#"{ "CreateHero": {
                    "name": "Saver", "race": "race:undead", "class": "class:priest",
                    "spec": "spec:priest.holy",
                    "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
                } }"#,
            ))
            .expect("hero");
        session
            .apply(Command::SetAutoPick { enabled: true })
            .expect("auto-pick");
        session.tick();
        assert_eq!(session.phase(), Phase::Hub);
        session
            .apply(command(
                r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
            ))
            .expect("the run");
        session
    }

    // [PRES-040] [PRES-023] A save made mid-fight and loaded again draws the frames the running game drew
    // at that tick, through the player's own frame, with no `CombatStarted`: frames come from the view.
    #[test]
    fn a_save_loaded_mid_fight_draws_the_same_frames() {
        let content = content();
        let mut live = started(&content);
        let mut model = HudModel::default();
        let (mut saves, mut casts, mut auras, mut down) = (0, 0, 0, 0);
        let mut until_next = 0_u32;
        for _ in 0..20_000 {
            live.tick();
            let _ = crate::player::drain_for_test(&mut live);
            let tick = live.now().0;
            let view = live.combat_view();
            let Some(drawn) = model.update(view.as_ref(), tick, 0.0, &content) else {
                continue;
            };
            if until_next > 0 {
                until_next -= 1;
                continue;
            }
            until_next = 7;

            let bytes = live.encode_for_test();
            let game = idle_sim::save::decode(content.clone(), &bytes)
                .expect("the save loads")
                .game;
            let mut loaded = Session::resume(game);
            let mut pacer = Pacer::new(None);
            pacer.resume_at(loaded.now().0);
            let (mut moves, mut dispatch) = (Moves::default(), Dispatch::default());
            let (mut frames, mut control) = (Frames::default(), Control::default());
            Frame {
                session: &mut loaded,
                pacer: &mut pacer,
                moves: &mut moves,
                dispatch: &mut dispatch,
                frames: &mut frames,
                control: &mut control,
                content: &content,
            }
            .advance(AppState::Run, Some(RunState::Combat), 0);
            assert!(
                !dispatch
                    .out
                    .iter()
                    .any(|event| matches!(event.kind, EventKind::CombatStarted { .. })),
                "no CombatStarted"
            );
            assert_eq!(frames.shown(), view.as_ref(), "tick {tick}");
            let again = HudModel::default()
                .update(frames.shown(), pacer.frame_tick(), 0.0, &content)
                .expect("a fight");
            assert_eq!(again, drawn, "tick {tick}");

            saves += 1;
            casts += drawn.all().filter(|frame| frame.cast.is_some()).count();
            auras +=
                drawn.all().map(|frame| frame.auras.len()).sum::<usize>() + drawn.party_auras.len();
            down += drawn
                .all()
                .filter(|frame| frame.status == UnitStatus::Dead)
                .count();
            if live.phase() == Phase::Hub || saves >= 120 {
                break;
            }
        }
        assert!(saves >= 60, "{saves} saves");
        assert!(casts > 0 && auras > 0, "{casts} casts, {auras} auras");
        eprintln!("{saves} saves, {casts} casts, {auras} auras, {down} down");
    }
    fn aura(id: usize, kind: AuraKind) -> AuraFrame {
        AuraFrame {
            aura: format!("aura:{id}"),
            name: format!("Aura {id}"),
            icon: None,
            kind,
            stacks: 1,
            until: None,
            remaining: None,
            still: false,
            clock: 0,
        }
    }

    fn holding(debuffs: usize, buffs: usize) -> UnitFrame {
        // Buffs listed first, so the test sees debuffs moved to the front.
        let mut auras: Vec<_> = (0..buffs).map(|id| aura(id, AuraKind::Buff)).collect();
        auras.extend((buffs..buffs + debuffs).map(|id| aura(id, AuraKind::Debuff)));
        UnitFrame {
            unit: UnitId(0),
            team: Team::Enemy,
            name: "Taragaman".to_owned(),
            level: 16,
            class: None,
            portrait: None,
            spec: None,
            classification: None,
            kind: None,
            status: UnitStatus::Active,
            hp: 1,
            hp_max: 1,
            resource: None,
            resource_now: 0,
            resource_max: 0,
            xp: None,
            cast: None,
            auras,
            abilities: Vec::new(),
        }
    }

    // [PRES-047] Two rows of six at most: more auras fold into a last `+N` icon, debuffs kept first.
    #[test]
    fn many_auras_fold_into_a_more_icon() {
        let crowded = holding(3, 17);
        let (shown, folded) = shown_auras(&crowded);
        assert_eq!((shown.len(), folded.len()), (11, 9));
        assert!(shown[..3].iter().all(|a| a.kind == AuraKind::Debuff));
        assert!(shown[3..].iter().all(|a| a.kind == AuraKind::Buff));
        assert!(folded.iter().all(|a| a.kind == AuraKind::Buff));

        let full = holding(2, 10);
        let (shown, folded) = shown_auras(&full);
        assert_eq!((shown.len(), folded.len()), (12, 0));

        let bare = holding(0, 0);
        let (shown, folded) = shown_auras(&bare);
        assert!(shown.is_empty() && folded.is_empty());
    }

    // [PRES-047] The capped aura area is no taller than an enemy frame block beside it.
    #[test]
    fn two_aura_rows_fit_beside_a_frame() {
        let block = theme::HUD_HEALTH_HEIGHT
            + theme::HUD_POWER_HEIGHT
            + 2.0 * theme::HUD_EDGE_WIDTH
            + theme::HUD_CAST_GAP
            + theme::HUD_CAST_HEIGHT;
        let height = aura_area_height(&HudMetrics::flat(0, 0.0));
        assert!(height <= block, "{height} > {block}");
    }
}
