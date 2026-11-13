//! Hero creation (spec 10 §3.7, spec 07 §3.2, `[PRES-053]`): faction, race, class and spec pickers, a
//! name with a random button, appearance dials, a live preview through the renderer port, and then the
//! `StarterTrait` slate the sim asks once `CreateHero` is taken.
//!
//! [`form::Form`] holds the picks and offers only what content allows, so an invalid combination has
//! no button to press. The screen is rebuilt from the form whenever a pick moves; typing into the name
//! only updates the Create button and the line that says what is wrong with the name.
//!
//! The preview is a model spawned with no interior loaded, at the origin, with a camera of its own
//! (spec 10 §3.3): the stub stands its class-coloured capsule there, and wenilla its character, with the
//! last map's light or the default where none was loaded. Each look the dials reach is a new spawn.

pub mod form;

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::common::{ChoiceKind, Faction};
use idle_content::id::{ClassId, RaceId, SpecId};
use idle_render::{AnimationId, CameraPose, CharacterVisual, ModelHandle, Pose};
use idle_sim::events::CharacterLook;
use idle_sim::state::ChoiceId;

use crate::AppConfig;
use crate::choice_ui::{ChoiceNotes, Facts, layout, spawn_dialog};
use crate::render::ActiveRenderer;
use crate::scene::character_visual;
use crate::screens::{FatalReason, Intent};
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::ui::{
    Disabled, TextValue, UiButton, UiEvent, UiFonts, button, panel, text_field, theme, wrap_row,
};
use form::{Dial, Form, faction_label};

/// What a button on this screen does.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Faction(Faction),
    Race(RaceId),
    Class(ClassId),
    Spec(SpecId),
    Step { dial: Dial, forward: bool },
    RandomName,
    Create,
    Back,
}

/// The name's field.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameField;

/// The line under the name that says what is wrong with it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct NameProblem;

/// The pickers' column, rebuilt as a whole.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct CreationRoot;

/// The starter trait's dialog, for the choice it answers.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slate(pub ChoiceId);

/// The picks so far.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct CreationForm(pub Form);

/// The screen shows an older form and is rebuilt this frame.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Stale(bool);

/// The preview's model, and the look it was spawned for.
#[derive(Resource, Debug, Default)]
pub struct Preview {
    pub handle: Option<ModelHandle>,
    pub look: Option<CharacterVisual>,
    /// How many models the preview has spawned, for a test.
    pub spawns: u32,
}

/// Where the preview stands: at the port's origin, facing +x, toward the camera.
const PREVIEW_POSE: Pose = Pose {
    pos: [0.0, 0.0, 0.0],
    yaw: 0.0,
};

/// In front of it and a little above, aimed to its right (the port's -y) so it stands in the screen's
/// right half, clear of the pickers. 4.5 yards at 40° shows 3.3 yards of height, a tauren with room.
const PREVIEW_CAMERA: CameraPose = CameraPose {
    pos: [4.5, 0.0, 1.4],
    look_at: [0.0, -1.3, 1.0],
    fov_deg: 40.0,
    pull_in: false,
};

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Stale>()
        .init_resource::<Preview>()
        .add_systems(OnEnter(AppState::HeroCreation), open_creation)
        .add_systems(OnExit(AppState::HeroCreation), close_creation)
        .add_systems(
            Update,
            (
                read_picks,
                build_screen,
                show_name_state,
                show_slate,
                update_preview,
            )
                .chain()
                .run_if(in_state(AppState::HeroCreation)),
        );
}

fn open_creation(
    mut commands: Commands,
    content: Res<Content>,
    config: Res<AppConfig>,
    mut renderer: ResMut<ActiveRenderer>,
    mut stale: ResMut<Stale>,
    mut next: ResMut<NextState<AppState>>,
) {
    let Some(form) = Form::new(&content.0, config.seed.unwrap_or(0)) else {
        // The validator keeps every pack from this (spec 07 §5.1).
        commands.insert_resource(FatalReason(
            "content has no race with a class to play".to_owned(),
        ));
        next.set(AppState::FatalError);
        return;
    };
    commands.insert_resource(CreationForm(form));
    renderer.0.set_camera(PREVIEW_CAMERA, 0.0);
    stale.0 = true;
}

