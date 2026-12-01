//! The boss loot pop-up (issue #7, spec 10 §3.7 "Boss loot", `[PRES-113]`): with auto-pick off, a
//! boss's held drops (`RunView.loot_rolls`, spec 08 §3.7) are shown together, a card each, and the
//! player answers Need, Greed or Pass per item (issue #12). As in the client, a press locks that
//! item's answer and hides its card in place (issue #39 D1 (b), D3 (a)); there is no confirm step.
//!
//! The sim asks one `LootRoll` per item, in drop order. [`LootPicks`] keeps the player's answers by
//! item, and the last lock confirms the batch ([`LootPicks::lock`]), so [`answer_loot_rolls`] then
//! answers each `LootRoll` the sim asks in turn with a `ResolveChoice`, and the pop-up is not shown
//! again for the batch's later items. Who may
//! roll, what randoms pick and who wins are all the sim's (`[ARCH-040]`): Need and Greed are offered
//! only where the sim enabled them.
//!
//! [`model`] is plain data with no Bevy, as `hud/model.rs` is; [`spawn_popup`] builds it from the
//! toolkit's widgets.
//!
//! In the Native theme (issue #37, `[PRES-129]`) [`open_popup`] builds [`spawn_native_popup`] instead: a
//! strip per item in the client's group loot frame (`native.rs`). Both share the root, the buttons'
//! rules and the lock ([`LootItem`], [`read_loot_buttons`]), so they answer the sim alike.
//!
//! The results (`[PRES-114]`): as the timeline lets out the batch's `LootRolled` events,
//! [`collect_results`] keeps them, and when the last is out it opens the results pop-up
//! ([`results_model`], [`spawn_results`]) and holds the timeline (`Control::set_held`) until the player
//! presses Continue, so the scene does not walk on and the boon pick waits behind it. Each item's rolls
//! tick up in turn, then the winner's row pops in the item's quality colour, a guild win with a burst; a
//! tap skips to the end.
//!
//! With auto-pick on (issue #15) the policy answers the rolls and no pick pop-up opens, but the results
//! still do: the sim's `LootRollsHeld` names the batch, [`collect_results`] *watches* it
//! ([`LootPicks::watch`]), and when its last `LootRolled` is out the same results open, then close by
//! themselves `theme::LOOT_AUTO_CLOSE_SECS` after the animation ends ([`AutoClose`]) unless Continue
//! comes first. An offline catch-up's events never reach the timeline, so it shows no results.

use bevy::input_focus::InputFocus;
use bevy::input_focus::tab_navigation::{TabGroup, TabIndex};
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use idle_content::ContentDb;
use idle_content::common::ChoiceKind;
use idle_content::progression::Quality;
use idle_content::run::{BossNode, Node as DungeonNode};
use idle_render::IconRef;
use idle_sim::events::{LootRollChoice, LootRollEntry, PartyMemberView};
use idle_sim::snapshot::{LootRollView, RollerView, RunView};
use idle_sim::state::{ChoiceId, HeroId, ItemInstanceId};
use idle_sim::{Choice, ChoiceContext, Command, EventKind};

use crate::choice_ui::ChoiceOverlay;
use crate::player::skip::Control;
use crate::player::{Dispatch, Moves};
use crate::screens::Intent;
use crate::session::{Content, Session};
use crate::states::RunState;
use crate::tooltips::{HeroNames, item_icon, item_tooltip, worn_tooltip};
mod native;

pub use native::{NativeLootItem, NativeLootStrip, spawn_native_popup};

use crate::ui::{
    ActiveTheme, Disabled, PortraitSource, RollFace, Skin, Theme, TipCompare, TipIcon, TipLine,
    TipPanel, Tooltip, UiEvent, UiFonts, button, portrait, roll_button, theme,
};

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
    /// The sim enabled Need and Greed: some guild hero may roll on it.
    pub can_roll: bool,
    /// The item's tooltip (`item_tooltip`), on its icon, name and Need/Greed/Pass buttons (issue #11).
    pub tip: Vec<TipLine>,
    /// Beside it, a "Currently equipped" panel per guild roller and slot the item would fill or
    /// empty, guild rollers in the card's order (`RollerView.worn`, `[PRES-115]`, D1).
    pub compare: Vec<TipPanel>,
}

/// The rollers' names, for the tooltips' upgrade and binding lines.
struct RollerNames<'a>(&'a [RollerView]);

impl HeroNames for RollerNames<'_> {
    fn name(&self, hero: HeroId) -> String {
        self.0
            .iter()
            .find(|r| r.hero == Some(hero))
            .map_or_else(|| "a hero".to_owned(), |r| r.name.clone())
    }
}

/// The comparison panels for one held item: each guild roller's worn slots, in roller order.
fn compare_panels(rollers: &[RollerView]) -> Vec<TipPanel> {
    let names = RollerNames(rollers);
    rollers
        .iter()
        .filter(|r| r.is_guild)
        .flat_map(|r| {
            r.worn.iter().enumerate().map(|(i, w)| {
                worn_tooltip(&r.name, w.slot, w.item.as_ref(), r.upgrade, i == 0, &names)
            })
        })
        .collect()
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
    let cards = run.loot_rolls.iter().map(card_of).collect();
    LootPopup { title, cards }
}

/// One held item's card (`[PRES-113]`): its words, its tooltip and the comparison panels.
pub fn card_of(held: &LootRollView) -> LootCard {
    let item = &held.item;
    let quality = item.quality;
    let mut kind_line = quality.map_or_else(String::new, |q| theme::quality_label(q).to_owned());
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
        tip: item_tooltip(item, &RollerNames(&held.rollers)),
        compare: compare_panels(&held.rollers),
    }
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

