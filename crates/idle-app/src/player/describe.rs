//! An event as one line of text (spec 10 `[PRES-042]`): the combat log ticker, and what a script or an
//! agent reads in place of the screen (spec 12 §3.9).
//!
//! `idle-headless play` keeps its own text for now (§7 Q2). Its log levels and multi-line reports are a
//! terminal's, so moving this into the sim waits until the two want the same strings.
//!
//! No `_` arm in [`describe`] or [`kind_name`], so a new variant does not compile until it has a line.
//! `tests/describe.rs` holds that to the source.

use crate::ui::Coin;
use idle_content::id::kind;
use idle_content::run::Node;
use idle_content::{ContentDb, DefOf};
use idle_sim::events::{
    DropReason, LootRollChoice, LootRollEntry, LootSource, MissionOutcome, ResolvedBy,
    SettingChange,
};
use idle_sim::state::{ChoiceContext, HeroId, ItemInstanceId, RunOutcome, Team, UnitId, WipeSite};
use idle_sim::{EventKind, Snapshot};

use idle_content::common::ChoiceKind;

/// Who is in the fight being presented, as its `CombatStarted` said. The snapshot is as of the sim, which
/// leads the screen: by the time a fight's last blows are shown, its `combat` view can be gone, or be the
/// next fight's, where the same ids are other units.
///
/// It outlives `CombatEnded`, as a fight's auras are stripped after that, and a run aura's `AuraApplied`
/// comes just before the next `CombatStarted`, on a party unit, whose id is its slot in every fight.
///
/// Empty means no `CombatStarted` has been seen for what is on screen: a save loaded mid-fight, or a run
/// that an offline session left mid-fight, whose events were not kept. The snapshot's fight is the one
/// on screen then.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cast(pub Vec<(UnitId, String)>);

impl Cast {
    /// Follows the log. Called with every event in order, before it is described.
    pub fn note(&mut self, event: &EventKind) {
        if let EventKind::CombatStarted { units, .. } = event {
            self.0 = units.iter().map(|u| (u.unit, u.name.clone())).collect();
        } else if matches!(
            event,
            EventKind::RunStarted { .. } | EventKind::OfflineSimulated { .. }
        ) {
            self.0.clear();
        }
    }
}

/// What a line's names come from, beside the snapshot: display data from content (`[PRES-050]`), and
/// the fight on screen.
#[derive(Clone, Copy)]
pub struct Names<'a> {
    pub content: &'a ContentDb,
    pub cast: &'a Cast,
}

impl Names<'_> {
    /// A content id's display name, or the end of the id for one the pack does not have.
    fn of(&self, id: &str) -> String {
        fn def<'a, K: DefOf>(db: &'a ContentDb, id: &str) -> Option<&'a K::Def> {
            db.table::<K>().key_str(id).map(|key| db.get(key))
        }
        let db = self.content;
        let found = match id.split(':').next().unwrap_or("") {
            "ability" => def::<kind::Ability>(db, id).map(|d| d.name.clone()),
            "aura" => def::<kind::Aura>(db, id).map(|d| d.name.clone()),
            "boon" => def::<kind::Boon>(db, id).map(|d| d.name.clone()),
            "class" => def::<kind::Class>(db, id).map(|d| d.name.clone()),
            "creature" => def::<kind::Creature>(db, id).map(|d| d.name.clone()),
            "dungeon" => def::<kind::Dungeon>(db, id).map(|d| d.name.clone()),
            "event" => def::<kind::Event>(db, id).map(|d| d.name.clone()),
            "item" => def::<kind::Item>(db, id).map(|d| d.name.clone()),
            "mission" => def::<kind::Mission>(db, id).map(|d| d.name.clone()),
            "modifier" => def::<kind::Modifier>(db, id).map(|d| d.name.clone()),
            "pack" => def::<kind::Pack>(db, id).and_then(|d| d.name.clone()),
            "race" => def::<kind::Race>(db, id).map(|d| d.name.clone()),
            "spec" => def::<kind::Spec>(db, id).map(|d| d.name.clone()),
            "talent" => def::<kind::Talent>(db, id).map(|d| d.name.clone()),
            "trait" => def::<kind::Trait>(db, id).map(|d| d.name.clone()),
            _ => None,
        };
        found.unwrap_or_else(|| id.rsplit(['.', ':']).next().unwrap_or(id).to_owned())
    }

    /// A unit of the fight on screen. With no `CombatStarted` seen, as on a save loaded mid-fight, the
    /// snapshot's fight is the one on screen.
    fn unit(&self, snapshot: &Snapshot, unit: UnitId) -> String {
        let cast = self.cast.0.iter().find(|(id, _)| *id == unit);
        let cast = cast.map(|(_, name)| name.clone());
        cast.or_else(|| {
            let fight = snapshot
                .combat
                .as_ref()
                .filter(|_| self.cast.0.is_empty())?;
            let view = fight.units.iter().find(|view| view.spawn.unit == unit)?;
            Some(view.spawn.name.clone())
        })
        .unwrap_or_else(|| format!("unit {}", unit.0))
    }

    fn units(&self, snapshot: &Snapshot, units: &[UnitId]) -> String {
        let names: Vec<_> = units.iter().map(|u| self.unit(snapshot, *u)).collect();
        names.join(", ")
    }
}

