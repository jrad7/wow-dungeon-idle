//! The boss loot pop-up (issue #7, spec 10 §3.7 "Boss loot", `[PRES-113]`): with auto-pick off, a
//! boss's held drops (`RunView.loot_rolls`, spec 08 §3.7) are shown together, a card each, and the
//! player picks Roll or Pass per item, then confirms once.
//!
//! The sim asks one `LootRoll` per item, in drop order. [`LootPicks`] keeps the player's answers by
//! item, so once the batch is confirmed [`answer_loot_rolls`] answers each `LootRoll` the sim asks in
//! turn with a `ResolveChoice`, and the pop-up is not shown again for the batch's later items. Who may
//! roll, what Roll can do and who wins are all the sim's (`[ARCH-040]`): Roll is offered only where the
//! sim enabled it.
//!
//! [`model`] is plain data with no Bevy, as `hud/model.rs` is; [`spawn_popup`] builds it from the
//! toolkit's widgets.

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use idle_content::ContentDb;
use idle_content::common::ChoiceKind;
use idle_content::progression::Quality;
use idle_content::run::{BossNode, Node as DungeonNode};
use idle_render::IconRef;
use idle_sim::snapshot::RunView;
use idle_sim::state::{ChoiceId, ItemInstanceId};
use idle_sim::{Choice, ChoiceContext, Command};

use crate::choice_ui::ChoiceOverlay;
use crate::player::Moves;
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::RunState;
use crate::tooltips::item_icon;
use crate::ui::{Disabled, PortraitSource, UiButton, UiEvent, UiFonts, button, portrait, theme};

/// One held item's card.
#[derive(Clone, Debug, PartialEq)]
pub struct LootCard {
    pub item: ItemInstanceId,
    pub name: String,
    pub icon: Option<IconRef>,
    pub quality: Option<Quality>,
    /// Quality in words and the slot (`[PRES-061]`: the colour never alone).
    pub kind_line: String,
    /// "Upgrade for NAME" for each guild hero it would improve.
    pub upgrades: Vec<String>,
    /// Who may roll, guild heroes first, then randoms.
    pub rollers: Vec<RollerLine>,
    /// The sim enabled Roll: some guild hero may roll on it.
    pub can_roll: bool,
}

/// A name on a card's "may roll" list; randoms are shown dimmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RollerLine {
    pub name: String,
    pub class: String,
    pub is_guild: bool,
}

/// The whole pop-up.
#[derive(Clone, Debug, PartialEq)]
pub struct LootPopup {
    pub title: String,
    pub cards: Vec<LootCard>,
}

/// What the cards say when a guild hero can do nothing with the item.
pub const NO_HERO_CAN_USE: &str = "None of your heroes can use this";

/// The pop-up for the held items, in drop order (`[PRES-113]`).
pub fn model(content: &ContentDb, run: &RunView) -> LootPopup {
    let title = boss_name(content, run)
        .map_or_else(|| "Boss defeated!".to_owned(), |b| format!("{b} defeated!"));
    let cards = run
        .loot_rolls
        .iter()
        .map(|held| {
            let item = &held.item;
            let quality = item.quality;
            let mut kind_line =
                quality.map_or_else(String::new, |q| theme::quality_label(q).to_owned());
            if let Some(kind) = item.slot_kind {
                if !kind_line.is_empty() {
                    kind_line += " ";
                }
                kind_line += crate::tooltips::slot_kind_label(kind);
            }
            let mut rollers: Vec<RollerLine> = held
                .rollers
                .iter()
                .map(|r| RollerLine {
                    name: r.name.clone(),
                    class: r.class.clone(),
                    is_guild: r.is_guild,
                })
                .collect();
            rollers.sort_by_key(|r| !r.is_guild);
            LootCard {
                item: item.id,
                name: item.name.clone().unwrap_or_else(|| item.item.clone()),
                icon: item_icon(item),
                quality,
                kind_line,
                upgrades: held
                    .rollers
                    .iter()
                    .filter(|r| r.upgrade.is_some())
                    .map(|r| format!("Upgrade for {}", r.name))
                    .collect(),
                rollers,
                can_roll: held.guild_can_roll,
            }
        })
        .collect();
    LootPopup { title, cards }
}

