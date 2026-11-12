//! The Guild Hall (spec 10 §3.7, spec 07 §3.8, spec 08 §3.9): the roster as a list with portraits, the
//! party's five slot plates under the stage its models stand on, the dungeon list with its locks and
//! best results, the run modifier, and Start. Dismiss asks first. The guild's name, gold and rename are
//! the hub's header (`hub.rs`).
//!
//! Everything shown comes from the snapshot (`[PRES-050]`): a locked dungeon or modifier is listed,
//! its button disabled and its reason under it, in the sim's words (`ProgressView`), never hidden.
//!
//! `[PRES-120]` A pick shows the same frame and respawns nothing: [`sync_picks`] puts the picks on the
//! entities already there. The screen is rebuilt only when the snapshot is ([`Session::view_builds`]),
//! or after a modal's answer.
//!
//! A recruit waiting in the hub (`OfflineRecruit`, ADR-0024 (1)) blocks Start, and the line saying so
//! has a button to the Candidates tab, where it is answered (`candidates.rs`).

pub mod model;

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use idle_content::id::kind;
use idle_sim::Command;
use idle_sim::snapshot::{HeroView, Snapshot};
use idle_sim::state::HeroId;

use crate::choice_ui::name_of;
use crate::hub::{HubBody, HubTab, SheetHero};
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::ui::{
    Disabled, ModalSpec, Portrait, PortraitSource, TipLine, TipTone, Tooltip, UiButton, UiEvent,
    UiFonts, button, check_box, empty_portrait, modal, panel, portrait, scroll_body,
    selectable_row_frame, theme,
};
use model::{
    PARTY_SLOTS, Picks, Plate, Tone, dungeon_lines, modifier_lines, plate, race_portrait,
    start_problem, trait_lines,
};

/// What a button in the hall does.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum HallButton {
    Dungeon(String),
    /// `None` is no modifier.
    Modifier(Option<String>),
    /// Into the party, or out of it: a roster row's check box.
    Party(HeroId),
    /// A roster row: picks the hero whose sheet and dismiss the buttons under the list are.
    Select(HeroId),
    /// A party slot plate: takes its hero out of the party.
    Slot(usize),
    Dismiss(HeroId),
    /// The hero's sheet, on the Heroes tab.
    Sheet(HeroId),
    /// The Candidates tab, while recruits wait.
    Candidates,
    Start,
}

/// The hall's root, rebuilt as a whole.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct HallRoot;

/// Where the party's models stand, over the slot plates (I19.6 fills it).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartyStage;

/// A party slot plate's parts, so a pick updates them in place.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotPlate {
    pub slot: usize,
    pub picture: Entity,
    pub crest: Entity,
    pub name: Entity,
    pub line: Entity,
}

/// The buttons under the roster that act on the selected hero: their meaning follows the selection.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
enum ForSelected {
    Sheet,
    Dismiss,
}

/// The line naming the picked dungeon and modifier.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct PickedLine;

/// Why Start cannot be pressed, under it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct StartProblem;

/// The picks, kept between visits to the hall and forgotten with the game.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct HallPicks(pub Picks);

/// The roster row picked out, whose Hero sheet and Dismiss show under the list; the first hero when
/// none is.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SelectedHero(pub Option<HeroId>);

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
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<HallPicks>()
        .init_resource::<SelectedHero>()
        .init_resource::<HallState>()
        .add_systems(OnEnter(AppState::Hub), open_hall)
        .add_systems(OnExit(AppState::Hub), close_hall)
        // A new game starts with no picks.
        .add_systems(OnEnter(AppState::HeroCreation), forget_picks)
        .add_systems(
            Update,
            (read_hall, build_hall, sync_picks)
                .chain()
                .run_if(in_state(AppState::Hub)),
        );
}