fn hero(snapshot: &Snapshot, id: HeroId) -> String {
    let roster = snapshot.roster.iter().find(|hero| hero.id == id);
    let queued = || {
        let guild = snapshot.guild.as_ref()?;
        let queue = &guild.pending_invites;
        queue.iter().map(|c| &c.hero).find(|hero| hero.id == id)
    };
    let in_run = || {
        let party = &snapshot.run.as_ref()?.party;
        party.iter().find(|member| member.hero == Some(id))
    };
    roster
        .or_else(queued)
        .map(|hero| hero.name.clone())
        .or_else(|| in_run().map(|member| member.name.clone()))
        .unwrap_or_else(|| format!("hero {}", id.0))
}

/// A party slot: a random has a name only in the run.
fn slot(snapshot: &Snapshot, at: u8, id: Option<HeroId>) -> String {
    let member = snapshot
        .run
        .as_ref()
        .and_then(|run| run.party.get(usize::from(at)));
    match (member, id) {
        (Some(member), _) => member.name.clone(),
        (None, Some(id)) => hero(snapshot, id),
        (None, None) => format!("party slot {at}"),
    }
}

/// An item that has left the guild has no name to ask for, which is `ItemSold` and `ItemDestroyed`.
fn item(snapshot: &Snapshot, id: ItemInstanceId) -> String {
    let worn = snapshot
        .roster
        .iter()
        .flat_map(|hero| &hero.equipment)
        .map(|slot| &slot.item);
    let found = snapshot
        .inventory
        .items
        .iter()
        .chain(worn)
        .find(|item| item.id == id);
    match found {
        Some(item) if item.quarantined => "Unknown item".to_owned(),
        Some(item) => item.name.clone().unwrap_or_else(|| item.item.clone()),
        None => format!("item {}", id.0),
    }
}

/// Each roller's choice and roll in slot order, as `NAME needs 42` ("-" for a Greed beaten by a Need).
fn rolls_said(snapshot: &Snapshot, rolls: &[LootRollEntry]) -> Vec<String> {
    rolls
        .iter()
        .map(|r| {
            let verb = match r.choice {
                LootRollChoice::Need => "needs",
                LootRollChoice::Greed => "greeds",
                LootRollChoice::Pass => "passes",
            };
            let roll = r.roll.map_or_else(|| "-".to_owned(), |n| n.to_string());
            format!("{} {verb} {roll}", slot(snapshot, r.slot, r.hero))
        })
        .collect()
}

/// Coin as the client writes it: `1g 23s 45c`.
pub fn money(copper: u64) -> String {
    let words: Vec<String> = money_coins(copper)
        .into_iter()
        .map(|(count, coin)| {
            let letter = match coin {
                Coin::Gold => 'g',
                Coin::Silver => 's',
                Coin::Copper => 'c',
            };
            format!("{count}{letter}")
        })
        .collect();
    words.join(" ")
}

