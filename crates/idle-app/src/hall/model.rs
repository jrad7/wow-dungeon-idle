//! What the Guild Hall shows and sends, as plain data with no Bevy (spec 10 §3.7).
//!
//! [`Picks`] holds the player's dungeon, party and modifier, kept to what the snapshot allows now.
//! What is locked and why comes from the sim (`ProgressView`'s lists, `[PROG-060]`, `[PROG-061]`): the
//! hall only puts it in words, so nothing here decides an outcome (`[ARCH-040]`).

use idle_content::ContentDb;
use idle_content::common::Rarity;
use idle_content::id::{DungeonId, ModifierId, kind};
use idle_content::run::ModifierEnemies;
use idle_render::IconRef;
use idle_sim::Command;
use idle_sim::snapshot::{
    ClearView, DungeonLock, DungeonStatusView, HeroView, ModifierStatusView, Snapshot,
};
use idle_sim::state::HeroId;

use crate::choice_ui::name_of;

/// A party's slots (spec 06 §3.1, `[DOM-010]`).
pub const PARTY_SLOTS: usize = 5;

/// The hall's picks, kept between visits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picks {
    pub dungeon: Option<String>,
    /// Guild members in slot order; the slots after them go to randoms.
    pub party: Vec<HeroId>,
    pub modifier: Option<String>,
    /// The party has been filled from the roster once.
    seeded: bool,
}

impl Picks {
    /// Keeps the picks to what `snapshot` allows: heroes no longer in the roster leave the party, a
    /// locked or unknown dungeon or modifier is let go, and with no dungeon the first open one not yet
    /// cleared is taken, else the last open one. The first time, the roster fills the party in order.
    pub fn settle(&mut self, snapshot: &Snapshot) {
        let roster: Vec<HeroId> = snapshot.roster.iter().map(|h| h.id).collect();
        if !self.seeded && !roster.is_empty() {
            self.party = roster.iter().copied().take(PARTY_SLOTS).collect();
            self.seeded = true;
        }
        self.party.retain(|id| roster.contains(id));
        let progress = &snapshot.progress;
        let open = |id: &str| {
            progress
                .dungeons
                .iter()
                .any(|d| d.dungeon == id && d.unlocked())
        };
        if self.dungeon.as_deref().is_some_and(|d| !open(d)) {
            self.dungeon = None;
        }
        if self.dungeon.is_none() {
            let cleared =
                |d: &DungeonStatusView| progress.cleared.iter().any(|c| c.dungeon == d.dungeon);
            let opened = progress.dungeons.iter().filter(|d| d.unlocked());
            self.dungeon = opened
                .clone()
                .find(|d| !cleared(d))
                .or_else(|| opened.clone().next_back())
                .map(|d| d.dungeon.clone());
        }
        if self
            .modifier
            .as_deref()
            .is_some_and(|m| !progress.modifiers.iter().any(|open| open == m))
        {
            self.modifier = None;
        }
    }

    /// Puts a hero in the party's next slot, or takes it out. Nothing happens to a full party.
    pub fn toggle(&mut self, hero: HeroId) {
        if let Some(at) = self.party.iter().position(|id| *id == hero) {
            self.party.remove(at);
        } else if self.party.len() < PARTY_SLOTS {
            self.party.push(hero);
        }
    }

    pub fn in_party(&self, hero: HeroId) -> bool {
        self.party.contains(&hero)
    }

    /// `StartRun` for the picks, if a dungeon is picked. The sim still says yes or no.
    pub fn command(&self) -> Option<Command> {
        let dungeon = DungeonId::new(self.dungeon.as_deref()?).ok()?;
        Some(Command::StartRun {
            dungeon,
            guild_members: self.party.clone(),
            modifiers: self
                .modifier
                .as_deref()
                .and_then(|m| ModifierId::new(m).ok())
                .into_iter()
                .collect(),
        })
    }
}

/// The client's portrait for a slot no guild member fills: a random, found when the run starts.
pub const RANDOM_PORTRAIT: &str = "Interface/CharacterFrame/TemporaryPortrait.blp";

/// A hero's race portrait for their gender, as content names it (`RaceDisplay.portraits`, `[0]` male,
/// `[1]` female); `None` where content gives none, and the class crest stands in.
pub fn race_portrait(db: &ContentDb, hero: &HeroView) -> Option<String> {
    let race = db
        .table::<kind::Race>()
        .key_str(&hero.race)
        .map(|key| db.get(key))?;
    let portraits = &race.display.portraits;
    portraits
        .get(usize::from(hero.appearance.gender))
        .or_else(|| portraits.first())
        .cloned()
}

