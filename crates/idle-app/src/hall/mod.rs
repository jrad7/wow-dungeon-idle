//! The Guild Hall (spec 10 §3.7, spec 07 §3.8, spec 08 §3.9): the roster, the dungeon list with its
//! locks and best results, the party's five slots with randoms after the guild members, the run
//! modifier, and Start. Dismiss and rename ask first.
//!
//! Everything shown comes from the snapshot (`[PRES-050]`): a locked dungeon or modifier is listed,
//! its button disabled and its reason under it, in the sim's words (`ProgressView`), never hidden. The
//! screen is rebuilt when the snapshot is ([`Session::view_builds`]) or a pick moves.
//!
//! A recruit waiting in the hub (`OfflineRecruit`, ADR-0024 (1)) blocks Start; until task 4.5.5's
//! Candidates tab, its choice opens here as a dialog of buttons (`choice_ui`).

pub mod model;

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use idle_content::id::kind;
use idle_sim::Command;
use idle_sim::snapshot::{HeroView, Snapshot};
use idle_sim::state::{ChoiceId, HeroId};

use crate::choice_ui::{ChoiceNotes, Facts, layout, name_of, spawn_dialog};
use crate::hub::{HubBody, HubTab, SheetHero};
use crate::player::describe::money;
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::ui::{
    CardSpec, Disabled, ModalSpec, PortraitSource, TextValue, UiButton, UiEvent, UiFonts, button,
    card, card_footer, modal, panel, scroll_body, text_field, theme, wrap_row,
};
use model::{PARTY_SLOTS, Picks, Tone, dungeon_lines, modifier_lines, start_problem};

/// What a button in the hall does.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum HallButton {
    Dungeon(String),
    /// `None` is no modifier.
    Modifier(Option<String>),
    /// Into the party, or out of it.
    Party(HeroId),
    Dismiss(HeroId),
    /// The hero's sheet, on the Heroes tab.
    Sheet(HeroId),
    Rename,
    SaveName,
    CancelName,
    Start,
    Menu,
}

/// The guild name's field, while renaming.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuildNameField;

/// The hall's root, rebuilt as a whole.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct HallRoot;

/// A waiting recruit's dialog, for the choice it answers.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecruitDialog(pub ChoiceId);

/// The picks, kept between visits to the hall and forgotten with the game.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct HallPicks(pub Picks);

/// What a confirm modal asks.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ask {
    Dismiss(HeroId),
    Rename(String),
}

#[derive(Resource, Debug, Default)]
struct HallState {
    renaming: bool,
    asked: Option<(Entity, Ask)>,
    /// The snapshot the screen was built from.
    built_from: Option<u64>,
    stale: bool,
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
            (read_hall, build_hall, show_recruit)
                .chain()
                .run_if(in_state(AppState::Hub)),
        );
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

/// Presses move the picks or ask the sim; a modal's yes sends what it asked.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn read_hall(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    mut events: MessageReader<UiEvent>,
    buttons: Query<&HallButton, Without<Disabled>>,
    fields: Query<&TextValue, With<GuildNameField>>,
    mut session: ResMut<Session>,
    mut picks: ResMut<HallPicks>,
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
                    HallButton::Rename => state.renaming = true,
                    HallButton::CancelName => state.renaming = false,
                    HallButton::SaveName => {
                        let name = fields
                            .iter()
                            .next()
                            .map(|v| v.0.clone())
                            .unwrap_or_default();
                        let id = ask(
                            &mut commands,
                            &fonts,
                            ModalSpec {
                                title: "Rename the guild?".to_owned(),
                                body: format!("The guild will be called {name}."),
                                confirm: "Rename".to_owned(),
                                cancel: Some("Cancel".to_owned()),
                            },
                        );
                        state.asked = Some((id, Ask::Rename(name)));
                    }
                    HallButton::Start => {
                        if let Some(command) = picks.0.command() {
                            intents.write(Intent::Issue(command));
                        }
                    }
                    HallButton::Menu => {
                        intents.write(Intent::QuitToMenu);
                    }
                }
                state.stale = true;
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
                        Ask::Rename(name) => {
                            state.renaming = false;
                            Command::RenameGuild { name }
                        }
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