/// A sum in the coins that are not zero: `6s`, `1g`, `1g 50s`, `1g 23s 45c`; `0c` for nothing. The
/// Missions board writes a reward range with it (issue #62 /fix), where [`money`]'s `6s 0c` reads
/// as noise.
pub fn coin_words(copper: u64) -> String {
    if copper == 0 {
        return "0c".to_owned();
    }
    let coins = [
        (copper / 10_000, 'g'),
        (copper / 100 % 100, 's'),
        (copper % 100, 'c'),
    ];
    let words: Vec<String> = coins
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, letter)| format!("{count}{letter}"))
        .collect();
    words.join(" ")
}

/// The same sum as [`money`], as coins (issue #19): gold and silver only once there are any, copper
/// always. `ui::coins` draws it with the client's coin icons.
pub fn money_coins(copper: u64) -> Vec<(u64, Coin)> {
    let (gold, silver, rest) = (copper / 10_000, copper / 100 % 100, copper % 100);
    let mut coins = Vec::with_capacity(3);
    if gold > 0 {
        coins.push((gold, Coin::Gold));
    }
    if gold > 0 || silver > 0 {
        coins.push((silver, Coin::Silver));
    }
    coins.push((rest, Coin::Copper));
    coins
}

fn counted(name: &str, count: u16) -> String {
    if count > 1 {
        format!("{name} x{count}")
    } else {
        name.to_owned()
    }
}

fn stacked(name: &str, stacks: u8) -> String {
    if stacks > 1 {
        format!("{name} ({stacks})")
    } else {
        name.to_owned()
    }
}

fn on_off(enabled: bool) -> &'static str {
    if enabled { "on" } else { "off" }
}

fn from_where(names: &Names, from: &LootSource) -> String {
    match from {
        LootSource::Kill { creature, .. } | LootSource::SequenceKill { creature } => {
            format!(" from {}", names.of(creature))
        }
        LootSource::Chest { .. } => " from a chest".to_owned(),
        LootSource::Event { .. } => String::new(),
    }
}