/// A hero's spec icon, as content names it (`SpecDef.icon`); `None` where content gives none.
pub fn spec_icon(db: &ContentDb, hero: &HeroView) -> Option<IconRef> {
    let spec = db
        .table::<kind::Spec>()
        .key_str(&hero.spec)
        .map(|key| db.get(key))?;
    spec.icon.clone().map(IconRef)
}

/// A hero's spec painting, the talent tree's background (`SpecDef.art`, issue #21); `None` where
/// content gives none.
pub fn spec_art(db: &ContentDb, hero: &HeroView) -> Option<String> {
    let spec = db
        .table::<kind::Spec>()
        .key_str(&hero.spec)
        .map(|key| db.get(key))?;
    spec.art.clone()
}

/// "Protection Warrior": what a hero does, for a slot plate.
pub fn spec_line(db: &ContentDb, hero: &HeroView) -> String {
    let class = name_of::<kind::Class>(db, &hero.class, |d| d.name.clone());
    let spec = name_of::<kind::Spec>(db, &hero.spec, |d| d.name.clone());
    format!("{spec} {class}")
}

/// What one of the party panel's five plates shows (`[PRES-050]`): a guild member, or a random.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plate {
    /// The guild member in the slot; `None` is a random.
    pub hero: Option<HeroId>,
    /// The client texture to show; `None` shows the class crest.
    pub portrait: Option<String>,
    /// The class and race, for the crest.
    pub crest: Option<(String, String)>,
    /// The painting behind the plate: the hero's spec art; `None` shows the gold dialog fill.
    pub art: Option<String>,
    pub name: String,
    /// The name's colour, in words beside it on the roster (`[PRES-061]`); `None` for a random.
    pub rarity: Option<Rarity>,
    pub line: String,
    /// The plate's hover line.
    pub hover: String,
}

/// Slot `slot`'s plate, from the picks and the snapshot.
pub fn plate(db: &ContentDb, snapshot: &Snapshot, picks: &Picks, slot: usize) -> Plate {
    let hero = picks
        .party
        .get(slot)
        .and_then(|id| snapshot.roster.iter().find(|h| h.id == *id));
    match hero {
        Some(hero) => Plate {
            hero: Some(hero.id),
            portrait: race_portrait(db, hero),
            crest: Some((hero.class.clone(), hero.race.clone())),
            art: spec_art(db, hero),
            name: hero.name.clone(),
            rarity: Some(hero.rarity),
            line: spec_line(db, hero),
            hover: "Click to take them out of the party".to_owned(),
        },
        None => Plate {
            hero: None,
            portrait: Some(RANDOM_PORTRAIT.to_owned()),
            crest: None,
            art: None,
            name: "Random".to_owned(),
            rarity: None,
            line: format!("Slot {}", slot + 1),
            hover: "Found when the run starts".to_owned(),
        },
    }
}

/// The traits a roster row's hover shows, by name.
pub fn trait_lines(db: &ContentDb, hero: &HeroView) -> Vec<String> {
    hero.traits
        .iter()
        .map(|t| name_of::<kind::Trait>(db, t, |d| d.name.clone()))
        .collect()
}

/// Why Start cannot be pressed now, if it cannot.
pub fn start_problem(snapshot: &Snapshot, picks: &Picks) -> Option<String> {
    if picks.dungeon.is_none() {
        return Some("Pick a dungeon to run.".to_owned());
    }
    // ADR-0024 (1): queued recruits are answered before the next run.
    let waiting = snapshot
        .guild
        .as_ref()
        .map_or(0, |g| g.pending_invites.len());
    if waiting > 0 || snapshot.pending_choice.is_some() {
        return Some("Recruits are waiting: answer them on the Candidates tab.".to_owned());
    }
    None
}

/// `[PROG-060]`'s reason, in words.
pub fn lock_line(lock: &DungeonLock) -> String {
    match lock {
        DungeonLock::Faction => "Locked: not open to your faction".to_owned(),
        DungeonLock::GuildLevel { needs } => format!("Locked: needs guild level {needs}"),
        DungeonLock::Clear { name, .. } => format!("Locked: clear {name} first"),
    }
}

