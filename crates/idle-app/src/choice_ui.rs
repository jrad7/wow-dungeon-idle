//! Every `ChoiceKind` on screen (spec 10 §3.7, `[PRES-051]`).
//!
//! [`layout`] says what a choice looks like, as plain data with no Bevy, from the choice, the snapshot's
//! views and display data from content (`[PRES-050]`); its `match` has no wildcard, so a new kind does not
//! compile until it has a rendering here. [`screen_of`] says where each is shown: the overlay on the run's
//! scene (`Run::Choice`, `[PRES-002]`), the run summary's panels (`summary.rs`), or a hub screen.
//! [`spawn_layout`] builds a layout from the toolkit's widgets for whichever screen it is.
//!
//! A button's press is the answer, a `ResolveChoice` with the option's index and, for an invite into a
//! full roster, whom to dismiss (spec 07 §3.6). The sim says what is enabled; nothing here decides it.

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use idle_content::common::ChoiceKind;
use idle_content::id::kind;
use idle_content::progression::Quality;
use idle_content::run::{BoonCategory, Risk};
use idle_content::{ContentDb, DefOf};
use idle_render::IconRef;
use idle_sim::commands::ChoicePayload;
use idle_sim::events::BoonOfferView;
use idle_sim::snapshot::{CandidateView, HeroView, RunView, aura_lines};
use idle_sim::state::{ChoiceId, HeroId, OptionAction};
use idle_sim::{Choice, ChoiceContext, Command, EventKind};

use crate::player::Moves;
use crate::player::describe::money;
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::RunState;
use crate::tooltips::boon_tooltip;
use crate::ui::{
    CardSpec, Disabled, ModalStack, PortraitSource, ShowToast, TipLine, Tooltip, UiEvent, UiFonts,
    button, card, card_footer, theme, wrap_row,
};

/// Where a kind of choice is answered (`[PRES-051]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChoiceScreen {
    /// `Run::Choice`, over the scene.
    Overlay,
    /// A panel of the run summary's, as the run has ended (spec 10 §3.7 Run summary).
    Summary,
    /// Hero creation's trait slate (task 4.5.2).
    HeroCreation,
    /// The hub's Candidates tab (`candidates.rs`).
    Candidates,
    /// The boss loot pop-up over the run's scene (`loot_rolls.rs`, issue #7): every held item at once.
    LootRolls,
}

/// No wildcard: a new kind says where it goes (`[PRES-051]`).
pub const fn screen_of(kind: ChoiceKind) -> ChoiceScreen {
    match kind {
        ChoiceKind::BoonPick | ChoiceKind::EventDecision | ChoiceKind::Vendor => {
            ChoiceScreen::Overlay
        }
        ChoiceKind::LootRoll => ChoiceScreen::LootRolls,
        // Asked once the run is over, talent picks before the invite (spec 08 §3.3, spec 07 §3.6).
        ChoiceKind::TalentPick | ChoiceKind::Invite => ChoiceScreen::Summary,
        ChoiceKind::StarterTrait => ChoiceScreen::HeroCreation,
        ChoiceKind::OfflineRecruit => ChoiceScreen::Candidates,
    }
}

/// The overlay, and the button that takes the focus when it is on screen.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChoiceOverlay {
    first: Option<Entity>,
}

impl ChoiceOverlay {
    /// An overlay whose `first` button takes the focus back after `Esc` (the loot pop-up's too).
    pub const fn new(first: Option<Entity>) -> Self {
        Self { first }
    }
}

/// A button's answer: what pressing it sends.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum ChoiceAnswer {
    /// An option of a pending choice.
    Option {
        choice: ChoiceId,
        option: u8,
        /// Whom an invite into a full roster dismisses (spec 07 §3.6, `[GUILD-022]`).
        payload: Option<ChoicePayload>,
    },
    /// A queued candidate, answered from Candidates whenever the player likes (spec 07 §3.7,
    /// `[GUILD-054]`): no choice is pending for it.
    Candidate {
        hero: HeroId,
        accept: bool,
        /// Whom accepting into a full roster dismisses (`[GUILD-022]`).
        dismiss: Option<HeroId>,
    },
}

impl ChoiceAnswer {
    pub fn command(&self) -> Command {
        match self {
            Self::Option {
                choice,
                option,
                payload,
            } => Command::ResolveChoice {
                choice: *choice,
                option: *option,
                payload: payload.clone(),
            },
            Self::Candidate {
                hero,
                accept,
                dismiss,
            } => Command::AnswerCandidate {
                hero: *hero,
                accept: *accept,
                dismiss: *dismiss,
            },
        }
    }

    /// The choice and option this answers, if it answers a choice.
    pub const fn option(&self) -> Option<(ChoiceId, u8)> {
        match self {
            Self::Option { choice, option, .. } => Some((*choice, *option)),
            Self::Candidate { .. } => None,
        }
    }
}

/// What the log said about a choice that the choice itself does not repeat: the boons a slate offers,
/// and the event an `EventDecision` or a vendor comes from, each by the choice's id. It follows the log
/// as the sim sends it, not as the timeline lets it out: `BoonOffered` comes just after its
/// `ChoiceRequested`, which the timeline stops at. A save loaded mid-choice has neither, and the layout
/// falls back to the options' own labels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChoiceNotes {
    boons: Vec<(ChoiceId, Vec<BoonOfferView>)>,
    events: Vec<(ChoiceId, String)>,
    last_event: Option<String>,
}

