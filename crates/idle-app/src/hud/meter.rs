//! The damage meter (spec 10 §3.6, `[PRES-045]`, issue #4): the party's damage in the current fight,
//! ranked, read from the events dispatch lets out, beside the ticker, so it moves with what is on
//! screen. A hit counts what reached HP less overkill and never a unit's damage to itself, the sim's
//! own `UnitTotals.damage`, so at `CombatEnded` the two agree (`[ARCH-040]`: it sums what events carry,
//! and decides nothing).
//!
//! [`DamageMeter`] is the model, which knows nothing of the screen. Below it, the panel's half: the
//! meter's body under the ticker panel's tabs ([`crate::player::ticker::spawn_ticker`]), [`LogTab`]
//! for which tab shows, and [`draw_meter`], which writes [`DamageMeter::rows`] into five bars.

use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::id::kind;
use idle_sim::events::{Event, EventKind, UnitSpawn, UnitVisual};
use idle_sim::state::{TICKS_PER_SEC, Team, Tick, UnitId};

/// One party unit in the fight.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Member {
    unit: UnitId,
    slot: u8,
    name: String,
    class: Option<String>,
    damage: u64,
    /// Healing that reached HP, less overheal, for a healing mode later (D4).
    healing: u64,
}

/// The current fight's sums, until the next `CombatStarted`.
#[derive(Resource, Debug, Default)]
pub struct DamageMeter {
    members: Vec<Member>,
    /// The fight's `CombatStarted`; `None` before the first fight of a run.
    start: Option<Tick>,
    end: Option<Tick>,
    last: Tick,
    /// In a run's preparation fight, which the meter neither resets for nor counts (`[PRES-118]`).
    preparing: bool,
    /// Something shown has moved since the panel last drew it.
    pub changed: bool,
}

/// One bar, in rank order.
#[derive(Clone, Debug, PartialEq)]
pub struct MeterRow {
    pub unit: UnitId,
    pub name: String,
    /// The class's content id, for its colour; `None` for a spec content does not know.
    pub class: Option<String>,
    pub damage: u64,
    /// Damage per second of the fight's game time, in tenths.
    pub dps_tenths: u64,
    /// Share of the party's damage, in basis points.
    pub share_bp: u32,
    /// The bar's fill: damage over the top unit's, 0 when nobody has done any.
    pub fraction: f32,
}

impl DamageMeter {
    /// Follows the log: every event dispatch lets out, in order.
    pub fn note(&mut self, event: &Event, content: &ContentDb) {
        let fighting = self.start.is_some() && self.end.is_none();
        if fighting && event.tick != self.last {
            self.changed = true;
        }
        self.last = event.tick;
        match &event.kind {
            EventKind::CombatStarted { prepare: true, .. } => self.preparing = true,
            EventKind::CombatEnded { .. } if self.preparing => self.preparing = false,
            EventKind::Damage { .. } | EventKind::Heal { .. } if self.preparing => {}
            EventKind::CombatStarted { units, .. } => {
                self.members = units
                    .iter()
                    .filter(|u| u.team == Team::Party)
                    .map(|u| Member {
                        unit: u.unit,
                        slot: u.index,
                        name: u.name.clone(),
                        class: class_of(u, content),
                        damage: 0,
                        healing: 0,
                    })
                    .collect();
                self.start = Some(event.tick);
                self.end = None;
                self.changed = true;
            }
            EventKind::Damage {
                source,
                target,
                amount,
                overkill,
                ..
            } if source != target => {
                if let Some(member) = self.member_mut(*source) {
                    member.damage = member
                        .damage
                        .saturating_add(u64::from(amount.saturating_sub(*overkill)));
                    self.changed = true;
                }
            }
            EventKind::Heal {
                source,
                amount,
                overheal,
                ..
            } => {
                if let Some(member) = self.member_mut(*source) {
                    member.healing = member
                        .healing
                        .saturating_add(u64::from(amount.saturating_sub(*overheal)));
                }
            }
            EventKind::CombatEnded { .. } if self.start.is_some() => {
                self.end = Some(event.tick);
                self.changed = true;
            }
            EventKind::RunStarted { .. } | EventKind::OfflineSimulated { .. } => self.clear(),
            _ => {}
        }
    }

    fn member_mut(&mut self, unit: UnitId) -> Option<&mut Member> {
        self.members.iter_mut().find(|m| m.unit == unit)
    }