/// The player's Need, Greed or Pass per held item, which items are locked, and whether the batch is
/// confirmed (every item locked). Once it is, each `LootRoll` of the batch is answered from it, once per
/// choice.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct LootPicks {
    picks: Vec<(ItemInstanceId, LootRollChoice)>,
    /// Each card's item tooltip, kept for the results' icons (D3 of issue #11).
    tips: Vec<(ItemInstanceId, Vec<TipLine>)>,
    /// The items whose answer a press locked (issue #39), in the order they were locked.
    locked: Vec<ItemInstanceId>,
    confirmed: bool,
    /// The policy answers this batch (auto-pick on): the app only watches it for the results.
    watched: bool,
    sent: Option<ChoiceId>,
}

impl LootPicks {
    /// A new batch: Need on everything a guild hero may roll on, else Pass (D2 of issue #12).
    pub fn start(popup: &LootPopup) -> Self {
        Self {
            picks: popup
                .cards
                .iter()
                .map(|c| {
                    let pick = if c.can_roll {
                        LootRollChoice::Need
                    } else {
                        LootRollChoice::Pass
                    };
                    (c.item, pick)
                })
                .collect(),
            tips: popup
                .cards
                .iter()
                .map(|c| (c.item, c.tip.clone()))
                .collect(),
            locked: Vec::new(),
            confirmed: false,
            watched: false,
            sent: None,
        }
    }

    /// A batch the policy answers (issue #15): `items` as `LootRollsHeld` named them, in drop order, with
    /// each one's tooltip where it is known. It answers nothing (`[ARCH-040]`) and covers no choice, so
    /// if auto-pick is turned off mid-batch the pick pop-up opens for what is left and replaces it.
    pub fn watch(items: &[ItemInstanceId], tips: Vec<(ItemInstanceId, Vec<TipLine>)>) -> Self {
        Self {
            picks: items.iter().map(|i| (*i, LootRollChoice::Pass)).collect(),
            tips,
            locked: Vec::new(),
            confirmed: true,
            watched: true,
            sent: None,
        }
    }

    /// Whether the policy answers this batch and the app only watches it.
    pub const fn watched(&self) -> bool {
        self.watched
    }

    /// Whether `item` is in this batch, picked or watched.
    pub fn holds(&self, item: ItemInstanceId) -> bool {
        self.picks.iter().any(|(i, _)| *i == item)
    }

    /// The item tooltip of `item`'s card, as the pop-up showed it.
    pub fn tip(&self, item: ItemInstanceId) -> Option<&[TipLine]> {
        self.tips
            .iter()
            .find(|(i, _)| *i == item)
            .map(|(_, tip)| tip.as_slice())
    }

    /// The answer picked for `item` so far, if it is in this batch and the player picks it.
    pub fn choice(&self, item: ItemInstanceId) -> Option<LootRollChoice> {
        if self.watched {
            return None;
        }
        self.picks.iter().find(|(i, _)| *i == item).map(|(_, c)| *c)
    }

    /// Picks `choice` for `item`.
    pub fn pick(&mut self, item: ItemInstanceId, choice: LootRollChoice) {
        if let Some((_, picked)) = self.picks.iter_mut().find(|(i, _)| *i == item) {
            *picked = choice;
        }
    }

    /// Locks `choice` for `item` (issue #39): a press on Need, Greed or Pass. The first lock of an item
    /// counts; once every item of the batch is locked, the batch is confirmed. Hands back whether this
    /// press locked the item (false if it was locked already or is not in the batch).
    pub fn lock(&mut self, item: ItemInstanceId, choice: LootRollChoice) -> bool {
        if self.watched || !self.holds(item) || self.locked(item) {
            return false;
        }
        self.pick(item, choice);
        self.locked.push(item);
        if self.picks.iter().all(|(i, _)| self.locked.contains(i)) {
            self.confirmed = true;
        }
        true
    }

    /// Whether a press locked `item`'s answer.
    pub fn locked(&self, item: ItemInstanceId) -> bool {
        self.locked.contains(&item)
    }

    pub const fn confirmed(&self) -> bool {
        self.confirmed
    }

    /// The batch's items, in drop order.
    pub fn items(&self) -> impl Iterator<Item = ItemInstanceId> + '_ {
        self.picks.iter().map(|(item, _)| *item)
    }

    /// The option to answer `choice` with: a `LootRoll` about an item of this confirmed batch, not
    /// answered yet. The picked answer's option (Need 0, Greed 1, Pass 2) where the sim enabled it,
    /// else Pass.
    pub fn answer(&self, choice: &Choice) -> Option<u8> {
        if choice.kind != ChoiceKind::LootRoll
            || !self.confirmed
            || self.watched
            || self.sent == Some(choice.id)
        {
            return None;
        }
        let Some(ChoiceContext::LootRoll { item_instance, .. }) = &choice.context else {
            return None;
        };
        let option = self.choice(*item_instance)?.option();
        let enabled = choice
            .options
            .get(usize::from(option))
            .is_some_and(|o| o.enabled);
        Some(if enabled {
            option
        } else {
            LootRollChoice::Pass.option()
        })
    }

    /// Whether `choice` is one this confirmed batch answers, so the pop-up stays closed for it.
    fn covers(&self, choice: &Choice) -> bool {
        self.confirmed
            && !self.watched
            && matches!(&choice.context, Some(ChoiceContext::LootRoll { item_instance, .. })
                if self.choice(*item_instance).is_some())
    }
}

/// The button face of an answer.
pub const fn face_of(choice: LootRollChoice) -> RollFace {
    match choice {
        LootRollChoice::Need => RollFace::Need,
        LootRollChoice::Greed => RollFace::Greed,
        LootRollChoice::Pass => RollFace::Pass,
    }
}

/// The pop-up's root.
#[derive(Component, Debug)]
pub struct LootPopupRoot;

/// One held item's card (Flat) or column (Native): what a lock hides in place (issue #39 D3 (a)).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LootItem {
    pub item: ItemInstanceId,
}

/// One of a card's Need, Greed and Pass buttons.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LootPick {
    pub item: ItemInstanceId,
    pub choice: LootRollChoice,
}

/// Scales the pop-up in when it opens.
#[derive(Component, Debug, Default)]
pub struct PopIn(f32);