fn close_creation(
    mut commands: Commands,
    mut renderer: ResMut<ActiveRenderer>,
    mut preview: ResMut<Preview>,
    mut focus: ResMut<InputFocus>,
) {
    if let Some(handle) = preview.handle.take() {
        renderer.0.despawn(handle);
    }
    preview.look = None;
    commands.remove_resource::<CreationForm>();
    focus.0 = None;
}

/// A press moves the form, and pressing Create issues `CreateHero`. The sim says if it refuses.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn read_picks(
    mut events: MessageReader<UiEvent>,
    picks: Query<&Pick, Without<Disabled>>,
    fields: Query<&TextValue, With<NameField>>,
    content: Res<Content>,
    form: Option<ResMut<CreationForm>>,
    mut stale: ResMut<Stale>,
    mut intents: MessageWriter<Intent>,
) {
    let Some(mut form) = form else {
        events.clear();
        return;
    };
    let db = &content.0;
    for event in events.read() {
        match *event {
            UiEvent::Pressed(entity) => {
                let Ok(pick) = picks.get(entity) else {
                    continue;
                };
                let form = &mut form.0;
                let moved = match pick {
                    Pick::Faction(faction) => form.set_faction(db, *faction),
                    Pick::Race(race) => form.set_race(db, race),
                    Pick::Class(class) => form.set_class(db, class),
                    Pick::Spec(spec) => form.set_spec(db, spec),
                    Pick::Step { dial, forward } => {
                        form.step(db, *dial, *forward);
                        true
                    }
                    Pick::RandomName => {
                        form.random_name(db);
                        true
                    }
                    Pick::Create => {
                        intents.write(Intent::Issue(form.command()));
                        false
                    }
                    Pick::Back => {
                        intents.write(Intent::LeaveCreation);
                        false
                    }
                };
                stale.0 |= moved;
            }
            UiEvent::Edited(entity) => {
                if let Ok(value) = fields.get(entity) {
                    form.0.set_name(value.0.clone());
                }
            }
            UiEvent::TabChosen { .. } | UiEvent::Closed(_) | UiEvent::Answered { .. } => {}
        }
    }
}

/// The pickers, built anew from the form, the focus kept on the same pick.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn build_screen(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    form: Option<Res<CreationForm>>,
    mut stale: ResMut<Stale>,
    mut focus: ResMut<InputFocus>,
    roots: Query<Entity, With<CreationRoot>>,
    picks: Query<&Pick>,
    names: Query<(), With<NameField>>,
) {
    let Some(form) = form else {
        return;
    };
    if !stale.0 {
        return;
    }
    stale.0 = false;
    let kept = focus.0.and_then(|at| {
        if names.contains(at) {
            Some(None)
        } else {
            picks.get(at).ok().map(|pick| Some(pick.clone()))
        }
    });
    for root in &roots {
        commands.entity(root).despawn();
    }
    let built = spawn_pickers(&mut commands, &fonts, &content.0, &form.0);
    focus.0 = match kept {
        Some(None) => Some(built.name),
        Some(Some(pick)) => built
            .picks
            .iter()
            .find(|(p, _)| *p == pick)
            .map(|(_, at)| *at)
            .or(focus.0),
        None => None,
    };
}

/// What [`spawn_pickers`] made, to put the focus back on.
struct Built {
    picks: Vec<(Pick, Entity)>,
    name: Entity,
}

fn heading(fonts: &UiFonts, text: &str) -> impl Bundle {
    theme::text(fonts, text, theme::FONT_HEADING, theme::TEXT_DIM)
}

/// One picker: its heading and a row of buttons, the current one picked.
fn picker(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    title: &str,
    options: Vec<(String, Pick, bool)>,
    built: &mut Built,
) {
    commands.spawn((ChildOf(parent), heading(fonts, title)));
    let row = commands.spawn((ChildOf(parent), wrap_row())).id();
    for (label, pick, current) in options {
        let mut entity = commands.spawn((ChildOf(row), button(fonts, label), pick.clone()));
        if current {
            entity.insert(UiButton::picked());
        }
        built.picks.push((pick, entity.id()));
    }
}