    /// Nothing to show: a new run, or back at the menu.
    pub fn clear(&mut self) {
        *self = Self {
            changed: true,
            ..Self::default()
        };
    }

    /// Whether a fight has been seen since the run started (or the save loaded).
    pub fn has_fight(&self) -> bool {
        self.start.is_some()
    }

    /// The fight's game time in ticks: to its end, or to the last event seen while it goes on.
    fn fight_ticks(&self) -> u64 {
        let Some(start) = self.start else { return 0 };
        self.end.unwrap_or(self.last).0.saturating_sub(start.0)
    }

    /// The fight's game time in whole seconds, for the header.
    pub fn fight_secs(&self) -> u64 {
        self.fight_ticks() / TICKS_PER_SEC
    }

    /// The bars, by damage, most first, ties by party slot. A unit with none still has one.
    pub fn rows(&self) -> Vec<MeterRow> {
        let mut members: Vec<&Member> = self.members.iter().collect();
        members.sort_by(|a, b| b.damage.cmp(&a.damage).then(a.slot.cmp(&b.slot)));
        let top = members.first().map_or(0, |m| m.damage);
        let total: u64 = members.iter().map(|m| m.damage).sum();
        let ticks = self.fight_ticks().max(1);
        members
            .into_iter()
            .map(|m| MeterRow {
                unit: m.unit,
                name: m.name.clone(),
                class: m.class.clone(),
                damage: m.damage,
                dps_tenths: m.damage.saturating_mul(TICKS_PER_SEC * 10) / ticks,
                share_bp: m
                    .damage
                    .saturating_mul(10_000)
                    .checked_div(total)
                    .map_or(0, |bp| u32::try_from(bp).unwrap_or(10_000)),
                fraction: if top == 0 {
                    0.0
                } else {
                    (m.damage as f64 / top as f64) as f32
                },
            })
            .collect()
    }

    /// A healing total, kept for a later mode (D4).
    pub fn healing(&self, unit: UnitId) -> Option<u64> {
        self.members
            .iter()
            .find(|m| m.unit == unit)
            .map(|m| m.healing)
    }
}

/// A hero's class: its spec's, from content, else the look's own (a random's spec is in content too).
fn class_of(unit: &UnitSpawn, content: &ContentDb) -> Option<String> {
    content
        .table::<kind::Spec>()
        .key_str(&unit.source)
        .map(|spec| content.get(content.spec_class(spec)).id.as_str().to_owned())
        .or_else(|| match &unit.visual {
            UnitVisual::Character(look) if !look.class.is_empty() => Some(look.class.clone()),
            _ => None,
        })
}

/// An amount as *Details!* writes it: `950`, `12.3K`, `1.2M`.
pub fn format_amount(amount: u64) -> String {
    if amount < 1_000 {
        amount.to_string()
    } else if amount < 1_000_000 {
        let tenths = amount / 100;
        format!("{}.{}K", tenths / 10, tenths % 10)
    } else {
        let tenths = amount / 100_000;
        format!("{}.{}M", tenths / 10, tenths % 10)
    }
}

/// A bar's right-hand text: `12.3K (215.4, 45%)`, total, DPS and share.
pub fn row_figures(row: &MeterRow) -> String {
    format!(
        "{} ({}.{}, {}%)",
        format_amount(row.damage),
        row.dps_tenths / 10,
        row.dps_tenths % 10,
        (row.share_bp + 50) / 100
    )
}

/// The header's fight time, `m:ss`.
pub fn clock(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// How many bars the meter has: a party is always 5.
pub const METER_SLOTS: usize = 5;

/// Which of the ticker panel's tabs shows: the meter on entering the first run, then whichever was
/// picked, for the rest of the app's session (not the save, and not reset at the menu).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogTab {
    #[default]
    Meter,
    Log,
}