impl ChoiceNotes {
    /// Follows the log, every event in order as the sim sends it.
    pub fn note(&mut self, event: &EventKind) {
        match event {
            EventKind::BoonOffered { choice, boons } => self.boons.push((*choice, boons.clone())),
            EventKind::EventTriggered { event } => self.last_event = Some(event.clone()),
            EventKind::ChoiceRequested { choice }
                if matches!(choice.kind, ChoiceKind::EventDecision | ChoiceKind::Vendor) =>
            {
                if let Some(event) = &self.last_event {
                    self.events.push((choice.id, event.clone()));
                }
            }
            EventKind::RunStarted { .. } => *self = Self::default(),
            _ => {}
        }
    }

    fn boons(&self, choice: ChoiceId) -> &[BoonOfferView] {
        self.boons
            .iter()
            .find(|(id, _)| *id == choice)
            .map_or(&[], |(_, boons)| boons)
    }

    fn event(&self, choice: ChoiceId) -> Option<&str> {
        self.events
            .iter()
            .find(|(id, _)| *id == choice)
            .map(|(_, event)| event.as_str())
    }
}

/// What a layout reads beside the choice.
#[derive(Clone, Copy)]
pub struct Facts<'a> {
    pub content: &'a ContentDb,
    pub roster: &'a [HeroView],
    pub run: Option<&'a RunView>,
    pub notes: &'a ChoiceNotes,
    /// The guild's queue, oldest first: an `OfflineRecruit` (auto-pick's, or an old save's) is about the
    /// first.
    pub pending_invites: &'a [CandidateView],
}

/// The guild's recruit queue in `view`, oldest first, for [`Facts::pending_invites`].
pub fn queue(view: &idle_sim::Snapshot) -> &[CandidateView] {
    view.guild.as_ref().map_or(&[][..], |g| &g.pending_invites)
}

/// How a line of text reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Dim,
    /// A boon's downside, in red (spec 10 §3.7).
    Bad,
    /// An item's quality colour. `[PRES-061]` The text says the quality too.
    Quality(Quality),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub tone: Tone,
}

impl Line {
    pub fn new(text: impl Into<String>, tone: Tone) -> Self {
        Self {
            text: text.into(),
            tone,
        }
    }
}

/// One button.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub label: String,
    /// As the sim says (`[RUN-012]`): a disabled option is shown greyed, and cannot be pressed.
    pub enabled: bool,
    pub answer: ChoiceAnswer,
}

/// One option: a card (a boon, a talent, a candidate) or a row, its lines, and its buttons. A candidate
/// into a full roster has one button per hero it could replace.
#[derive(Clone, Debug)]
pub struct Entry {
    /// What the card shows on hover (a boon's, spec 10 §3.8, from Phase 5).
    pub tooltip: Option<Vec<TipLine>>,
    pub card: Option<CardSpec>,
    pub lines: Vec<Line>,
    pub answers: Vec<Answer>,
}

/// A whole choice on screen.
#[derive(Clone, Debug)]
pub struct Layout {
    pub title: String,
    pub lines: Vec<Line>,
    pub entries: Vec<Entry>,
}

const fn title(kind: ChoiceKind) -> &'static str {
    match kind {
        ChoiceKind::BoonPick => "Choose a boon",
        ChoiceKind::EventDecision => "Decide what to do",
        ChoiceKind::Vendor => "A vendor offers wares",
        ChoiceKind::StarterTrait => "Choose a starting trait",
        ChoiceKind::Invite => "Invite one of the party",
        ChoiceKind::OfflineRecruit => "Consider a recruit",
        ChoiceKind::TalentPick => "Pick a talent",
        ChoiceKind::LootRoll => "Boss loot",
    }
}

pub(crate) const fn category_label(category: BoonCategory) -> &'static str {
    match category {
        BoonCategory::Offense => "Offense",
        BoonCategory::Defense => "Defense",
        BoonCategory::Healing => "Healing",
        BoonCategory::Utility => "Utility",
        BoonCategory::Cursed => "Cursed",
    }
}

const fn risk_label(risk: Risk) -> Option<&'static str> {
    match risk {
        Risk::None => None,
        Risk::Low => Some("Risk: low"),
        Risk::Medium => Some("Risk: medium"),
        Risk::High => Some("Risk: high"),
    }
}

fn def<'a, K: DefOf>(db: &'a ContentDb, id: &str) -> Option<&'a K::Def> {
    db.table::<K>().key_str(id).map(|key| db.get(key))
}

/// A content id's name, or the end of the id for one the pack does not have.
pub(crate) fn name_of<K: DefOf>(
    db: &ContentDb,
    id: &str,
    name: impl Fn(&K::Def) -> String,
) -> String {
    def::<K>(db, id).map_or_else(
        || id.rsplit(['.', ':']).next().unwrap_or(id).to_owned(),
        name,
    )
}