/// `OnEnter(Run::Choice)`: a `LootRoll` the timeline shows opens the pop-up, unless the batch it
/// belongs to is already confirmed (then [`answer_loot_rolls`] answers it).
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(crate) fn open_popup(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    moves: Res<Moves>,
    content: Res<Content>,
    mut session: ResMut<Session>,
    mut picks: ResMut<LootPicks>,
    mut focus: ResMut<InputFocus>,
    look: Res<ActiveTheme>,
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
    // `[PRES-129]` The pop-up takes the theme it opens with (issue #37 D1 (a)).
    let (root, first) = match look.0 {
        Theme::Native => native::spawn_native_popup(&mut commands, &fonts, &popup),
        Theme::Flat => spawn_popup(&mut commands, &fonts, &popup),
    };
    commands
        .entity(root)
        .insert((DespawnOnExit(RunState::Choice), ChoiceOverlay::new(first)));
    focus.0 = first;
}

/// Builds the pop-up over the whole screen; hands back the root and the first item's first enabled
/// button (Need where a guild hero may roll, else Pass), which takes the focus.
pub fn spawn_popup(
    commands: &mut Commands,
    fonts: &UiFonts,
    popup: &LootPopup,
) -> (Entity, Option<Entity>) {
    let root = spawn_root(commands);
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
            "Need, greed or pass on each item",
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
    let mut first = None;
    for card in &popup.cards {
        let focus = spawn_card(commands, row, fonts, card);
        first = first.or(Some(focus));
    }
    (root, first)
}

/// The pop-up's root over the whole screen: the backdrop, the modal tab group, above the rest.
fn spawn_root(commands: &mut Commands) -> Entity {
    commands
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
        .id()
}