impl LogTab {
    pub const ALL: [LogTab; 2] = [LogTab::Meter, LogTab::Log];
    pub const LABELS: [&'static str; 2] = ["Damage", "Log"];

    pub fn index(self) -> usize {
        match self {
            LogTab::Meter => 0,
            LogTab::Log => 1,
        }
    }
}

/// The ticker panel's tab row.
#[derive(Component, Clone, Copy, Debug)]
pub struct TickerTabs;

/// What shows under one tab of the ticker panel.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TickerBody(pub LogTab);

/// The meter tab's body.
#[derive(Component, Clone, Copy, Debug)]
pub struct MeterBody;

/// The fight's time, at the right end of the panel's header strip.
#[derive(Component, Clone, Copy, Debug)]
pub struct MeterHeader;

/// The bar for rank `0` (the top) to `METER_SLOTS - 1`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeterSlot(pub usize);

/// A bar's text: `1. Name` on the left, or `12.3K (215.4, 45%)` on the right.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeterLabel {
    pub rank: usize,
    pub right: bool,
}

/// The meter's body, as a child of the panel's body: the bars, empty until drawn, smooth and in the HUD
/// style (issue #6, `[PRES-047]`). The fight's time is in the panel's header strip. In Native (issue
/// #37, `[PRES-129]`) each bar is the client's `UI-StatusBar` on a clear track, tinted by class when
/// drawn.
pub(crate) fn spawn_meter_body(
    body: &mut ChildSpawnerCommands,
    fonts: &crate::ui::UiFonts,
    look: crate::ui::Theme,
) {
    use crate::ui::{Theme, client_bar, hud_text, smooth_bar, theme};
    body.spawn((
        MeterBody,
        TickerBody(LogTab::Meter),
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::HUD_EDGE_WIDTH),
            width: percent(100),
            ..default()
        },
    ))
    .with_children(|meter| {
        for rank in 0..METER_SLOTS {
            let mut slot = meter.spawn((MeterSlot(rank), Visibility::Hidden));
            match look {
                Theme::Flat => slot.insert(smooth_bar(
                    theme::hud_fill(theme::HUD_TEXT),
                    0.0,
                    theme::HUD_METER_BAR_HEIGHT,
                )),
                Theme::Native => slot.insert(client_bar(
                    theme::HUD_TEXT,
                    0.0,
                    theme::TRANSPARENT,
                    Node {
                        height: px(theme::HUD_METER_BAR_HEIGHT),
                        width: percent(100),
                        ..default()
                    },
                )),
            };
            slot.with_children(|bar| {
                bar.spawn(Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    right: px(0),
                    top: px(0),
                    bottom: px(0),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    padding: UiRect::horizontal(px(theme::SPACE_S)),
                    ..default()
                })
                .with_children(|label| {
                    for right in [false, true] {
                        label.spawn((
                            MeterLabel { rank, right },
                            hud_text(fonts, "", theme::FONT_SMALL, theme::HUD_TEXT),
                            Node {
                                flex_shrink: if right { 0.0 } else { 1.0 },
                                min_width: px(0),
                                ..default()
                            },
                        ));
                    }
                });
            });
        }
    });
}

/// The header strip's clock: the fight's time, `m:ss`, or nothing before the first fight.
pub(crate) fn header(secs: Option<u64>) -> String {
    secs.map(clock).unwrap_or_default()
}

/// Writes the meter into its bars when it has moved (`[PRES-045]`, `[PRES-100]`). A bar slides to its
/// fraction; one past the party's size, and all of them before the first fight, are hidden.
#[allow(
    clippy::type_complexity,
    reason = "a system's queries, read where they are written"
)]
pub(crate) fn draw_meter(
    mut meter: ResMut<DamageMeter>,
    mut header_text: Query<&mut Text, (With<MeterHeader>, Without<MeterLabel>)>,
    mut slots: Query<(&MeterSlot, &mut crate::ui::Bar, &mut Visibility, &Children)>,
    mut fills: Query<(Option<&mut ImageNode>, &mut BackgroundColor), With<crate::ui::BarFill>>,
    mut labels: Query<(&MeterLabel, &mut Text), Without<MeterHeader>>,
    look: Option<Res<crate::ui::ActiveTheme>>,
) {
    if !meter.changed || slots.is_empty() {
        return;
    }
    meter.changed = false;
    let rows = meter.rows();
    let secs = meter.has_fight().then(|| meter.fight_secs());
    for mut text in &mut header_text {
        let line = header(secs);
        if text.0 != line {
            text.0 = line;
        }
    }
    for (slot, mut bar, mut visibility, children) in &mut slots {
        let Some(row) = rows.get(slot.0) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        visibility.set_if_neq(Visibility::Inherited);
        if bar.target() != row.fraction {
            bar.set(row.fraction);
        }
        let class = row
            .class
            .as_deref()
            .map_or(crate::ui::theme::TEXT, crate::ui::theme::class_colour);
        // Native's bars are the client's, in the class colour itself (issue #37).
        let colour = match look.as_deref() {
            Some(crate::ui::ActiveTheme(crate::ui::Theme::Native)) => class,
            _ => crate::ui::theme::hud_fill(class),
        };
        for child in children {
            if let Ok((image, background)) = fills.get_mut(*child) {
                crate::ui::tint_fill(image, background, colour);
            }
        }
    }
    for (label, mut text) in &mut labels {
        let line = match rows.get(label.rank) {
            Some(row) if label.right => row_figures(row),
            Some(row) => format!("{}. {}", label.rank + 1, row.name),
            None => String::new(),
        };
        if text.0 != line {
            text.0 = line;
        }
    }
}