/// What a choice looks like (`[PRES-051]`). No wildcard on the kind.
pub fn layout(choice: &Choice, facts: Facts<'_>) -> Layout {
    let mut layout = Layout {
        title: title(choice.kind).to_owned(),
        lines: Vec::new(),
        entries: Vec::new(),
    };
    match choice.kind {
        ChoiceKind::BoonPick => boons(choice, facts, &mut layout),
        ChoiceKind::EventDecision => event(choice, facts, &mut layout),
        ChoiceKind::Vendor => vendor(choice, facts, &mut layout),
        ChoiceKind::TalentPick => talents(choice, facts, &mut layout),
        ChoiceKind::Invite => invite(choice, facts, &mut layout),
        ChoiceKind::StarterTrait => starter_traits(choice, facts, &mut layout),
        ChoiceKind::OfflineRecruit => offline_recruit(choice, facts, &mut layout),
        ChoiceKind::LootRoll => loot_roll(choice, facts, &mut layout),
    }
    layout
}

/// The options with the index `ResolveChoice` takes.
fn options(choice: &Choice) -> impl Iterator<Item = (u8, &idle_sim::state::ChoiceOption)> {
    choice
        .options
        .iter()
        .enumerate()
        .filter_map(|(at, option)| u8::try_from(at).ok().map(|at| (at, option)))
}

fn answer(choice: &Choice, at: u8, label: impl Into<String>) -> Answer {
    Answer {
        label: label.into(),
        enabled: choice.options[usize::from(at)].enabled,
        answer: ChoiceAnswer::Option {
            choice: choice.id,
            option: at,
            payload: None,
        },
    }
}

/// An option as a button with its own label, greyed if the sim says so.
fn plain(choice: &Choice, at: u8) -> Entry {
    let option = &choice.options[usize::from(at)];
    let mut lines = Vec::new();
    if !option.enabled {
        lines.push(Line::new("Unavailable", Tone::Dim));
    }
    Entry {
        tooltip: None,
        card: None,
        lines,
        answers: vec![answer(choice, at, option.label.clone())],
    }
}

/// 2–3 cards and Skip: icon, name in its category's colour, what the aura does, and its downside in red.
fn boons(choice: &Choice, facts: Facts<'_>, layout: &mut Layout) {
    let offers = facts.notes.boons(choice.id);
    for (at, option) in options(choice) {
        let offer = offers.get(usize::from(at));
        let boon = offer.and_then(|o| def::<kind::Boon>(facts.content, &o.boon));
        let entry = match (option.facts.action, boon) {
            (OptionAction::Take, Some(boon)) => {
                let mut lines = Vec::new();
                if let Some(downside) = offer.and_then(|o| o.downside.as_deref()) {
                    let name = name_of::<kind::Aura>(facts.content, downside, |d| d.name.clone());
                    lines.push(Line::new(format!("Downside: {name}"), Tone::Bad));
                    for line in aura_lines(facts.content, downside) {
                        lines.push(Line::new(line, Tone::Bad));
                    }
                }
                let downside = offer.and_then(|o| o.downside.as_deref());
                Entry {
                    tooltip: Some(boon_tooltip(facts.content, boon, downside)),
                    card: Some(CardSpec {
                        image: Some(PortraitSource::Icon(IconRef(boon.icon.clone()))),
                        title: boon.name.clone(),
                        title_colour: theme::boon_colour(boon.category),
                        subtitle: format!("{} boon", category_label(boon.category)),
                        body: aura_lines(facts.content, boon.aura.as_str()).join("\n"),
                    }),
                    lines,
                    answers: vec![answer(choice, at, "Take")],
                }
            }
            // A save loaded mid-choice has no `BoonOffered`: the option's own label and category.
            (OptionAction::Take, None) => match option.facts.category {
                Some(category) => Entry {
                    tooltip: None,
                    card: Some(CardSpec {
                        image: None,
                        title: option.label.clone(),
                        title_colour: theme::boon_colour(category),
                        subtitle: format!("{} boon", category_label(category)),
                        body: String::new(),
                    }),
                    lines: Vec::new(),
                    answers: vec![answer(choice, at, "Take")],
                },
                None => plain(choice, at),
            },
            (OptionAction::Decline | OptionAction::Queue, _) => plain(choice, at),
        };
        layout.entries.push(entry);
    }
}

/// Hero creation's slate (spec 07 §3.2): a card per trait, with its flavour and what its aura does. An
/// option names its trait only by the trait's name, which content keeps unique; one content no longer
/// knows is a plain button with that label.
fn starter_traits(choice: &Choice, facts: Facts<'_>, layout: &mut Layout) {
    layout
        .lines
        .push(Line::new("Your hero keeps it for life.", Tone::Dim));
    for (at, option) in options(choice) {
        let found = facts
            .content
            .table::<kind::Trait>()
            .iter()
            .map(|(_, t)| t)
            .find(|t| t.name == option.label);
        let entry = match found {
            Some(t) => Entry {
                tooltip: None,
                card: Some(CardSpec {
                    image: t
                        .icon
                        .clone()
                        .map(|icon| PortraitSource::Icon(IconRef(icon))),
                    title: t.name.clone(),
                    title_colour: theme::TEXT_TITLE,
                    subtitle: "Trait".to_owned(),
                    body: t.flavor.clone(),
                }),
                lines: t
                    .aura
                    .as_ref()
                    .map(|aura| aura_lines(facts.content, aura.as_str()))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|line| Line::new(line, Tone::Normal))
                    .collect(),
                answers: vec![answer(choice, at, format!("Choose {}", t.name))],
            },
            None => plain(choice, at),
        };
        layout.entries.push(entry);
    }
}

