//! The run's HUD: party frames on the left, enemy frames on the right (spec 10 §3.6, `[PRES-040]`).
//!
//! [`model`] says what each frame shows, from [`Frames::shown`], the sim's own view of the tick on
//! screen, and between fights the party's from [`Frames::walk`] (D10 of Phase 5). An aura icon carries
//! a `Tooltip` that is `aura_tooltip` of its aura as of that tick (`[PRES-063]`). This draws it: a frame per unit in the fight, made when the fight's units change and moved in
//! place each frame after, touching a node only when what it shows has moved (`[PRES-100]`). The speed,
//! skip and abandon bar is [`crate::player::controls`]'s.

pub mod flash;
pub mod floating;
pub mod meter;
pub mod model;

use std::collections::BTreeMap;

use bevy::prelude::*;
use idle_content::abilities::AuraKind;
use idle_content::common::Resource;
use idle_render::IconRef;
use idle_sim::snapshot::{AuraView, UnitStatus, aura_lines};
use idle_sim::state::{Team, Tick, UnitId};
use model::{AuraFrame, HudFrames, HudModel, UnitFrame, fraction, hp_text, walk_frames};

use crate::player::Player;
use crate::player::frames::Frames;
use crate::session::Content;
use crate::states::{AppState, RunState};
use crate::tooltips::aura_tooltip;
use crate::ui::{
    Bar, BarKind, PortraitSource, TipLine, Tooltip, UiFonts, portrait, sized_bar, theme,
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

/// One frame's nodes.
#[derive(Clone, Debug)]
struct Parts {
    frame: Entity,
    name: Entity,
    hp: Entity,
    hp_text: Entity,
    resource: Option<Entity>,
    /// A party frame's XP bar; an enemy frame has none.
    xp: Option<Entity>,
    cast_slot: Entity,
    cast: Entity,
    cast_text: Entity,
    auras: Entity,
    /// What the aura row was built for: each aura's id and stacks.
    aura_key: Vec<(String, u8)>,
    /// Each aura icon and its sweep, in the row's order.
    icons: Vec<(Entity, Entity)>,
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

/// An aura icon: whose, and which aura, for a test to read its `Tooltip` against the sim.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct AuraIcon {
    pub unit: UnitId,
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

pub(crate) fn spawn_hud(mut commands: Commands, mut hud: ResMut<Hud>) {
    hud.clear();
    for (team, left) in [(Team::Party, true), (Team::Enemy, false)] {
        let mut node = Node {
            position_type: PositionType::Absolute,
            top: px(theme::SPACE_XL),
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::SPACE_S),
            width: px(theme::UNIT_FRAME_WIDTH),
            ..default()
        };
        if left {
            node.left = px(theme::SPACE_XL);
        } else {
            node.right = px(theme::SPACE_XL);
            // Under the speed and skip bar.
            node.top = px(theme::SPACE_XL * 2.0 + theme::BAR_HEIGHT * 2.0);
        }
        commands.spawn((
            DespawnOnExit(AppState::Run),
            HudColumn(team),
            node,
            Visibility::Hidden,
            Pickable::IGNORE,
        ));
    }
}

/// The resource bar's colour.
fn resource_kind(resource: Resource) -> BarKind {
    match resource {
        Resource::Mana => BarKind::Mana,
        Resource::Rage => BarKind::Rage,
        Resource::Energy => BarKind::Energy,
    }
}

fn name_colour(frame: &UnitFrame) -> Color {
    if matches!(frame.status, UnitStatus::Dead | UnitStatus::Fled) {
        return theme::TEXT_DISABLED;
    }
    frame
        .class
        .as_deref()
        .map_or(theme::TEXT, theme::class_colour)
}

fn name_line(frame: &UnitFrame) -> String {
    format!("{}  {}", frame.level, frame.name)
}

/// Spawns `child` under `parent` and hands back its id.
fn child(commands: &mut Commands, parent: Entity, bundle: impl Bundle) -> Entity {
    let id = commands.spawn(bundle).id();
    commands.entity(parent).add_child(id);
    id
}

/// One frame's nodes. Under the resource bar is a slot the cast bar shows in while the unit casts; on
/// a party frame it holds the XP bar (issue #3), on an enemy's it is empty between casts, so frames keep
/// their height. A walk frame has no aura row (`display: none`); frames are made again when the walk
/// gives way to a fight.
fn spawn_frame(
    commands: &mut Commands,
    fonts: &UiFonts,
    column: Entity,
    frame: &UnitFrame,
    walk: bool,
) -> Parts {
    let display = if walk { Display::None } else { Display::Flex };
    let root = child(
        commands,
        column,
        (
            UnitFrameNode(frame.clone()),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::SPACE_XS),
                padding: UiRect::all(px(theme::SPACE_S)),
                border: UiRect::all(px(theme::BORDER_WIDTH)),
                width: percent(100),
                ..default()
            },
            BackgroundColor(theme::UNIT_FRAME),
            BorderColor::all(theme::BORDER),
            crate::ui::Skin::Tooltip,
            Pickable::IGNORE,
        ),
    );
    let name = child(
        commands,
        root,
        theme::text(
            fonts,
            name_line(frame),
            theme::FONT_SMALL,
            name_colour(frame),
        ),
    );
    let hp = child(
        commands,
        root,
        (
            FrameBar::Hp,
            sized_bar(
                fonts,
                BarKind::Health,
                fraction(frame.hp as f32, frame.hp_max),
                None,
                theme::BAR_HEIGHT_CAST,
            ),
        ),
    );
    let hp_text = child(
        commands,
        hp,
        (
            theme::text(fonts, hp_text(frame), theme::FONT_SMALL, theme::TEXT),
            theme::text_shadow(),
        ),
    );
    let resource = frame.resource.map(|resource| {
        child(
            commands,
            root,
            (
                FrameBar::Resource,
                sized_bar(
                    fonts,
                    resource_kind(resource),
                    fraction(frame.resource_now as f32, frame.resource_max),
                    None,
                    theme::BAR_HEIGHT_THIN,
                ),
            ),
        )
    });
    // The XP bar and the cast bar share a slot: the cast covers the XP bar while it runs.
    let slot = child(
        commands,
        root,
        Node {
            height: px(theme::BAR_HEIGHT_CAST),
            width: percent(100),
            align_items: AlignItems::Center,
            ..default()
        },
    );
    let xp = (frame.team == Team::Party).then(|| {
        child(
            commands,
            slot,
            (
                FrameBar::Xp,
                sized_bar(
                    fonts,
                    BarKind::Xp,
                    frame.xp.unwrap_or(0.0),
                    None,
                    theme::BAR_HEIGHT_THIN,
                ),
                if frame.xp.is_some() {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                },
            ),
        )
    });
    let cast_slot = child(
        commands,
        slot,
        (
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            Visibility::Hidden,
        ),
    );
    let cast = child(
        commands,
        cast_slot,
        (
            FrameBar::Cast,
            sized_bar(fonts, BarKind::Cast, 0.0, None, theme::BAR_HEIGHT_CAST),
        ),
    );
    let cast_text = child(
        commands,
        cast,
        (
            theme::text(fonts, "", theme::FONT_SMALL, theme::TEXT),
            theme::text_shadow(),
        ),
    );
    let auras = child(
        commands,
        root,
        Node {
            display,
            min_height: px(theme::AURA_ICON),
            column_gap: px(theme::SPACE_XS),
            row_gap: px(theme::SPACE_XS),
            flex_wrap: FlexWrap::Wrap,
            ..default()
        },
    );
    Parts {
        frame: root,
        name,
        hp,
        hp_text,
        resource,
        xp,
        cast_slot,
        cast,
        cast_text,
        auras,
        aura_key: Vec::new(),
        icons: Vec::new(),
    }
}