/// The hall, built anew when the snapshot or a pick has moved, the focus kept on the same button.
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
    names: Query<&TextValue, With<GuildNameField>>,
    tab: Res<HubTab>,
    bodies: Query<Entity, With<HubBody>>,
) {
    // Another tab's screen has the body.
    if *tab != HubTab::Hall {
        for root in &roots {
            commands.entity(root).despawn();
        }
        state.built_from = None;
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
    state.stale = false;
    state.built_from = Some(builds);
    picks.0.settle(&snapshot);
    let kept = focus.0.and_then(|at| buttons.get(at).ok().cloned());
    let typed = names.iter().next().map(|v| v.0.clone());
    for root in &roots {
        commands.entity(root).despawn();
    }
    let built = spawn_hall(
        &mut commands,
        body,
        &fonts,
        &content.0,
        &snapshot,
        &picks.0,
        state.renaming.then_some(typed).flatten(),
        state.renaming,
    );
    focus.0 = kept
        .and_then(|k| built.iter().find(|(b, _)| *b == k).map(|(_, e)| *e))
        .or_else(|| {
            built
                .iter()
                .find(|(b, _)| *b == HallButton::Start)
                .map(|(_, e)| *e)
        });
}

fn small(fonts: &UiFonts, text: impl Into<String>, colour: Color) -> impl Bundle {
    theme::text(fonts, text, theme::FONT_SMALL, colour)
}

fn heading(fonts: &UiFonts, text: &str) -> impl Bundle {
    theme::text(fonts, text, theme::FONT_HEADING, theme::TEXT_DIM)
}

/// A column of the hall: a panel taking `share` of the width, its body scrolling.
fn column(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    title: &str,
    share: f32,
) -> Entity {
    let holder = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: percent(share),
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();
    let frame = commands
        .spawn((ChildOf(holder), panel(fonts, title, false)))
        .id();
    commands.spawn((ChildOf(frame), scroll_body())).id()
}

/// What [`spawn_hall`] made, to put the focus back on.
type Built = Vec<(HallButton, Entity)>;

#[allow(
    clippy::too_many_arguments,
    reason = "a button's label, meaning and two states"
)]
fn hall_button(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    label: impl Into<String>,
    pressed: HallButton,
    picked: bool,
    enabled: bool,
    built: &mut Built,
) -> Entity {
    let mut entity = commands.spawn((ChildOf(parent), button(fonts, label), pressed.clone()));
    if picked {
        entity.insert(UiButton::picked());
    }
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

#[allow(clippy::too_many_lines, reason = "one screen, top to bottom")]
#[allow(
    clippy::too_many_arguments,
    reason = "what the screen is built from, read where it is passed"
)]
fn spawn_hall(
    commands: &mut Commands,
    body: Entity,
    fonts: &UiFonts,
    db: &idle_content::ContentDb,
    snapshot: &Snapshot,
    picks: &Picks,
    typed: Option<String>,
    renaming: bool,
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
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::SPACE_M),
                ..default()
            },
        ))
        .id();

    // The guild: name, level, gold, roster; rename and the way out.
    let header = commands
        .spawn((
            ChildOf(root),
            Node {
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .id();
    let frame = commands
        .spawn((ChildOf(header), panel(fonts, guild.name.clone(), false)))
        .id();
    let padded = commands
        .spawn((
            ChildOf(frame),
            Node {
                padding: UiRect::all(px(theme::SPACE_M)),
                ..default()
            },
        ))
        .id();
    let row = commands.spawn((ChildOf(padded), wrap_row())).id();
    commands.spawn((
        ChildOf(row),
        theme::text(
            fonts,
            format!(
                "Guild level {}, {}, roster {} of {}",
                guild.level,
                money(guild.gold_copper),
                snapshot.roster.len(),
                guild.roster_cap
            ),
            theme::FONT_BODY,
            theme::TEXT,
        ),
    ));
    if renaming {
        let max = usize::from(db.tuning().guild.guild_name_rules.max);
        commands.spawn((
            ChildOf(row),
            text_field(fonts, typed.unwrap_or_else(|| guild.name.clone()), max),
            GuildNameField,
        ));
        hall_button(
            commands,
            row,
            fonts,
            "Save name",
            HallButton::SaveName,
            false,
            true,
            &mut built,
        );
        hall_button(
            commands,
            row,
            fonts,
            "Cancel",
            HallButton::CancelName,
            false,
            true,
            &mut built,
        );
    } else {
        hall_button(
            commands,
            row,
            fonts,
            "Rename",
            HallButton::Rename,
            false,
            true,
            &mut built,
        );
    }
    hall_button(
        commands,
        row,
        fonts,
        "Main menu",
        HallButton::Menu,
        false,
        true,
        &mut built,
    );

    let columns = commands
        .spawn((
            ChildOf(root),
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                column_gap: px(theme::SPACE_L),
                ..default()
            },
        ))
        .id();

    // The roster: a card per hero, with party and dismiss.
    let roster = column(commands, columns, fonts, "Roster", 36.0);
    let cards = commands.spawn((ChildOf(roster), wrap_row())).id();
    for hero in &snapshot.roster {
        let traits: Vec<String> = hero
            .traits
            .iter()
            .map(|t| name_of::<kind::Trait>(db, t, |d| d.name.clone()))
            .collect();
        let at = commands
            .spawn((
                ChildOf(cards),
                card(
                    fonts,
                    CardSpec {
                        image: Some(PortraitSource::Class {
                            class: hero.class.clone(),
                            race: hero.race.clone(),
                        }),
                        title: hero.name.clone(),
                        title_colour: theme::rarity_colour(hero.rarity),
                        subtitle: hero_line(db, hero),
                        body: format!("Traits: {}", traits.join(", ")),
                    },
                ),
            ))
            .id();
        let footer = commands.spawn((ChildOf(at), card_footer())).id();
        let member = picks.in_party(hero.id);
        let room = picks.party.len() < PARTY_SLOTS;
        hall_button(
            commands,
            footer,
            fonts,
            if member { "Leave party" } else { "Join party" },
            HallButton::Party(hero.id),
            member,
            member || room,
            &mut built,
        );
        hall_button(
            commands,
            footer,
            fonts,
            "Hero sheet",
            HallButton::Sheet(hero.id),
            false,
            true,
            &mut built,
        );
        hall_button(
            commands,
            footer,
            fonts,
            "Dismiss",
            HallButton::Dismiss(hero.id),
            false,
            hero.dismissable,
            &mut built,
        );
    }

    // The dungeons, open or not, and the modifiers.
    let dungeons = column(commands, columns, fonts, "Dungeons", 34.0);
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
            picks.dungeon.as_deref() == Some(dungeon.dungeon.as_str()),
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
        picks.modifier.is_none(),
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
            picks.modifier.as_deref() == Some(modifier.modifier.as_str()),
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

    // The party's slots, then Start.
    let party = column(commands, columns, fonts, "Party", 30.0);
    for slot in 0..PARTY_SLOTS {
        let line = picks
            .party
            .get(slot)
            .and_then(|id| snapshot.roster.iter().find(|h| h.id == *id))
            .map_or_else(
                || format!("{}. Random, found when the run starts", slot + 1),
                |hero| format!("{}. {}, {}", slot + 1, hero.name, hero_line(db, hero)),
            );
        commands.spawn((
            ChildOf(party),
            theme::text(fonts, line, theme::FONT_BODY, theme::TEXT),
        ));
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
    commands.spawn((
        ChildOf(party),
        theme::text(
            fonts,
            format!("{picked}, {modifier}"),
            theme::FONT_HEADING,
            theme::TEXT_TITLE,
        ),
    ));
    let problem = start_problem(snapshot, picks);
    hall_button(
        commands,
        party,
        fonts,
        "Start",
        HallButton::Start,
        false,
        problem.is_none(),
        &mut built,
    );
    if let Some(problem) = problem {
        commands.spawn((ChildOf(party), small(fonts, problem, theme::DOWNSIDE)));
    }
    built
}

/// A recruit waiting in the hub opens as a dialog until it is answered (ADR-0024 (1)).
fn show_recruit(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    mut session: ResMut<Session>,
    dialogs: Query<(Entity, &RecruitDialog)>,
    mut focus: ResMut<InputFocus>,
) {
    let pending = session.pending_choice().cloned();
    for (entity, dialog) in &dialogs {
        if pending.as_ref().map(|c| c.id) != Some(dialog.0) {
            commands.entity(entity).despawn();
        }
    }
    let Some(choice) = pending else {
        return;
    };
    if dialogs.iter().any(|(_, d)| d.0 == choice.id) || session.auto_pick_pending() {
        return;
    }
    let notes = ChoiceNotes::default();
    let view = session.view();
    let shown = layout(
        &choice,
        Facts {
            content: &content.0,
            roster: &view.roster,
            run: None,
            notes: &notes,
        },
    );
    let (root, first) = spawn_dialog(&mut commands, &fonts, &shown);
    commands
        .entity(root)
        .insert((DespawnOnExit(AppState::Hub), RecruitDialog(choice.id)));
    focus.0 = first;
}
