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
//! A recruit waiting in the hub (`OfflineRecruit`, ADR-0024 (1)) blocks Start, and the line saying so
//! has a button to the Candidates tab, where it is answered (`candidates.rs`).

pub mod model;
pub mod stage;

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use idle_content::id::kind;
use idle_render::IconRef;
use idle_sim::Command;
use idle_sim::snapshot::{ClearView, DungeonStatusView, HeroView, Snapshot};
use idle_sim::state::HeroId;

use crate::choice_ui::name_of;
use crate::hub::{HubBody, HubTab, SheetHero};
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::ui::{
    Disabled, GoldEdge, ModalSpec, Part, Portrait, PortraitSource, SeeThrough, Skin, TipLine,
    TipTone, Tooltip, UiButton, UiEvent, UiFonts, big_button, button, cancel_box, check_box,
    divider, empty_portrait, gold_edge, icon_button, modal, portrait, scroll_body,
    selectable_row_frame, slot_frame, theme, window,
};
use model::{
    Difficulty, PARTY_SLOTS, Picks, Plate, Tone, blocked_line, clear_line, difficulty, dungeon_art,
    level_range, lock_line, modifier_tip, party_level, plate, race_portrait, spec_icon,
    start_problem, trait_lines,
};

/// What a button in the hall does.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum HallButton {
    Dungeon(String),
    /// `None` is no modifier.
    Modifier(Option<String>),
    /// A roster row: into the party or out of it, and the hero whose sheet and dismiss the buttons
    /// under the list are. With the party full, a hero out of it is only selected.
    Hero(HeroId),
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

/// Where the party's models stand, over the slot plates: a hole in the hub window the world shows
/// through (`[PRES-122]`, `stage.rs`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartyStage;

/// A party slot plate's parts, so a pick updates them in place.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotPlate {
    pub slot: usize,
    /// The painting behind the plate: the hero's spec art, hidden on an empty plate.
    pub art: Entity,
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

/// A picture cut to its node's shape, never stretched: the dungeon banner, a plate's painting
/// ([`crop_to_fill`]).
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