fn spawn_pickers(commands: &mut Commands, fonts: &UiFonts, db: &ContentDb, form: &Form) -> Built {
    let root = commands
        .spawn((
            CreationRoot,
            DespawnOnExit(AppState::HeroCreation),
            Node {
                position_type: PositionType::Absolute,
                left: px(theme::SPACE_XL),
                top: px(theme::SPACE_XL),
                bottom: px(theme::SPACE_XL),
                width: px(theme::CREATION_WIDTH),
                max_width: percent(60),
                ..default()
            },
        ))
        .id();
    let frame = commands
        .spawn((ChildOf(root), panel(fonts, "Create your hero", false)))
        .id();
    let body = commands
        .spawn((
            ChildOf(frame),
            // `panel_body`'s column, scrolling where a small window cannot hold it all.
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_height: px(0),
                row_gap: px(theme::SPACE_S),
                padding: UiRect::all(px(theme::SPACE_M)),
                overflow: Overflow::scroll_y(),
                ..default()
            },
        ))
        .id();
    let mut built = Built {
        picks: Vec::new(),
        name: Entity::PLACEHOLDER,
    };

    let factions = Form::factions(db)
        .into_iter()
        .map(|f| {
            (
                faction_label(f).to_owned(),
                Pick::Faction(f),
                f == form.faction(),
            )
        })
        .collect();
    picker(commands, body, fonts, "Faction", factions, &mut built);
    let races = form
        .races(db)
        .into_iter()
        .map(|r| {
            (
                r.name.clone(),
                Pick::Race(r.id.clone()),
                &r.id == form.race(),
            )
        })
        .collect();
    picker(commands, body, fonts, "Race", races, &mut built);
    let classes = form
        .classes(db)
        .into_iter()
        .map(|c| {
            (
                c.name.clone(),
                Pick::Class(c.id.clone()),
                &c.id == form.class(),
            )
        })
        .collect();
    picker(commands, body, fonts, "Class", classes, &mut built);
    let specs = form
        .specs(db)
        .into_iter()
        .map(|s| {
            (
                s.name.clone(),
                Pick::Spec(s.id.clone()),
                &s.id == form.spec(),
            )
        })
        .collect();
    picker(commands, body, fonts, "Specialization", specs, &mut built);

    commands.spawn((ChildOf(body), heading(fonts, "Name")));
    let row = commands.spawn((ChildOf(body), wrap_row())).id();
    let max = usize::from(db.tuning().guild.name_rules.max);
    built.name = commands
        .spawn((ChildOf(row), text_field(fonts, form.name(), max), NameField))
        .id();
    let random = commands
        .spawn((ChildOf(row), button(fonts, "Random"), Pick::RandomName))
        .id();
    built.picks.push((Pick::RandomName, random));
    commands.spawn((
        ChildOf(body),
        NameProblem,
        theme::text(fonts, "", theme::FONT_SMALL, theme::DOWNSIDE),
    ));

    commands.spawn((ChildOf(body), heading(fonts, "Appearance")));
    for dial in form.dials(db) {
        let row = commands.spawn((ChildOf(body), wrap_row())).id();
        for forward in [false, true] {
            let pick = Pick::Step {
                dial: dial.dial,
                forward,
            };
            let mut entity = commands.spawn((
                ChildOf(row),
                button(fonts, if forward { ">" } else { "<" }),
                pick.clone(),
            ));
            if !dial.steppable {
                entity.insert(Disabled);
            }
            built.picks.push((pick, entity.id()));
            if !forward {
                commands.spawn((
                    ChildOf(row),
                    Node {
                        width: px(theme::FIELD_WIDTH),
                        ..default()
                    },
                    children![theme::text(
                        fonts,
                        format!("{}: {}", dial.dial.label(), dial.text),
                        theme::FONT_BODY,
                        theme::TEXT,
                    )],
                ));
            }
        }
    }

    let footer = commands.spawn((ChildOf(body), wrap_row())).id();
    for (label, pick) in [("Create", Pick::Create), ("Back", Pick::Back)] {
        let entity = commands
            .spawn((ChildOf(footer), button(fonts, label), pick.clone()))
            .id();
        built.picks.push((pick, entity));
    }
    built
}