/// The boss whose node the run is at: the last pack of its node, by name, else its first creature's.
fn boss_name(content: &ContentDb, run: &RunView) -> Option<String> {
    let dungeon = content.by_id(&idle_content::id::DungeonId::new(&run.dungeon).ok()?)?;
    let segment = dungeon.segments.get(usize::from(run.segment_index))?;
    let pack = match segment.node.as_ref()? {
        DungeonNode::Boss(BossNode::Single(pack)) => pack,
        DungeonNode::Boss(BossNode::Sequence(packs)) => packs.last()?,
        _ => return None,
    };
    let pack = content.by_id(pack)?;
    pack.name.clone().or_else(|| {
        let unit = pack.units.first()?;
        content.by_id(&unit.creature).map(|c| c.name.clone())
    })
}

/// The player's Roll or Pass per held item, and whether the batch is confirmed. Once it is, each
/// `LootRoll` of the batch is answered from it, once per choice.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct LootPicks {
    picks: Vec<(ItemInstanceId, bool)>,
    confirmed: bool,
    sent: Option<ChoiceId>,
}

impl LootPicks {
    /// A new batch: Roll on everything a guild hero may roll on.
    pub fn start(popup: &LootPopup) -> Self {
        Self {
            picks: popup.cards.iter().map(|c| (c.item, c.can_roll)).collect(),
            confirmed: false,
            sent: None,
        }
    }

    /// Roll on `item`, as picked so far.
    pub fn roll(&self, item: ItemInstanceId) -> Option<bool> {
        self.picks.iter().find(|(i, _)| *i == item).map(|(_, r)| *r)
    }

    /// Flips `item` between Roll and Pass.
    pub fn toggle(&mut self, item: ItemInstanceId) {
        if let Some((_, roll)) = self.picks.iter_mut().find(|(i, _)| *i == item) {
            *roll = !*roll;
        }
    }

    /// The player confirmed: Pass on everything with `pass_all`.
    pub fn confirm(&mut self, pass_all: bool) {
        if pass_all {
            for (_, roll) in &mut self.picks {
                *roll = false;
            }
        }
        self.confirmed = true;
    }

    pub const fn confirmed(&self) -> bool {
        self.confirmed
    }

    /// The option to answer `choice` with: a `LootRoll` about an item of this confirmed batch, not
    /// answered yet. Roll (0) where picked and the sim enabled it, else Pass (1).
    pub fn answer(&self, choice: &Choice) -> Option<u8> {
        if choice.kind != ChoiceKind::LootRoll || !self.confirmed || self.sent == Some(choice.id) {
            return None;
        }
        let Some(ChoiceContext::LootRoll { item_instance, .. }) = &choice.context else {
            return None;
        };
        let roll = self.roll(*item_instance)?;
        let enabled = choice.options.first().is_some_and(|o| o.enabled);
        Some(if roll && enabled { 0 } else { 1 })
    }

    /// Whether `choice` is one this confirmed batch answers, so the pop-up stays closed for it.
    fn covers(&self, choice: &Choice) -> bool {
        self.confirmed
            && matches!(&choice.context, Some(ChoiceContext::LootRoll { item_instance, .. })
                if self.roll(*item_instance).is_some())
    }
}

/// The pop-up's root.
#[derive(Component, Debug)]
pub struct LootPopupRoot;

/// A card's Roll/Pass toggle.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LootToggle(pub ItemInstanceId);

/// "Roll!" (as picked) or "Pass all".
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LootConfirm {
    pub pass_all: bool,
}