/// The gold dot on a roster row's spec icon: a talent waits to be picked (issue #21, D5 (b)).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TalentDot;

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
            (
                read_hall,
                build_hall,
                sync_picks,
                crop_to_fill,
                stage::stand_party,
            )
                .chain()
                .run_if(in_state(AppState::Hub)),
        );
    stage::plugin(app);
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
    content: Res<Content>,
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
                    // In or out (a full role takes no one more, D9 (a)), and selected either way.
                    HallButton::Hero(hero) => {
                        if let Some(view) = session.view().roster.iter().find(|h| h.id == *hero) {
                            picks.0.toggle(&content.0, view);
                        }
                        selected.0 = Some(*hero);
                    }
                    HallButton::Slot(slot) => {
                        if let Some(hero) = picks.0.party.get(*slot).copied().flatten() {
                            picks.0.take_out(hero);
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
            HallButton::Hero(hero) => select(&mut button, chosen == Some(*hero)),
            HallButton::Start => able(&mut commands, entity, disabled, problem.is_none()),
            HallButton::Slot(_)
            | HallButton::Dismiss(_)
            | HallButton::Sheet(_)
            | HallButton::Candidates => {}
        }
    }

    for (parts, row, mut tip) in &mut tips {
        // A roster row's hover says when the hero's role is full (D9 (a)).
        if let Some(row) = row {
            let blocked = snapshot
                .roster
                .iter()
                .find(|h| h.id == row.hero)
                .and_then(|hero| picks.blocked(db, hero));
            let mut want = row.base.clone();
            if let Some(role) = blocked {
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
        if let Ok((mut picture, mut node, mut visible)) = portraits.get_mut(parts.art) {
            match &shown.art {
                Some(art) => {
                    show_portrait(&mut picture, &mut node, PortraitSource::Art(art.clone()));
                    visible.set_if_neq(Visibility::Inherited);
                }
                None => {
                    visible.set_if_neq(Visibility::Hidden);
                }
            }
        }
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

/// A roster row (issue #21): the face, the class crest and the spec icon, one size, each in the
/// action button's slot frame, then the name in its rarity's colour, the only text. A gold dot sits on
/// the spec icon while a talent waits; the hero's line, traits and the waiting talent show on hover. A
/// gold edge, hidden here, marks a hero in the party ([`sync_picks`] shows it).
fn roster_row(
    commands: &mut Commands,
    list: Entity,
    fonts: &UiFonts,
    db: &idle_content::ContentDb,
    hero: &HeroView,
    built: &mut Built,
) {
    let colour = theme::rarity_colour(hero.rarity);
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
    let meaning = HallButton::Hero(hero.id);
    let row = commands
        .spawn((
            ChildOf(list),
            selectable_row_frame(theme::ROSTER_ROW),
            meaning.clone(),
            RosterTip {
                hero: hero.id,
                base: tip.clone(),
            },
            Tooltip(tip),
        ))
        .id();
    built.push((meaning, row));
    commands.spawn((ChildOf(row), gold_edge(), PartyEdge(hero.id)));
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
        commands.spawn((
            ChildOf(spec),
            TalentDot,
            Node {
                position_type: PositionType::Absolute,
                right: px(0),
                top: px(0),
                width: px(theme::TALENT_DOT),
                height: px(theme::TALENT_DOT),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(theme::PARTY_GOLD),
            ZIndex(2),
            Pickable::IGNORE,
        ));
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
        theme::text(fonts, hero.name.clone(), theme::FONT_BODY, colour),
        TextLayout::new_with_no_wrap(),
        Pickable::IGNORE,
    ));
}

/// A party slot plate (issue #21): a fifth of the stage's foot, the hero's spec painting behind a
/// portrait, a name and what the hero does; an empty plate shows the gold dialog fill. [`sync_picks`]
/// fills it.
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
            selectable_row_frame(theme::PLATE_HEIGHT),
            meaning.clone(),
            Tooltip(Vec::new()),
        ))
        .id();
    built.push((meaning, at));
    // The five share the row's width exactly, whatever their text.
    commands.entity(at).insert(Node {
        height: px(theme::PLATE_HEIGHT),
        flex_grow: 1.0,
        flex_shrink: 1.0,
        flex_basis: px(0),
        min_width: px(0),
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        row_gap: px(theme::SPACE_XS),
        padding: UiRect::all(px(theme::SPACE_S)),
        overflow: Overflow::clip(),
        ..default()
    });
    // Under everything on the plate, its highlight included: the gold fill, the painting over it,
    // then a wash so the text reads.
    let fill = || Node {
        position_type: PositionType::Absolute,
        left: px(0),
        right: px(0),
        top: px(0),
        bottom: px(0),
        ..default()
    };
    commands.spawn((
        ChildOf(at),
        fill(),
        BackgroundColor(theme::PANEL),
        Skin::Art(Part::GoldBackground),
        ZIndex(-1),
        Pickable::IGNORE,
    ));
    let art = commands
        .spawn((
            ChildOf(at),
            empty_portrait(theme::PLATE_PORTRAIT),
            CropToFill,
            Visibility::Hidden,
            ZIndex(-1),
            Pickable::IGNORE,
        ))
        .id();
    commands.entity(art).insert(fill());
    commands.spawn((
        ChildOf(at),
        fill(),
        BackgroundColor(theme::PLATE_SHADE),
        ZIndex(-1),
        Pickable::IGNORE,
    ));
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
            TextLayout::new_with_no_wrap(),
            theme::text_shadow(),
            Pickable::IGNORE,
        ))
        .id();
    let line = commands
        .spawn((
            ChildOf(words),
            small(fonts, String::new(), theme::TEXT_DIM),
            // "Protection Warrior" goes on two lines where a plate is narrow.
            TextLayout::new_with_justify(Justify::Center),
            theme::text_shadow(),
            Pickable::IGNORE,
        ))
        .id();
    commands.entity(at).insert(SlotPlate {
        slot,
        art,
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

    // The roster: its size on the banner (`[PRES-119]`), a row per hero, then what acts on the
    // selected one.
    let roster = column(
        commands,
        root,
        fonts,
        &format!("Roster {}/{}", snapshot.roster.len(), guild.roster_cap),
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

    // The party: a stage filling the window, its models standing over five plates along its foot,
    // each a fifth of the width under its model. The window's fill (and the hub window's) goes around
    // the stage, so the world shows through it (`[PRES-122]`); the plates draw over the hole.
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
    let plates = commands
        .spawn((
            ChildOf(stage),
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                bottom: px(0),
                height: px(theme::PLATE_HEIGHT),
                column_gap: px(theme::SPACE_XS),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    for slot in 0..PARTY_SLOTS {
        slot_plate(commands, plates, fonts, slot, &mut built);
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
    let body = commands.spawn((ChildOf(frame), scroll_body())).id();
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

    // Start, why it cannot be pressed, and the way to the recruits that stop it.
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
/// one narrower (a plate's painting). Once the art is in and whenever the node's size moves.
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