/// The event's text and a row per option, with its risk and cost.
fn event(choice: &Choice, facts: Facts<'_>, layout: &mut Layout) {
    if let Some(event) = facts
        .notes
        .event(choice.id)
        .and_then(|id| def::<kind::Event>(facts.content, id))
    {
        layout.title.clone_from(&event.name);
        layout
            .lines
            .push(Line::new(event.text.clone(), Tone::Normal));
    }
    for (at, option) in options(choice) {
        let mut entry = plain(choice, at);
        if let Some(risk) = option.facts.risk.and_then(risk_label) {
            entry.lines.push(Line::new(risk, Tone::Dim));
        }
        if let Some(cost) = option.facts.gold_cost_copper {
            entry
                .lines
                .push(Line::new(format!("Costs {}", money(cost)), Tone::Dim));
        }
        layout.entries.push(entry);
    }
}

/// The stock with prices, what the run can spend, and what cannot be bought greyed (ADR-0044 changes
/// only which, as the sim reports it).
fn vendor(choice: &Choice, facts: Facts<'_>, layout: &mut Layout) {
    if let Some(run) = facts.run {
        layout.lines.push(Line::new(
            format!("The run has {}.", money(run.gold_copper)),
            Tone::Normal,
        ));
    }
    for (at, option) in options(choice) {
        let mut entry = plain(choice, at);
        if let Some(cost) = option.facts.gold_cost_copper {
            entry.lines.insert(0, Line::new(money(cost), Tone::Dim));
        }
        layout.entries.push(entry);
    }
}

/// The held item's name, then Need, Greed and Pass as plain buttons.
fn loot_roll(choice: &Choice, facts: Facts<'_>, layout: &mut Layout) {
    if let Some(ChoiceContext::LootRoll { item, .. }) = &choice.context {
        let name = facts
            .content
            .by_id(item)
            .map_or_else(|| item.as_str().to_owned(), |d| d.name.clone());
        layout.lines.push(Line::new(name, Tone::Normal));
    }
    for (at, _) in options(choice) {
        layout.entries.push(plain(choice, at));
    }
}

/// Whose pick and which tier, from the choice's `context`, and a card per talent.
fn talents(choice: &Choice, facts: Facts<'_>, layout: &mut Layout) {
    let picker = match &choice.context {
        Some(ChoiceContext::TalentPick { hero, tier }) => {
            let hero = facts.roster.iter().find(|h| h.id == *hero);
            if let Some(hero) = hero {
                layout.title = format!("Pick a talent for {}", hero.name);
            }
            layout
                .lines
                .push(Line::new(format!("Tier {tier}"), Tone::Normal));
            hero.map(|h| (h.spec.as_str(), *tier))
        }
        Some(ChoiceContext::LootRoll { .. }) | None => None,
    };
    for (at, option) in options(choice) {
        let talent = picker.and_then(|(spec, tier)| {
            facts
                .content
                .table::<kind::Talent>()
                .iter()
                .map(|(_, d)| d)
                .find(|d| d.spec.as_str() == spec && d.tier == tier && d.name == option.label)
        });
        let entry = match talent {
            Some(talent) => Entry {
                tooltip: None,
                card: Some(CardSpec {
                    image: Some(PortraitSource::Icon(IconRef(talent.icon.clone()))),
                    title: talent.name.clone(),
                    title_colour: theme::TEXT_TITLE,
                    subtitle: format!("Tier {} talent", talent.tier),
                    body: talent.description.clone(),
                }),
                lines: Vec::new(),
                answers: vec![answer(choice, at, "Pick")],
            },
            None => plain(choice, at),
        };
        layout.entries.push(entry);
    }
}

/// A card per random (`RunView.randoms`, the accept options' order) and Decline. Into a full roster, each
/// card has a button per hero who may be dismissed to make room, which is the payload (spec 07 §3.6).
fn invite(choice: &Choice, facts: Facts<'_>, layout: &mut Layout) {
    let randoms = facts.run.map_or(&[][..], |run| &run.randoms);
    let mut next = 0;
    if choice.options.iter().any(|o| o.facts.requires_dismiss) {
        layout.lines.push(Line::new(
            "The roster is full: inviting someone means dismissing a hero.",
            Tone::Normal,
        ));
    }
    for (at, option) in options(choice) {
        let entry = match (option.facts.action, option.facts.candidate) {
            (OptionAction::Take, Some(_)) => {
                let hero = randoms.get(next);
                next += 1;
                match hero {
                    Some(hero) => candidate_card(choice, at, hero, facts, "Invite"),
                    None => plain(choice, at),
                }
            }
            (OptionAction::Take | OptionAction::Queue | OptionAction::Decline, _) => {
                plain(choice, at)
            }
        };
        layout.entries.push(entry);
    }
}

/// A queued recruit (spec 07 §3.7): the oldest candidate's card, answered with Accept (one button per
/// hero it could replace when the roster is full) or Reject. A queue that does not start with the
/// option's hero, which a save from elsewhere could hold, falls back to the options' own labels.
fn offline_recruit(choice: &Choice, facts: Facts<'_>, layout: &mut Layout) {
    if choice.options.iter().any(|o| o.facts.requires_dismiss) {
        layout.lines.push(Line::new(
            "The roster is full: accepting means dismissing a hero.",
            Tone::Normal,
        ));
    }
    for (at, option) in options(choice) {
        let entry = match option.facts.action {
            OptionAction::Take => match facts
                .pending_invites
                .first()
                .filter(|c| c.hero.name == option.label)
            {
                Some(candidate) => candidate_card(choice, at, &candidate.hero, facts, "Accept"),
                None => plain(choice, at),
            },
            OptionAction::Decline | OptionAction::Queue => plain(choice, at),
        };
        layout.entries.push(entry);
    }
}

