//! What the Guild Hall shows and sends, as plain data with no Bevy (spec 10 §3.7).
//!
//! [`Picks`] holds the player's dungeon, party and modifier, kept to what the snapshot allows now.
//! What is locked and why comes from the sim (`ProgressView`'s lists, `[PROG-060]`, `[PROG-061]`): the
//! hall only puts it in words, so nothing here decides an outcome (`[ARCH-040]`).

use idle_content::ContentDb;
use idle_content::common::{Rarity, Role};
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

/// The party's places, one per container, in order (issue #21 round 2): one tank, one healer and
/// three damage dealers. A guild member takes a place of their spec's role; an empty place is a random
/// at Start (spec 07 §3.2 fills it, `[RUN-002]`).
pub const PLACES: [Role; PARTY_SLOTS] = [Role::Tank, Role::Healer, Role::Dps, Role::Dps, Role::Dps];

/// The hall's picks, kept between visits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picks {
    pub dungeon: Option<String>,
    /// The guild member in each of [`PLACES`]; `None` goes to a random.
    pub party: [Option<HeroId>; PARTY_SLOTS],
    pub modifier: Option<String>,
}

impl Picks {
    /// Keeps the picks to what `snapshot` allows: a hero no longer in the roster, or whose role no
    /// longer fits their place (a respec), leaves the party; a locked or unknown dungeon or modifier is
    /// let go, and with no dungeon the first open one not yet cleared is taken, else the last open
    /// one. The party starts empty (D10).
    pub fn settle(&mut self, db: &ContentDb, snapshot: &Snapshot) {
        for (place, slot) in self.party.iter_mut().enumerate() {
            let fits = slot.is_some_and(|id| {
                snapshot
                    .roster
                    .iter()
                    .find(|h| h.id == id)
                    .is_some_and(|h| role_of(db, h) == Some(PLACES[place]))
            });
            if !fits {
                *slot = None;
            }
        }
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

    /// Takes `hero` out of the party, or puts them in the first empty place of their spec's role.
    /// With that role full, nothing changes (D9 (a)): [`Picks::blocked`] says why.
    pub fn toggle(&mut self, db: &ContentDb, hero: &HeroView) {
        if self.in_party(hero.id) {
            self.take_out(hero.id);
        } else if hero.busy.is_some() {
            // On a mission: they cannot join (`[GUILD-041]`, `[PRES-135]`).
        } else if let Some(role) = role_of(db, hero) {
            self.put_in(hero.id, role);
        }
    }

    /// Puts `hero` in the first empty place of `role`; `false`, and nothing changes, if there is none
    /// or they are in already.
    pub fn put_in(&mut self, hero: HeroId, role: Role) -> bool {
        if self.in_party(hero) {
            return false;
        }
        let free = PLACES
            .iter()
            .zip(self.party.iter_mut())
            .find(|(place, slot)| **place == role && slot.is_none());
        match free {
            Some((_, slot)) => {
                *slot = Some(hero);
                true
            }
            None => false,
        }
    }

    /// Empties `hero`'s place, if they have one.
    pub fn take_out(&mut self, hero: HeroId) {
        for slot in &mut self.party {
            if *slot == Some(hero) {
                *slot = None;
            }
        }
    }

    /// The role whose places are all taken, if `hero` is out of the party and cannot join for it.
    pub fn blocked(&self, db: &ContentDb, hero: &HeroView) -> Option<Role> {
        if self.in_party(hero.id) {
            return None;
        }
        role_of(db, hero).filter(|role| self.role_full(*role))
    }

    /// Every place of `role` holds a guild member.
    pub fn role_full(&self, role: Role) -> bool {
        PLACES
            .iter()
            .zip(&self.party)
            .all(|(place, slot)| *place != role || slot.is_some())
    }

    pub fn in_party(&self, hero: HeroId) -> bool {
        self.party.contains(&Some(hero))
    }

    /// The guild members in place order, empty places skipped.
    pub fn members(&self) -> impl Iterator<Item = HeroId> + '_ {
        self.party.iter().flatten().copied()
    }

    /// `StartRun` for the picks, if a dungeon is picked. The sim still says yes or no.
    pub fn command(&self) -> Option<Command> {
        let dungeon = DungeonId::new(self.dungeon.as_deref()?).ok()?;
        Some(Command::StartRun {
            dungeon,
            guild_members: self.members().collect(),
            modifiers: self
                .modifier
                .as_deref()
                .and_then(|m| ModifierId::new(m).ok())
                .into_iter()
                .collect(),
        })
    }
}