/// A dungeon's lines under its button: levels, its best result, and each lock.
pub fn dungeon_lines(dungeon: &DungeonStatusView, clear: Option<&ClearView>) -> Vec<String> {
    let [low, high] = dungeon.level_range;
    let mut lines = vec![format!(
        "Levels {low}-{high}, item level {}",
        dungeon.recommended_item_level
    )];
    lines.push(clear_line(clear));
    lines.extend(dungeon.locks.iter().map(lock_line));
    lines
}

/// A dungeon's best result, or that it has none: the line under its name in the list.
pub fn clear_line(clear: Option<&ClearView>) -> String {
    match clear {
        Some(clear) => format!(
            "Cleared {} {}, best {}",
            clear.count,
            if clear.count == 1 { "time" } else { "times" },
            crate::summary::duration(clear.best_ticks)
        ),
        None => "Not cleared yet".to_owned(),
    }
}

/// The picture the Dungeons window's banner shows for `view`'s dungeon (`[PRES-121]`): the client
/// picture content names for it (`DungeonDef.art`), its loading screen. Display data read from
/// content, deciding nothing (`[ARCH-040]`).
pub fn dungeon_art(db: &ContentDb, view: &DungeonStatusView) -> Option<String> {
    db.table::<kind::Dungeon>()
        .key_str(&view.dungeon)
        .and_then(|key| db.get(key).art.clone())
}

/// "13-18": a dungeon's level range, as the list shows it beside the name.
pub fn level_range(dungeon: &DungeonStatusView) -> String {
    let [low, high] = dungeon.level_range;
    format!("{low}-{high}")
}

/// How hard a level range is for a party, in the client's quest colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    /// Grey: far below the party.
    Trivial,
    Easy,
    Fair,
    Hard,
    /// Red: five levels or more above the party.
    Deadly,
}

/// How `range` stands to a party of `level`, as the client colours a quest of the range's middle
/// level: red five or more above, orange three or four, yellow within two, green down to the grey
/// level (`level - 5 - level/10` under 40, `level - 1 - level/5` from 40), grey at or below it.
pub fn difficulty(level: u8, range: [u8; 2]) -> Difficulty {
    let mid = (i32::from(range[0]) + i32::from(range[1])) / 2;
    let level = i32::from(level);
    let grey = if level < 40 {
        level - 5 - level / 10
    } else {
        level - 1 - level / 5
    };
    match mid - level {
        d if d >= 5 => Difficulty::Deadly,
        3 | 4 => Difficulty::Hard,
        d if d >= -2 => Difficulty::Fair,
        _ if mid > grey => Difficulty::Easy,
        _ => Difficulty::Trivial,
    }
}

/// The level the Dungeons window colours ranges against: the picked guild members' average, else
/// the roster's, else 1.
pub fn party_level(snapshot: &Snapshot, picks: &Picks) -> u8 {
    let average = |levels: &[u8]| -> Option<u8> {
        let count = u32::try_from(levels.len()).ok().filter(|n| *n > 0)?;
        let sum: u32 = levels.iter().map(|l| u32::from(*l)).sum();
        u8::try_from(sum / count).ok()
    };
    let picked: Vec<u8> = snapshot
        .roster
        .iter()
        .filter(|h| picks.in_party(h.id))
        .map(|h| h.level)
        .collect();
    let all: Vec<u8> = snapshot.roster.iter().map(|h| h.level).collect();
    average(&picked).or_else(|| average(&all)).unwrap_or(1)
}

/// A modifier icon's tooltip under its name: the reward, what it does to whom and, while it is
/// locked, what opens it.
pub fn modifier_tip(modifier: &ModifierStatusView) -> Vec<(String, Tone)> {
    let mut lines = modifier_lines(modifier);
    if let Some(last) = lines.last_mut()
        && last.1 == Tone::Locked
        && !modifier.unlocked_by.is_empty()
    {
        last.0 = format!("Unlocked by clearing {}", modifier.unlocked_by.join(" or "));
    }
    lines
}

/// `reward_mult_bp` as a change: 11000 is `+10% rewards`.
pub fn reward_text(bp: u32) -> String {
    let change = i64::from(bp) - 10_000;
    let sign = if change < 0 { '-' } else { '+' };
    let abs = change.unsigned_abs();
    if abs % 100 == 0 {
        format!("{sign}{}% rewards", abs / 100)
    } else {
        format!("{sign}{}.{:02}% rewards", abs / 100, abs % 100)
    }
}

const fn enemies_label(enemies: ModifierEnemies) -> &'static str {
    match enemies {
        ModifierEnemies::All => "Enemies",
        ModifierEnemies::Bosses => "Bosses",
        ModifierEnemies::NonBosses => "Other enemies",
        ModifierEnemies::FinalBoss => "Final boss",
    }
}