/// A candidate's card: portrait, name in its rarity's colour, level, rarity, spec and class, traits.
pub fn candidate_spec(db: &ContentDb, hero: &HeroView) -> CardSpec {
    let spec = name_of::<kind::Spec>(db, &hero.spec, |d| d.name.clone());
    let class = name_of::<kind::Class>(db, &hero.class, |d| d.name.clone());
    let traits: Vec<String> = hero
        .traits
        .iter()
        .map(|t| name_of::<kind::Trait>(db, t, |d| d.name.clone()))
        .collect();
    CardSpec {
        image: Some(PortraitSource::Class {
            class: hero.class.clone(),
            race: hero.race.clone(),
        }),
        title: hero.name.clone(),
        title_colour: theme::rarity_colour(hero.rarity),
        subtitle: format!(
            "Level {} {} {spec} {class}",
            hero.level,
            theme::rarity_label(hero.rarity)
        ),
        body: format!("Traits: {}", traits.join(", ")),
    }
}

/// `verb` is the button's word: "Invite" after a run, "Accept" for a queued recruit.
fn candidate_card(choice: &Choice, at: u8, hero: &HeroView, facts: Facts<'_>, verb: &str) -> Entry {
    let option = &choice.options[usize::from(at)];
    let answers = if option.facts.requires_dismiss {
        let mut answers: Vec<Answer> = facts
            .roster
            .iter()
            // `DismissHero`'s rules: not the created hero, not on a mission (`[GUILD-041]`).
            .filter(|h| h.dismissable && h.busy.is_none())
            .map(|h| Answer {
                label: format!("{verb}, dismissing {}", h.name),
                enabled: option.enabled,
                answer: ChoiceAnswer::Option {
                    choice: choice.id,
                    option: at,
                    payload: Some(ChoicePayload::Dismiss(h.id)),
                },
            })
            .collect();
        if answers.is_empty() {
            let mut none = answer(choice, at, format!("{verb} (no one can be dismissed)"));
            none.enabled = false;
            answers.push(none);
        }
        answers
    } else {
        vec![answer(choice, at, verb)]
    };
    Entry {
        tooltip: None,
        card: Some(candidate_spec(facts.content, hero)),
        lines: Vec::new(),
        answers,
    }
}

fn tone_colour(tone: Tone) -> Color {
    match tone {
        Tone::Normal => theme::TEXT,
        Tone::Dim => theme::TEXT_DIM,
        Tone::Bad => theme::DOWNSIDE,
        Tone::Quality(quality) => theme::quality_colour(quality),
    }
}

pub(crate) fn spawn_lines(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    lines: &[Line],
) {
    for line in lines {
        commands.spawn((
            ChildOf(parent),
            theme::text(
                fonts,
                line.text.clone(),
                theme::FONT_BODY,
                tone_colour(line.tone),
            ),
        ));
    }
}

fn spawn_answers(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    answers: &[Answer],
    first: &mut Option<Entity>,
) {
    for answer in answers {
        let mut entity = commands.spawn((
            ChildOf(parent),
            button(fonts, answer.label.clone()),
            answer.answer.clone(),
        ));
        if answer.enabled {
            *first = first.or(Some(entity.id()));
        } else {
            entity.insert(Disabled);
        }
    }
}

/// Builds `layout` under `parent`: its title and lines, the cards in a row, the rest under them. Hands
/// back the first enabled button, for the focus.
pub fn spawn_layout(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    layout: &Layout,
) -> Option<Entity> {
    commands.spawn((
        ChildOf(parent),
        theme::text(
            fonts,
            layout.title.clone(),
            theme::FONT_TITLE,
            theme::TEXT_TITLE,
        ),
    ));
    spawn_lines(commands, parent, fonts, &layout.lines);
    let mut first = None;
    let has_cards = layout.entries.iter().any(|e| e.card.is_some());
    let cards = has_cards.then(|| commands.spawn((ChildOf(parent), wrap_row())).id());
    for entry in &layout.entries {
        match (&entry.card, cards) {
            (Some(spec), Some(row)) => {
                let card = commands
                    .spawn((ChildOf(row), card(fonts, spec.clone())))
                    .id();
                if let Some(tip) = &entry.tooltip {
                    commands.entity(card).insert(Tooltip(tip.clone()));
                }
                spawn_lines(commands, card, fonts, &entry.lines);
                let footer = commands.spawn((ChildOf(card), card_footer())).id();
                spawn_answers(commands, footer, fonts, &entry.answers, &mut first);
            }
            _ => {
                let row = commands
                    .spawn((
                        ChildOf(parent),
                        Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: px(theme::SPACE_XS),
                            ..default()
                        },
                    ))
                    .id();
                spawn_answers(commands, row, fonts, &entry.answers, &mut first);
                spawn_lines(commands, row, fonts, &entry.lines);
            }
        }
    }
    first
}