/// A hero's role, from their spec (`SpecDef.role`); `None` where content does not know the spec.
pub fn role_of(db: &ContentDb, hero: &HeroView) -> Option<Role> {
    db.table::<kind::Spec>()
        .key_str(&hero.spec)
        .map(|key| db.get(key).role)
}

/// A role in words, as a container names it: "Tank", "Healer", "Damage".
pub const fn role_word(role: Role) -> &'static str {
    match role {
        Role::Tank => "Tank",
        Role::Healer => "Healer",
        Role::Dps => "Damage",
    }
}

/// A role as an icon, as an empty place shows it (issue #23, D4 (ii)): the client's shield wall,
/// flash heal and sword. Three fixed display pictures, like [`RANDOM_PORTRAIT`], not tuning.
pub const fn role_icon(role: Role) -> &'static str {
    match role {
        Role::Tank => "Ability_Defend",
        Role::Healer => "Spell_Holy_FlashHeal",
        Role::Dps => "INV_Sword_04",
    }
}

/// The roster row's hover line for a hero whose role is full (D9 (a)).
pub fn blocked_line(role: Role) -> String {
    let word = role_word(role);
    match role {
        Role::Dps => {
            format!(
                "The party's {word} places are taken: click one of them to take them out first."
            )
        }
        Role::Tank | Role::Healer => {
            format!("The party's {word} place is taken: click the {word} to take them out first.")
        }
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
    gender_portrait(race, hero.appearance.gender)
}

/// A race's portrait for `gender` (`[0]` male, `[1]` female), else its first; `None` where content
/// gives none. Shared by the hall's plates and the Native HUD's party frames (issue #36).
pub fn gender_portrait(race: &idle_content::guild::RaceDef, gender: u8) -> Option<String> {
    let portraits = &race.display.portraits;
    portraits
        .get(usize::from(gender))
        .or_else(|| portraits.first())
        .cloned()
}

/// The portrait of the race whose `display.race_id` is `race_id` (a unit's `CharacterLook`), for
/// `gender`; `None` for a race that left the pack or has no portrait.
pub fn race_id_portrait(db: &ContentDb, race_id: u32, gender: u8) -> Option<String> {
    db.table::<kind::Race>()
        .iter()
        .find(|(_, race)| race.display.race_id == race_id)
        .and_then(|(_, race)| gender_portrait(race, gender))
}

/// A hero's spec icon, as content names it (`SpecDef.icon`); `None` where content gives none.
pub fn spec_icon(db: &ContentDb, hero: &HeroView) -> Option<IconRef> {
    spec_icon_by_id(db, &hero.spec)
}

/// The spec `spec`'s icon (`SpecDef.icon`), for a unit that carries only its spec id (a fight's
/// `UnitSpawn.source`, a run's `PartyMemberView.spec`; issue #41); `None` for an unknown spec or one
/// content gives no icon.
pub fn spec_icon_by_id(db: &ContentDb, spec: &str) -> Option<IconRef> {
    let spec = db
        .table::<kind::Spec>()
        .key_str(spec)
        .map(|key| db.get(key))?;
    spec.icon.clone().map(IconRef)
}

/// "Holy Priest" for the spec `spec`: its name, then the name of the class holding it, for the
/// Native party frame's spec icon hover (issue #41); `None` for a spec the pack does not have.
pub fn spec_line_by_id(db: &ContentDb, spec: &str) -> Option<String> {
    let key = db.table::<kind::Spec>().key_str(spec)?;
    let class = db.get(db.spec_class(key));
    Some(format!("{} {}", db.get(key).name, class.name))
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
    pub name: String,
    /// The name's colour, in words beside it on the roster (`[PRES-061]`); `None` for a random.
    pub rarity: Option<Rarity>,
    /// The spec's icon, before the name on the plate (issue #23); the place's [`role_icon`] for a
    /// random; `None` where content gives none.
    pub icon: Option<IconRef>,
    /// The spec's line for a hero, in the plate's tooltip (issue #23); the role's word for a random.
    pub line: String,
    /// The plate's last hover line: what a click does.
    pub hover: String,
}

/// Place `slot`'s plate, from the picks and the snapshot.
pub fn plate(db: &ContentDb, snapshot: &Snapshot, picks: &Picks, slot: usize) -> Plate {
    let hero = picks
        .party
        .get(slot)
        .copied()
        .flatten()
        .and_then(|id| snapshot.roster.iter().find(|h| h.id == id));
    match hero {
        Some(hero) => Plate {
            hero: Some(hero.id),
            portrait: race_portrait(db, hero),
            crest: Some((hero.class.clone(), hero.race.clone())),
            name: hero.name.clone(),
            rarity: Some(hero.rarity),
            icon: spec_icon(db, hero),
            line: spec_line(db, hero),
            hover: "Click to take them out of the party".to_owned(),
        },
        None => {
            let role = PLACES.get(slot).copied();
            let word = role.map_or("", role_word);
            Plate {
                hero: None,
                portrait: Some(RANDOM_PORTRAIT.to_owned()),
                crest: None,
                name: "Random".to_owned(),
                rarity: None,
                icon: role.map(|r| IconRef(role_icon(r).to_owned())),
                line: word.to_owned(),
                // The role's word is in the hover, as the place shows its icon (issue #23).
                hover: format!("{word}: found when the run starts"),
            }
        }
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
    // A hero picked before they set out on a mission (`[GUILD-041]`, `[PRES-135]`).
    let busy = picks
        .members()
        .filter_map(|id| snapshot.roster.iter().find(|h| h.id == id))
        .find(|h| h.busy.is_some());
    if let Some(hero) = busy {
        return Some(format!("{} is on a mission.", hero.name));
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
        picks.settle(&db(), &snapshot);
        assert_eq!(picks.dungeon.as_deref(), Some("dungeon:ragefire_chasm"));
        let order: Vec<&str> = snapshot
            .progress
            .dungeons
            .iter()
            .map(|d| d.dungeon.as_str())
            .collect();
        // Every dungeon in content, by tier (issue #31: the count is content's, not a hand list).
        let mut by_tier: Vec<(u32, String)> = db()
            .table::<kind::Dungeon>()
            .iter()
            .map(|(_, d)| (u32::from(d.tier), d.id.as_str().to_owned()))
            .collect();
        by_tier.sort();
        let expected: Vec<&str> = by_tier.iter().map(|(_, id)| id.as_str()).collect();
        assert_eq!(order, expected, "by tier");
        assert_eq!(order[0], "dungeon:ragefire_chasm");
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
        picks.settle(&db(), &snapshot);
        assert_eq!(picks.modifier, None);
        let mut picks = Picks {
            modifier: Some("modifier:fortified".to_owned()),
            ..Picks::default()
        };
        picks.settle(&db(), &snapshot);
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
        picks.settle(&db, &snapshot);
        let hero = &snapshot.roster[0];
        picks.toggle(&db, hero);
        let place = picks
            .party
            .iter()
            .position(|p| *p == Some(hero.id))
            .expect("the hero took a place");
        assert_eq!(
            Some(PLACES[place]),
            role_of(&db, hero),
            "a place of their role"
        );
        let first = plate(&db, &snapshot, &picks, place);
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
        assert_eq!(first.icon, spec_icon(&db, hero));
        assert!(first.icon.is_some(), "content names the spec's icon");

        // The healer's place, unless the hero took it; then the tank's.
        let empty = if place == 1 { 0 } else { 1 };
        let random = plate(&db, &snapshot, &picks, empty);
        assert_eq!(random.hero, None);
        assert_eq!(random.portrait.as_deref(), Some(RANDOM_PORTRAIT));
        assert_eq!(random.name, "Random");
        assert_eq!(random.line, role_word(PLACES[empty]));
        assert_eq!(
            random.hover,
            format!("{}: found when the run starts", role_word(PLACES[empty]))
        );
        assert_eq!(random.rarity, None);
        assert_eq!(
            random.icon,
            Some(IconRef(role_icon(PLACES[empty]).to_owned()))
        );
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

    // [RUN-002] The party holds five places at most; Start sends its guild members in place order,
    // and the empty places are randoms.
    #[test]
    fn the_party_toggles_and_stops_at_five() {
        let mut picks = Picks::default();
        let roles = [
            Role::Dps,
            Role::Tank,
            Role::Dps,
            Role::Healer,
            Role::Dps,
            Role::Dps,
        ];
        let joined: Vec<bool> = (1..=6)
            .zip(roles)
            .map(|(id, role)| picks.put_in(HeroId(id), role))
            .collect();
        assert_eq!(joined, [true, true, true, true, true, false]);
        assert_eq!(picks.members().count(), PARTY_SLOTS);
        assert!(!picks.in_party(HeroId(6)));
        picks.take_out(HeroId(3));
        assert_eq!(
            picks.party,
            [
                Some(HeroId(2)),
                Some(HeroId(4)),
                Some(HeroId(1)),
                None,
                Some(HeroId(5))
            ]
        );
        picks.dungeon = Some("dungeon:ragefire_chasm".to_owned());
        let Some(Command::StartRun { guild_members, .. }) = picks.command() else {
            panic!("a StartRun");
        };
        assert_eq!(guild_members, [HeroId(2), HeroId(4), HeroId(1), HeroId(5)]);
    }

    // [PRES-122] Issue #21 round 2: a tank takes place 0, a healer place 1, damage dealers 2 to 4,
    // whatever order they come in.
    #[test]
    fn a_hero_takes_the_first_empty_place_of_their_role() {
        let mut picks = Picks::default();
        assert!(picks.put_in(HeroId(1), Role::Dps));
        assert!(picks.put_in(HeroId(2), Role::Healer));
        assert!(picks.put_in(HeroId(3), Role::Dps));
        assert!(picks.put_in(HeroId(4), Role::Tank));
        assert!(picks.put_in(HeroId(5), Role::Dps));
        assert_eq!(
            picks.party,
            [
                Some(HeroId(4)),
                Some(HeroId(2)),
                Some(HeroId(1)),
                Some(HeroId(3)),
                Some(HeroId(5))
            ]
        );
        // A freed damage place is the next damage dealer's.
        picks.take_out(HeroId(3));
        assert!(picks.put_in(HeroId(6), Role::Dps));
        assert_eq!(picks.party[3], Some(HeroId(6)));
        assert!(!picks.put_in(HeroId(6), Role::Dps), "in already");
    }

    // [PRES-122] D9 (a): a hero whose role is full stays out, and `blocked` names the role.
    #[test]
    fn a_full_role_refuses_and_says_why() {
        let db = db();
        let snapshot = hall().snapshot();
        let hero = &snapshot.roster[0];
        let role = role_of(&db, hero).expect("the hero's spec has a role");
        let mut picks = Picks::default();
        assert_eq!(picks.blocked(&db, hero), None, "room for them");
        for (id, place) in (100..).zip(PLACES) {
            if place == role {
                assert!(picks.put_in(HeroId(id), role));
            }
        }
        let before = picks.clone();
        picks.toggle(&db, hero);
        assert_eq!(picks, before, "a full role takes no one more");
        assert_eq!(picks.blocked(&db, hero), Some(role));
        assert!(blocked_line(role).contains(role_word(role)));
        assert_eq!(
            blocked_line(Role::Tank),
            "The party's Tank place is taken: click the Tank to take them out first."
        );
    }

    // [PRES-122] D10 (a): the party starts empty; a hero who leaves the roster, or whose role no
    // longer fits their place, is let go.
    #[test]
    fn the_party_starts_empty() {
        let db = db();
        let snapshot = hall().snapshot();
        let mut picks = Picks::default();
        picks.settle(&db, &snapshot);
        assert_eq!(picks.party, [None; PARTY_SLOTS]);
        assert_eq!(picks.members().count(), 0);
        let hero = &snapshot.roster[0];
        picks.toggle(&db, hero);
        assert!(picks.in_party(hero.id));
        picks.settle(&db, &snapshot);
        assert!(picks.in_party(hero.id), "still on the roster, same role");
        // Moved into a place of another role, as after a respec.
        let role = role_of(&db, hero).expect("a role");
        let other = PLACES
            .iter()
            .position(|p| *p != role)
            .expect("another role");
        picks.party = [None; PARTY_SLOTS];
        picks.party[other] = Some(hero.id);
        picks.settle(&db, &snapshot);
        assert_eq!(picks.party, [None; PARTY_SLOTS]);
        picks.party[0] = Some(HeroId(9_999));
        picks.settle(&db, &snapshot);
        assert_eq!(picks.party, [None; PARTY_SLOTS], "not on the roster");
    }

    // [PRES-128] issue #41: the party frame's spec icon hover reads "<Spec> <Class>"; Holy Priest's
    // icon is not Holy Paladin's (issue #41 D2 (b)).
    #[test]
    fn spec_line_by_id_names_spec_and_class() {
        let db = db();
        assert_eq!(
            spec_line_by_id(&db, "spec:priest.holy").as_deref(),
            Some("Holy Priest")
        );
        assert_eq!(spec_line_by_id(&db, "spec:priest.nonesuch"), None);
        assert_eq!(
            spec_icon_by_id(&db, "spec:priest.holy"),
            Some(IconRef("Spell_Holy_GreaterHeal".to_owned()))
        );
        assert_ne!(
            spec_icon_by_id(&db, "spec:priest.holy"),
            spec_icon_by_id(&db, "spec:paladin.holy")
        );
    }
}