/// Scales the pop-up in when it opens.
#[derive(Component, Debug, Default)]
pub struct PopIn(f32);

/// `OnEnter(Run::Choice)`: a `LootRoll` the timeline shows opens the pop-up, unless the batch it
/// belongs to is already confirmed (then [`answer_loot_rolls`] answers it).
pub(crate) fn open_popup(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    moves: Res<Moves>,
    content: Res<Content>,
    mut session: ResMut<Session>,
    mut picks: ResMut<LootPicks>,
    mut focus: ResMut<InputFocus>,
) {
    let Some(choice) = moves.open_choice().cloned() else {
        return;
    };
    if choice.kind != ChoiceKind::LootRoll
        || session.pending_choice().map(|p| p.id) != Some(choice.id)
        || picks.covers(&choice)
    {
        return;
    }
    let Some(run) = session.view().run.clone() else {
        return;
    };
    let popup = model(&content.0, &run);
    *picks = LootPicks::start(&popup);
    let (root, first) = spawn_popup(&mut commands, &fonts, &popup, &picks);
    commands
        .entity(root)
        .insert((DespawnOnExit(RunState::Choice), ChoiceOverlay::new(first)));
    focus.0 = first;
}

/// Builds the pop-up over the whole screen; hands back the root and the "Roll!" button.
pub fn spawn_popup(
    commands: &mut Commands,
    fonts: &UiFonts,
    popup: &LootPopup,
    picks: &LootPicks,
) -> (Entity, Option<Entity>) {
    let root = commands
        .spawn((
            LootPopupRoot,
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
            PopIn::default(),
            UiTransform::from_scale(Vec2::splat(theme::LOOT_POP_FROM)),
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                min_width: px(theme::MODAL_WIDTH),
                max_width: percent(92),
                row_gap: px(theme::SPACE_L),
                padding: UiRect::all(px(theme::SPACE_XL)),
                border: UiRect::all(px(theme::BORDER_WIDTH)),
                ..default()
            },
            BackgroundColor(theme::PANEL),
            BorderColor::all(theme::BORDER),
            crate::ui::Skin::Dialog,
        ))
        .id();
    commands.spawn((
        ChildOf(dialog),
        theme::text(
            fonts,
            popup.title.clone(),
            theme::FONT_TITLE,
            theme::TEXT_TITLE,
        ),
    ));
    commands.spawn((
        ChildOf(dialog),
        theme::text(
            fonts,
            "Roll or pass on each item, then Roll!",
            theme::FONT_BODY,
            theme::TEXT_DIM,
        ),
    ));
    let row = commands
        .spawn((
            ChildOf(dialog),
            Node {
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                column_gap: px(theme::SPACE_L),
                row_gap: px(theme::SPACE_S),
                ..default()
            },
        ))
        .id();
    for card in &popup.cards {
        spawn_card(
            commands,
            row,
            fonts,
            card,
            picks.roll(card.item).unwrap_or(false),
        );
    }
    let buttons = commands
        .spawn((
            ChildOf(dialog),
            Node {
                column_gap: px(theme::SPACE_L),
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    let roll = commands
        .spawn((
            ChildOf(buttons),
            button(fonts, "Roll!"),
            LootConfirm { pass_all: false },
        ))
        .id();
    commands
        .entity(roll)
        .entry::<Node>()
        .and_modify(|mut node| node.padding = UiRect::all(px(theme::LOOT_BUTTON_PAD)));
    commands.spawn((
        ChildOf(buttons),
        button(fonts, "Pass all"),
        LootConfirm { pass_all: true },
    ));
    (root, Some(roll))
}

fn spawn_card(commands: &mut Commands, row: Entity, fonts: &UiFonts, card: &LootCard, roll: bool) {
    let colour = card.quality.map_or(theme::TEXT, theme::quality_colour);
    let node = commands
        .spawn((
            ChildOf(row),
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                width: px(theme::LOOT_CARD_WIDTH),
                row_gap: px(theme::SPACE_S),
                padding: UiRect::all(px(theme::SPACE_M)),
                border: UiRect::all(px(theme::BORDER_WIDTH)),
                ..default()
            },
            BackgroundColor(theme::ROW),
            BorderColor::all(colour),
        ))
        .id();
    let ring = commands
        .spawn((
            ChildOf(node),
            Node {
                border: UiRect::all(px(theme::LOOT_ICON_RING)),
                ..default()
            },
            BorderColor::all(colour),
        ))
        .id();
    let source = card.icon.clone().map_or_else(
        || PortraitSource::Icon(IconRef(String::new())),
        PortraitSource::Icon,
    );
    commands.spawn((ChildOf(ring), portrait(source, theme::LOOT_ICON)));
    commands.spawn((
        ChildOf(node),
        theme::text(fonts, card.name.clone(), theme::FONT_HEADING, colour),
    ));
    if !card.kind_line.is_empty() {
        commands.spawn((
            ChildOf(node),
            theme::text(
                fonts,
                card.kind_line.clone(),
                theme::FONT_SMALL,
                theme::TEXT_DIM,
            ),
        ));
    }
    for upgrade in &card.upgrades {
        commands.spawn((
            ChildOf(node),
            theme::text(fonts, upgrade.clone(), theme::FONT_SMALL, theme::TEXT_TITLE),
        ));
    }
    let names = commands
        .spawn((
            ChildOf(node),
            Node {
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                column_gap: px(theme::SPACE_L),
                row_gap: px(theme::SPACE_S),
                ..default()
            },
        ))
        .id();
    for r in &card.rollers {
        let tone = if r.is_guild {
            theme::class_colour(&r.class)
        } else {
            theme::TEXT_DISABLED
        };
        commands.spawn((
            ChildOf(names),
            theme::text(fonts, r.name.clone(), theme::FONT_SMALL, tone),
        ));
    }
    let toggle = commands
        .spawn((
            ChildOf(node),
            button(fonts, toggle_label(card.can_roll, roll)),
            LootToggle(card.item),
        ))
        .id();
    commands
        .entity(toggle)
        .entry::<Node>()
        .and_modify(|mut node| node.padding = UiRect::all(px(theme::LOOT_BUTTON_PAD)));
    if card.can_roll {
        if roll {
            commands.entity(toggle).insert(UiButton::picked());
        }
    } else {
        commands.entity(toggle).insert(Disabled);
        commands.spawn((
            ChildOf(node),
            theme::text(fonts, NO_HERO_CAN_USE, theme::FONT_SMALL, theme::TEXT_DIM),
        ));
    }
}

/// A toggle's face: what pressing Roll! will do with the item.
pub fn toggle_label(can_roll: bool, roll: bool) -> &'static str {
    if can_roll && roll { "Roll" } else { "Pass" }
}