/// Builds nothing for a choice already answered, which is auto-pick's every choice and closes next frame.
pub(crate) fn open_overlay(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    moves: Res<Moves>,
    content: Res<Content>,
    mut session: ResMut<Session>,
    mut focus: ResMut<InputFocus>,
) {
    let Some(choice) = moves.open_choice().cloned() else {
        return;
    };
    if session.pending_choice().map(|pending| pending.id) != Some(choice.id)
        || screen_of(choice.kind) != ChoiceScreen::Overlay
    {
        // A `LootRoll` is the loot pop-up's (`loot_rolls::open_popup`).
        return;
    }
    let view = session.view();
    let layout = layout(
        &choice,
        Facts {
            content: &content.0,
            roster: &view.roster,
            run: view.run.as_ref(),
            notes: moves.notes(),
            pending_invites: queue(view),
        },
    );
    let (root, first) = spawn_dialog(&mut commands, &fonts, &layout);
    commands
        .entity(root)
        .insert((DespawnOnExit(RunState::Choice), ChoiceOverlay { first }));
    focus.0 = first;
}

/// A choice in a dialog over the whole screen, which takes every click meant for what is under it and
/// keeps the focus inside. Hands back the root, for the caller's scope, and the first enabled button.
pub(crate) fn spawn_dialog(
    commands: &mut Commands,
    fonts: &UiFonts,
    layout: &Layout,
) -> (Entity, Option<Entity>) {
    let root = commands
        .spawn((
            TabGroup::modal(),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(theme::BACKDROP),
            FocusPolicy::Block,
            Interaction::default(),
            GlobalZIndex(theme::Z_OVERLAY),
        ))
        .id();
    let dialog = commands
        .spawn((
            ChildOf(root),
            Node {
                flex_direction: FlexDirection::Column,
                min_width: px(theme::MODAL_WIDTH),
                max_width: percent(90),
                row_gap: px(theme::SPACE_M),
                padding: UiRect::all(px(theme::SPACE_L)),
                border: UiRect::all(px(theme::BORDER_WIDTH)),
                ..default()
            },
            BackgroundColor(theme::PANEL),
            BorderColor::all(theme::BORDER),
            crate::ui::Skin::Dialog,
        ))
        .id();
    let first = spawn_layout(commands, dialog, fonts, layout);
    (root, first)
}

pub(crate) fn close_overlay(mut focus: ResMut<InputFocus>) {
    focus.0 = None;
}

/// A button's press is the answer, on the overlay or the summary. If the sim refuses it, the command path
/// says why (`[PRES-111]`).
pub(crate) fn read_answers(
    mut events: MessageReader<UiEvent>,
    answers: Query<&ChoiceAnswer>,
    mut intents: MessageWriter<Intent>,
) {
    for event in events.read() {
        if let UiEvent::Pressed(entity) = event
            && let Ok(answer) = answers.get(*entity)
        {
            intents.write(Intent::Issue(answer.command()));
        }
    }
}

