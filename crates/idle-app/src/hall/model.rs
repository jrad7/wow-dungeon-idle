//! What the Guild Hall shows and sends, as plain data with no Bevy (spec 10 §3.7).
//!
//! [`Picks`] holds the player's dungeon, party and modifier, kept to what the snapshot allows now.
//! What is locked and why comes from the sim (`ProgressView`'s lists, `[PROG-060]`, `[PROG-061]`): the
//! hall only puts it in words, so nothing here decides an outcome (`[ARCH-040]`).

use idle_content::id::{DungeonId, ModifierId};
use idle_content::run::ModifierEnemies;
use idle_sim::Command;
use idle_sim::snapshot::{ClearView, DungeonLock, DungeonStatusView, ModifierStatusView, Snapshot};
use idle_sim::state::HeroId;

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
    lines.push(match clear {
        Some(clear) => format!(
            "Cleared {} {}, best {}",
            clear.count,
            if clear.count == 1 { "time" } else { "times" },
            crate::summary::duration(clear.best_ticks)
        ),
        None => "Not cleared yet".to_owned(),
    });
    lines.extend(dungeon.locks.iter().map(lock_line));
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
