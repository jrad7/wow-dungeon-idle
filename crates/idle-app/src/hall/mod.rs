//! The Guild Hall (spec 10 §3.7, spec 07 §3.8, spec 08 §3.9): the roster as a list with portraits, the
//! party's five slot plates under the stage its models stand on, and the Dungeons window, after the
//! client's group finder (`[PRES-121]`): the picked dungeon's art, the dungeon list with its locks and
//! best results, a divider, the run modifier's cancel box and icons, and Start. A click on a roster
//! row puts the hero in the party or takes them out, and selects them. Dismiss asks first. The guild's
//! name, gold and rename are the hub's header (`hub.rs`).
//!
//! Everything shown comes from the snapshot (`[PRES-050]`): a locked dungeon or modifier is listed,
//! its button disabled and its reason under it, in the sim's words (`ProgressView`), never hidden.
//!
//! `[PRES-120]` A pick shows the same frame and respawns nothing: [`sync_picks`] puts the picks on the
//! entities already there. The screen is rebuilt only when the snapshot is ([`Session::view_builds`]),
//! or after a modal's answer.
//!
//! Recruits waiting in the queue never block Start (issue #65, spec 07 `[GUILD-054]`): a note under it
//! says how many wait, with a button to the Recruits tab, where they are answered (`candidates.rs`).

pub mod model;
pub mod stage;

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use idle_content::id::kind;
use idle_render::IconRef;
use idle_sim::Command;
use idle_sim::snapshot::{ClearView, DungeonStatusView, HeroView, Snapshot};
use idle_sim::state::{HeroId, TICKS_PER_SEC};

use crate::choice_ui::name_of;
use crate::hub::{HubBody, HubTab};
use crate::missions::{READY_BUSY_LINE, busy_line};
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::ui::{
    Disabled, GoldEdge, KeepScroll, ModalSpec, NativeSkin, Part, Portrait, PortraitSource,
    PortraitTint, ScrollKey, SeeThrough, Skin, TipLine, TipTone, Tooltip, UiButton, UiEvent,
    UiFonts, big_button, button, cancel_box, cancel_box_sized, check_box, divider, empty_portrait,
    gold_dot, gold_edge, icon_button, modal, portrait, round_rim, rounded_row_frame, scroll_body,
    selectable_row_frame, slot_frame, theme, window,
};
use model::{
    Difficulty, PARTY_SLOTS, PLACES, Picks, Tone, blocked_line, clear_line, difficulty,
    dungeon_art, level_range, lock_line, modifier_tip, party_level, plate, race_portrait,
    role_icon, spec_icon, start_problem, trait_lines,
};

/// What a button in the hall does.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum HallButton {
    Dungeon(String),
    /// `None` is no modifier.
    Modifier(Option<String>),
    /// A roster row: into the party or out of it. A row has no other state (issue #23, D2 (a)): a full
    /// role takes no one more, and the click moves nothing.
    Hero(HeroId),
    /// A party slot plate: takes its hero out of the party.
    Slot(usize),
    /// The cancel icon at the far right of a dismissable hero's roster row (issue #23).
    Dismiss(HeroId),
    /// The Recruits tab, while recruits wait.
    Candidates,
    Start,
}

/// The hall's root, rebuilt as a whole.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct HallRoot;

/// Where the party's places stand, in a star: a hole in the hub window the world shows through
/// (`[PRES-122]`, `stage.rs`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartyStage;

/// A place's container on the stage, by place (`model::PLACES` order): its frame over its plate,
/// placed on the star by `stage::place_star`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct StarPlace(pub usize);

/// A container's frame, whose open middle the place's model stands in (`stage::stand_party`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct StarOpening(pub usize);

/// A party place's name plate's parts, so a pick updates them in place.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotPlate {
    pub slot: usize,
    pub name: Entity,
    /// The spec's icon before the name (issue #23), hidden for a random.
    pub icon: Entity,
    /// The place's [`EmptyBacking`], shown while the place is empty.
    pub backing: Entity,
}

/// An empty party place's translucent backing in the frame's open middle, its role's icon on it
/// (issue #23, D4 (ii)), so the rim does not frame nothing. Hidden while a hero stands there: the
/// models draw under the UI, so it would cover them.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmptyBacking(pub usize);

/// A text of the Dungeons window that follows the picks (`[PRES-121]`).
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum DungeonText {
    /// The picked dungeon's name, on the banner.
    Title,
    /// "Levels 13-18", on the banner.
    Levels,
    /// A list row's level range, coloured against the party's level.
    Range(String),
}

/// The banner's picture: the picked dungeon's art, cropped to the banner's shape.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DungeonBanner;

/// A picture cut to its node's shape, never stretched: the dungeon banner ([`crop_to_fill`]).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CropToFill;

/// A dungeon row's radio check: it mirrors the pick and is not pressed itself (the row is).
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct DungeonTick(pub String);

/// A roster row's gold edge: shown while the hero is in the party (issue #21, D1). It is not pressed
/// itself (the row is).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartyEdge(pub HeroId);

/// A roster row's hover as built, without the line [`sync_picks`] adds while the hero's role is full
/// (issue #21 round 2, D9 (a)).
#[derive(Component, Clone, Debug, PartialEq)]
pub struct RosterTip {
    pub hero: HeroId,
    pub base: Vec<TipLine>,
}

/// A roster row whose hero is away on a mission: dimmed and not pressable (`[PRES-135]`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusyRow(pub HeroId);

/// A roster row's "Busy" tag, in every list built by [`hero_row`] (`[PRES-135]`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusyTag;

/// The gold dot on a roster row's spec icon: a talent waits to be picked (issue #21, D5 (b)).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TalentDot;

/// Why Start cannot be pressed, under it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct StartProblem;

/// The picks, kept between visits to the hall and forgotten with the game.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct HallPicks(pub Picks);

/// What a confirm modal asks.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ask {
    Dismiss(HeroId),
}