/// Whether a modifier line is good news, bad news, or neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Locked,
}

/// A modifier's lines under its button: the reward, what it does to whom, and its lock.
pub fn modifier_lines(modifier: &ModifierStatusView) -> Vec<(String, Tone)> {
    let mut lines = vec![(reward_text(modifier.reward_mult_bp), Tone::Normal)];
    let who = enemies_label(modifier.enemies);
    lines.extend(
        modifier
            .party_lines
            .iter()
            .map(|l| (format!("Party: {l}"), Tone::Normal)),
    );
    lines.extend(
        modifier
            .enemy_lines
            .iter()
            .map(|l| (format!("{who}: {l}"), Tone::Normal)),
    );
    if !modifier.unlocked {
        let line = match modifier.unlocked_by.as_slice() {
            [] => "Locked".to_owned(),
            names => format!("Locked: clear {} once", names.join(" or ")),
        };
        lines.push((line, Tone::Locked));
    }
    lines
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::session::Session;

    fn db() -> Arc<idle_content::ContentDb> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        Arc::new(idle_content::load_dir(path).expect("the base pack"))
    }

    /// A founded guild of one, its starter trait taken.
    fn hall() -> Session {
        let db = db();
        let form = crate::creation::form::Form::new(&db, 3).expect("a form");
        let mut session = Session::new(db, 3);
        session.apply(form.command()).expect("CreateHero");
        let choice = session.pending_choice().expect("the trait slate").id;
        session
            .apply(Command::ResolveChoice {
                choice,
                option: 0,
                payload: None,
            })
            .expect("a trait");
        session
    }

    // [PROG-060] spec 10 §3.7: a fresh guild's picker names Ragefire Chasm, open, and the other two
    // shut with the sim's reason; the default pick is the open one never cleared.
    #[test]
    fn a_fresh_guild_has_ragefire_picked_and_the_rest_locked() {
        let session = hall();
        let snapshot = session.snapshot();
        let mut picks = Picks::default();
        picks.settle(&snapshot);
        assert_eq!(picks.dungeon.as_deref(), Some("dungeon:ragefire_chasm"));
        assert_eq!(picks.party, vec![snapshot.roster[0].id]);
        let order: Vec<&str> = snapshot
            .progress
            .dungeons
            .iter()
            .map(|d| d.dungeon.as_str())
            .collect();
        assert_eq!(
            order,
            [
                "dungeon:ragefire_chasm",
                "dungeon:wailing_caverns",
                "dungeon:deadmines"
            ],
            "by tier"
        );
        let lines: Vec<Vec<String>> = snapshot
            .progress
            .dungeons
            .iter()
            .map(|d| dungeon_lines(d, None))
            .collect();
        assert_eq!(lines[0][1], "Not cleared yet");
        assert_eq!(lines[0].len(), 2, "Ragefire Chasm is open");
        assert!(
            lines[1].contains(&"Locked: clear Ragefire Chasm first".to_owned()),
            "{:?}",
            lines[1]
        );
        assert!(lines[2].iter().any(|l| l.starts_with("Locked: ")));
        assert_eq!(start_problem(&snapshot, &picks), None);
        assert!(matches!(picks.command(), Some(Command::StartRun { .. })));
    }

    // [PROG-061] A modifier a first clear unlocks says which clear; a pick of it is dropped while it
    // is locked, so Start never sends what the sim refuses as `ModifierLocked`.
    #[test]
    fn a_locked_modifier_says_how_to_open_it() {
        let snapshot = hall().snapshot();
        let venomous = snapshot
            .progress
            .modifier_list
            .iter()
            .find(|m| m.modifier == "modifier:venomous")
            .expect("venomous");
        let lines = modifier_lines(venomous);
        assert_eq!(lines[0].0, "+10% rewards");
        assert_eq!(
            lines.last(),
            Some(&(
                "Locked: clear Wailing Caverns once".to_owned(),
                Tone::Locked
            ))
        );
        let mut picks = Picks {
            modifier: Some("modifier:venomous".to_owned()),
            ..Picks::default()
        };
        picks.settle(&snapshot);
        assert_eq!(picks.modifier, None);
        let mut picks = Picks {
            modifier: Some("modifier:fortified".to_owned()),
            ..Picks::default()
        };
        picks.settle(&snapshot);
        assert_eq!(picks.modifier.as_deref(), Some("modifier:fortified"));
    }

    #[test]
    fn rewards_and_locks_read_as_words() {
        assert_eq!(reward_text(11_500), "+15% rewards");
        assert_eq!(reward_text(10_000), "+0% rewards");
        assert_eq!(reward_text(10_050), "+0.50% rewards");
        assert_eq!(reward_text(9_000), "-10% rewards");
        assert_eq!(
            lock_line(&DungeonLock::GuildLevel { needs: 4 }),
            "Locked: needs guild level 4"
        );
        assert_eq!(
            lock_line(&DungeonLock::Faction),
            "Locked: not open to your faction"
        );
    }

    // [PRES-050] A slot plate shows the guild member in it, with their race's portrait for their
    // gender; past them, a random with the client's generic portrait.
    #[test]
    fn a_plate_shows_its_hero_or_a_random() {
        let db = db();
        let snapshot = hall().snapshot();
        let mut picks = Picks::default();
        picks.settle(&snapshot);
        let hero = &snapshot.roster[0];
        let first = plate(&db, &snapshot, &picks, 0);
        assert_eq!(first.hero, Some(hero.id));
        assert_eq!(first.name, hero.name);
        assert_eq!(first.rarity, Some(hero.rarity));
        let portrait = first.portrait.expect("content names the race's portrait");
        assert!(portrait.starts_with("Interface/CharacterFrame/TemporaryPortrait-"));
        let sex = if hero.appearance.gender == 0 {
            "-Male-"
        } else {
            "-Female-"
        };
        assert!(portrait.contains(sex), "{portrait}");
        assert!(!first.line.is_empty() && !first.line.starts_with("Slot"));

        let random = plate(&db, &snapshot, &picks, 1);
        assert_eq!(random.hero, None);
        assert_eq!(random.portrait.as_deref(), Some(RANDOM_PORTRAIT));
        assert_eq!(random.name, "Random");
        assert_eq!(random.line, "Slot 2");
        assert_eq!(random.hover, "Found when the run starts");
        assert_eq!(random.rarity, None);
        assert_eq!(trait_lines(&db, hero).len(), hero.traits.len());
    }

    // [PRES-121] The Dungeons window's banner for Ragefire Chasm is its loading screen; its row
    // shows its level range.
    #[test]
    fn ragefire_banner_is_its_loading_screen() {
        let db = db();
        let snapshot = hall().snapshot();
        let rfc = &snapshot.progress.dungeons[0];
        assert_eq!(
            dungeon_art(&db, rfc).as_deref(),
            Some("Interface/Glues/LoadingScreens/LoadScreenRagefireChasm.blp")
        );
        assert_eq!(
            level_range(rfc),
            format!("{}-{}", rfc.level_range[0], rfc.level_range[1])
        );
    }

    // [PRES-121] Level ranges in the client's quest colours, against the party's level.
    #[test]
    fn ranges_take_the_quest_colours() {
        assert_eq!(difficulty(10, [13, 18]), Difficulty::Deadly);
        assert_eq!(difficulty(12, [13, 18]), Difficulty::Hard);
        assert_eq!(difficulty(15, [13, 18]), Difficulty::Fair);
        assert_eq!(difficulty(20, [13, 18]), Difficulty::Easy);
        assert_eq!(difficulty(25, [13, 18]), Difficulty::Trivial);
        assert_eq!(difficulty(60, [50, 54]), Difficulty::Easy);
        assert_eq!(difficulty(60, [45, 49]), Difficulty::Trivial);
        let snapshot = hall().snapshot();
        let picks = Picks::default();
        assert_eq!(party_level(&snapshot, &picks), snapshot.roster[0].level);
    }

    // [RUN-002] The party takes guild members in slot order up to five; the rest are randoms.
    #[test]
    fn the_party_toggles_and_stops_at_five() {
        let mut picks = Picks::default();
        for id in 1..=6 {
            picks.toggle(HeroId(id));
        }
        assert_eq!(picks.party.len(), PARTY_SLOTS);
        assert!(!picks.in_party(HeroId(6)));
        picks.toggle(HeroId(2));
        assert_eq!(
            picks.party,
            vec![HeroId(1), HeroId(3), HeroId(4), HeroId(5)]
        );
        picks.dungeon = Some("dungeon:ragefire_chasm".to_owned());
        let Some(Command::StartRun { guild_members, .. }) = picks.command() else {
            panic!("a StartRun");
        };
        assert_eq!(guild_members.len(), 4);
    }
}