/// One aura's icon, its stacks, its sweep and its tooltip; hands back the icon and the sweep.
fn spawn_aura(
    commands: &mut Commands,
    fonts: &UiFonts,
    row: Entity,
    unit: UnitId,
    aura: &AuraFrame,
    tip: Vec<TipLine>,
) -> (Entity, Entity) {
    let border = match aura.kind {
        AuraKind::Debuff => theme::AURA_DEBUFF,
        AuraKind::Buff | AuraKind::Hidden => theme::AURA_BUFF,
    };
    let icon = child(
        commands,
        row,
        (
            Node {
                width: px(theme::AURA_ICON),
                height: px(theme::AURA_ICON),
                border: UiRect::all(px(theme::BORDER_WIDTH)),
                overflow: Overflow::clip(),
                ..default()
            },
            BorderColor::all(border),
            BackgroundColor(theme::SLOT),
            AuraIcon {
                unit,
                aura: aura.aura.clone(),
            },
            Tooltip(tip),
        ),
    );
    if let Some(name) = &aura.icon {
        child(
            commands,
            icon,
            portrait(
                PortraitSource::Icon(IconRef(name.clone())),
                theme::AURA_ICON - 2.0 * theme::BORDER_WIDTH,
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
    if aura.stacks > 1 {
        child(
            commands,
            icon,
            (
                Node {
                    position_type: PositionType::Absolute,
                    right: px(0),
                    bottom: px(-theme::SPACE_XS),
                    ..default()
                },
                theme::text(
                    fonts,
                    aura.stacks.to_string(),
                    theme::FONT_SMALL,
                    theme::TEXT,
                ),
                theme::text_shadow(),
            ),
        );
    }
    (icon, sweep)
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
    let shown = hud.model.update(frames.shown(), tick, into, &content.0);
    let run = run.map(|state| *state.get());
    hud.shown = shown.or_else(|| {
        frames
            .walk()
            .filter(|_| walk_shows(run))
            .map(|vitals| walk_frames(vitals, tick))
    });
}

#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
#[allow(clippy::type_complexity, reason = "a system's queries")]
pub(crate) fn draw_hud(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    mut hud: ResMut<Hud>,
    mut columns: Query<(Entity, &HudColumn, &mut Visibility), Without<UnitFrameNode>>,
    mut nodes: Query<&mut UnitFrameNode>,
    mut bars: Query<&mut Bar>,
    mut texts: Query<(&mut Text, &mut TextColor)>,
    mut visibility: Query<&mut Visibility, (Without<HudColumn>, Without<UnitFrameNode>)>,
    mut sweeps: Query<&mut Node, With<AuraSweep>>,
    mut tips: Query<&mut Tooltip, With<AuraIcon>>,
) {
    let hud = hud.as_mut();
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
                    let parts = spawn_frame(&mut commands, &fonts, column, frame, shown.walk);
                    hud.parts.insert(frame.unit, parts);
                }
            }
        }
        hud.layout = layout;
    }
    let Some(shown) = &hud.shown else {
        return;
    };
    let lines_of = &mut hud.aura_lines;
    let mut tip = |aura: &AuraFrame| {
        let lines = lines_of
            .entry(aura.aura.clone())
            .or_insert_with(|| aura_lines(&content.0, &aura.aura));
        aura_tip(aura, lines)
    };
    for frame in shown.all() {
        let Some(parts) = hud.parts.get_mut(&frame.unit) else {
            continue;
        };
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
        say(parts.name, name_line(frame), Some(name_colour(frame)));
        say(parts.hp_text, hp_text(frame), None);
        let cast_name = frame
            .cast
            .as_ref()
            .map_or_else(String::new, |cast| cast.name.clone());
        say(parts.cast_text, cast_name, None);

        let mut move_bar = |entity: Entity, to: f32, snap: bool| {
            if let Ok(mut bar) = bars.get_mut(entity)
                && bar.target() != to
            {
                if snap {
                    bar.snap(to);
                } else {
                    bar.set(to);
                }
            }
        };
        move_bar(parts.hp, fraction(frame.hp as f32, frame.hp_max), false);
        if let Some(resource) = parts.resource {
            move_bar(
                resource,
                fraction(frame.resource_now as f32, frame.resource_max),
                false,
            );
        }
        // XP jumps after a fight: the tween shows it fill.
        if let Some(xp) = parts.xp {
            move_bar(xp, frame.xp.unwrap_or(0.0), false);
            if let Ok(mut shown) = visibility.get_mut(xp) {
                shown.set_if_neq(if frame.xp.is_some() {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
        }
        // The cast moves on its own clock already, so a tween would only lag it.
        move_bar(
            parts.cast,
            frame.cast.as_ref().map_or(0.0, |cast| cast.fraction),
            true,
        );
        if let Ok(mut slot) = visibility.get_mut(parts.cast_slot) {
            slot.set_if_neq(if frame.cast.is_some() {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }

        let key: Vec<(String, u8)> = frame
            .auras
            .iter()
            .map(|aura| (aura.aura.clone(), aura.stacks))
            .collect();
        if key != parts.aura_key {
            commands.entity(parts.auras).despawn_related::<Children>();
            parts.icons = frame
                .auras
                .iter()
                .map(|aura| {
                    let lines = tip(aura);
                    spawn_aura(&mut commands, &fonts, parts.auras, frame.unit, aura, lines)
                })
                .collect();
            parts.aura_key = key;
        } else {
            for ((icon, sweep), aura) in parts.icons.iter().zip(&frame.auras) {
                let height = percent(sweep_percent(aura));
                if let Ok(mut node) = sweeps.get_mut(*sweep)
                    && node.height != height
                {
                    node.height = height;
                }
                let lines = tip(aura);
                if let Ok(mut on) = tips.get_mut(*icon)
                    && on.0 != lines
                {
                    on.0 = lines;
                }
            }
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
            auras += drawn.all().map(|frame| frame.auras.len()).sum::<usize>();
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
}