/// A tab picked on the ticker panel, by click.
pub(crate) fn read_log_tabs(
    mut events: MessageReader<crate::ui::UiEvent>,
    rows: Query<(), With<TickerTabs>>,
    mut tab: ResMut<LogTab>,
) {
    for event in events.read() {
        if let crate::ui::UiEvent::TabChosen { tabs, index } = *event
            && rows.contains(tabs)
            && let Some(chosen) = LogTab::ALL.get(index)
        {
            tab.set_if_neq(*chosen);
        }
    }
}

/// The panel shows [`LogTab`]'s body and hides the other, which stays spawned and up to date (the log's
/// text is what a script reads, `[PRES-042]`); the row marks it.
pub(crate) fn show_log_tab(
    tab: Res<LogTab>,
    mut rows: Query<&mut crate::ui::Tabs, With<TickerTabs>>,
    mut bodies: Query<(&TickerBody, &mut Node)>,
) {
    for mut row in &mut rows {
        if row.selected != tab.index() {
            row.selected = tab.index();
        }
    }
    for (body, mut node) in &mut bodies {
        let display = if body.0 == *tab {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::sync::Arc;

    use idle_content::common::School;
    use idle_content::run::{HeldWeapons, Row};
    use idle_sim::events::{CharacterLook, UnitTotals};
    use idle_sim::state::{Appearance, RunId};
    use idle_sim::{Command, Phase};

    use super::*;
    use crate::session::Session;

    fn content() -> Arc<ContentDb> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        Arc::new(idle_content::load_dir(path).expect("the base pack"))
    }

    fn command(text: &str) -> Command {
        serde_json::from_str(text).expect("the command parses")
    }

    fn at(tick: u64, kind: EventKind) -> Event {
        Event {
            tick: Tick(tick),
            seq: 0,
            kind,
        }
    }

    fn spawn(id: u32, team: Team, index: u8, source: &str) -> UnitSpawn {
        UnitSpawn {
            unit: UnitId(id),
            team,
            row: Row::Front,
            index,
            source: source.to_owned(),
            name: format!("Unit {id}"),
            visual: match team {
                Team::Party => UnitVisual::Character(CharacterLook {
                    race_id: 2,
                    class: "class:warrior".to_owned(),
                    appearance: Appearance {
                        gender: 0,
                        skin: 0,
                        face: 0,
                        hair_style: 0,
                        hair_color: 0,
                        facial_feature: 0,
                    },
                    gear: BTreeMap::new(),
                }),
                Team::Enemy => UnitVisual::Creature {
                    display_id: 100,
                    held: HeldWeapons::default(),
                },
            },
            level: 1,
            hp: 100,
            hp_max: 100,
            resource: None,
            resource_now: 0,
            resource_max: 0,
            abilities: Vec::new(),
        }
    }

    /// Three party units (slots 0–2, ids 1–3, the second a mage) and an enemy, id 9.
    fn started(tick: u64) -> Event {
        at(
            tick,
            EventKind::CombatStarted {
                prepare: false,
                pack: "pack:test".to_owned(),
                units: vec![
                    spawn(1, Team::Party, 0, "spec:warrior.protection"),
                    spawn(2, Team::Party, 1, "spec:mage.fire"),
                    spawn(3, Team::Party, 2, "spec:priest.holy"),
                    spawn(9, Team::Enemy, 0, "creature:test"),
                ],
            },
        )
    }

    fn hit(tick: u64, source: u32, target: u32, amount: u32, overkill: u32) -> Event {
        at(
            tick,
            EventKind::Damage {
                source: UnitId(source),
                target: UnitId(target),
                amount,
                school: School::Physical,
                crit: false,
                absorbed: 0,
                overkill,
                hp: 0,
            },
        )
    }

    fn ended(tick: u64) -> Event {
        at(
            tick,
            EventKind::CombatEnded {
                victory: true,
                totals: vec![],
            },
        )
    }

    fn feed(meter: &mut DamageMeter, events: &[Event]) {
        let content = content();
        for event in events {
            meter.note(event, &content);
        }
    }

    fn damage_by_unit(meter: &DamageMeter) -> Vec<(u32, u64)> {
        meter.rows().iter().map(|r| (r.unit.0, r.damage)).collect()
    }

    // [PRES-045] Over a whole seeded Ragefire Chasm run, at every `CombatEnded` each party unit's
    // meter total equals the sim's own `UnitTotals.damage` from that event.
    #[test]
    fn totals_match_the_sims_at_combat_end() {
        let content = content();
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
        session
            .apply(command(
                r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
            ))
            .expect("the run");

        let mut meter = DamageMeter::default();
        let mut checked = 0;
        let mut ran = false;
        // The run's preparation fight is not the meter's (`[PRES-118]`).
        let mut preparing = false;
        for _ in 0..200_000 {
            session.tick();
            for event in crate::player::drain_for_test(&mut session) {
                meter.note(&event, &content);
                if let EventKind::CombatStarted { prepare, .. } = &event.kind {
                    preparing = *prepare;
                }
                if let EventKind::CombatEnded { totals, .. } = &event.kind
                    && !preparing
                {
                    let shown = meter.rows();
                    assert!(!shown.is_empty(), "a fight with no party on the meter");
                    for row in &shown {
                        let sims: &UnitTotals = totals
                            .iter()
                            .find(|t| t.unit == row.unit)
                            .expect("the sim totals every unit");
                        assert_eq!(
                            row.damage, sims.damage,
                            "{} at tick {}",
                            row.name, event.tick.0
                        );
                    }
                    checked += 1;
                }
            }
            let phase = session.phase();
            if matches!(phase, Phase::Walking | Phase::InCombat) {
                ran = true;
            } else if ran && matches!(phase, Phase::Hub | Phase::HubChoice) {
                break;
            }
        }
        assert!(ran, "the run started");
        assert!(checked >= 3, "only {checked} fights checked");
    }

    // [PRES-118] A run's preparation fight neither resets the meter nor feeds it: after it nothing is
    // on the meter, and the first pack fight's bars and clock are that fight's alone.
    #[test]
    fn meter_ignores_preparation() {
        let mut meter = DamageMeter::default();
        let prepare = at(
            1,
            EventKind::CombatStarted {
                prepare: true,
                pack: String::new(),
                units: vec![
                    spawn(1, Team::Party, 0, "spec:warrior.protection"),
                    spawn(2, Team::Party, 1, "spec:mage.fire"),
                ],
            },
        );
        let mended = at(
            5,
            EventKind::Heal {
                source: UnitId(2),
                target: UnitId(1),
                amount: 40,
                school: School::Holy,
                overheal: 0,
                crit: false,
                hp: 100,
            },
        );
        feed(
            &mut meter,
            &[prepare, hit(4, 2, 1, 30, 0), mended, ended(70)],
        );
        assert!(
            !meter.has_fight(),
            "the preparation is no fight of the meter's"
        );
        assert!(meter.rows().is_empty(), "{:?}", meter.rows());
        assert_eq!(meter.healing(UnitId(2)), None);

        feed(
            &mut meter,
            &[started(100), hit(105, 1, 9, 25, 0), ended(120)],
        );
        assert!(meter.has_fight());
        assert_eq!(damage_by_unit(&meter), vec![(1, 25), (2, 0), (3, 0)]);
        assert_eq!(meter.healing(UnitId(2)), Some(0));
        assert_eq!(meter.fight_secs(), 2, "the pack fight's 20 ticks");
    }

    // [PRES-045] Overkill and a unit's damage to itself do not count.
    #[test]
    fn overkill_and_self_damage_do_not_count() {
        let mut meter = DamageMeter::default();
        feed(
            &mut meter,
            &[started(10), hit(11, 1, 9, 100, 30), hit(12, 2, 2, 50, 0)],
        );
        assert_eq!(damage_by_unit(&meter), vec![(1, 70), (2, 0), (3, 0)]);
    }

    // [PRES-045] Enemies deal damage but are not ranked.
    #[test]
    fn enemies_are_not_ranked() {
        let mut meter = DamageMeter::default();
        feed(&mut meter, &[started(10), hit(11, 9, 1, 500, 0)]);
        let rows = meter.rows();
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|r| r.unit != UnitId(9) && r.damage == 0));
    }

    // [PRES-045] Most damage first, ties by party slot; the top bar is full, the others scaled to it,
    // shares of the party's total; classes from the spec.
    #[test]
    fn ranks_by_damage_then_slot() {
        let mut meter = DamageMeter::default();
        feed(
            &mut meter,
            &[
                started(10),
                hit(11, 3, 9, 50, 0),
                hit(12, 2, 9, 100, 0),
                hit(13, 1, 9, 50, 0),
            ],
        );
        let rows = meter.rows();
        assert_eq!(
            rows.iter().map(|r| r.unit.0).collect::<Vec<_>>(),
            vec![2, 1, 3]
        );
        assert_eq!(rows[0].fraction, 1.0);
        assert_eq!(rows[1].fraction, 0.5);
        assert_eq!(
            rows.iter().map(|r| r.share_bp).collect::<Vec<_>>(),
            vec![5_000, 2_500, 2_500]
        );
        assert_eq!(rows[0].class.as_deref(), Some("class:mage"));
        assert_eq!(rows[2].class.as_deref(), Some("class:priest"));
    }

    // [PRES-045] D3 (a): the last fight's bars stay through the walk until the next fight starts.
    #[test]
    fn the_last_fight_stays_until_the_next_starts() {
        let mut meter = DamageMeter::default();
        feed(&mut meter, &[started(10), hit(11, 1, 9, 80, 0), ended(20)]);
        let walk = at(
            40,
            EventKind::SegmentEntered {
                index: 1,
                zone: "zone:test".to_owned(),
            },
        );
        feed(&mut meter, &[walk]);
        assert_eq!(meter.rows()[0].damage, 80);
        assert_eq!(meter.fight_secs(), 1, "the clock stops at the fight's end");
        feed(&mut meter, &[started(50)]);
        assert!(meter.rows().iter().all(|r| r.damage == 0));
    }

    // [PRES-045] A run's start, and an offline session, clear the meter.
    #[test]
    fn a_run_start_clears_it() {
        let mut meter = DamageMeter::default();
        feed(&mut meter, &[started(10), hit(11, 1, 9, 80, 0), ended(20)]);
        let run = at(
            30,
            EventKind::RunStarted {
                run: RunId(2),
                dungeon: "dungeon:ragefire_chasm".to_owned(),
                party: vec![],
                modifiers: vec![],
            },
        );
        meter.changed = false;
        feed(&mut meter, &[run]);
        assert!(meter.rows().is_empty());
        assert!(!meter.has_fight());
        assert!(meter.changed);
    }

    // [PRES-045] DPS is over the fight's game ticks, to the last event while it goes on and to its
    // end after, at 10 ticks a second.
    #[test]
    fn dps_is_over_the_fights_ticks() {
        let mut meter = DamageMeter::default();
        feed(&mut meter, &[started(100), hit(150, 1, 9, 1_000, 0)]);
        // 1000 over 5 s.
        assert_eq!(meter.rows()[0].dps_tenths, 2_000);
        feed(&mut meter, &[hit(200, 2, 9, 1, 0), ended(200)]);
        // 1000 over 10 s.
        assert_eq!(meter.rows()[0].dps_tenths, 1_000);
        assert_eq!(meter.fight_secs(), 10);
        assert_eq!(row_figures(&meter.rows()[0]), "1.0K (100.0, 100%)");
        assert_eq!(clock(83), "1:23");
    }

    // [PRES-045]
    #[test]
    fn format_amount_reads_like_details() {
        assert_eq!(format_amount(0), "0");
        assert_eq!(format_amount(999), "999");
        assert_eq!(format_amount(1_000), "1.0K");
        assert_eq!(format_amount(12_345), "12.3K");
        assert_eq!(format_amount(1_234_567), "1.2M");
    }
}