/// A toggle flips its item; "Roll!" or "Pass all" confirms the batch, which closes nothing by itself:
/// the answers do, as the sim takes them.
pub(crate) fn read_loot_buttons(
    mut events: MessageReader<UiEvent>,
    toggles: Query<(&LootToggle, &Children)>,
    confirms: Query<&LootConfirm>,
    mut buttons: Query<&mut UiButton>,
    mut labels: Query<&mut Text>,
    mut picks: ResMut<LootPicks>,
    mut popups: Query<&mut Visibility, With<LootPopupRoot>>,
) {
    for event in events.read() {
        let UiEvent::Pressed(entity) = event else {
            continue;
        };
        if let Ok((toggle, children)) = toggles.get(*entity) {
            picks.toggle(toggle.0);
            let roll = picks.roll(toggle.0).unwrap_or(false);
            if let Ok(mut b) = buttons.get_mut(*entity) {
                b.selected = roll;
            }
            for child in children {
                if let Ok(mut text) = labels.get_mut(*child) {
                    text.0 = toggle_label(true, roll).to_owned();
                }
            }
        } else if let Ok(confirm) = confirms.get(*entity) {
            picks.confirm(confirm.pass_all);
            for mut visibility in &mut popups {
                *visibility = Visibility::Hidden;
            }
        }
    }
}