#[derive(Resource, Debug, Default)]
struct HallState {
    asked: Option<(Entity, Ask)>,
    /// The snapshot the screen was built from.
    built_from: Option<u64>,
    stale: bool,
    /// The picks are on the screen built last.
    synced: bool,
    /// The game minute of the last sync: a busy hero's "N min left" follows it (`[PRES-135]`).
    minute: Option<u64>,
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<HallPicks>()
        .init_resource::<HallState>()
        .add_systems(OnEnter(AppState::Hub), open_hall)
        .add_systems(OnExit(AppState::Hub), close_hall)
        // A new game starts with no picks.
        .add_systems(OnEnter(AppState::HeroCreation), forget_picks)
        .add_systems(
            Update,
            (
                read_hall,
                build_hall,
                sync_picks,
                crop_to_fill,
                stage::place_star,
                stage::stand_party,
            )
                .chain()
                .run_if(in_state(AppState::Hub)),
        );
    stage::plugin(app);
}

fn forget_picks(mut picks: ResMut<HallPicks>) {
    picks.0 = Picks::default();
}

fn open_hall(mut state: ResMut<HallState>) {
    *state = HallState {
        stale: true,
        ..HallState::default()
    };
}

fn close_hall(mut focus: ResMut<InputFocus>) {
    focus.0 = None;
}

/// Presses move the picks or ask the sim; a modal's yes sends what it asked. A pick only moves the
/// picks: [`sync_picks`] shows it, and nothing is rebuilt (`[PRES-120]`).
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn read_hall(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    mut events: MessageReader<UiEvent>,
    buttons: Query<&HallButton, Without<Disabled>>,
    mut session: ResMut<Session>,
    mut picks: ResMut<HallPicks>,
    mut state: ResMut<HallState>,
    mut intents: MessageWriter<Intent>,
    mut tab: ResMut<HubTab>,
) {
    for event in events.read() {
        match *event {
            UiEvent::Pressed(entity) => {
                let Ok(pressed) = buttons.get(entity) else {
                    continue;
                };
                match pressed {
                    HallButton::Dungeon(id) => picks.0.dungeon = Some(id.clone()),
                    HallButton::Modifier(id) => picks.0.modifier.clone_from(id),
                    // In or out (a full role takes no one more, D9 (a)).
                    HallButton::Hero(hero) => {
                        if let Some(view) = session.view().roster.iter().find(|h| h.id == *hero) {
                            picks.0.toggle(&content.0, view);
                        }
                    }
                    HallButton::Slot(slot) => {
                        if let Some(hero) = picks.0.party.get(*slot).copied().flatten() {
                            picks.0.take_out(hero);
                        }
                    }
                    HallButton::Dismiss(hero) => {
                        let view = session.view();
                        let shown = view.roster.iter().find(|h| h.id == *hero);
                        let name = shown.map_or_else(|| "this hero".to_owned(), |h| h.name.clone());
                        // D3 of issue #33: bound items cannot go anywhere, so they are destroyed.
                        let items = shown.map_or(0, |h| h.equipment.len())
                            + view
                                .inventory
                                .items
                                .iter()
                                .filter(|i| i.holder == Some(*hero))
                                .count();
                        let gone = match items {
                            0 => "They leave the guild for good.".to_owned(),
                            1 => "They leave the guild for good. Their 1 item is destroyed."
                                .to_owned(),
                            n => format!(
                                "They leave the guild for good. Their {n} items are destroyed."
                            ),
                        };
                        let id = ask(
                            &mut commands,
                            &fonts,
                            ModalSpec {
                                title: format!("Dismiss {name}?"),
                                body: gone,
                                confirm: "Dismiss".to_owned(),
                                cancel: Some("Keep".to_owned()),
                            },
                        );
                        state.asked = Some((id, Ask::Dismiss(*hero)));
                    }
                    HallButton::Candidates => *tab = HubTab::Candidates,
                    HallButton::Start => {
                        if let Some(command) = picks.0.command() {
                            intents.write(Intent::Issue(command));
                        }
                    }
                }
            }
            UiEvent::Answered { modal, confirmed } => {
                let Some((asked, what)) = state.asked.take() else {
                    continue;
                };
                if asked != modal {
                    state.asked = Some((asked, what));
                    continue;
                }
                if confirmed {
                    intents.write(Intent::Issue(match what {
                        Ask::Dismiss(hero) => Command::DismissHero { hero },
                    }));
                }
                state.stale = true;
            }
            UiEvent::TabChosen { .. } | UiEvent::Closed(_) | UiEvent::Edited(_) => {}
        }
    }
}

fn ask(commands: &mut Commands, fonts: &UiFonts, spec: ModalSpec) -> Entity {
    commands
        .spawn((DespawnOnExit(AppState::Hub), modal(fonts, spec)))
        .id()
}

/// The hall, built anew when the snapshot has moved (or a modal was answered), the focus kept on the
/// same button. A pick alone never comes here (`[PRES-120]`).
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn build_hall(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    mut session: ResMut<Session>,
    mut picks: ResMut<HallPicks>,
    mut state: ResMut<HallState>,
    mut focus: ResMut<InputFocus>,
    roots: Query<Entity, With<HallRoot>>,
    buttons: Query<&HallButton>,
    nodes: Query<(), With<Node>>,
    tab: Res<HubTab>,
    bodies: Query<Entity, With<HubBody>>,
) {
    // Another tab's screen has the body.
    if *tab != HubTab::Hall {
        for root in &roots {
            commands.entity(root).despawn();
        }
        if state.built_from.is_some() {
            state.built_from = None;
        }
        return;
    }
    let Some(body) = bodies.iter().next() else {
        return;
    };
    // Refreshed if something changed; cloned only when the hall is rebuilt.
    session.view();
    let builds = session.view_builds();
    if !state.stale && state.built_from == Some(builds) {
        return;
    }
    // A modal open over the hall keeps what it was opened over.
    if state.asked.is_some() && state.built_from.is_some() {
        return;
    }
    let snapshot = session.view().clone();
    let rebuilt = state.built_from.is_some();
    state.stale = false;
    state.synced = false;
    state.built_from = Some(builds);
    picks.0.settle(&content.0, &snapshot);
    let kept = focus.0.and_then(|at| buttons.get(at).ok().cloned());
    // A rebuild leaves the focus on something on screen not the hall's (the hub's header) alone.
    let elsewhere = rebuilt && kept.is_none() && focus.0.is_some_and(|at| nodes.contains(at));
    for root in &roots {
        commands.entity(root).despawn();
    }
    let built = spawn_hall(&mut commands, body, &fonts, &content.0, &snapshot);
    if elsewhere {
        return;
    }
    focus.0 = kept
        .and_then(|k| built.iter().find(|(b, _)| *b == k).map(|(_, e)| *e))
        .or_else(|| {
            built
                .iter()
                .find(|(b, _)| *b == HallButton::Start)
                .map(|(_, e)| *e)
        });
}