/// One item's card under `row`; hands back its first enabled button.
fn spawn_card(commands: &mut Commands, row: Entity, fonts: &UiFonts, card: &LootCard) -> Entity {
    let colour = card.quality.map_or(theme::TEXT, theme::quality_colour);
    let node = commands
        .spawn((
            ChildOf(row),
            LootItem { item: card.item },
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
    let name = commands
        .spawn((
            ChildOf(node),
            theme::text(fonts, card.name.clone(), theme::FONT_HEADING, colour),
        ))
        .id();
    // D2 of issue #11: the icon, the name and the buttons (for keyboard focus) show the tooltip.
    for anchor in [ring, name] {
        add_card_tooltip(commands, anchor, card);
    }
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
    spawn_roller_names(commands, node, fonts, card, JustifyContent::Center);
    // `[PRES-113]` Need · Greed · Pass; Need and Greed only where the sim enabled them. A press locks
    // the item (issue #39).
    let choices = commands
        .spawn((
            ChildOf(node),
            Node {
                column_gap: px(theme::SPACE_M),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .id();
    let mut focus = None;
    for choice in [
        LootRollChoice::Need,
        LootRollChoice::Greed,
        LootRollChoice::Pass,
    ] {
        let pick = commands
            .spawn((ChildOf(choices), roll_button(fonts, face_of(choice))))
            .id();
        pick_rules(commands, pick, card, choice);
        add_card_tooltip(commands, pick, card);
        if first_enabled(card, choice) {
            focus = Some(pick);
        }
    }
    if !card.can_roll {
        commands.spawn((
            ChildOf(node),
            theme::text(fonts, NO_HERO_CAN_USE, theme::FONT_SMALL, theme::TEXT_DIM),
        ));
    }
    focus.expect("Pass is always enabled")
}

/// Whether `choice` is the first enabled button of `card`'s three: Need where a guild hero may roll on
/// it, else Pass. It takes the focus when the card is the first unlocked one.
fn first_enabled(card: &LootCard, choice: LootRollChoice) -> bool {
    match choice {
        LootRollChoice::Need => card.can_roll,
        LootRollChoice::Greed => false,
        LootRollChoice::Pass => !card.can_roll,
    }
}

/// Who may roll on `card`, a wrapping row under `parent`: guild heroes in their class colour, randoms
/// dimmed.
fn spawn_roller_names(
    commands: &mut Commands,
    parent: Entity,
    fonts: &UiFonts,
    card: &LootCard,
    justify: JustifyContent,
) {
    let names = commands
        .spawn((
            ChildOf(parent),
            Node {
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                justify_content: justify,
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
}

/// A Need, Greed or Pass button's rules, in either look (`[PRES-113]`): a press locks `choice` for the
/// card's item (issue #39); Need and Greed are disabled where the sim did not enable them. No answer is
/// shown as picked: there is nothing to confirm.
fn pick_rules(commands: &mut Commands, pick: Entity, card: &LootCard, choice: LootRollChoice) {
    commands.entity(pick).insert(LootPick {
        item: card.item,
        choice,
    });
    if !card.can_roll && choice != LootRollChoice::Pass {
        commands.entity(pick).insert(Disabled);
    }
}

/// The card's item tooltip, its icon and its comparison panels, on `anchor` (`[PRES-113]`,
/// `[PRES-115]`).
fn add_card_tooltip(commands: &mut Commands, anchor: Entity, card: &LootCard) {
    let mut entity = commands.entity(anchor);
    entity.insert((Tooltip(card.tip.clone()), TipCompare(card.compare.clone())));
    if let Some(icon) = &card.icon {
        entity.insert(TipIcon(icon.clone()));
    }
}

/// A Need, Greed or Pass button locks its answer for the item (issue #39, `[PRES-113]`): the item's
/// card or column hides in place, keeping its space so no other button moves under the pointer (D3
/// (a)); its buttons leave the tab walk and take no more presses; the focus moves to the next unlocked
/// item's first enabled button, and `Esc` brings the focus back there. The last lock confirms the batch
/// and hides the pop-up; the answers then go to the sim as it asks them. A disabled button sends no
/// press, and a press on a locked item is ignored.
#[allow(clippy::type_complexity, reason = "a Bevy system's queries")]
pub(crate) fn read_loot_buttons(
    mut commands: Commands,
    mut events: MessageReader<UiEvent>,
    buttons: Query<(Entity, &LootPick, Has<Disabled>)>,
    mut items: Query<(&LootItem, &mut Visibility), Without<LootPopupRoot>>,
    mut picks: ResMut<LootPicks>,
    mut popups: Query<(Entity, &mut Visibility), With<LootPopupRoot>>,
    mut focus: ResMut<InputFocus>,
) {
    for event in events.read() {
        let UiEvent::Pressed(entity) = event else {
            continue;
        };
        let Ok((_, pressed, _)) = buttons.get(*entity) else {
            continue;
        };
        let pressed = *pressed;
        if !picks.lock(pressed.item, pressed.choice) {
            continue;
        }
        for (item, mut visibility) in &mut items {
            if item.item == pressed.item {
                *visibility = Visibility::Hidden;
            }
        }
        for (button, pick, _) in &buttons {
            if pick.item == pressed.item {
                commands
                    .entity(button)
                    .remove::<TabIndex>()
                    .insert(Disabled);
            }
        }
        // The next unlocked item, in drop order, and its first enabled button.
        let next = picks
            .items()
            .filter(|item| !picks.locked(*item))
            .find_map(|item| {
                buttons
                    .iter()
                    .filter(|(_, pick, disabled)| pick.item == item && !disabled)
                    .min_by_key(|(_, pick, _)| pick.choice.option())
                    .map(|(button, ..)| button)
            });
        focus.0 = next;
        for (root, mut visibility) in &mut popups {
            commands.entity(root).insert(ChoiceOverlay::new(next));
            if picks.confirmed() {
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

/// A run's end (or a new run) forgets the last batch and its results.
pub(crate) fn forget_picks(mut picks: ResMut<LootPicks>, mut results: ResMut<LootResults>) {
    *picks = LootPicks::default();
    *results = LootResults::default();
}

/// One `LootRolled`, as the results read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rolled {
    pub item_instance: ItemInstanceId,
    /// The item's content id.
    pub item: String,
    pub rolls: Vec<LootRollEntry>,
    pub winner: Option<u8>,
    pub to_bag: bool,
    /// With no winner, the guild hero the quiet roll bound it to (`[PROG-059]`).
    pub assigned: Option<HeroId>,
}

impl Rolled {
    /// The event's fields, if it is a `LootRolled`.
    pub fn of(event: &EventKind) -> Option<Self> {
        match event {
            EventKind::LootRolled {
                item_instance,
                item,
                rolls,
                winner,
                to_bag,
                assigned,
                ..
            } => Some(Self {
                item_instance: *item_instance,
                item: item.clone(),
                rolls: rolls.clone(),
                winner: *winner,
                to_bag: *to_bag,
                assigned: *assigned,
            }),
            _ => None,
        }
    }
}

/// One roller on the results: the rolls highest first, then the Greeds a Need left unrolled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultRoll {
    pub name: String,
    /// Need or Greed.
    pub choice: LootRollChoice,
    /// `None`: a Greed beaten by a Need, which drew no number (`[PROG-057]`).
    pub roll: Option<u8>,
    pub is_guild: bool,
    pub winner: bool,
}

/// One item on the results.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultItem {
    pub item: ItemInstanceId,
    pub name: String,
    pub icon: Option<IconRef>,
    pub quality: Option<Quality>,
    pub rolls: Vec<ResultRoll>,
    /// "Won by NAME!", "NAME takes it", "Goes to NAME" (the quiet roll, `[PROG-059]`), or "The
    /// randoms keep it" (no guild hero to take it; run loot never enters the guild bank, issue #63).
    pub outcome: String,
    /// A guild hero won it: the celebration.
    pub guild_win: bool,
    /// The item's tooltip on its icon, without comparison (D3 of issue #11); empty if unknown.
    pub tip: Vec<TipLine>,
}

/// The results for a batch's `LootRolled` events, in the order they came (`[PRES-114]`): each roller
/// marked Need or Greed, the rolls high to low (a tie in slot order, as the sim breaks it) and then the
/// Greeds a Need left unrolled, the winner marked, and what became of the item.
/// Names come from the run's party by slot.
pub fn results_model(
    content: &ContentDb,
    party: &[PartyMemberView],
    rolled: &[Rolled],
) -> Vec<ResultItem> {
    let name_of = |slot: u8| {
        party
            .iter()
            .find(|m| m.slot == slot)
            .map_or_else(|| format!("Slot {}", slot + 1), |m| m.name.clone())
    };
    let hero_name = |h: HeroId| {
        party
            .iter()
            .find(|m| m.hero == Some(h))
            .map_or_else(|| "a guild hero".to_owned(), |m| m.name.clone())
    };
    rolled
        .iter()
        .map(|r| {
            let def = idle_content::id::ItemId::new(&r.item)
                .ok()
                .and_then(|id| content.by_id(&id));
            let mut rolls: Vec<ResultRoll> = r
                .rolls
                .iter()
                .map(|e| ResultRoll {
                    name: name_of(e.slot),
                    choice: e.choice,
                    roll: e.roll,
                    is_guild: e.hero.is_some(),
                    winner: Some(e.slot) == r.winner,
                })
                .collect();
            // Stable: equal rolls keep slot order, so the winner of a tie stays first; `None` (a
            // Greed beaten by a Need) sorts after every number.
            rolls.sort_by_key(|x| std::cmp::Reverse(x.roll));
            let won = rolls.iter().find(|x| x.winner);
            let outcome = match won {
                Some(w) if w.is_guild => format!("Won by {}!", w.name),
                Some(w) => format!("{} takes it", w.name),
                None => match r.assigned {
                    Some(h) => format!("Goes to {}", hero_name(h)),
                    None => "The randoms keep it".to_owned(),
                },
            };
            ResultItem {
                item: r.item_instance,
                name: def.map_or_else(|| r.item.clone(), |d| d.name.clone()),
                icon: def
                    .map(|d| d.icon.clone())
                    .filter(|i| !i.is_empty())
                    .map(IconRef),
                quality: def.map(|d| d.quality),
                guild_win: won.is_some_and(|w| w.is_guild),
                rolls,
                outcome,
                tip: Vec::new(),
            }
        })
        .collect()
}

/// The confirmed batch's `LootRolled` events so far, and whether the results are open.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct LootResults {
    rolled: Vec<Rolled>,
    open: bool,
}

impl LootResults {
    pub const fn is_open(&self) -> bool {
        self.open
    }
}

/// The results pop-up's root.
#[derive(Component, Debug)]
pub struct LootResultsRoot;

/// Its Continue button.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LootResultsContinue;

/// Seconds since the results opened; at `end` everything is shown.
#[derive(Component, Debug, Default)]
pub struct ResultsClock {
    pub t: f32,
    pub end: f32,
}

/// A roll's number, ticking up from 1 while its item's turn runs.
#[derive(Component, Debug)]
pub struct RollTicker {
    start: f32,
    target: u8,
}

/// The winner's row: pops in the item's colour when its item's turn ends.
#[derive(Component, Debug)]
pub struct WinnerRow {
    at: f32,
    colour: Color,
}

/// Shown from this time on: the item's outcome line.
#[derive(Component, Debug)]
pub struct RevealAt(f32);

/// A guild win's ring, growing and fading from `at`.
#[derive(Component, Debug)]
pub struct Burst {
    at: f32,
    colour: Color,
}

/// When item `index`'s rolls start and end ticking.
fn turn(index: usize) -> (f32, f32) {
    let start = theme::LOOT_ROLL_SECS * f32::from(u16::try_from(index).unwrap_or(u16::MAX));
    (start, start + theme::LOOT_ROLL_SECS)
}

/// A roll's number at `t`: none before its turn, then 1 up to `target` across it.
pub fn ticker_value(t: f32, start: f32, target: u8) -> Option<u8> {
    if t < start {
        return None;
    }
    let p = ((t - start) / theme::LOOT_ROLL_SECS).min(1.0);
    let span = f32::from(target.saturating_sub(1));
    // A display tween in 0..=span, never a game number.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "0..=99"
    )]
    let n = 1 + (span * p) as u8;
    Some(n.min(target))
}

/// Keeps the timeline's `LootRolled` events for a confirmed or watched batch and, when the batch's last
/// is out, opens the results and holds the timeline (`[PRES-114]`). A `LootRollsHeld` starts a watched
/// batch unless the player's confirmed batch is under way (issue #15); with auto-pick off the pick
/// pop-up replaces it as soon as the batch's first `LootRoll` is shown.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(crate) fn collect_results(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    dispatch: Res<Dispatch>,
    mut picks: ResMut<LootPicks>,
    mut results: ResMut<LootResults>,
    mut control: ResMut<Control>,
    mut session: ResMut<Session>,
    mut focus: ResMut<InputFocus>,
) {
    if results.open {
        return;
    }
    for event in dispatch.released() {
        if let EventKind::LootRollsHeld { items } = &event.kind
            && (!picks.confirmed() || picks.watched())
        {
            let tips = watched_tips(&mut session, items);
            *picks = LootPicks::watch(items, tips);
            results.rolled.clear();
            continue;
        }
        if let Some(rolled) = Rolled::of(&event.kind)
            && picks.confirmed()
            && picks.holds(rolled.item_instance)
            && !results
                .rolled
                .iter()
                .any(|r| r.item_instance == rolled.item_instance)
        {
            results.rolled.push(rolled);
        }
    }
    let done = picks.confirmed()
        && picks.items().next().is_some()
        && picks
            .items()
            .all(|item| results.rolled.iter().any(|r| r.item_instance == item));
    if !done {
        return;
    }
    let party = session
        .view()
        .run
        .as_ref()
        .map(|r| r.party.clone())
        .unwrap_or_default();
    let mut items = results_model(&content.0, &party, &results.rolled);
    for item in &mut items {
        item.tip = picks
            .tip(item.item)
            .map(<[TipLine]>::to_vec)
            .unwrap_or_default();
    }
    let (_, first) = spawn_results(&mut commands, &fonts, &items, picks.watched());
    results.open = true;
    control.set_held(true);
    focus.0 = first;
}

/// Each watched item's tooltip, from the run's held items as the view has them now: best effort, as the
/// sim may have rolled some already (an item with no view gets no tooltip).
fn watched_tips(
    session: &mut Session,
    items: &[ItemInstanceId],
) -> Vec<(ItemInstanceId, Vec<TipLine>)> {
    let Some(run) = session.view().run.as_ref() else {
        return Vec::new();
    };
    run.loot_rolls
        .iter()
        .filter(|held| items.contains(&held.item.id))
        .map(|held| {
            (
                held.item.id,
                item_tooltip(&held.item, &RollerNames(&held.rollers)),
            )
        })
        .collect()
}

/// A watched batch's results (auto-pick on, issue #15) close by themselves once `left` has run out
/// after the animation ends (`[PRES-114]`).
#[derive(Component, Debug)]
pub struct AutoClose {
    pub left: f32,
}

/// The dim "Going on in N s" line of a watched batch's results.
#[derive(Component, Debug)]
pub struct AutoCloseLine;

/// What the auto-close line says with `secs` to go.
pub fn going_on_in(secs: f32) -> String {
    // A display count in whole seconds, never a game number.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a few seconds"
    )]
    let n = secs.max(0.0).ceil() as u32;
    format!("Going on in {n} s")
}

/// Builds the results over the whole screen; hands back the root and its Continue button. `auto_close`
/// (a watched batch) adds the "Going on in N s" line and the [`AutoClose`] countdown.
pub fn spawn_results(
    commands: &mut Commands,
    fonts: &UiFonts,
    items: &[ResultItem],
    auto_close: bool,
) -> (Entity, Option<Entity>) {
    let end = turn(items.len().saturating_sub(1)).1 + theme::LOOT_BURST_SECS;
    let root = commands
        .spawn((
            LootResultsRoot,
            ResultsClock { t: 0.0, end },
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
        theme::text(fonts, "The rolls", theme::FONT_TITLE, theme::TEXT_TITLE),
    ));
    let row = commands
        .spawn((
            ChildOf(dialog),
            Node {
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::FlexStart,
                justify_content: JustifyContent::Center,
                column_gap: px(theme::SPACE_L),
                row_gap: px(theme::SPACE_S),
                ..default()
            },
        ))
        .id();
    for (index, item) in items.iter().enumerate() {
        spawn_result(commands, row, fonts, item, turn(index));
    }
    if auto_close {
        commands.entity(root).insert(AutoClose {
            left: theme::LOOT_AUTO_CLOSE_SECS,
        });
        commands.spawn((
            ChildOf(dialog),
            AutoCloseLine,
            theme::text(
                fonts,
                going_on_in(end + theme::LOOT_AUTO_CLOSE_SECS),
                theme::FONT_SMALL,
                theme::TEXT_DIM,
            ),
        ));
    }
    let next = commands
        .spawn((
            ChildOf(dialog),
            button(fonts, "Continue"),
            LootResultsContinue,
        ))
        .id();
    commands
        .entity(next)
        .entry::<Node>()
        .and_modify(|mut node| node.padding = UiRect::all(px(theme::LOOT_BUTTON_PAD)));
    (root, Some(next))
}

fn spawn_result(
    commands: &mut Commands,
    row: Entity,
    fonts: &UiFonts,
    item: &ResultItem,
    (start, end): (f32, f32),
) {
    let colour = item.quality.map_or(theme::TEXT, theme::quality_colour);
    let card = commands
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
            ChildOf(card),
            Node {
                border: UiRect::all(px(theme::LOOT_ICON_RING)),
                ..default()
            },
            BorderColor::all(colour),
        ))
        .id();
    // D3 of issue #11: the item's tooltip, without comparison: the roll is decided.
    if !item.tip.is_empty() {
        commands.entity(ring).insert(Tooltip(item.tip.clone()));
        if let Some(icon) = &item.icon {
            commands.entity(ring).insert(TipIcon(icon.clone()));
        }
    }
    if item.guild_win {
        commands.spawn((
            ChildOf(ring),
            Burst { at: end, colour },
            Node {
                position_type: PositionType::Absolute,
                left: px(-theme::LOOT_ICON_RING),
                top: px(-theme::LOOT_ICON_RING),
                width: px(theme::LOOT_ICON + 2.0 * theme::LOOT_ICON_RING),
                height: px(theme::LOOT_ICON + 2.0 * theme::LOOT_ICON_RING),
                border: UiRect::all(px(theme::LOOT_ICON_RING)),
                ..default()
            },
            BorderColor::all(colour.with_alpha(0.0)),
            UiTransform::default(),
        ));
    }
    let source = item.icon.clone().map_or_else(
        || PortraitSource::Icon(IconRef(String::new())),
        PortraitSource::Icon,
    );
    commands.spawn((ChildOf(ring), portrait(source, theme::LOOT_ICON)));
    commands.spawn((
        ChildOf(card),
        theme::text(fonts, item.name.clone(), theme::FONT_HEADING, colour),
    ));
    for roll in &item.rolls {
        let line = commands
            .spawn((
                ChildOf(card),
                Node {
                    width: percent(100),
                    justify_content: JustifyContent::SpaceBetween,
                    padding: UiRect::horizontal(px(theme::SPACE_S)),
                    ..default()
                },
                BackgroundColor(theme::TRANSPARENT),
                UiTransform::default(),
            ))
            .id();
        if roll.winner {
            commands.entity(line).insert(WinnerRow { at: end, colour });
        }
        let tone = if roll.is_guild {
            theme::TEXT
        } else {
            theme::TEXT_DIM
        };
        commands.spawn((
            ChildOf(line),
            theme::text(fonts, roll.name.clone(), theme::FONT_BODY, tone),
        ));
        spawn_roll_mark(commands, line, fonts, roll, start);
    }
    let outcome = if item.guild_win {
        theme::TEXT_TITLE
    } else {
        theme::TEXT_DIM
    };
    commands.spawn((
        ChildOf(card),
        RevealAt(end),
        Visibility::Hidden,
        theme::text(fonts, item.outcome.clone(), theme::FONT_BODY, outcome),
    ));
}

/// A result row's right side (`[PRES-114]`): the answer's small client face (the dice or the coin;
/// nothing drawn on the stub), its word, and the number ticking up, or "-" for a Greed a Need left
/// unrolled.
fn spawn_roll_mark(
    commands: &mut Commands,
    line: Entity,
    fonts: &UiFonts,
    roll: &ResultRoll,
    start: f32,
) {
    let mark = commands
        .spawn((
            ChildOf(line),
            Node {
                align_items: AlignItems::Center,
                column_gap: px(theme::SPACE_XS),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(mark),
        Skin::Roll(face_of(roll.choice)),
        Node {
            width: px(theme::LOOT_ROLL_MARK),
            height: px(theme::LOOT_ROLL_MARK),
            ..default()
        },
        BackgroundColor(theme::TRANSPARENT),
    ));
    commands.spawn((
        ChildOf(mark),
        theme::text(
            fonts,
            roll.choice.label(),
            theme::FONT_SMALL,
            theme::TEXT_DIM,
        ),
    ));
    match roll.roll {
        Some(target) => {
            commands.spawn((
                ChildOf(mark),
                RollTicker { start, target },
                theme::text(fonts, "...", theme::FONT_BODY, theme::TEXT),
            ));
        }
        None => {
            commands.spawn((
                ChildOf(mark),
                theme::text(fonts, "-", theme::FONT_BODY, theme::TEXT_DIM),
            ));
        }
    }
}

/// Runs the results' clock and shows what it has reached: the rolls ticking up, the winner's pop, the
/// burst, the outcome lines. A tap on the pop-up skips to the end.
#[allow(clippy::type_complexity, reason = "a system's queries")]
pub fn animate_results(
    time: Res<Time>,
    mut clocks: Query<(&mut ResultsClock, Ref<Interaction>, Option<&mut AutoClose>)>,
    mut lines: Query<&mut Text, (With<AutoCloseLine>, Without<RollTicker>)>,
    mut tickers: Query<(&RollTicker, &mut Text)>,
    mut winners: Query<(&WinnerRow, &mut BackgroundColor, &mut UiTransform), Without<Burst>>,
    mut reveals: Query<(&RevealAt, &mut Visibility)>,
    mut bursts: Query<(&Burst, &mut BorderColor, &mut UiTransform), Without<WinnerRow>>,
) {
    let Some(t) = clocks
        .iter_mut()
        .next()
        .map(|(mut clock, interaction, auto)| {
            if interaction.is_changed() && *interaction == Interaction::Pressed {
                clock.t = clock.end;
            }
            let before = clock.t;
            clock.t = (clock.t + time.delta_secs()).min(clock.end);
            // The countdown runs once the animation has ended, with whatever of the frame is past it.
            if let Some(mut auto) = auto {
                let past = time.delta_secs() - (clock.t - before);
                if clock.t >= clock.end && past > 0.0 {
                    auto.left -= past;
                }
                let shown = going_on_in(clock.end - clock.t + auto.left);
                for mut text in &mut lines {
                    if text.0 != shown {
                        text.0.clone_from(&shown);
                    }
                }
            }
            clock.t
        })
    else {
        return;
    };
    for (ticker, mut text) in &mut tickers {
        let shown = ticker_value(t, ticker.start, ticker.target)
            .map_or_else(|| "...".to_owned(), |n| n.to_string());
        if text.0 != shown {
            text.0 = shown;
        }
    }
    for (row, mut background, mut transform) in &mut winners {
        if t >= row.at {
            background.0 = row.colour.with_alpha(theme::LOOT_WIN_TINT);
            let p = ((t - row.at) / theme::LOOT_POP_SECS).min(1.0);
            // Up to LOOT_WIN_SCALE and back.
            let bump = 1.0 - (2.0 * p - 1.0).powi(2);
            transform.scale = Vec2::splat(1.0 + (theme::LOOT_WIN_SCALE - 1.0) * bump);
        }
    }
    for (reveal, mut visibility) in &mut reveals {
        let want = if t >= reveal.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != want {
            *visibility = want;
        }
    }
    for (burst, mut border, mut transform) in &mut bursts {
        if t < burst.at {
            continue;
        }
        let p = ((t - burst.at) / theme::LOOT_BURST_SECS).min(1.0);
        transform.scale = Vec2::splat(1.0 + p);
        *border = BorderColor::all(burst.colour.with_alpha(1.0 - p));
    }
}

/// Continue closes the results and gives the timeline back; the boon pick (if any) opens next. A
/// watched batch's results also close when their [`AutoClose`] runs out (issue #15).
pub(crate) fn close_results(
    mut commands: Commands,
    mut events: MessageReader<UiEvent>,
    continues: Query<(), With<LootResultsContinue>>,
    roots: Query<(Entity, Option<&AutoClose>), With<LootResultsRoot>>,
    mut results: ResMut<LootResults>,
    mut picks: ResMut<LootPicks>,
    mut control: ResMut<Control>,
) {
    let pressed = events
        .read()
        .any(|e| matches!(e, UiEvent::Pressed(entity) if continues.contains(*entity)));
    let timed_out = roots
        .iter()
        .any(|(_, auto)| auto.is_some_and(|a| a.left <= 0.0));
    if !pressed && !timed_out {
        return;
    }
    for (root, _) in &roots {
        commands.entity(root).despawn();
    }
    *results = LootResults::default();
    *picks = LootPicks::default();
    control.set_held(false);
}

#[cfg(test)]
mod tests {
    use idle_content::progression::{Slot, SlotKind};
    use idle_sim::snapshot::{ItemView, WornView};
    use idle_sim::state::{ChoiceOption, OptionFacts};

    use super::*;

    fn ring(id: u64, name: &str) -> ItemView {
        ItemView {
            id: ItemInstanceId(id),
            item: format!("item:{id}"),
            name: Some(name.to_owned()),
            icon: Some("INV_Jewelry_Ring_01".to_owned()),
            quality: Some(Quality::Uncommon),
            slot_kind: Some(SlotKind::Finger),
            armor_type: None,
            weapon_type: None,
            raw: None,
            required_level: 1,
            item_level: 20,
            count: 1,
            sell_price_copper: 0,
            bound_to: None,
            holder: None,
            quarantined: false,
            upgrades: Vec::new(),
            contributions: Vec::new(),
            auras: Vec::new(),
            ability_book: None,
            merged: 0,
            rank: 0,
            rank_progress: (0, 0),
            copies_ready: 0,
            copy_of_worn: false,
        }
    }

    fn roller(slot: u8, name: &str, guild: bool, upgrade: Option<i64>) -> RollerView {
        RollerView {
            slot,
            hero: guild.then_some(HeroId(u64::from(slot) + 1)),
            name: name.to_owned(),
            class: "class:warrior".to_owned(),
            is_guild: guild,
            upgrade,
            worn: Vec::new(),
        }
    }

    // [PRES-113] [PRES-115] issue #11: a card's tooltip is the held item's, and beside it a panel per
    // guild roller and slot it would fill, with what is worn there; none for a random.
    #[test]
    fn a_card_compares_with_what_guild_rollers_wear() {
        let mut first = roller(0, "Brann", true, Some(12));
        first.worn = vec![
            WornView {
                slot: Slot::Finger1,
                item: Some(ring(2, "Worn Band")),
            },
            WornView {
                slot: Slot::Finger2,
                item: None,
            },
        ];
        let mut second = roller(2, "Hallkeep", true, None);
        second.worn = vec![
            WornView {
                slot: Slot::Finger1,
                item: None,
            },
            WornView {
                slot: Slot::Finger2,
                item: None,
            },
        ];
        let held = LootRollView {
            item: ring(1, "Held Band"),
            rollers: vec![first, roller(1, "Random", false, None), second],
            guild_can_roll: true,
        };
        let card = card_of(&held);
        assert_eq!(card.tip.first().map(|l| l.text.as_str()), Some("Held Band"));
        let text = |panel: &TipPanel| -> Vec<String> {
            panel.lines.iter().map(|l| l.text.clone()).collect()
        };
        assert_eq!(card.compare.len(), 4, "two guild rollers, two slots each");
        let brann = text(&card.compare[0]);
        assert_eq!(brann[0], "Currently equipped: Brann");
        assert_eq!(brann[1], "Worn Band");
        assert_eq!(
            brann.last().map(String::as_str),
            Some("Upgrade for Brann (score +12)")
        );
        assert_eq!(
            card.compare[0].icon,
            Some(IconRef("INV_Jewelry_Ring_01".to_owned()))
        );
        assert_eq!(
            text(&card.compare[1]),
            ["Currently equipped: Brann", "Nothing in Finger"]
        );
        assert_eq!(
            text(&card.compare[2]),
            [
                "Currently equipped: Hallkeep",
                "Nothing in Finger",
                "Not an upgrade for Hallkeep"
            ]
        );
        assert!(
            card.compare
                .iter()
                .all(|p| !text(p).iter().any(|l| l.contains("Random"))),
            "no panel for a random"
        );
    }

    // [PRES-113] Picks start Need where the sim enabled it, else Pass. A press locks its item (issue
    // #39) and the last lock confirms the batch; then each `LootRoll` of it is answered once: Need 0,
    // Greed 1, Pass 2, and Pass for a Need or Greed the sim did not enable; nothing before the last lock.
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
            tip: Vec::new(),
            compare: Vec::new(),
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
                    label: "Need".into(),
                    enabled,
                    facts: OptionFacts::default(),
                },
                ChoiceOption {
                    label: "Greed".into(),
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
        assert_eq!(picks.choice(ItemInstanceId(1)), Some(LootRollChoice::Need));
        assert_eq!(picks.choice(ItemInstanceId(3)), Some(LootRollChoice::Pass));
        // Issue #39: each press locks its item; the batch is confirmed by the last lock only.
        assert!(picks.lock(ItemInstanceId(2), LootRollChoice::Greed));
        assert!(picks.locked(ItemInstanceId(2)) && !picks.locked(ItemInstanceId(1)));
        assert!(
            !picks.lock(ItemInstanceId(2), LootRollChoice::Pass),
            "a locked item keeps its answer"
        );
        assert!(
            !picks.lock(ItemInstanceId(9), LootRollChoice::Pass),
            "not in the batch"
        );
        assert!(picks.lock(ItemInstanceId(3), LootRollChoice::Pass));
        assert!(!picks.confirmed(), "one item still open");
        assert_eq!(picks.answer(&roll(5, 1, true)), None, "not confirmed yet");
        assert!(picks.lock(ItemInstanceId(1), LootRollChoice::Need));
        assert!(picks.confirmed(), "the last lock confirms");
        assert_eq!(picks.answer(&roll(5, 1, true)), Some(0));
        assert_eq!(picks.answer(&roll(6, 2, true)), Some(1), "picked Greed");
        assert_eq!(picks.answer(&roll(7, 3, false)), Some(2));
        let lock_all = |picks: &mut LootPicks, first: LootRollChoice, third: LootRollChoice| {
            picks.lock(ItemInstanceId(1), first);
            picks.lock(ItemInstanceId(2), LootRollChoice::Need);
            picks.lock(ItemInstanceId(3), third);
        };
        let mut pass = LootPicks::start(&popup);
        lock_all(&mut pass, LootRollChoice::Pass, LootRollChoice::Pass);
        assert_eq!(pass.answer(&roll(5, 1, true)), Some(2), "locked Pass");
        // A Need or Greed the sim did not enable is never sent.
        let mut stale = LootPicks::start(&popup);
        lock_all(&mut stale, LootRollChoice::Need, LootRollChoice::Greed);
        assert_eq!(stale.answer(&roll(7, 3, false)), Some(2));
        assert_eq!(picks.answer(&roll(8, 9, true)), None, "another batch's");
        picks.sent = Some(ChoiceId(5));
        assert_eq!(picks.answer(&roll(5, 1, true)), None, "answered once");
    }

    // [ARCH-040] [PRES-114] Issue #15: a watched batch (auto-pick on) holds its items for the results but
    // answers no `LootRoll` and covers none, so the policy answers them, and turning auto-pick off
    // mid-batch opens the pick pop-up for what is left.
    #[test]
    fn a_watched_batch_answers_nothing() {
        let roll = Choice {
            id: ChoiceId(5),
            kind: ChoiceKind::LootRoll,
            options: ["Need", "Greed", "Pass"]
                .into_iter()
                .map(|label| ChoiceOption {
                    label: label.into(),
                    enabled: true,
                    facts: OptionFacts::default(),
                })
                .collect(),
            context: Some(ChoiceContext::LootRoll {
                item_instance: ItemInstanceId(1),
                item: idle_content::id::ItemId::new("item:x").expect("id"),
            }),
        };
        let picks = LootPicks::watch(&[ItemInstanceId(1), ItemInstanceId(2)], Vec::new());
        assert!(picks.watched() && picks.confirmed());
        assert!(picks.holds(ItemInstanceId(1)) && picks.holds(ItemInstanceId(2)));
        assert!(!picks.holds(ItemInstanceId(3)));
        assert_eq!(picks.choice(ItemInstanceId(1)), None, "nothing picked");
        assert_eq!(picks.answer(&roll), None);
        assert!(!picks.covers(&roll));
        assert_eq!(
            picks.items().collect::<Vec<_>>(),
            [ItemInstanceId(1), ItemInstanceId(2)]
        );
        assert_eq!(going_on_in(4.2), "Going on in 5 s");
        assert_eq!(going_on_in(-1.0), "Going on in 0 s");
    }
}