/// Answers the pending `LootRoll` from the confirmed batch, once per choice (`[PRES-113]`).
pub(crate) fn answer_loot_rolls(
    session: Res<Session>,
    mut picks: ResMut<LootPicks>,
    mut intents: MessageWriter<Intent>,
) {
    let Some(choice) = session.pending_choice() else {
        return;
    };
    if let Some(option) = picks.answer(choice) {
        picks.sent = Some(choice.id);
        intents.write(Intent::Issue(Command::ResolveChoice {
            choice: choice.id,
            option,
            payload: None,
        }));
    }
}

/// Eases the pop-up in.
pub fn pop_in(time: Res<Time>, mut popups: Query<(&mut PopIn, &mut UiTransform)>) {
    for (mut pop, mut transform) in &mut popups {
        if pop.0 >= 1.0 {
            continue;
        }
        pop.0 = (pop.0 + time.delta_secs() / theme::LOOT_POP_SECS).min(1.0);
        let eased = 1.0 - (1.0 - pop.0).powi(3);
        let scale = theme::LOOT_POP_FROM + (1.0 - theme::LOOT_POP_FROM) * eased;
        transform.scale = Vec2::splat(scale);
    }
}

/// A run's end (or a new run) forgets the last batch.
pub(crate) fn forget_picks(mut picks: ResMut<LootPicks>) {
    *picks = LootPicks::default();
}

#[cfg(test)]
mod tests {
    use idle_sim::state::{ChoiceOption, OptionFacts};

    use super::*;

    // [PRES-113] Confirmed picks answer each `LootRoll` of the batch once: Roll where picked and enabled,
    // else Pass; Pass all passes on everything; nothing is answered before the confirm.
    #[test]
    fn picks_answer_each_loot_roll_once() {
        let card = |item, can_roll| LootCard {
            item: ItemInstanceId(item),
            name: String::new(),
            icon: None,
            quality: None,
            kind_line: String::new(),
            upgrades: Vec::new(),
            rollers: Vec::new(),
            can_roll,
        };
        let popup = LootPopup {
            title: String::new(),
            cards: vec![card(1, true), card(2, true), card(3, false)],
        };
        let roll = |id, item, enabled| Choice {
            id: ChoiceId(id),
            kind: ChoiceKind::LootRoll,
            options: vec![
                ChoiceOption {
                    label: "Roll".into(),
                    enabled,
                    facts: OptionFacts::default(),
                },
                ChoiceOption {
                    label: "Pass".into(),
                    enabled: true,
                    facts: OptionFacts::default(),
                },
            ],
            context: Some(ChoiceContext::LootRoll {
                item_instance: ItemInstanceId(item),
                item: idle_content::id::ItemId::new("item:x").expect("id"),
            }),
        };
        let mut picks = LootPicks::start(&popup);
        assert_eq!(picks.answer(&roll(5, 1, true)), None, "not confirmed");
        picks.toggle(ItemInstanceId(2));
        picks.confirm(false);
        assert_eq!(picks.answer(&roll(5, 1, true)), Some(0));
        assert_eq!(picks.answer(&roll(6, 2, true)), Some(1), "toggled to Pass");
        assert_eq!(picks.answer(&roll(7, 3, false)), Some(1));
        assert_eq!(picks.answer(&roll(8, 9, true)), None, "another batch's");
        picks.sent = Some(ChoiceId(5));
        assert_eq!(picks.answer(&roll(5, 1, true)), None, "answered once");
        let mut all = LootPicks::start(&popup);
        all.confirm(true);
        assert_eq!(all.answer(&roll(5, 1, true)), Some(1));
    }
}