/// Create is pressed only with a name the rules allow and no hero yet, and the line under the name says
/// why not. Back goes once the hero exists, as there is then no going back to the menu without one.
fn show_name_state(
    mut commands: Commands,
    content: Res<Content>,
    form: Option<Res<CreationForm>>,
    session: Option<Res<Session>>,
    buttons: Query<(Entity, &Pick, Has<Disabled>)>,
    mut problems: Query<&mut Text, With<NameProblem>>,
) {
    let Some(form) = form else {
        return;
    };
    let created = session.is_some_and(|s| s.phase() != idle_sim::Phase::NoGuild);
    let problem = form.0.name_problem(&content.0);
    for (entity, pick, disabled) in &buttons {
        let off = match pick {
            Pick::Create => created || problem.is_some(),
            Pick::Back => created,
            _ => continue,
        };
        if off && !disabled {
            commands.entity(entity).insert(Disabled);
        } else if !off && disabled {
            commands.entity(entity).remove::<Disabled>();
        }
    }
    for mut text in &mut problems {
        text.set_if_neq(Text(problem.clone().unwrap_or_default()));
    }
}

/// The sim asked the starter trait (spec 07 §3.2): its cards over the screen, until it is answered and
/// the hall opens (`screens::hero_creation`).
fn show_slate(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    session: Option<ResMut<Session>>,
    slates: Query<(Entity, &Slate)>,
    mut focus: ResMut<InputFocus>,
) {
    let Some(mut session) = session else {
        return;
    };
    let pending = session
        .pending_choice()
        .filter(|c| c.kind == ChoiceKind::StarterTrait)
        .cloned();
    for (entity, slate) in &slates {
        if pending.as_ref().map(|c| c.id) != Some(slate.0) {
            commands.entity(entity).despawn();
        }
    }
    let Some(choice) = pending else {
        return;
    };
    if slates.iter().any(|(_, slate)| slate.0 == choice.id) {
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
            pending_invites: crate::choice_ui::queue(view),
        },
    );
    let (root, first) = spawn_dialog(&mut commands, &fonts, &shown);
    commands
        .entity(root)
        .insert((DespawnOnExit(AppState::HeroCreation), Slate(choice.id)));
    focus.0 = first;
}

/// The look the form makes now, in the port's types, with nothing worn yet (starter gear is the sim's
/// to roll, once the hero exists).
pub fn preview_look(db: &ContentDb, form: &Form) -> CharacterVisual {
    character_visual(&CharacterLook {
        race_id: db.by_id(form.race()).map_or(0, |r| r.display.race_id),
        class: form.class().as_str().to_owned(),
        appearance: form.appearance(),
        gear: Default::default(),
    })
}

/// A new look is a new model: the old one goes, the new one stands where it stood.
fn update_preview(
    content: Res<Content>,
    form: Option<Res<CreationForm>>,
    mut renderer: ResMut<ActiveRenderer>,
    mut preview: ResMut<Preview>,
) {
    let Some(form) = form else {
        return;
    };
    let look = preview_look(&content.0, &form.0);
    if preview.look.as_ref() == Some(&look) {
        return;
    }
    if let Some(handle) = preview.handle.take() {
        renderer.0.despawn(handle);
    }
    let handle = renderer.0.spawn(&look, "", PREVIEW_POSE);
    renderer.0.play_animation(handle, AnimationId::STAND, true);
    preview.handle = Some(handle);
    preview.look = Some(look);
    preview.spawns += 1;
}

#[cfg(test)]
mod tests {
    use super::*;

    // Spec 10 §3.3: the preview stands in front of the camera, which looks to its right of it and down at
    // it, so it is in the screen's right half and its feet and head both show.
    #[test]
    fn the_preview_camera_frames_the_model() {
        let [cx, cy, cz] = PREVIEW_CAMERA.pos;
        let [lx, ly, lz] = PREVIEW_CAMERA.look_at;
        assert!(cx > PREVIEW_POSE.pos[0], "the camera is in front, on +x");
        assert!(
            ly < PREVIEW_POSE.pos[1],
            "it looks to the model's left, so the model is right"
        );
        assert!(lz > 0.0 && lz < cz);
        let distance = ((cx - lx).powi(2) + (cy - ly).powi(2) + (cz - lz).powi(2)).sqrt();
        let height = 2.0 * distance * (PREVIEW_CAMERA.fov_deg.to_radians() / 2.0).tan();
        assert!(height > 3.0, "a tauren fits: {height} yards");
    }
}