fn forget_picks(mut picks: ResMut<HallPicks>, mut selected: ResMut<SelectedHero>) {
    picks.0 = Picks::default();
    selected.0 = None;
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
    mut events: MessageReader<UiEvent>,
    buttons: Query<&HallButton, Without<Disabled>>,
    mut session: ResMut<Session>,
    mut picks: ResMut<HallPicks>,
    mut selected: ResMut<SelectedHero>,
    mut state: ResMut<HallState>,
    mut intents: MessageWriter<Intent>,
    mut tab: ResMut<HubTab>,
    mut sheet: ResMut<SheetHero>,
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
                    HallButton::Party(hero) => picks.0.toggle(*hero),
                    HallButton::Select(hero) => selected.0 = Some(*hero),
                    HallButton::Slot(slot) => {
                        if let Some(hero) = picks.0.party.get(*slot).copied() {
                            picks.0.toggle(hero);
                        }
                    }
                    HallButton::Dismiss(hero) => {
                        let name = session
                            .view()
                            .roster
                            .iter()
                            .find(|h| h.id == *hero)
                            .map_or_else(|| "this hero".to_owned(), |h| h.name.clone());
                        let id = ask(
                            &mut commands,
                            &fonts,
                            ModalSpec {
                                title: format!("Dismiss {name}?"),
                                body: "They leave the guild for good. What they wear goes to the \
                                       guild bank."
                                    .to_owned(),
                                confirm: "Dismiss".to_owned(),
                                cancel: Some("Keep".to_owned()),
                            },
                        );
                        state.asked = Some((id, Ask::Dismiss(*hero)));
                    }
                    HallButton::Sheet(hero) => {
                        sheet.0 = Some(*hero);
                        *tab = HubTab::Heroes;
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
    picks.0.settle(&snapshot);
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

fn plate_source(plate: &Plate) -> PortraitSource {
    match (&plate.portrait, &plate.crest) {
        (Some(path), _) => PortraitSource::Art(path.clone()),
        (None, Some((class, race))) => PortraitSource::Class {
            class: class.clone(),
            race: race.clone(),
        },
        (None, None) => PortraitSource::Art(model::RANDOM_PORTRAIT.to_owned()),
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
    mut selected: ResMut<SelectedHero>,
    mut state: ResMut<HallState>,
    mut buttons: Query<
        (
            Entity,
            &mut HallButton,
            &mut UiButton,
            Has<Disabled>,
            Option<&ForSelected>,
        ),
        Without<SlotPlate>,
    >,
    mut plates: Query<(&SlotPlate, &mut Tooltip)>,
    mut portraits: Query<(&mut Portrait, &mut ImageNode, &mut Visibility)>,
    mut texts: Query<(
        &mut Text,
        &mut TextColor,
        Has<PickedLine>,
        Has<StartProblem>,
    )>,
    mut seen: Query<&mut Visibility, (With<StartProblem>, Without<Portrait>)>,
    lines: Query<Entity, Or<(With<PickedLine>, With<StartProblem>)>>,
) {
    if state.synced && !picks.is_changed() && !selected.is_changed() {
        return;
    }
    if state.built_from.is_none() {
        return;
    }
    state.synced = true;
    let db = &content.0;
    let snapshot = session.view();
    let picks = &picks.0;
    // A selection gone from the roster falls back to the first hero.
    let chosen = selected
        .0
        .filter(|id| snapshot.roster.iter().any(|h| h.id == *id))
        .or_else(|| snapshot.roster.first().map(|h| h.id));
    if selected.0 != chosen {
        selected.0 = chosen;
    }
    let chosen_hero = chosen.and_then(|id| snapshot.roster.iter().find(|h| h.id == id));
    let full = picks.party.len() >= PARTY_SLOTS;
    let problem = start_problem(snapshot, picks);

    for (entity, mut meaning, mut button, disabled, for_selected) in &mut buttons {
        match (for_selected, chosen_hero) {
            (Some(which), Some(hero)) => {
                let want = match which {
                    ForSelected::Sheet => HallButton::Sheet(hero.id),
                    ForSelected::Dismiss => HallButton::Dismiss(hero.id),
                };
                if *meaning != want {
                    *meaning = want;
                }
                let enabled = matches!(which, ForSelected::Sheet) || hero.dismissable;
                able(&mut commands, entity, disabled, enabled);
                continue;
            }
            (Some(_), None) => {
                able(&mut commands, entity, disabled, false);
                continue;
            }
            (None, _) => {}
        }
        match &*meaning {
            HallButton::Dungeon(id) => {
                select(&mut button, picks.dungeon.as_deref() == Some(id.as_str()));
            }
            HallButton::Modifier(id) => select(&mut button, picks.modifier == *id),
            HallButton::Party(hero) => {
                let member = picks.in_party(*hero);
                select(&mut button, member);
                able(&mut commands, entity, disabled, member || !full);
            }
            HallButton::Select(hero) => select(&mut button, chosen == Some(*hero)),
            HallButton::Start => able(&mut commands, entity, disabled, problem.is_none()),
            HallButton::Slot(_)
            | HallButton::Dismiss(_)
            | HallButton::Sheet(_)
            | HallButton::Candidates => {}
        }
    }

    for (parts, mut tip) in &mut plates {
        let shown = plate(db, snapshot, picks, parts.slot);
        if let Ok((mut picture, mut node, _)) = portraits.get_mut(parts.picture) {
            show_portrait(&mut picture, &mut node, plate_source(&shown));
        }
        if let Ok((mut crest, mut node, mut visible)) = portraits.get_mut(parts.crest) {
            match &shown.crest {
                Some((class, race)) => {
                    show_portrait(
                        &mut crest,
                        &mut node,
                        PortraitSource::Class {
                            class: class.clone(),
                            race: race.clone(),
                        },
                    );
                    visible.set_if_neq(Visibility::Inherited);
                }
                None => {
                    visible.set_if_neq(Visibility::Hidden);
                }
            }
        }
        let colour = shown.rarity.map_or(theme::TEXT_DIM, theme::rarity_colour);
        if let Ok((mut text, mut tint, _, _)) = texts.get_mut(parts.name) {
            if text.0 != shown.name {
                text.0.clone_from(&shown.name);
            }
            tint.set_if_neq(TextColor(colour));
        }
        if let Ok((mut text, _, _, _)) = texts.get_mut(parts.line)
            && text.0 != shown.line
        {
            text.0.clone_from(&shown.line);
        }
        let want = Tooltip(vec![
            TipLine::new(shown.name.clone(), TipTone::Title(colour)),
            TipLine::new(shown.hover.clone(), TipTone::Dim),
        ]);
        if *tip != want {
            *tip = want;
        }
    }

    let picked = picks
        .dungeon
        .as_deref()
        .and_then(|d| snapshot.progress.dungeons.iter().find(|v| v.dungeon == d))
        .map_or_else(|| "No dungeon picked".to_owned(), |d| d.name.clone());
    let modifier = picks
        .modifier
        .as_deref()
        .and_then(|m| {
            snapshot
                .progress
                .modifier_list
                .iter()
                .find(|v| v.modifier == m)
        })
        .map_or_else(|| "no modifier".to_owned(), |m| m.name.clone());
    let summary = format!("{picked}, {modifier}");
    for entity in &lines {
        let Ok((mut text, _, is_summary, is_problem)) = texts.get_mut(entity) else {
            continue;
        };
        let want = if is_summary {
            summary.clone()
        } else if is_problem {
            problem.clone().unwrap_or_default()
        } else {
            continue;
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

fn heading(fonts: &UiFonts, text: &str) -> impl Bundle {
    theme::text(fonts, text, theme::FONT_HEADING, theme::TEXT_DIM)
}

/// A column of the hall: a panel, `share` percent of the width or else the room left; its panel.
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
        .spawn((ChildOf(holder), panel(fonts, title, false)))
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

/// A portrait `size` square with the class crest as a badge in its lower-right corner; the crest,
/// whole, where content names no race portrait. Returns the picture and the badge.
fn crested_portrait(
    commands: &mut Commands,
    parent: Entity,
    picture: PortraitSource,
    crest: Option<PortraitSource>,
    size: f32,
) -> (Entity, Entity) {
    let holder = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: px(size),
                height: px(size),
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let shown = commands
        .spawn((ChildOf(holder), portrait(picture, size), Pickable::IGNORE))
        .id();
    let seen = if crest.is_some() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    let badge = match crest {
        // No crest yet asks for nothing until it is given one.
        Some(crest) => commands
            .spawn((ChildOf(holder), portrait(crest, theme::CREST_BADGE)))
            .id(),
        None => commands
            .spawn((ChildOf(holder), empty_portrait(theme::CREST_BADGE)))
            .id(),
    };
    commands.entity(badge).insert((
        Node {
            position_type: PositionType::Absolute,
            right: px(0),
            bottom: px(0),
            width: px(theme::CREST_BADGE),
            height: px(theme::CREST_BADGE),
            ..default()
        },
        seen,
        Pickable::IGNORE,
    ));
    (shown, badge)
}

/// A roster row: the party check box, the race portrait with its crest, the name in its rarity's
/// colour over the hero's line, and a talent badge; its traits on hover.
fn roster_row(
    commands: &mut Commands,
    list: Entity,
    fonts: &UiFonts,
    db: &idle_content::ContentDb,
    hero: &HeroView,
    built: &mut Built,
) {
    let colour = theme::rarity_colour(hero.rarity);
    let line = hero_line(db, hero);
    let mut tip = vec![
        TipLine::new(hero.name.clone(), TipTone::Title(colour)),
        TipLine::new(line.clone(), TipTone::Body),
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
    let select = HallButton::Select(hero.id);
    let row = commands
        .spawn((
            ChildOf(list),
            selectable_row_frame(theme::ROSTER_ROW),
            select.clone(),
            Tooltip(tip),
        ))
        .id();
    built.push((select, row));
    let party = HallButton::Party(hero.id);
    let tick = commands
        .spawn((ChildOf(row), check_box(false), party.clone()))
        .id();
    built.push((party, tick));
    let crest = PortraitSource::Class {
        class: hero.class.clone(),
        race: hero.race.clone(),
    };
    match race_portrait(db, hero) {
        Some(path) => {
            crested_portrait(
                commands,
                row,
                PortraitSource::Art(path),
                Some(crest),
                theme::ROSTER_PORTRAIT,
            );
        }
        None => {
            crested_portrait(commands, row, crest, None, theme::ROSTER_PORTRAIT);
        }
    }
    let words = commands
        .spawn((
            ChildOf(row),
            Node {
                flex_direction: FlexDirection::Column,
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
        theme::text(fonts, hero.name.clone(), theme::FONT_BODY, colour),
        Pickable::IGNORE,
    ));
    commands.spawn((
        ChildOf(words),
        small(fonts, line, theme::TEXT_DIM),
        Pickable::IGNORE,
    ));
    if pending {
        commands.spawn((
            ChildOf(row),
            Node::default(),
            Pickable::IGNORE,
            children![small(fonts, "Talent", theme::TEXT_TITLE)],
        ));
    }
}

/// A party slot plate: a portrait over a name and what the hero does. [`sync_picks`] fills it.
fn slot_plate(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    slot: usize,
    built: &mut Built,
) {
    let meaning = HallButton::Slot(slot);
    let at = commands
        .spawn((
            ChildOf(parent),
            selectable_row_frame(theme::PLATE_PORTRAIT),
            meaning.clone(),
            Tooltip(Vec::new()),
        ))
        .id();
    built.push((meaning, at));
    commands.entity(at).insert(Node {
        width: px(theme::PLATE_WIDTH),
        flex_shrink: 0.0,
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: px(theme::SPACE_XS),
        padding: UiRect::all(px(theme::SPACE_S)),
        ..default()
    });
    let random = PortraitSource::Art(model::RANDOM_PORTRAIT.to_owned());
    let (picture, crest) = crested_portrait(commands, at, random, None, theme::PLATE_PORTRAIT);
    let words = commands
        .spawn((
            ChildOf(at),
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                max_width: percent(100),
                overflow: Overflow::clip(),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    let name = commands
        .spawn((
            ChildOf(words),
            small(fonts, "Random", theme::TEXT_DIM),
            Pickable::IGNORE,
        ))
        .id();
    let line = commands
        .spawn((
            ChildOf(words),
            small(fonts, String::new(), theme::TEXT_DIM),
            Pickable::IGNORE,
        ))
        .id();
    commands.entity(at).insert(SlotPlate {
        slot,
        picture,
        crest,
        name,
        line,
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
    if snapshot.guild.is_none() {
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

    // The roster: a row per hero, then what acts on the selected one.
    let roster = column(
        commands,
        root,
        fonts,
        "Roster",
        Some(theme::HALL_ROSTER_SHARE),
    );
    let rows = commands.spawn((ChildOf(roster), scroll_body())).id();
    for hero in &snapshot.roster {
        roster_row(commands, rows, fonts, db, hero, &mut built);
    }
    let actions = commands
        .spawn((
            ChildOf(roster),
            Node {
                flex_shrink: 0.0,
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(theme::SPACE_S),
                padding: UiRect::all(px(theme::SPACE_S)),
                ..default()
            },
        ))
        .id();
    let first = snapshot.roster.first().map(|h| h.id);
    for (label, which, meaning) in [
        (
            "Hero sheet",
            ForSelected::Sheet,
            first.map(HallButton::Sheet),
        ),
        (
            "Dismiss",
            ForSelected::Dismiss,
            first.map(HallButton::Dismiss),
        ),
    ] {
        let Some(meaning) = meaning else {
            continue;
        };
        let at = hall_button(commands, actions, fonts, label, meaning, true, &mut built);
        commands.entity(at).insert(which);
    }

    // The party: the stage its models stand on, the five plates, then Start.
    let party = column(commands, root, fonts, "Party", None);
    commands.spawn((
        ChildOf(party),
        PartyStage,
        Node {
            flex_grow: 1.0,
            min_height: px(0),
            ..default()
        },
        Pickable::IGNORE,
    ));
    let plates = commands
        .spawn((
            ChildOf(party),
            // Five in a row where there is room, else on two.
            Node {
                flex_shrink: 0.0,
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::Center,
                column_gap: px(theme::SPACE_XS),
                row_gap: px(theme::SPACE_XS),
                padding: UiRect::horizontal(px(theme::SPACE_S)),
                ..default()
            },
        ))
        .id();
    for slot in 0..PARTY_SLOTS {
        slot_plate(commands, plates, fonts, slot, &mut built);
    }
    let foot = commands
        .spawn((
            ChildOf(party),
            Node {
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(theme::SPACE_S),
                padding: UiRect::all(px(theme::SPACE_S)),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(foot),
        PickedLine,
        theme::text(fonts, String::new(), theme::FONT_HEADING, theme::TEXT_TITLE),
    ));
    hall_button(
        commands,
        foot,
        fonts,
        "Start",
        HallButton::Start,
        true,
        &mut built,
    );
    commands.spawn((
        ChildOf(foot),
        StartProblem,
        small(fonts, String::new(), theme::DOWNSIDE),
        Visibility::Hidden,
    ));
    if snapshot
        .guild
        .as_ref()
        .is_some_and(|g| !g.pending_invites.is_empty())
    {
        hall_button(
            commands,
            foot,
            fonts,
            "Candidates",
            HallButton::Candidates,
            true,
            &mut built,
        );
    }

    // The dungeons, open or not, and the modifiers: the Dungeons window's place (I19.5).
    let dungeons_frame = column(
        commands,
        root,
        fonts,
        "Dungeons",
        Some(theme::HALL_DUNGEONS_SHARE),
    );
    let dungeons = commands
        .spawn((ChildOf(dungeons_frame), scroll_body()))
        .id();
    for dungeon in &snapshot.progress.dungeons {
        let clear = snapshot
            .progress
            .cleared
            .iter()
            .find(|c| c.dungeon == dungeon.dungeon);
        hall_button(
            commands,
            dungeons,
            fonts,
            dungeon.name.clone(),
            HallButton::Dungeon(dungeon.dungeon.clone()),
            dungeon.unlocked(),
            &mut built,
        );
        for (at, line) in dungeon_lines(dungeon, clear).into_iter().enumerate() {
            // The first two say what it is; any after them are its locks.
            let colour = if at < 2 {
                theme::TEXT_DIM
            } else {
                theme::DOWNSIDE
            };
            commands.spawn((ChildOf(dungeons), small(fonts, line, colour)));
        }
    }
    commands.spawn((ChildOf(dungeons), heading(fonts, "Run modifier")));
    hall_button(
        commands,
        dungeons,
        fonts,
        "No modifier",
        HallButton::Modifier(None),
        true,
        &mut built,
    );
    for modifier in &snapshot.progress.modifier_list {
        hall_button(
            commands,
            dungeons,
            fonts,
            modifier.name.clone(),
            HallButton::Modifier(Some(modifier.modifier.clone())),
            modifier.unlocked,
            &mut built,
        );
        for (line, tone) in modifier_lines(modifier) {
            let colour = match tone {
                Tone::Normal => theme::TEXT_DIM,
                Tone::Locked => theme::DOWNSIDE,
            };
            commands.spawn((ChildOf(dungeons), small(fonts, line, colour)));
        }
    }
    built
}