/// `[PRES-062]` `Esc` closes the topmost overlay, but this one cannot go until it is answered
/// (`[SIM-002]`), so it steps aside to show the scene, the sim still waiting, and `Esc` brings it back.
pub(crate) fn read_escape(
    keys: Res<ButtonInput<KeyCode>>,
    stack: Res<ModalStack>,
    mut overlays: Query<(&ChoiceOverlay, &mut Visibility)>,
    mut focus: ResMut<InputFocus>,
    mut toasts: MessageWriter<ShowToast>,
) {
    if !keys.just_pressed(KeyCode::Escape) || stack.any() {
        return;
    }
    for (overlay, mut visibility) in &mut overlays {
        if *visibility == Visibility::Hidden {
            *visibility = Visibility::Inherited;
            focus.0 = overlay.first;
        } else {
            *visibility = Visibility::Hidden;
            focus.0 = None;
            toasts.write(ShowToast::info("Esc brings the choice back."));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use idle_sim::Snapshot;
    use idle_sim::state::{CandidateFacts, ChoiceOption, HeroId, OptionFacts};

    use super::*;
    use crate::ui::TipTone;

    fn db() -> Arc<ContentDb> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        Arc::new(idle_content::load_dir(path).expect("the base pack"))
    }

    /// A guild of one, its hero's starter trait taken.
    fn founded(db: &Arc<ContentDb>) -> Session {
        let mut game = Session::new(db.clone(), 6);
        game.apply(founded_command()).expect("hero");
        let trait_choice = game.pending_choice().expect("the trait slate").id;
        game.apply(Command::ResolveChoice {
            choice: trait_choice,
            option: 0,
            payload: None,
        })
        .expect("a trait");
        game
    }

    fn founded_command() -> Command {
        serde_json::from_str(
            r#"{ "CreateHero": {
                "name": "Layout", "race": "race:orc", "class": "class:warrior",
                "spec": "spec:warrior.protection",
                "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
            } }"#,
        )
        .expect("the command parses")
    }

    fn option(label: &str, facts: OptionFacts) -> ChoiceOption {
        ChoiceOption {
            label: label.to_owned(),
            enabled: true,
            facts,
        }
    }

    fn choice(kind: ChoiceKind, options: Vec<ChoiceOption>) -> Choice {
        Choice {
            id: ChoiceId(7),
            kind,
            options,
            context: None,
        }
    }

    fn facts<'a>(db: &'a ContentDb, snapshot: &'a Snapshot, notes: &'a ChoiceNotes) -> Facts<'a> {
        Facts {
            content: db,
            roster: &snapshot.roster,
            run: snapshot.run.as_ref(),
            notes,
            pending_invites: queue(snapshot),
        }
    }

    // [PRES-051] Every kind has a screen, and the ones the run shows are the overlay's or the summary's.
    #[test]
    fn every_kind_has_a_screen() {
        for kind in [
            ChoiceKind::BoonPick,
            ChoiceKind::EventDecision,
            ChoiceKind::Vendor,
            ChoiceKind::StarterTrait,
            ChoiceKind::Invite,
            ChoiceKind::OfflineRecruit,
            ChoiceKind::TalentPick,
            ChoiceKind::LootRoll,
        ] {
            let screen = screen_of(kind);
            let in_run = matches!(
                screen,
                ChoiceScreen::Overlay | ChoiceScreen::Summary | ChoiceScreen::LootRolls
            );
            assert_eq!(
                in_run,
                !matches!(kind, ChoiceKind::StarterTrait | ChoiceKind::OfflineRecruit),
                "{kind:?}"
            );
            let one = choice(kind, vec![option("Only", OptionFacts::default())]);
            let db = db();
            let snapshot = Session::new(db.clone(), 1).snapshot();
            let notes = ChoiceNotes::default();
            let shown = layout(&one, facts(&db, &snapshot, &notes));
            assert!(!shown.title.is_empty());
            assert_eq!(shown.entries.len(), 1, "{kind:?}");
        }
    }

    // [PRES-051] spec 07 §3.2: the starter slate is a card per trait, its flavour and its aura's lines,
    // each answered by its own option; a label content does not know is a plain button.
    #[test]
    fn the_starter_slate_is_a_card_per_trait() {
        let db = db();
        let mut game = Session::new(db.clone(), 6);
        game.apply(founded_command()).expect("hero");
        let slate = game.pending_choice().cloned().expect("the trait slate");
        assert_eq!(slate.kind, ChoiceKind::StarterTrait);
        let snapshot = game.snapshot();
        let notes = ChoiceNotes::default();
        let shown = layout(&slate, facts(&db, &snapshot, &notes));
        assert_eq!(shown.entries.len(), slate.options.len());
        for (at, (entry, option)) in shown.entries.iter().zip(&slate.options).enumerate() {
            let card = entry.card.as_ref().expect("a card");
            assert_eq!(card.title, option.label);
            assert_eq!(entry.answers.len(), 1);
            assert_eq!(
                entry.answers[0]
                    .answer
                    .option()
                    .map(|(_, o)| usize::from(o)),
                Some(at)
            );
            assert_eq!(entry.answers[0].label, format!("Choose {}", option.label));
        }
        assert!(
            shown.entries.iter().any(|e| !e.lines.is_empty()),
            "an aura says what it does"
        );
        let unknown = choice(
            ChoiceKind::StarterTrait,
            vec![option("Nonesuch", OptionFacts::default())],
        );
        let shown = layout(&unknown, facts(&db, &snapshot, &notes));
        assert!(shown.entries[0].card.is_none());
        assert_eq!(shown.entries[0].answers[0].label, "Nonesuch");
    }

    // [PRES-051] spec 10 §3.7: a boon slate is a card each, from its `BoonOffered`, name in the category's
    // colour with the category in words (`[PRES-061]`), the aura's lines, the downside in red, and Skip.
    #[test]
    fn a_boon_slate_is_cards_and_skip() {
        let db = db();
        let snapshot = Session::new(db.clone(), 1).snapshot();
        let (_, cursed) = db
            .table::<kind::Boon>()
            .iter()
            .find(|(_, b)| b.downside.is_some())
            .expect("a boon with a downside");
        let (_, plain_boon) = db
            .table::<kind::Boon>()
            .iter()
            .find(|(_, b)| b.downside.is_none())
            .expect("a boon without");
        let mut notes = ChoiceNotes::default();
        notes.note(&EventKind::BoonOffered {
            choice: ChoiceId(7),
            boons: [plain_boon, cursed]
                .iter()
                .map(|b| BoonOfferView {
                    boon: b.id.as_str().to_owned(),
                    downside: b.downside.as_ref().map(|d| d.as_str().to_owned()),
                })
                .collect(),
        });
        let take = |boon: &idle_content::run::BoonDef| OptionFacts {
            category: Some(boon.category),
            ..OptionFacts::default()
        };
        let skip = OptionFacts {
            action: OptionAction::Decline,
            ..OptionFacts::default()
        };
        let slate = choice(
            ChoiceKind::BoonPick,
            vec![
                option(&plain_boon.name, take(plain_boon)),
                option(&cursed.name, take(cursed)),
                option("Skip", skip),
            ],
        );
        let shown = layout(&slate, facts(&db, &snapshot, &notes));
        assert_eq!(shown.entries.len(), 3);
        let card = shown.entries[0].card.as_ref().expect("a card");
        assert_eq!(card.title, plain_boon.name);
        assert_eq!(card.title_colour, theme::boon_colour(plain_boon.category));
        assert!(card.subtitle.contains(category_label(plain_boon.category)));
        assert_eq!(
            card.body,
            aura_lines(&db, plain_boon.aura.as_str()).join("\n")
        );
        assert!(!card.body.is_empty(), "what the aura does");
        let downside = &shown.entries[1].lines;
        assert!(downside[0].text.starts_with("Downside: "));
        assert!(downside.iter().all(|line| line.tone == Tone::Bad));
        assert!(shown.entries[2].card.is_none());
        assert_eq!(shown.entries[2].answers[0].label, "Skip");

        // [PRES-063] Spec 10 §3.8, from Phase 5: each card's tooltip is `boon_tooltip` of the boon and the
        // downside its offer drew; Skip has none.
        let tip = |at: usize| shown.entries[at].tooltip.clone().expect("a tooltip");
        assert_eq!(tip(0), boon_tooltip(&db, plain_boon, None));
        let cursed_tip = tip(1);
        assert_eq!(
            cursed_tip,
            boon_tooltip(&db, cursed, cursed.downside.as_ref().map(|d| d.as_str()))
        );
        assert_eq!(cursed_tip[0].text, cursed.name);
        assert!(
            cursed_tip
                .iter()
                .any(|line| line.text.starts_with("Downside: ") && line.tone == TipTone::Bad),
            "{cursed_tip:?}"
        );
        assert!(tip(0).iter().any(|line| line.tone == TipTone::Good));
        assert!(shown.entries[2].tooltip.is_none());
        let options: Vec<u8> = shown
            .entries
            .iter()
            .filter_map(|e| e.answers[0].answer.option().map(|(_, o)| o))
            .collect();
        assert_eq!(options, [0, 1, 2]);

        // Another choice's slate is not this one's.
        let other = Choice {
            id: ChoiceId(8),
            ..slate
        };
        assert!(
            layout(&other, facts(&db, &snapshot, &notes)).entries[0]
                .card
                .as_ref()
                .is_some_and(|c| c.image.is_none())
        );
    }

    // [RUN-012] An option the sim disabled is greyed and says so; the vendor shows prices and the run's gold.
    #[test]
    fn the_vendor_greys_what_the_sim_disabled() {
        let db = db();
        let snapshot = Session::new(db.clone(), 1).snapshot();
        let notes = ChoiceNotes::default();
        let priced = |copper| OptionFacts {
            gold_cost_copper: Some(copper),
            ..OptionFacts::default()
        };
        let mut dear = option("Swiftness Potion", priced(12_345));
        dear.enabled = false;
        let wares = choice(
            ChoiceKind::Vendor,
            vec![
                option("Elixir of Wisdom", priced(250)),
                dear,
                option("Leave", OptionFacts::default()),
            ],
        );
        let shown = layout(&wares, facts(&db, &snapshot, &notes));
        assert_eq!(shown.entries[0].lines[0].text, "2s 50c");
        assert!(shown.entries[0].answers[0].enabled);
        assert!(!shown.entries[1].answers[0].enabled);
        assert_eq!(shown.entries[1].lines[0].text, "1g 23s 45c");
        assert_eq!(shown.entries[1].lines[1].text, "Unavailable");
    }

    // [PRES-051] spec 07 §3.6: into a full roster, each candidate has a button per hero who may go, and
    // its answer carries the dismissal; the created hero is never one (`[GUILD-004]`).
    #[test]
    fn an_invite_into_a_full_roster_names_whom_to_dismiss() {
        let db = db();
        let game = founded(&db);
        let mut snapshot = game.snapshot();
        let mut second = snapshot.roster[0].clone();
        second.id = HeroId(9);
        second.name = "Second".to_owned();
        second.dismissable = true;
        snapshot.roster.push(second);
        let notes = ChoiceNotes::default();
        let candidate = OptionFacts {
            candidate: Some(CandidateFacts {
                rarity: idle_content::common::Rarity::Rare,
                role_needed: false,
                level: 13,
                trait_count: 1,
            }),
            requires_dismiss: true,
            ..OptionFacts::default()
        };
        let decline = OptionFacts {
            action: OptionAction::Decline,
            ..OptionFacts::default()
        };
        let invite = choice(
            ChoiceKind::Invite,
            vec![option("Someone", candidate), option("Decline", decline)],
        );
        let shown = layout(&invite, facts(&db, &snapshot, &notes));
        assert!(shown.lines[0].text.contains("roster is full"));
        // No run, so no card to show; the option still has its buttons.
        let answers = &shown.entries[0].answers;
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0].label, "Someone");

        let mut run_snapshot = snapshot.clone();
        let mut random = snapshot.roster[0].clone();
        random.name = "Someone".to_owned();
        run_snapshot.run = Some(RunView {
            randoms: vec![random],
            ..founded_run_view(&db)
        });
        let shown = layout(&invite, facts(&db, &run_snapshot, &notes));
        let entry = &shown.entries[0];
        let card = entry.card.as_ref().expect("a candidate card");
        assert_eq!(card.title, "Someone");
        assert!(card.body.starts_with("Traits: "), "{}", card.body);
        assert_eq!(entry.answers.len(), 1, "the created hero cannot go");
        assert_eq!(entry.answers[0].label, "Invite, dismissing Second");
        assert_eq!(
            entry.answers[0].answer.command(),
            Command::ResolveChoice {
                choice: ChoiceId(7),
                option: 0,
                payload: Some(ChoicePayload::Dismiss(HeroId(9))),
            }
        );
        assert!(matches!(
            shown.entries[1].answers[0].answer,
            ChoiceAnswer::Option { payload: None, .. }
        ));
    }

    /// A run view to build on, from a real run.
    fn founded_run_view(db: &Arc<ContentDb>) -> RunView {
        let mut game = founded(db);
        game.apply(
            serde_json::from_str(
                r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
            )
            .expect("the command parses"),
        )
        .expect("a run");
        game.snapshot().run.expect("the run")
    }
}