/// `UiButton.selected` set to `want`, touched only when it moves.
fn select(button: &mut Mut<UiButton>, want: bool) {
    if button.selected != want {
        button.selected = want;
    }
}

/// `Disabled` on or off, by command only when it moves.
fn able(commands: &mut Commands, entity: Entity, disabled: bool, enabled: bool) {
    if disabled == enabled {
        if enabled {
            commands.entity(entity).remove::<Disabled>();
        } else {
            commands.entity(entity).insert(Disabled);
        }
    }
}

/// A portrait shown from `source`: a new picture starts as the dark slot, so a hero's face never stays
/// on a plate another hero (or a random) has taken.
fn show_portrait(portrait: &mut Mut<Portrait>, node: &mut Mut<ImageNode>, source: PortraitSource) {
    if portrait.source != source {
        portrait.set_source(source);
        **node = ImageNode::solid_color(theme::SLOT);
    }
}

/// `[PRES-120]` The picks onto the hall's entities, the frame they move: check boxes and rows picked
/// or not, each slot plate's hero, the dungeon and modifier picked, Start and its problem. Nothing is
/// spawned; what has not moved is not touched.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
#[allow(clippy::type_complexity, reason = "a system's queries")]
fn sync_picks(
    mut commands: Commands,
    content: Res<Content>,
    mut session: ResMut<Session>,
    picks: Res<HallPicks>,
    mut state: ResMut<HallState>,
    mut buttons: Query<(Entity, &HallButton, &mut UiButton, Has<Disabled>), Without<SlotPlate>>,
    mut tips: Query<
        (Option<&SlotPlate>, Option<&RosterTip>, &mut Tooltip),
        Or<(With<SlotPlate>, With<RosterTip>)>,
    >,
    mut portraits: Query<(&mut Portrait, &mut ImageNode, &mut Visibility)>,
    mut texts: Query<(
        &mut Text,
        &mut TextColor,
        Option<&DungeonText>,
        Has<StartProblem>,
    )>,
    mut seen: Query<&mut Visibility, (With<StartProblem>, Without<Portrait>)>,
    lines: Query<Entity, Or<(With<DungeonText>, With<StartProblem>)>>,
    mut ticks: Query<(&DungeonTick, &mut UiButton), Without<HallButton>>,
    mut edges: Query<(&PartyEdge, &mut GoldEdge)>,
    banners: Query<Entity, With<DungeonBanner>>,
    mut backings: Query<
        &mut Visibility,
        (With<EmptyBacking>, Without<Portrait>, Without<StartProblem>),
    >,
) {
    let now = session.now().0;
    let minute = now / (60 * TICKS_PER_SEC);
    if state.synced && !picks.is_changed() && state.minute == Some(minute) {
        return;
    }
    if state.built_from.is_none() {
        return;
    }
    state.synced = true;
    state.minute = Some(minute);
    let db = &content.0;
    let snapshot = session.view();
    let picks = &picks.0;
    let problem = start_problem(snapshot, picks);

    for (entity, meaning, mut button, disabled) in &mut buttons {
        match meaning {
            HallButton::Dungeon(id) => {
                select(&mut button, picks.dungeon.as_deref() == Some(id.as_str()));
            }
            HallButton::Modifier(id) => select(&mut button, picks.modifier == *id),
            HallButton::Start => able(&mut commands, entity, disabled, problem.is_none()),
            HallButton::Hero(_)
            | HallButton::Slot(_)
            | HallButton::Dismiss(_)
            | HallButton::Candidates => {}
        }
    }

    for (parts, row, mut tip) in &mut tips {
        // A roster row's hover says when the hero is away on a mission (`[PRES-135]`), or when
        // their role is full (D9 (a)).
        if let Some(row) = row {
            let hero = snapshot.roster.iter().find(|h| h.id == row.hero);
            let busy = hero.and_then(|hero| busy_line(snapshot, hero, now));
            let blocked = hero.and_then(|hero| picks.blocked(db, hero));
            let mut want = row.base.clone();
            if let Some(busy) = busy {
                // A ready mission's line (issue #62) names no time, so it has no "(game time)".
                let ready = busy == READY_BUSY_LINE;
                let line = if ready {
                    busy
                } else {
                    format!("{busy} (game time)")
                };
                want.push(TipLine::new(line, TipTone::Bad));
                want.push(TipLine::new(
                    if ready {
                        "Cannot join a run until it is collected"
                    } else {
                        "Cannot join a run until they are back"
                    },
                    TipTone::Dim,
                ));
            } else if let Some(role) = blocked {
                want.push(TipLine::new(blocked_line(role), TipTone::Bad));
            }
            if tip.0 != want {
                tip.0 = want;
            }
            continue;
        }
        let Some(parts) = parts else {
            continue;
        };
        let shown = plate(db, snapshot, picks, parts.slot);
        if let Ok(mut visible) = backings.get_mut(parts.backing) {
            visible.set_if_neq(if shown.hero.is_none() {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
        let colour = shown.rarity.map_or(theme::TEXT_DIM, theme::rarity_colour);
        if let Ok((mut text, mut tint, _, _)) = texts.get_mut(parts.name) {
            if text.0 != shown.name {
                text.0.clone_from(&shown.name);
            }
            tint.set_if_neq(TextColor(colour));
        }
        if let Ok((mut picture, mut node, mut visible)) = portraits.get_mut(parts.icon) {
            match &shown.icon {
                Some(icon) => {
                    show_portrait(&mut picture, &mut node, PortraitSource::Icon(icon.clone()));
                    visible.set_if_neq(Visibility::Inherited);
                }
                None => {
                    visible.set_if_neq(Visibility::Hidden);
                }
            }
        }
        // The spec's line is in the hover now, between the name and what a click does (issue #23).
        let mut want = vec![TipLine::new(shown.name.clone(), TipTone::Title(colour))];
        if shown.hero.is_some() {
            want.push(TipLine::new(shown.line.clone(), TipTone::Body));
        }
        want.push(TipLine::new(shown.hover.clone(), TipTone::Dim));
        let want = Tooltip(want);
        if *tip != want {
            *tip = want;
        }
    }

    // The mirrors: a roster row's gold edge shows party membership; a dungeon row's radio check
    // shows the pick.
    for (tick, mut button) in &mut ticks {
        select(
            &mut button,
            picks.dungeon.as_deref() == Some(tick.0.as_str()),
        );
    }
    for (edge, mut gold) in &mut edges {
        gold.set_if_neq(GoldEdge(picks.in_party(edge.0)));
    }

    // The Dungeons window: the banner of the one picked, and each range coloured against the party's
    // level.
    let picked = picks
        .dungeon
        .as_deref()
        .and_then(|d| snapshot.progress.dungeons.iter().find(|v| v.dungeon == d));
    let art = picked.and_then(|d| dungeon_art(db, d));
    for entity in &banners {
        if let Ok((mut picture, mut node, mut visible)) = portraits.get_mut(entity) {
            match &art {
                Some(art) => {
                    show_portrait(&mut picture, &mut node, PortraitSource::Art(art.clone()));
                    visible.set_if_neq(Visibility::Inherited);
                }
                None => {
                    visible.set_if_neq(Visibility::Hidden);
                }
            }
        }
    }
    let level = party_level(snapshot, picks);
    for entity in &lines {
        let Ok((mut text, mut tint, part, is_problem)) = texts.get_mut(entity) else {
            continue;
        };
        let want = match (part, picked) {
            (Some(DungeonText::Title), Some(d)) => d.name.clone(),
            (Some(DungeonText::Title), None) => "No dungeon picked".to_owned(),
            (Some(DungeonText::Levels), Some(d)) => format!("Levels {}", level_range(d)),
            (Some(DungeonText::Levels), None) => String::new(),
            (Some(DungeonText::Range(id)), _) => {
                if let Some(d) = snapshot.progress.dungeons.iter().find(|d| d.dungeon == *id) {
                    let colour = if d.unlocked() {
                        quest_colour(difficulty(level, d.level_range))
                    } else {
                        theme::TEXT_DISABLED
                    };
                    tint.set_if_neq(TextColor(colour));
                }
                continue;
            }
            (None, _) if is_problem => problem.clone().unwrap_or_default(),
            (None, _) => continue,
        };
        if text.0 != want {
            text.0 = want;
        }
        if is_problem && let Ok(mut visible) = seen.get_mut(entity) {
            visible.set_if_neq(if problem.is_some() {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
}

fn small(fonts: &UiFonts, text: impl Into<String>, colour: Color) -> impl Bundle {
    theme::text(fonts, text, theme::FONT_SMALL, colour)
}

/// A column of the hall: a window with `title` on its banner, `share` percent of the width or else
/// the room left; its window, whose children go under the banner.
fn column(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    title: &str,
    share: Option<f32>,
) -> Entity {
    let holder = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: share.map_or(Val::Auto, percent),
                flex_grow: if share.is_some() { 0.0 } else { 1.0 },
                flex_shrink: if share.is_some() { 0.0 } else { 1.0 },
                min_width: px(0),
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();
    commands
        .spawn((ChildOf(holder), window(fonts, title, None)))
        .id()
}

/// What [`spawn_hall`] made, to put the focus back on.
type Built = Vec<(HallButton, Entity)>;

/// A button of the hall; [`sync_picks`] picks it out and greys it as the picks say. `enabled` is
/// what the snapshot says.
fn hall_button(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    label: impl Into<String>,
    pressed: HallButton,
    enabled: bool,
    built: &mut Built,
) -> Entity {
    let mut entity = commands.spawn((ChildOf(parent), button(fonts, label), pressed.clone()));
    if !enabled {
        entity.insert(Disabled);
    }
    let id = entity.id();
    built.push((pressed, id));
    id
}

/// "Level 14 Rare Orc Protection Warrior": rarity in words as well as colour (`[PRES-061]`).
pub fn hero_line(db: &idle_content::ContentDb, hero: &HeroView) -> String {
    let race = name_of::<kind::Race>(db, &hero.race, |d| d.name.clone());
    let class = name_of::<kind::Class>(db, &hero.class, |d| d.name.clone());
    let spec = name_of::<kind::Spec>(db, &hero.spec, |d| d.name.clone());
    format!(
        "Level {} {} {race} {spec} {class}",
        hero.level,
        theme::rarity_label(hero.rarity)
    )
}

/// A hall roster row: [`hero_row`], then a gold edge, hidden here, that marks a hero in the party
/// ([`sync_picks`] shows it), and the dismiss icon.
fn roster_row(
    commands: &mut Commands,
    list: Entity,
    fonts: &UiFonts,
    db: &idle_content::ContentDb,
    hero: &HeroView,
    built: &mut Built,
) {
    let colour = theme::rarity_colour(hero.rarity);
    let (row, tip) = hero_row(commands, list, fonts, db, hero);
    let meaning = HallButton::Hero(hero.id);
    commands.entity(row).insert((
        meaning.clone(),
        RosterTip {
            hero: hero.id,
            base: tip,
        },
    ));
    built.push((meaning, row));
    // Away on a mission: a click does nothing and there is no dismiss icon; the hover says where
    // and for how long (`[PRES-135]`, `[GUILD-041]`). `hero_row` dims it and tags it "Busy".
    if hero.busy.is_some() {
        commands.entity(row).insert((Disabled, BusyRow(hero.id)));
    }
    commands.spawn((ChildOf(row), gold_edge(), PartyEdge(hero.id)));
    // Dismiss, as a small cancel icon at the row's far right (issue #23, `[PRES-120]`). The X is a
    // button over the row, so a press on it stops there and never toggles the hero.
    if hero.dismissable && hero.busy.is_none() {
        let meaning = HallButton::Dismiss(hero.id);
        let cancel = commands
            .spawn((
                ChildOf(row),
                cancel_box_sized(fonts, "Dismiss", theme::ROW_CANCEL),
                meaning.clone(),
                Tooltip(vec![
                    TipLine::new(format!("Dismiss {}", hero.name), TipTone::Title(colour)),
                    TipLine::new("They leave the guild for good", TipTone::Body),
                ]),
            ))
            .id();
        built.push((meaning, cancel));
    }
}

/// A roster row's look (issue #21), shared by the Guild Hall and the Heroes tab (issue #26): a
/// [`selectable_row_frame`] holding the face, the class crest and the spec icon, one size, each in the
/// action button's slot frame, then the name in its rarity's colour, the only text. A gold dot sits on
/// the spec icon while a talent waits; the hero's line, traits and the waiting talent show on hover.
/// The row lies on solid black, as the party plates (issue #21 round 4). Returns the row and its
/// tooltip; the screen adds the row's meaning and anything else it holds.
pub(crate) fn hero_row(
    commands: &mut Commands,
    list: Entity,
    fonts: &UiFonts,
    db: &idle_content::ContentDb,
    hero: &HeroView,
) -> (Entity, Vec<TipLine>) {
    let colour = theme::rarity_colour(hero.rarity);
    // Away on a mission, in every roster list: the name dimmed and a "Busy" tag (`[PRES-135]`).
    let busy = hero.busy.is_some();
    let name_colour = if busy { theme::TEXT_DISABLED } else { colour };
    let mut tip = vec![
        TipLine::new(hero.name.clone(), TipTone::Title(colour)),
        TipLine::new(hero_line(db, hero), TipTone::Body),
    ];
    let traits = trait_lines(db, hero);
    if !traits.is_empty() {
        tip.push(TipLine::new("Traits", TipTone::Dim));
        tip.extend(traits.into_iter().map(|t| TipLine::new(t, TipTone::Good)));
    }
    let pending = !hero.pending_talent_tiers.is_empty();
    if pending {
        tip.push(TipLine::new("A talent to pick", TipTone::Money));
    }
    let row = commands
        .spawn((
            ChildOf(list),
            selectable_row_frame(theme::ROSTER_ROW),
            Tooltip(tip.clone()),
        ))
        .id();
    // Under everything on the row, its highlight and gold edge included: solid black, as the party
    // plates (issue #21 round 4).
    commands.spawn((
        ChildOf(row),
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            right: px(0),
            top: px(0),
            bottom: px(0),
            ..default()
        },
        BackgroundColor(theme::PLATE_FILL),
        ZIndex(-1),
        Pickable::IGNORE,
    ));
    let crest = PortraitSource::Class {
        class: hero.class.clone(),
        race: hero.race.clone(),
    };
    let face = race_portrait(db, hero).map_or_else(|| crest.clone(), PortraitSource::Art);
    commands.spawn((ChildOf(row), slot_frame(face, theme::ROSTER_ICON)));
    commands.spawn((ChildOf(row), slot_frame(crest, theme::ROSTER_ICON)));
    let spec = match spec_icon(db, hero) {
        Some(icon) => commands
            .spawn((
                ChildOf(row),
                slot_frame(PortraitSource::Icon(icon), theme::ROSTER_ICON),
            ))
            .id(),
        None => {
            // An empty slot: the frame with nothing asked for in it.
            let at = commands
                .spawn((
                    ChildOf(row),
                    Node {
                        width: px(theme::ROSTER_ICON),
                        height: px(theme::ROSTER_ICON),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .id();
            commands.spawn((
                ChildOf(at),
                empty_portrait(theme::ROSTER_ICON),
                Pickable::IGNORE,
            ));
            at
        }
    };
    if pending {
        commands.spawn((ChildOf(spec), TalentDot, gold_dot(2)));
    }
    let words = commands
        .spawn((
            ChildOf(row),
            Node {
                flex_grow: 1.0,
                min_width: px(0),
                overflow: Overflow::clip(),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        ChildOf(words),
        theme::text(fonts, hero.name.clone(), theme::FONT_BODY, name_colour),
        TextLayout::new_with_no_wrap(),
        Pickable::IGNORE,
    ));
    if busy {
        commands.spawn((
            ChildOf(row),
            BusyTag,
            theme::text(fonts, "Busy", theme::FONT_SMALL, theme::TEXT_DIM),
            TextLayout::new_with_no_wrap(),
            Pickable::IGNORE,
        ));
    }
    (row, tip)
}

/// A party place's container (issue #21, round 2): a rounded rim with an open middle (issue #23,
/// D1 (a)), where the place's model stands and an empty place shows its role's icon on a translucent
/// [`EmptyBacking`], over a rounded
/// name plate: the spec's icon and the name in its rarity's colour, on solid black (issue #21 round
/// 3); the spec's line is in its tooltip (issue #23). `stage::place_star` sizes and places it on the
/// star; [`sync_picks`] fills it.
fn star_place(
    commands: &mut Commands,
    stage: Entity,
    fonts: &UiFonts,
    slot: usize,
    built: &mut Built,
) {
    let fill = || Node {
        position_type: PositionType::Absolute,
        left: px(0),
        right: px(0),
        top: px(0),
        bottom: px(0),
        ..default()
    };
    let container = commands
        .spawn((
            ChildOf(stage),
            StarPlace(slot),
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    // The frame: its rim only, so the model behind shows through the middle (the stage is the
    // window's hole). The client's tooltip edge stays sharp at any size, as the slot art did not
    // (issue #23).
    let opening = commands
        .spawn((
            ChildOf(container),
            StarOpening(slot),
            Node {
                width: percent(100),
                flex_shrink: 0.0,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    // Under the rim: the empty place's backing, its role's icon faded on it (issue #23).
    let backing = commands
        .spawn((
            ChildOf(opening),
            EmptyBacking(slot),
            Node {
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border_radius: BorderRadius::all(px(theme::ROUND_RADIUS)),
                ..fill()
            },
            BackgroundColor(theme::EMPTY_PLACE_FILL),
            Pickable::IGNORE,
        ))
        .id();
    let role = PLACES.get(slot).map_or("", |r| role_icon(*r));
    // The icon takes a share of the opening's width, not fixed pixels: the star sizes the places.
    commands
        .spawn((
            ChildOf(backing),
            portrait(PortraitSource::Icon(IconRef(role.to_owned())), 0.0),
            PortraitTint(theme::EMPTY_ROLE_TINT),
            Pickable::IGNORE,
        ))
        .insert(Node {
            width: percent(theme::EMPTY_ROLE_SHARE * 100.0),
            aspect_ratio: Some(1.0),
            flex_shrink: 0.0,
            ..default()
        });
    commands.spawn((ChildOf(opening), round_rim()));

    let meaning = HallButton::Slot(slot);
    let at = commands
        .spawn((
            ChildOf(container),
            rounded_row_frame(theme::PLATE_MIN_HEIGHT),
            meaning.clone(),
            Tooltip(Vec::new()),
        ))
        .id();
    built.push((meaning, at));
    // The plate takes the container's height under the frame, whatever its text.
    let round = BorderRadius::all(px(theme::ROUND_RADIUS));
    commands.entity(at).insert(Node {
        flex_grow: 1.0,
        min_height: px(0),
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        padding: UiRect::axes(px(theme::SPACE_XS), px(0)),
        overflow: Overflow::clip(),
        border_radius: round,
        ..default()
    });
    // Under everything on the plate, its highlight included: solid black (issue #21 round 3),
    // rounded as the plate (issue #23).
    commands.spawn((
        ChildOf(at),
        Node {
            border_radius: round,
            ..fill()
        },
        BackgroundColor(theme::PLATE_FILL),
        ZIndex(-1),
        Pickable::IGNORE,
    ));
    commands.spawn((ChildOf(at), round_rim()));
    // One row: the spec's icon, then the name (issue #23).
    let words = commands
        .spawn((
            ChildOf(at),
            Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(theme::SPACE_XS),
                max_width: percent(100),
                overflow: Overflow::clip(),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let icon = commands
        .spawn((
            ChildOf(words),
            empty_portrait(theme::PLATE_ICON),
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .id();
    let name = commands
        .spawn((
            ChildOf(words),
            small(fonts, "Random", theme::TEXT_DIM),
            TextLayout::new_with_no_wrap(),
            theme::text_shadow(),
            Pickable::IGNORE,
        ))
        .id();
    commands.entity(at).insert(SlotPlate {
        slot,
        name,
        icon,
        backing,
    });
}

#[allow(clippy::too_many_lines, reason = "one screen, left to right")]
fn spawn_hall(
    commands: &mut Commands,
    body: Entity,
    fonts: &UiFonts,
    db: &idle_content::ContentDb,
    snapshot: &Snapshot,
) -> Built {
    let mut built = Built::new();
    let Some(guild) = snapshot.guild.as_ref() else {
        return built;
    };
    let root = commands
        .spawn((
            HallRoot,
            ChildOf(body),
            DespawnOnExit(AppState::Hub),
            TabGroup::default(),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                column_gap: px(theme::SPACE_L),
                ..default()
            },
        ))
        .id();

    // The roster: its size on the banner (`[PRES-119]`), a row per hero, each dismissable one with
    // its cancel icon (issue #23).
    let roster = column(
        commands,
        root,
        fonts,
        &format!("Roster {}/{}", snapshot.roster.len(), guild.roster_cap),
        Some(theme::HALL_ROSTER_SHARE),
    );
    let rows = commands
        .spawn((
            ChildOf(roster),
            scroll_body(),
            KeepScroll(ScrollKey::one("hall.roster")),
        ))
        .id();
    for hero in &snapshot.roster {
        roster_row(commands, rows, fonts, db, hero, &mut built);
    }

    // The party: a stage filling the window, its five places in a star (issue #21, round 2), each
    // model standing in its place's frame. The window's fill (and the hub window's) goes around the
    // stage, so the world shows through it (`[PRES-122]`); the frames and plates draw over the hole.
    let party = column(commands, root, fonts, "Party", None);
    let stage = commands
        .spawn((
            ChildOf(party),
            PartyStage,
            SeeThrough,
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    for slot in 0..PARTY_SLOTS {
        star_place(commands, stage, fonts, slot, &mut built);
    }
    spawn_dungeons(commands, root, fonts, snapshot, &mut built);
    built
}

/// Text over the banner's picture, legible on any part of it.
fn banner_text(fonts: &UiFonts, part: DungeonText, size: f32, colour: Color) -> impl Bundle {
    (
        part,
        theme::text(fonts, String::new(), size, colour),
        theme::text_shadow(),
        Pickable::IGNORE,
    )
}

/// `[PRES-121]` The Dungeons window, as the client's group finder: the picked dungeon's art as a
/// banner with its name and levels, every dungeon in a list (open or not, its range against the
/// party's level, its best clear, a shut one's reasons), a divider, the run modifiers (a red cancel
/// box for none, then their icons), and Start with why it is refused. [`sync_picks`] fills what follows the picks.
#[allow(clippy::too_many_lines, reason = "one window, top to bottom")]
fn spawn_dungeons(
    commands: &mut Commands,
    root: Entity,
    fonts: &UiFonts,
    snapshot: &Snapshot,
    built: &mut Built,
) {
    let holder = commands
        .spawn((
            ChildOf(root),
            Node {
                width: percent(theme::HALL_DUNGEONS_SHARE),
                flex_shrink: 0.0,
                min_width: px(0),
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();
    let frame = commands
        .spawn((ChildOf(holder), window(fonts, "Dungeons", None)))
        .id();

    // The banner: the art under the name and levels; the panel's colour where there is no art.
    let banner = commands
        .spawn((
            ChildOf(frame),
            Node {
                height: px(theme::DUNGEON_BANNER),
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                overflow: Overflow::clip(),
                border: UiRect::all(px(theme::BORDER_WIDTH)),
                ..default()
            },
            BackgroundColor(theme::PANEL),
            BorderColor::all(theme::BORDER),
        ))
        .id();
    let art = commands
        .spawn((
            ChildOf(banner),
            empty_portrait(theme::DUNGEON_BANNER),
            DungeonBanner,
            CropToFill,
            Pickable::IGNORE,
        ))
        .id();
    commands.entity(art).insert(Node {
        position_type: PositionType::Absolute,
        left: px(0),
        right: px(0),
        top: px(0),
        bottom: px(0),
        ..default()
    });
    // In Native the gold border over the art (issue #37, `[PRES-129]`): on a child, as a node's own
    // picture is drawn under its children. In Flat it has no colour, so nothing shows.
    commands.spawn((
        ChildOf(banner),
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            right: px(0),
            top: px(0),
            bottom: px(0),
            ..default()
        },
        ZIndex(1),
        Pickable::IGNORE,
        NativeSkin(Skin::Art(Part::GoldBorder)),
    ));
    commands.spawn((
        ChildOf(banner),
        banner_text(
            fonts,
            DungeonText::Title,
            theme::FONT_TITLE,
            theme::WINDOW_TITLE,
        ),
    ));
    commands.spawn((
        ChildOf(banner),
        banner_text(fonts, DungeonText::Levels, theme::FONT_BODY, theme::TEXT),
    ));

    // The list, the detail and the modifiers scroll; Start stays in sight under them.
    let body = commands
        .spawn((
            ChildOf(frame),
            scroll_body(),
            KeepScroll(ScrollKey::one("hall.dungeons")),
        ))
        .id();
    commands.entity(body).insert(Node {
        flex_direction: FlexDirection::Column,
        flex_grow: 1.0,
        min_height: px(0),
        row_gap: px(theme::SPACE_XS),
        overflow: Overflow::scroll_y(),
        ..default()
    });
    for dungeon in &snapshot.progress.dungeons {
        let clear = snapshot
            .progress
            .cleared
            .iter()
            .find(|c| c.dungeon == dungeon.dungeon);
        dungeon_row(commands, body, fonts, dungeon, clear, built);
    }
    // A line between the list and the modifiers, under their own heading.
    commands.spawn((ChildOf(body), divider()));
    commands.spawn((
        ChildOf(body),
        theme::text(
            fonts,
            "Run modifier",
            theme::FONT_HEADING,
            theme::WINDOW_TITLE,
        ),
    ));
    let icons = commands
        .spawn((
            ChildOf(body),
            Node {
                flex_shrink: 0.0,
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                column_gap: px(theme::SPACE_XS),
                row_gap: px(theme::SPACE_XS),
                ..default()
            },
        ))
        .id();
    // No modifier: the red cancel box, first; scripts press it by its label.
    let none = HallButton::Modifier(None);
    let cancel = commands
        .spawn((
            ChildOf(icons),
            cancel_box(fonts, "No modifier"),
            none.clone(),
            Tooltip(vec![
                TipLine::new("No modifier", TipTone::Title(theme::TEXT_TITLE)),
                TipLine::new("Run the dungeon as it is", TipTone::Body),
            ]),
        ))
        .id();
    built.push((none, cancel));
    for modifier in &snapshot.progress.modifier_list {
        let meaning = HallButton::Modifier(Some(modifier.modifier.clone()));
        let mut tip = vec![TipLine::new(
            modifier.name.clone(),
            TipTone::Title(theme::TEXT_TITLE),
        )];
        tip.extend(modifier_tip(modifier).into_iter().map(|(line, tone)| {
            TipLine::new(
                line,
                match tone {
                    Tone::Normal => TipTone::Body,
                    Tone::Locked => TipTone::Bad,
                },
            )
        }));
        let mut icon = commands.spawn((
            ChildOf(icons),
            icon_button(IconRef(modifier.icon.clone())),
            meaning.clone(),
            Tooltip(tip),
        ));
        if !modifier.unlocked {
            icon.insert(Disabled);
        }
        built.push((meaning, icon.id()));
    }

    // Start, why it cannot be pressed, and the way to the recruits waiting.
    let foot = commands
        .spawn((
            ChildOf(frame),
            Node {
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(theme::SPACE_XS),
                ..default()
            },
        ))
        .id();
    let start = commands
        .spawn((ChildOf(foot), big_button(fonts, "Start"), HallButton::Start))
        .id();
    built.push((HallButton::Start, start));
    commands.spawn((
        ChildOf(foot),
        StartProblem,
        small(fonts, String::new(), theme::DOWNSIDE),
        Visibility::Hidden,
    ));
    let waiting = snapshot
        .guild
        .as_ref()
        .map_or(0, |g| g.pending_invites.len());
    if waiting > 0 {
        let note = if waiting == 1 {
            "1 recruit waiting".to_owned()
        } else {
            format!("{waiting} recruits waiting")
        };
        commands.spawn((ChildOf(foot), small(fonts, note, theme::TEXT_DIM)));
        hall_button(
            commands,
            foot,
            fonts,
            "Recruits",
            HallButton::Candidates,
            true,
            built,
        );
    }
}

/// A dungeon's row: its radio check, its name (the label a script presses) and level range, its best
/// clear under them; a shut one disabled, its reasons in red under the row (`[PROG-060]`).
fn dungeon_row(
    commands: &mut Commands,
    list: Entity,
    fonts: &UiFonts,
    dungeon: &DungeonStatusView,
    clear: Option<&ClearView>,
    built: &mut Built,
) {
    let meaning = HallButton::Dungeon(dungeon.dungeon.clone());
    let row = commands
        .spawn((
            ChildOf(list),
            selectable_row_frame(theme::DUNGEON_ROW),
            meaning.clone(),
        ))
        .id();
    if !dungeon.unlocked() {
        commands.entity(row).insert(Disabled);
    }
    built.push((meaning, row));
    // Two lines: the check, name and range, then the best clear under the name.
    commands.entity(row).insert(Node {
        height: px(theme::DUNGEON_ROW),
        flex_shrink: 0.0,
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        align_content: AlignContent::Center,
        column_gap: px(theme::SPACE_S),
        padding: UiRect::horizontal(px(theme::SPACE_S)),
        ..default()
    });
    let tick = commands
        .spawn((
            ChildOf(row),
            check_box(false),
            DungeonTick(dungeon.dungeon.clone()),
            Pickable::IGNORE,
        ))
        .id();
    commands
        .entity(tick)
        .remove::<bevy::input_focus::tab_navigation::TabIndex>();
    if !dungeon.unlocked() {
        commands.entity(tick).insert(Disabled);
    }
    commands.spawn((
        ChildOf(row),
        theme::text(fonts, dungeon.name.clone(), theme::FONT_BODY, theme::TEXT),
        Node {
            flex_grow: 1.0,
            min_width: px(0),
            ..default()
        },
        Pickable::IGNORE,
    ));
    commands.spawn((
        ChildOf(row),
        Node::default(),
        Pickable::IGNORE,
        children![(
            DungeonText::Range(dungeon.dungeon.clone()),
            small(fonts, level_range(dungeon), theme::TEXT_DIM),
        )],
    ));
    commands.spawn((
        ChildOf(row),
        Node {
            width: percent(100),
            padding: UiRect::left(px(theme::CHECK_BOX + theme::SPACE_S)),
            ..default()
        },
        Pickable::IGNORE,
        children![small(fonts, clear_line(clear), theme::TEXT_DIM)],
    ));
    for lock in &dungeon.locks {
        commands.spawn((
            ChildOf(list),
            Node {
                padding: UiRect::left(px(theme::CHECK_BOX + theme::SPACE_M)),
                ..default()
            },
            children![small(fonts, lock_line(lock), theme::DOWNSIDE)],
        ));
    }
}

/// A level range's colour for how hard it is.
const fn quest_colour(difficulty: Difficulty) -> Color {
    match difficulty {
        Difficulty::Trivial => theme::QUEST_TRIVIAL,
        Difficulty::Easy => theme::QUEST_EASY,
        Difficulty::Fair => theme::QUEST_FAIR,
        Difficulty::Hard => theme::QUEST_HARD,
        Difficulty::Deadly => theme::QUEST_DEADLY,
    }
}

/// `[PRES-121]` A [`CropToFill`] picture cut to its node's shape, never stretched: the middle of the
/// art, its full width for a node wider than the art (the dungeon banner's band), its full height for
/// one narrower. Once the art is in and whenever the node's size moves.
pub(crate) fn crop_to_fill(
    mut pictures: Query<(&mut ImageNode, &ComputedNode, &Portrait), With<CropToFill>>,
    images: Res<Assets<Image>>,
) {
    for (mut node, computed, portrait) in &mut pictures {
        if !matches!(portrait.source, PortraitSource::Art(_)) || !portrait.ready() {
            continue;
        }
        let Some(image) = images.get(&node.image) else {
            continue;
        };
        let want = Some(fill_crop(image.size_f32(), computed.size()));
        if want.is_some_and(|r| r.width() > 0.0 && r.height() > 0.0) && node.rect != want {
            node.rect = want;
        }
    }
}

/// The middle of an `art`-sized picture with `shape`'s proportions, as large as fits.
fn fill_crop(art: Vec2, shape: Vec2) -> Rect {
    if art.x <= 0.0 || art.y <= 0.0 || shape.x <= 0.0 || shape.y <= 0.0 {
        return Rect::default();
    }
    let width = (art.y * shape.x / shape.y).min(art.x);
    let height = (art.x * shape.y / shape.x).min(art.y);
    let corner = (art - Vec2::new(width, height)) / 2.0;
    Rect::from_corners(corner, corner + Vec2::new(width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-121] [PRES-061] issue #21: a wide node takes a band from the art's middle, its full
    // width; a tall one a column, its full height; a node of the art's shape all of it.
    #[test]
    fn a_crop_fills_the_node_from_the_middle() {
        let art = Vec2::new(256.0, 256.0);
        assert_eq!(
            fill_crop(art, Vec2::new(400.0, 100.0)),
            Rect::new(0.0, 96.0, 256.0, 160.0)
        );
        assert_eq!(
            fill_crop(art, Vec2::new(100.0, 200.0)),
            Rect::new(64.0, 0.0, 192.0, 256.0)
        );
        assert_eq!(
            fill_crop(art, Vec2::new(50.0, 50.0)),
            Rect::new(0.0, 0.0, 256.0, 256.0)
        );
        assert_eq!(fill_crop(art, Vec2::ZERO), Rect::default());
    }
}