/// The one line for an event (`[PRES-042]`). The snapshot may be ahead of the event, as the sim is, so
/// a name it no longer has falls back to the id, and no line depends on a number in it.
pub fn describe(event: &EventKind, snapshot: &Snapshot, names: &Names) -> String {
    let unit = |id: &UnitId| names.unit(snapshot, *id);
    match event {
        #[cfg(feature = "sim-trace")]
        EventKind::Trace { msg } => format!("Trace: {msg}"),
        EventKind::ChoiceRequested { choice } => {
            let what = match choice.kind {
                ChoiceKind::BoonPick => "Choose a boon".to_owned(),
                ChoiceKind::EventDecision => "Decide what to do".to_owned(),
                ChoiceKind::Vendor => "A vendor offers wares".to_owned(),
                ChoiceKind::StarterTrait => "Choose a starting trait".to_owned(),
                ChoiceKind::Invite => "Invite one of the party".to_owned(),
                ChoiceKind::OfflineRecruit => "Consider a recruit".to_owned(),
                ChoiceKind::TalentPick => match &choice.context {
                    Some(ChoiceContext::TalentPick { hero: id, tier }) => {
                        format!("{} picks a tier {tier} talent", hero(snapshot, *id))
                    }
                    Some(ChoiceContext::LootRoll { .. }) | None => "Pick a talent".to_owned(),
                },
                ChoiceKind::LootRoll => match &choice.context {
                    Some(ChoiceContext::LootRoll { item, .. }) => {
                        format!("Roll for {}?", names.of(item.as_str()))
                    }
                    Some(ChoiceContext::TalentPick { .. }) | None => "Roll for loot?".to_owned(),
                },
            };
            let options: Vec<_> = choice.options.iter().map(|o| o.label.as_str()).collect();
            format!("{what}: {}", options.join(", "))
        }
        EventKind::ChoiceResolved { option, by, .. } => {
            let who = match by {
                ResolvedBy::Player => "you chose",
                ResolvedBy::Policy => "auto-pick chose",
            };
            format!("Answered: {who} option {}", u16::from(*option) + 1)
        }
        EventKind::ChoiceWithdrawn { .. } => "The question is set aside for now".to_owned(),
        EventKind::RunStarted {
            dungeon,
            party,
            modifiers,
            ..
        } => {
            let members: Vec<_> = party.iter().map(|member| member.name.as_str()).collect();
            let modifiers: Vec<_> = modifiers.iter().map(|id| names.of(id)).collect();
            let modifiers = if modifiers.is_empty() {
                String::new()
            } else {
                format!(" ({})", modifiers.join(", "))
            };
            format!(
                "{} begins{modifiers}: {}",
                names.of(dungeon),
                members.join(", ")
            )
        }
        EventKind::SegmentEntered { zone, .. } => format!("Walking on: {zone}"),
        EventKind::WalkProgress { index, progress_bp } => {
            format!("Walking stretch {}, {}%", index + 1, progress_bp / 100)
        }
        EventKind::NodeReached { node, .. } => match node {
            Node::Boss(_) => "A boss bars the way".to_owned(),
            Node::Event(_) => "Something stirs ahead".to_owned(),
            Node::Shrine(_) => "A shrine".to_owned(),
            Node::Chest(_) => "A chest".to_owned(),
            Node::Exit => "The exit".to_owned(),
        },
        EventKind::DungeonCleared { dungeon } => format!("{} cleared!", names.of(dungeon)),
        EventKind::ModifierUnlocked { modifier } => {
            format!("Modifier unlocked: {}", names.of(modifier))
        }
        EventKind::DungeonUnlocked { dungeon } => {
            format!("Dungeon unlocked: {}", names.of(dungeon))
        }
        EventKind::RunFinished { outcome, summary } => {
            let how = match outcome {
                RunOutcome::Cleared => "cleared".to_owned(),
                RunOutcome::Abandoned => "abandoned".to_owned(),
                RunOutcome::Wiped { at } => {
                    let site = match at {
                        WipeSite::Boss { pack } | WipeSite::Random { pack } => pack.as_str(),
                        WipeSite::Event { event } => event.as_str(),
                    };
                    format!("wiped at {}", names.of(site))
                }
            };
            format!(
                "Run over: {} {how}, {} fights, {} kills, {} items, {}, {} guild xp",
                names.of(summary.dungeon.as_str()),
                summary.fights,
                summary.kills,
                summary.loot_count,
                money(summary.gold_copper),
                summary.guild_xp
            )
        }
        EventKind::GuildXpGained { amount, xp } => format!("The guild gains {amount} xp ({xp})"),
        EventKind::GuildLevelUp { level, roster_cap } => {
            format!("The guild reaches level {level}, roster cap {roster_cap}")
        }
        EventKind::HeroCreated { name, guild, .. } => format!("{name} founds {guild}"),
        EventKind::HeroDismissed { hero: id, .. } => {
            format!("{} leaves the guild", hero(snapshot, *id))
        }
        EventKind::GuildRenamed { name } => format!("The guild is now {name}"),
        EventKind::OfflineSimulated { report } => format!(
            "While away: {} runs, {} clears, {} wipes, {} items, {}{}",
            report.runs,
            report.clears,
            report.wipes.len(),
            report.loot.len(),
            money(report.gold_copper),
            if report.truncated {
                ", cut short at the cap"
            } else {
                ""
            }
        ),
        EventKind::TraitGained { hero: id, r#trait } => {
            format!(
                "{} gains the trait {}",
                hero(snapshot, *id),
                names.of(r#trait)
            )
        }
        // A random has no name in the snapshot; the `ChoiceRequested` after this lists them.
        EventKind::InviteOffered { candidates, .. } => {
            format!("The run went well: {} may be invited", candidates.len())
        }
        EventKind::HeroRecruited { name, .. } => format!("{name} joins the guild"),
        EventKind::CandidateQueued { hero: id, .. } => {
            format!("{} waits to be asked again", hero(snapshot, *id))
        }
        EventKind::CandidateDropped { name, reason, .. } => {
            let why = match reason {
                DropReason::Overflow => "the queue is full",
                DropReason::SameRunAccepted => "another from that run was taken",
                DropReason::Rejected => "turned down",
            };
            format!("{name} is no longer waiting: {why}")
        }
        EventKind::MissionBoardRefreshed { offers, .. } => {
            format!("New missions on the board: {}", offers.len())
        }
        EventKind::MissionStarted { def, heroes, .. } => {
            let who: Vec<_> = heroes.iter().map(|h| hero(snapshot, *h)).collect();
            format!("{} set out on {}", who.join(", "), names.of(def))
        }
        EventKind::MissionFinished {
            def,
            outcome,
            gold_copper,
            ..
        } => {
            let how = match outcome {
                MissionOutcome::Failed => "failed",
                MissionOutcome::Success => "succeeded",
                MissionOutcome::Critical => "was a critical success",
            };
            let gold = if *gold_copper > 0 {
                format!(" ({})", money(*gold_copper))
            } else {
                String::new()
            };
            format!("{} {how}{gold}", names.of(def))
        }
        EventKind::MissionRecalled { heroes, .. } => {
            let who: Vec<_> = heroes.iter().map(|h| hero(snapshot, *h)).collect();
            format!("{} called back from a mission", who.join(", "))
        }
        EventKind::CombatStarted { prepare: true, .. } => "The party prepares.".to_owned(),
        EventKind::CombatStarted { pack, units, .. } => {
            let foes: Vec<_> = units
                .iter()
                .filter(|spawn| match spawn.team {
                    Team::Enemy => true,
                    Team::Party => false,
                })
                .map(|spawn| spawn.name.as_str())
                .collect();
            format!("Fight, {}: {}", names.of(pack), foes.join(", "))
        }
        EventKind::AtbFilled { unit: id } => format!("{} is ready", unit(id)),
        EventKind::CooldownStarted {
            unit: id,
            ability,
            ready_at,
        } => format!(
            "{}'s {} is ready again at tick {}",
            unit(id),
            names.of(ability),
            ready_at.0
        ),
        EventKind::CastStarted {
            unit: id, ability, ..
        } => {
            format!("{} begins casting {}", unit(id), names.of(ability))
        }
        EventKind::AbilityUsed {
            unit: id,
            ability,
            targets,
        } => {
            let on = names.units(snapshot, targets);
            let on = if on.is_empty() {
                on
            } else {
                format!(" on {on}")
            };
            format!("{} uses {}{on}", unit(id), names.of(ability))
        }
        EventKind::HpRegen {
            unit: id,
            amount,
            hp,
        } => {
            format!("{} regains {amount} ({hp} hp)", unit(id))
        }
        EventKind::Damage {
            source,
            target,
            amount,
            school,
            crit,
            absorbed,
            overkill,
            hp,
        } => {
            let mut notes = String::new();
            if *crit {
                notes.push_str(", crit");
            }
            if *absorbed > 0 {
                notes.push_str(&format!(", {absorbed} absorbed"));
            }
            if *overkill > 0 {
                notes.push_str(&format!(", {overkill} overkill"));
            }
            format!(
                "{} hits {} for {amount} {school:?}{notes} ({hp} hp left)",
                unit(source),
                unit(target)
            )
        }
        EventKind::Heal {
            source,
            target,
            amount,
            school,
            crit,
            overheal,
            hp,
        } => {
            let mut notes = String::new();
            if *crit {
                notes.push_str(", crit");
            }
            if *overheal > 0 {
                notes.push_str(&format!(", {overheal} overheal"));
            }
            format!(
                "{} heals {} for {amount} {school:?}{notes} ({hp} hp)",
                unit(source),
                unit(target)
            )
        }
        EventKind::AuraApplied {
            target,
            aura,
            stacks,
            ..
        } => {
            format!(
                "{} gains {}",
                unit(target),
                stacked(&names.of(aura), *stacks)
            )
        }
        EventKind::AuraRefreshed {
            target,
            aura,
            stacks,
            ..
        } => {
            format!(
                "{} renews {}",
                unit(target),
                stacked(&names.of(aura), *stacks)
            )
        }
        EventKind::AuraRemoved { target, aura } => {
            format!("{} loses {}", unit(target), names.of(aura))
        }
        EventKind::AuraExpired { target, aura } => {
            format!("{} fades from {}", names.of(aura), unit(target))
        }
        EventKind::ResourceChanged {
            unit: id,
            delta,
            now,
        } => {
            format!("{} resource {delta:+}, now {now}", unit(id))
        }
        EventKind::ThreatChanged {
            unit: id,
            target,
            now,
        } => {
            format!("{}'s threat on {} is {now}", unit(id), unit(target))
        }
        EventKind::CastInterrupted { unit: id } => format!("{}'s cast is interrupted", unit(id)),
        EventKind::UnitDied { unit: id, killer } => match killer {
            Some(killer) => format!("{} is killed by {}", unit(id), unit(killer)),
            None => format!("{} dies", unit(id)),
        },
        EventKind::UnitFled { unit: id } => format!("{} flees", unit(id)),
        EventKind::UnitResurrected { unit: id, hp } => {
            format!("{} is back on their feet ({hp} hp)", unit(id))
        }
        EventKind::UnitActivated { unit: id } => format!("{} joins the fight", unit(id)),
        EventKind::CombatEnded { victory, .. } => if *victory {
            "The fight is won"
        } else {
            "The party falls"
        }
        .to_owned(),
        EventKind::XpGained {
            slot: at,
            hero: id,
            amount,
            level_up,
        } => {
            let who = slot(snapshot, *at, *id);
            match level_up {
                Some(level) => format!("{who} reaches level {level}"),
                None => format!("{who} gains {amount} xp"),
            }
        }
        EventKind::TalentTierUnlocked {
            slot: at,
            hero: id,
            tier,
        } => {
            format!("{} can pick a tier {tier} talent", slot(snapshot, *at, *id))
        }
        EventKind::AbilityLearned {
            slot: at,
            hero: id,
            ability,
            quality,
        } => {
            format!(
                "{} learns {} ({quality:?})",
                slot(snapshot, *at, *id),
                names.of(ability),
            )
        }
        EventKind::AbilityUpgraded {
            hero: id,
            ability,
            quality,
        } => {
            format!(
                "{}'s {} is now {quality:?}",
                hero(snapshot, *id),
                names.of(ability),
            )
        }
        EventKind::TalentPicked {
            hero: id,
            talent,
            tier,
        } => {
            format!(
                "{} learns {} (tier {tier})",
                hero(snapshot, *id),
                names.of(talent)
            )
        }
        EventKind::LootDropped {
            item: id,
            count,
            from,
            ..
        } => {
            format!(
                "Loot: {}{}",
                counted(&names.of(id), *count),
                from_where(names, from)
            )
        }
        EventKind::LootRollsHeld { items } => match items.len() {
            1 => "1 item held for loot rolls".to_owned(),
            n => format!("{n} items held for loot rolls"),
        },
        EventKind::LootRolled {
            item: id,
            rolls,
            winner,
            assigned,
            ..
        } => {
            // `[PRES-114]` The Needs and Greeds with their rolls ("-" for a Greed beaten by a
            // Need), then who wins: a guild hero keeps it in their bags, a random takes it away,
            // and with no roll the quiet roll binds it to a guild hero (`[PROG-059]`).
            let item = names.of(id);
            let said = rolls_said(snapshot, rolls);
            let won = rolls.iter().find(|r| Some(r.slot) == *winner);
            let end = match won {
                Some(r) if r.hero.is_some() => {
                    format!("{} wins it", slot(snapshot, r.slot, r.hero))
                }
                Some(r) => format!(
                    "{} wins it and takes it away",
                    slot(snapshot, r.slot, r.hero)
                ),
                None => match assigned {
                    Some(h) => format!("nobody rolls; to {}'s bags", hero(snapshot, *h)),
                    None => "nobody rolls; to the guild bank".to_owned(),
                },
            };
            if said.is_empty() {
                format!("Loot roll for {item}: {end}")
            } else {
                format!("Loot roll for {item}: {}; {end}", said.join(", "))
            }
        }
        // `[PROG-059]` The quiet roll at run end (issue #33): who it is bound to, then the rolls.
        EventKind::LootAssigned {
            item: id,
            hero: h,
            rolls,
            ..
        } => {
            let said = rolls_said(snapshot, rolls);
            let to = format!("{} goes to {}", names.of(id), hero(snapshot, *h));
            if said.is_empty() {
                to
            } else {
                format!("{to} (rolls {})", said.join(", "))
            }
        }
        EventKind::GoldGained { amount } => format!("+{}", money(*amount)),
        EventKind::GoldSpent { amount } => format!("Spent {}", money(*amount)),
        EventKind::ItemEquipped {
            hero: id,
            slot: place,
            def,
            ..
        } => {
            format!(
                "{} equips {} ({place:?})",
                hero(snapshot, *id),
                names.of(def)
            )
        }
        EventKind::ItemUnequipped {
            hero: id,
            slot: place,
            item: instance,
        } => format!(
            "{} takes off {} ({place:?})",
            hero(snapshot, *id),
            item(snapshot, *instance)
        ),
        EventKind::ItemRanked {
            item: instance,
            merged,
            rank_before,
            rank,
            ..
        } => {
            if rank > rank_before {
                format!("{} reached +{rank}", item(snapshot, *instance))
            } else {
                format!(
                    "{} copies merged into {}",
                    merged,
                    item(snapshot, *instance)
                )
            }
        }
        EventKind::ItemSold {
            item: instance,
            copper,
        } => {
            format!("Sold {} for {}", item(snapshot, *instance), money(*copper))
        }
        EventKind::ItemDestroyed { item: instance } => {
            format!("Destroyed {}", item(snapshot, *instance))
        }
        EventKind::BoonOffered { boons, .. } => {
            let offers: Vec<_> = boons.iter().map(|offer| names.of(&offer.boon)).collect();
            format!("Boons on offer: {}", offers.join(", "))
        }
        EventKind::BoonTaken { boon, stacks } => {
            format!("Boon: {}", stacked(&names.of(boon), *stacks))
        }
        EventKind::RunAuraApplied { aura, slots } => {
            let on: Vec<_> = slots.iter().map(|at| slot(snapshot, *at, None)).collect();
            let on = if on.is_empty() {
                "the party".to_owned()
            } else {
                on.join(", ")
            };
            format!("{} on {on}", names.of(aura))
        }
        EventKind::EventTriggered { event: id } => format!("Event: {}", names.of(id)),
        EventKind::EventResolved {
            event: id,
            option,
            outcome,
        } => format!(
            "{}: option {}, outcome {}",
            names.of(id),
            u16::from(*option) + 1,
            u16::from(*outcome) + 1
        ),
        EventKind::PartyHpChanged {
            slot: at,
            hero: id,
            delta,
            hp,
            hp_max,
        } => {
            let verb = if *delta < 0 { "loses" } else { "gains" };
            format!(
                "{} {verb} {} hp ({hp}/{hp_max})",
                slot(snapshot, *at, *id),
                delta.unsigned_abs()
            )
        }
        EventKind::ConsumableUsed {
            item: id,
            count,
            from,
        } => {
            format!(
                "Used: {}{}",
                counted(&names.of(id), *count),
                from_where(names, from)
            )
        }
        EventKind::ItemBought { item: id, price } => {
            format!("Bought {} for {}", names.of(id), money(*price))
        }
        EventKind::SettingChanged { setting } => match setting {
            SettingChange::SkipCombat { enabled } => format!("Skip combat {}", on_off(*enabled)),
            SettingChange::OfflineCapHours { hours } => format!("Offline cap {hours} h"),
            SettingChange::AutoEquip { enabled } => format!("Auto-equip {}", on_off(*enabled)),
        },
    }
}

/// A variant's name, for the coverage counter (`[PRES-020]`).
pub const fn kind_name(event: &EventKind) -> &'static str {
    match event {
        #[cfg(feature = "sim-trace")]
        EventKind::Trace { .. } => "Trace",
        EventKind::ChoiceRequested { .. } => "ChoiceRequested",
        EventKind::ChoiceResolved { .. } => "ChoiceResolved",
        EventKind::ChoiceWithdrawn { .. } => "ChoiceWithdrawn",
        EventKind::RunStarted { .. } => "RunStarted",
        EventKind::SegmentEntered { .. } => "SegmentEntered",
        EventKind::WalkProgress { .. } => "WalkProgress",
        EventKind::NodeReached { .. } => "NodeReached",
        EventKind::DungeonCleared { .. } => "DungeonCleared",
        EventKind::ModifierUnlocked { .. } => "ModifierUnlocked",
        EventKind::DungeonUnlocked { .. } => "DungeonUnlocked",
        EventKind::RunFinished { .. } => "RunFinished",
        EventKind::GuildXpGained { .. } => "GuildXpGained",
        EventKind::GuildLevelUp { .. } => "GuildLevelUp",
        EventKind::HeroCreated { .. } => "HeroCreated",
        EventKind::HeroDismissed { .. } => "HeroDismissed",
        EventKind::GuildRenamed { .. } => "GuildRenamed",
        EventKind::OfflineSimulated { .. } => "OfflineSimulated",
        EventKind::TraitGained { .. } => "TraitGained",
        EventKind::InviteOffered { .. } => "InviteOffered",
        EventKind::HeroRecruited { .. } => "HeroRecruited",
        EventKind::CandidateQueued { .. } => "CandidateQueued",
        EventKind::CandidateDropped { .. } => "CandidateDropped",
        EventKind::MissionBoardRefreshed { .. } => "MissionBoardRefreshed",
        EventKind::MissionStarted { .. } => "MissionStarted",
        EventKind::MissionFinished { .. } => "MissionFinished",
        EventKind::MissionRecalled { .. } => "MissionRecalled",
        EventKind::CombatStarted { .. } => "CombatStarted",
        EventKind::AtbFilled { .. } => "AtbFilled",
        EventKind::CooldownStarted { .. } => "CooldownStarted",
        EventKind::CastStarted { .. } => "CastStarted",
        EventKind::AbilityUsed { .. } => "AbilityUsed",
        EventKind::HpRegen { .. } => "HpRegen",
        EventKind::Damage { .. } => "Damage",
        EventKind::Heal { .. } => "Heal",
        EventKind::AuraApplied { .. } => "AuraApplied",
        EventKind::AuraRefreshed { .. } => "AuraRefreshed",
        EventKind::AuraRemoved { .. } => "AuraRemoved",
        EventKind::AuraExpired { .. } => "AuraExpired",
        EventKind::ResourceChanged { .. } => "ResourceChanged",
        EventKind::ThreatChanged { .. } => "ThreatChanged",
        EventKind::CastInterrupted { .. } => "CastInterrupted",
        EventKind::UnitDied { .. } => "UnitDied",
        EventKind::UnitFled { .. } => "UnitFled",
        EventKind::UnitResurrected { .. } => "UnitResurrected",
        EventKind::UnitActivated { .. } => "UnitActivated",
        EventKind::CombatEnded { .. } => "CombatEnded",
        EventKind::XpGained { .. } => "XpGained",
        EventKind::TalentTierUnlocked { .. } => "TalentTierUnlocked",
        EventKind::AbilityLearned { .. } => "AbilityLearned",
        EventKind::AbilityUpgraded { .. } => "AbilityUpgraded",
        EventKind::TalentPicked { .. } => "TalentPicked",
        EventKind::LootDropped { .. } => "LootDropped",
        EventKind::LootRollsHeld { .. } => "LootRollsHeld",
        EventKind::LootRolled { .. } => "LootRolled",
        EventKind::LootAssigned { .. } => "LootAssigned",
        EventKind::GoldGained { .. } => "GoldGained",
        EventKind::GoldSpent { .. } => "GoldSpent",
        EventKind::ItemEquipped { .. } => "ItemEquipped",
        EventKind::ItemUnequipped { .. } => "ItemUnequipped",
        EventKind::ItemRanked { .. } => "ItemRanked",
        EventKind::ItemSold { .. } => "ItemSold",
        EventKind::ItemDestroyed { .. } => "ItemDestroyed",
        EventKind::BoonOffered { .. } => "BoonOffered",
        EventKind::BoonTaken { .. } => "BoonTaken",
        EventKind::RunAuraApplied { .. } => "RunAuraApplied",
        EventKind::EventTriggered { .. } => "EventTriggered",
        EventKind::EventResolved { .. } => "EventResolved",
        EventKind::PartyHpChanged { .. } => "PartyHpChanged",
        EventKind::ConsumableUsed { .. } => "ConsumableUsed",
        EventKind::ItemBought { .. } => "ItemBought",
        EventKind::SettingChanged { .. } => "SettingChanged",
    }
}
