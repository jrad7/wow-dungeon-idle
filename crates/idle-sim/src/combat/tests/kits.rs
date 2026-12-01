//! Task 1.10.5: every v1 kit ability is used in play, and the triggered
//! pieces (heals, procs) do what their notes say (spec 05 §11,
//! `[ABIL-040]`). RFC runs end before most abilities above level 15
//! unlock, so these fights put each of the sixteen specs at level 25, in
//! `bracket_blue` gear with its default talents, into a party against the
//! `tests/packs/combat` training packs. Both packs open with
//! `aura:test.rising_fury` (the leader deals 25% more damage every 100
//! ticks), so every fight ends and the low-HP and low-mana rules come up.

use std::collections::BTreeSet;

use idle_content::common::{Role, School};
use idle_content::id::kind;

use super::*;

const LEVEL: u8 = 25;
/// Ticks a training fight may last before it is stopped (4000 until task 5.2.4,
/// whose healers' heals x3 keep a party standing against Rising Fury longer).
const FIGHT_LIMIT: u64 = 8_000;
/// The training packs: a boss fight (a boss with a party-wide pulse that
/// the party cannot kill, and two weak adds; Flamestrike, Swipe, then a
/// long single-target phase and a wipe) and a trash fight (two sturdy
/// enemies, one a caster, that the party kills; Curse of Agony, Kick,
/// Execute), and that fight with a dispellable debuff on the party (Dispel
/// Magic).
const PACKS: [&str; 3] = [
    "pack:test.training",
    "pack:test.sparring",
    "pack:test.stinging",
];
/// Seeds tried per spec and pack; abilities seen in any of them count.
const SEEDS: u64 = 5;

/// A level-25 hero of `spec` with its default talents to tier 25, in the
/// `bracket_blue` gear set (spec 12 `[TEST-043]`; its level-23 tier).
fn trainee(db: &ContentDb, spec: &str) -> Member {
    let mut m = member(db, spec, LEVEL, &[]);
    let mut hero = crate::state::Hero::stand_in(spec, LEVEL);
    let set = &db.tuning().gear_presets.sets["bracket_blue"];
    let at = (crate::state::RunId(1), Tick::ZERO);
    crate::loot::gear::wear_gear_set(db, &mut Default::default(), &mut hero, set, at);
    m.items = hero
        .equipment
        .values()
        .map(|i| (db.key(&i.def).unwrap(), 0))
        .collect();
    let def = db.get(m.spec);
    // Only the tiers a level-25 hero has reached (spec 08 §3.3): the cap's
    // higher tiers would change the fights (issue #40's tier 35 healed well
    // enough that the healers skipped Swiftmend and Power Word: Shield).
    m.talents = def
        .default_talents
        .iter()
        .map(|t| db.key(t).unwrap())
        .filter(|k| db.get(*k).tier <= LEVEL)
        .collect();
    m
}

/// The training party: `spec` in the tank, healer or first DPS slot by its
/// role, a Protection Warrior and a Holy Priest in the other two of those,
/// and two or three of a Fire Mage, a Combat Rogue and a Marksmanship
/// Hunter (never `spec` again) in the rest. A classmate can still cast a
/// shared buff first (the Protection Warrior's Battle Shout for Fury, the
/// Holy Priest's Power Word: Fortitude for Shadow, Battle Shout against
/// Blessing of Might in `party_ap`), so those depend on turn order and the
/// seeds.
fn training_party(db: &ContentDb, spec: &str) -> Vec<Member> {
    let role = db.get(key::<kind::Spec>(db, spec)).role;
    let mut specs = vec![
        if role == Role::Tank {
            spec
        } else {
            "spec:warrior.protection"
        },
        if role == Role::Healer {
            spec
        } else {
            "spec:priest.holy"
        },
    ];
    if role == Role::Dps {
        specs.push(spec);
    }
    specs.extend(
        [
            "spec:mage.fire",
            "spec:rogue.combat",
            "spec:hunter.marksmanship",
        ]
        .into_iter()
        .filter(|s| *s != spec)
        .take(5 - specs.len()),
    );
    specs.iter().map(|s| trainee(db, s)).collect()
}

/// One training fight to its end; returns its events and `spec`'s hero.
fn training_fight(spec: &str, pack: &str, seed: u64) -> (Vec<Event>, UnitId) {
    training_fight_with(spec, pack, seed, None)
}

/// [`training_fight`] with `spec`'s hero on the player list `gambits`
/// (`[COMBAT-075]`) when given.
fn training_fight_with(
    spec: &str,
    pack: &str,
    seed: u64,
    gambits: Option<Vec<Gambit>>,
) -> (Vec<Event>, UnitId) {
    let mut w = World::new(seed);
    let db = w.db.clone();
    let mut party = training_party(&db, spec);
    let spec_key = key::<kind::Spec>(&db, spec);
    let ours = party.iter().position(|m| m.spec == spec_key).unwrap();
    party[ours].gambit_overrides = gambits;
    w.start(&party, pack);
    let stop = w.now.0 + FIGHT_LIMIT;
    while w.combat.result.is_none() && w.now.0 < stop {
        w.now = w.now.next();
        tick(&mut w.ctx()).unwrap();
    }
    assert!(
        w.combat.result.is_some(),
        "{spec} vs {pack} (seed {seed}) still going after {FIGHT_LIMIT} ticks"
    );
    (w.drain(), UnitId(ours as u32))
}

/// Ability ids `hero` used in `events`.
fn used_by(events: &[Event], hero: UnitId) -> BTreeSet<String> {
    events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::AbilityUsed { unit, ability, .. } if *unit == hero => Some(ability.clone()),
            _ => None,
        })
        .collect()
}

// [ABIL-040] Spec 05 §11 (task 1.10.5): at level 25 every spec uses every
// ability of its kit in training fights.
#[test]
fn every_kit_ability_is_used_at_level_25() {
    let db = db();
    let mut missing = Vec::new();
    assert_eq!(db.table::<kind::Spec>().len(), 16);
    for (_, spec) in db.table::<kind::Spec>().iter() {
        let id = spec.id.as_str();
        let kit: BTreeSet<String> = spec.kit.iter().map(|a| a.as_str().to_owned()).collect();
        let mut seen = BTreeSet::new();
        let mut log = Vec::new();
        for (pack, seed) in PACKS.iter().flat_map(|p| (0..SEEDS).map(move |s| (*p, s))) {
            let (events, ours) = training_fight(id, pack, 1000 + seed);
            let end = events.iter().rev().find_map(|e| match &e.kind {
                EventKind::CombatEnded { victory, .. } => Some((e.tick.0, *victory)),
                _ => None,
            });
            log.push(format!("{pack} seed {seed}: end {end:?}"));
            seen.extend(used_by(&events, ours));
        }
        let gone: Vec<&String> = kit.difference(&seen).collect();
        if !gone.is_empty() {
            missing.push(format!("{id}: never used {gone:?} ({})", log.join(", ")));
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// `(tick, target, amount)` of every `school` heal `source` gave.
fn heals(events: &[Event], source: UnitId, school: School) -> Vec<(u64, UnitId, u32)> {
    events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Heal {
                source: s,
                target,
                amount,
                school: sc,
                ..
            } if s == source && sc == school => Some((e.tick.0, target, amount)),
            _ => None,
        })
        .collect()
}

/// `(tick, target, crit)` of every `school` hit `source` landed.
fn hits(events: &[Event], source: UnitId, school: School) -> Vec<(u64, UnitId, bool)> {
    events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::Damage {
                source: s,
                target,
                school: sc,
                crit,
                ..
            } if s == source && sc == school => Some((e.tick.0, target, crit)),
            _ => None,
        })
        .collect()
}

/// Ticks at which `hero` used `ability`.
fn uses(events: &[Event], hero: UnitId, ability: &str) -> Vec<u64> {
    events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::AbilityUsed {
                unit, ability: a, ..
            } if *unit == hero && a == ability => Some(e.tick.0),
            _ => None,
        })
        .collect()
}

const PARTY: [UnitId; 5] = [UnitId(0), UnitId(1), UnitId(2), UnitId(3), UnitId(4)];

// [ABIL-024] Vampiric Embrace (05 §6, "heal all allies 20% of shadow damage
// dealt", approximated as a 10% SP heal): once it is up, each of the
// Shadow Priest's shadow hits heals every party member, and there is no
// such heal before it (the priest Mind Blasts for 100 ticks first).
#[test]
fn vampiric_embrace_heals_the_party_on_shadow_hits() {
    let list = vec![
        rule(
            10,
            r#"{ "all_of": [ { "combat_tick_gte": { "ticks": 100 } },
                { "aura_missing_on": { "aura": "aura:priest.vampiric_embrace", "who": "self" } } ] }"#,
            "ability:priest.vampiric_embrace",
            "self",
        ),
        rule(
            20,
            "always",
            "ability:priest.mind_blast",
            "highest_threat_enemy",
        ),
        rule(90, "always", "basic_attack", "highest_threat_enemy"),
    ];
    let (events, priest) =
        training_fight_with("spec:priest.shadow", "pack:test.sparring", 1, Some(list));
    let cast = uses(&events, priest, "ability:priest.vampiric_embrace")[0];
    let shadow = hits(&events, priest, School::Shadow);
    let healed = heals(&events, priest, School::Shadow);
    assert!(
        shadow.iter().any(|&(t, _, _)| t < cast),
        "no Mind Blast landed before Vampiric Embrace"
    );
    assert!(healed.iter().all(|&(t, _, _)| t >= cast), "{healed:?}");
    // From the cast on, one round of party heals per shadow hit, and
    // every party member alive at the first such hit gets a heal at its tick.
    let shadow: Vec<_> = shadow.into_iter().filter(|&(t, _, _)| t >= cast).collect();
    assert!(
        !shadow.is_empty(),
        "no Mind Blast landed after Vampiric Embrace"
    );
    let first = shadow[0].0;
    let at_first: BTreeSet<UnitId> = healed
        .iter()
        .filter(|&&(t, _, _)| t == first)
        .map(|&(_, u, _)| u)
        .collect();
    assert_eq!(at_first, PARTY.into_iter().collect(), "{healed:?}");
    // One round of party heals per shadow hit (a Mind Blast that kills
    // still triggers).
    let ticks: BTreeSet<u64> = healed.iter().map(|&(t, _, _)| t).collect();
    let hit_ticks: BTreeSet<u64> = shadow.iter().map(|&(t, _, _)| t).collect();
    assert_eq!(ticks, hit_ticks);
}

// [ABIL-024] Devouring Plague (05 §6, "heal caster 100% of the damage",
// approximated as the same SP coefficient): every periodic tick of the
// plague heals the Shadow Priest, and only it.
#[test]
fn devouring_plague_heals_its_caster_each_tick() {
    let list = vec![
        rule(
            10,
            "always",
            "ability:priest.devouring_plague",
            "highest_threat_enemy",
        ),
        rule(90, "always", "basic_attack", "highest_threat_enemy"),
    ];
    let (events, priest) =
        training_fight_with("spec:priest.shadow", "pack:test.sparring", 1, Some(list));
    assert!(!uses(&events, priest, "ability:priest.devouring_plague").is_empty());
    let ticks = hits(&events, priest, School::Shadow);
    let healed = heals(&events, priest, School::Shadow);
    assert!(ticks.len() >= 8, "{ticks:?}");
    assert_eq!(
        healed.iter().map(|&(t, u, _)| (t, u)).collect::<Vec<_>>(),
        ticks
            .iter()
            .map(|&(t, _, _)| (t, priest))
            .collect::<Vec<_>>()
    );
}

// [ABIL-024] Drain Life (05 §6, "heal caster 100% of it"): each Drain Life
// that lands heals the Warlock, and only it, at the same tick.
#[test]
fn drain_life_heals_its_caster() {
    let list = vec![
        rule(
            10,
            "always",
            "ability:warlock.drain_life",
            "highest_threat_enemy",
        ),
        rule(90, "always", "basic_attack", "highest_threat_enemy"),
    ];
    let (events, warlock) = training_fight_with(
        "spec:warlock.affliction",
        "pack:test.sparring",
        1,
        Some(list),
    );
    let drains = uses(&events, warlock, "ability:warlock.drain_life");
    let healed = heals(&events, warlock, School::Shadow);
    assert!(drains.len() >= 3, "{drains:?}");
    assert_eq!(
        healed.iter().map(|&(t, u, _)| (t, u)).collect::<Vec<_>>(),
        drains.iter().map(|&t| (t, warlock)).collect::<Vec<_>>()
    );
}

// [ABIL-022] Seal of Command (05 §6, "OnHit chance 3500 → holy Damage 70%
// AP"): with the seal up, some but not all of the Paladin's melee hits
// add a holy hit on the same target, and there is none without it (the
// paladin swings for 100 ticks first).
#[test]
fn seal_of_command_procs_holy_damage_on_some_hits() {
    let list = vec![
        rule(
            10,
            r#"{ "all_of": [ { "combat_tick_gte": { "ticks": 100 } },
                { "aura_missing_on": { "aura": "aura:paladin.seal_of_command", "who": "self" } } ] }"#,
            "ability:paladin.seal_of_command",
            "self",
        ),
        rule(90, "always", "basic_attack", "highest_threat_enemy"),
    ];
    let (events, paladin) = training_fight_with(
        "spec:paladin.retribution",
        "pack:test.sparring",
        1,
        Some(list),
    );
    let sealed = uses(&events, paladin, "ability:paladin.seal_of_command")[0];
    let melee = hits(&events, paladin, School::Physical);
    let procs = hits(&events, paladin, School::Holy);
    assert!(
        melee.iter().filter(|&&(t, _, _)| t < sealed).count() >= 3,
        "too few unsealed swings: {melee:?}"
    );
    let melee: Vec<_> = melee.into_iter().filter(|&(t, _, _)| t >= sealed).collect();
    assert!(melee.len() >= 10, "{melee:?}");
    assert!(!procs.is_empty() && procs.len() < melee.len(), "{procs:?}");
    for &(t, target, _) in &procs {
        assert!(t >= sealed);
        assert!(melee.iter().any(|&(m, u, _)| m == t && u == target), "{t}");
    }
}

/// Absorb auras (`Modifier::Absorb`) on `unit` at each of its `Damage`
/// events, in event order: an aura counts from its `AuraApplied` to its
/// `AuraRemoved`/`AuraExpired`, and one removed at the hit's own tick
/// still counts (a shield used up by a hit is removed before the hit's
/// `Damage` event). Returns `(tick, attacker, absorbed, auras)`.
fn absorbs_at_hits(
    db: &ContentDb,
    events: &[Event],
    unit: UnitId,
) -> Vec<(u64, UnitId, u32, BTreeSet<String>)> {
    let is_absorb = |aura: &str| {
        let def = db.get(key::<kind::Aura>(db, aura));
        crate::abilities::modifiers::absorb_covers(def, None)
    };
    let mut up = BTreeSet::new();
    let mut gone: Vec<(u64, String)> = Vec::new();
    let mut out = Vec::new();
    for e in events {
        match &e.kind {
            EventKind::AuraApplied { target, aura, .. }
            | EventKind::AuraRefreshed { target, aura, .. }
                if *target == unit && is_absorb(aura) =>
            {
                up.insert(aura.clone());
            }
            EventKind::AuraRemoved { target, aura } | EventKind::AuraExpired { target, aura }
                if *target == unit && is_absorb(aura) =>
            {
                up.remove(aura);
                gone.push((e.tick.0, aura.clone()));
            }
            EventKind::Damage {
                source,
                target,
                absorbed,
                ..
            } if *target == unit => {
                let mut on = up.clone();
                on.extend(
                    gone.iter()
                        .filter(|(t, _)| *t == e.tick.0)
                        .map(|(_, a)| a.clone()),
                );
                out.push((e.tick.0, *source, *absorbed, on));
            }
            _ => {}
        }
    }
    out
}

// [ABIL-022] Holy Shield (05 §6, "Absorb 40 …, OnDamaged trigger: holy
// Damage 20% SP to attacker"): while it is up the Protection Paladin's
// damage taken is partly absorbed (with no other shield on it, so the
// Holy Priest's Power Word: Shield does not stand in for it), every hit
// on it burns the attacker at once, and every burn answers such a hit.
#[test]
fn holy_shield_absorbs_and_burns_the_attacker() {
    const SHIELD: &str = "aura:paladin.holy_shield";
    let list = vec![
        rule(
            10,
            r#"{ "aura_missing_on": { "aura": "aura:paladin.holy_shield", "who": "self" } }"#,
            "ability:paladin.holy_shield",
            "self",
        ),
        rule(90, "always", "basic_attack", "highest_threat_enemy"),
    ];
    // Over the file's seeds: some hit lands on the shielded paladin, some
    // with Holy Shield as its only absorb (which seeds depends on how fast
    // the party kills), and on every seed the burns answer exactly the
    // shielded hits.
    let mut only_holy_shield = 0;
    let mut shielded_hits = 0;
    for seed in 1..=SEEDS {
        let (events, paladin) = training_fight_with(
            "spec:paladin.protection",
            "pack:test.sparring",
            seed,
            Some(list.clone()),
        );
        assert!(!uses(&events, paladin, "ability:paladin.holy_shield").is_empty());
        let struck = absorbs_at_hits(&db(), &events, paladin);
        only_holy_shield += struck
            .iter()
            .filter(|(_, _, absorbed, on)| *absorbed > 0 && on.len() == 1 && on.contains(SHIELD))
            .count();
        let burns = hits(&events, paladin, School::Holy);
        let shielded: Vec<(u64, UnitId)> = struck
            .iter()
            .filter(|(_, _, _, on)| on.contains(SHIELD))
            .map(|&(t, a, _, _)| (t, a))
            .collect();
        shielded_hits += shielded.len();
        // The hit that uses up the shield's absorb removes the aura before its
        // `OnDamaged` runs, so that one hit burns nobody (as built; spec 05 does
        // not say otherwise). Since task 5.2.4's kits a seed reaches it.
        let broke_at: Vec<u64> = events
            .iter()
            .filter_map(|e| match &e.kind {
                EventKind::AuraRemoved { target, aura } if *target == paladin && aura == SHIELD => {
                    Some(e.tick.0)
                }
                _ => None,
            })
            .collect();
        for &(t, attacker) in shielded.iter().filter(|(t, _)| !broke_at.contains(t)) {
            assert!(
                burns.iter().any(|&(b, u, _)| b == t && u == attacker),
                "seed {seed}: {attacker:?} hit the shielded paladin at {t} and was not burned"
            );
        }
        for &(t, attacker, _) in &burns {
            assert!(
                shielded.contains(&(t, attacker)),
                "seed {seed}: burned {attacker:?} at {t}, which did not hit the shielded paladin"
            );
        }
    }
    assert!(shielded_hits > 0, "nothing hit the shielded paladin");
    assert!(only_holy_shield > 0, "Holy Shield alone absorbed nothing");
}

// [ABIL-024] Nature's Grace (05 §6, a Balance talent: "OnCrit → self
// CastTimeMod -3000"): a Balance Druid's crit puts the buff on it at once,
// and its next cast is 30% shorter.
#[test]
fn natures_grace_follows_a_crit_and_speeds_the_next_cast() {
    let list = vec![
        rule(
            10,
            "always",
            "ability:druid.starfire",
            "highest_threat_enemy",
        ),
        rule(90, "always", "basic_attack", "highest_threat_enemy"),
    ];
    let (events, druid) =
        training_fight_with("spec:druid.balance", "pack:test.sparring", 1, Some(list));
    let crit = events
        .iter()
        .find(|e| matches!(e.kind, EventKind::Damage { source, crit: true, .. } if source == druid))
        .expect("the druid never crit")
        .tick;
    let graced = events.iter().any(|e| {
        e.tick == crit
            && matches!(&e.kind, EventKind::AuraApplied { target, aura, .. }
                | EventKind::AuraRefreshed { target, aura, .. }
                if *target == druid && aura == "aura:druid.natures_grace")
    });
    assert!(graced, "no Nature's Grace at the crit ({crit:?})");
    let casts: Vec<(Tick, u64)> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::CastStarted { unit, ends_at, .. } if *unit == druid => {
                Some((e.tick, ends_at.0 - e.tick.0))
            }
            _ => None,
        })
        .collect();
    let base = casts[0].1;
    let next = casts
        .iter()
        .find(|&&(t, _)| t > crit)
        .expect("no cast after the crit")
        .1;
    // Nature's Grace's -3000 bp adds to the talents' CastTimeMod and the
    // sum scales Starfire's 10 cast ticks once, rounded down (`atb`
    // `cast_ticks`): 10 -> 7 bare, 9 -> 6 with Improved Wrath's -500, so 3
    // ticks either way. (Task 5.2.3 cut Starfire from 30 ticks, where this
    // read 9 and also told -3000 from -3300 bp; at 10 ticks that pair can
    // differ by one tick at most.)
    assert!(casts[0].0 < crit, "the first cast already had the buff");
    assert_eq!(base - next, 3, "{base} -> {next}");
}

// ---- Task 1.10.6: healer gambit targeting ----

const HEALERS: [&str; 4] = [
    "spec:priest.holy",
    "spec:paladin.holy",
    "spec:shaman.restoration",
    "spec:druid.restoration",
];
/// Training-party slots (`training_party` with a healer spec).
const TANK: UnitId = UnitId(0);
const HEALER: UnitId = UnitId(1);
const MAGE: UnitId = UnitId(2);

/// `healer`'s training party at the start of a `pack:test.training` fight,
/// with the tank under the druid's Rejuvenation (so Swiftmend's
/// `aura_present_on` holds; it has no source, so its ticks are no one's heal).
fn healer_world(healer: &str) -> World {
    let mut w = World::new(7);
    let db = w.db.clone();
    let party = training_party(&db, healer);
    assert_eq!(
        party[HEALER.0 as usize].spec,
        key::<kind::Spec>(&db, healer)
    );
    w.start(&party, "pack:test.training");
    let rejuv = aura(&db, "aura:druid.rejuvenation");
    crate::abilities::auras::apply(&mut w.ctx(), TANK, rejuv, 1, None, None, 1).unwrap();
    w.drain();
    w
}

fn set_hp(w: &mut World, unit: UnitId, hp: u32) {
    w.combat.unit_mut(unit).unwrap().hp = hp;
}

/// The healer's next pick: `(ability id, targets)`.
fn healer_pick(w: &mut World) -> (String, Vec<UnitId>) {
    let action = super::super::select::select(&mut w.ctx(), HEALER).expect("an action");
    (
        w.db.table().id_of(action.ability).to_owned(),
        action.targets,
    )
}

// [COMBAT-070] [COMBAT-071] Task 1.10.6: with a DPS low and the tank full
// (under Rejuvenation), every healer's default list heals the DPS, and
// Restoration's Swiftmend (`who: tank`, ADR-0026) does not fire on the
// full tank.
#[test]
fn healers_heal_the_low_dps_not_the_full_tank() {
    for healer in HEALERS {
        let mut w = healer_world(healer);
        let low = w.unit(MAGE.0).hp_max() * 3000 / 10_000;
        set_hp(&mut w, MAGE, low);
        let (ability, targets) = healer_pick(&mut w);
        assert_ne!(ability, "ability:druid.swiftmend", "{healer}");
        let def = w.db.get(key::<kind::Ability>(&w.db, &ability));
        assert!(def.tags.iter().any(|t| t == "heal"), "{healer}: {ability}");
        assert_eq!(targets, vec![MAGE], "{healer}: {ability}");
        // The heal lands on the mage once the healer's bar fills.
        let stop = w.now.0 + 200;
        let mut healed = None;
        while healed.is_none() && w.now.0 < stop {
            w.now = w.now.next();
            tick(&mut w.ctx()).unwrap();
            healed = w.drain().into_iter().find_map(|e| match e.kind {
                EventKind::Heal { source, target, .. } if source == HEALER => Some(target),
                _ => None,
            });
        }
        assert_eq!(healed, Some(MAGE), "{healer}");
    }
}

// [COMBAT-071] Task 1.10.6 (a): the emergency heal goes to the ally lowest
// by HP ratio (`lowest_hp_ally_bp`), the tank at 34 %, not to a cloth
// ally with less HP left who is above the threshold. Swiftmend fires
// here, since the tank itself is low.
#[test]
fn emergency_heals_go_to_the_lowest_ratio_ally() {
    for healer in HEALERS {
        let mut w = healer_world(healer);
        let tank_hp = w.unit(TANK.0).hp_max() * 3400 / 10_000;
        set_hp(&mut w, TANK, tank_hp);
        let mage_max = w.unit(MAGE.0).hp_max();
        let mage_hp = tank_hp - 1;
        assert!(
            mage_hp * 10_000 / mage_max >= 6_000,
            "{healer}: mage {mage_hp}/{mage_max} is not above every heal threshold"
        );
        set_hp(&mut w, MAGE, mage_hp);
        let (ability, targets) = healer_pick(&mut w);
        assert_eq!(targets, vec![TANK], "{healer}: {ability}");
        if healer == "spec:druid.restoration" {
            assert_eq!(ability, "ability:druid.swiftmend");
        }
    }
}

// Task 1.10.6 (b): Nature's Swiftness and Divine Favor are banked when an
// ally is hurt (below 60 %), not spent in an emergency: below 35 % the
// emergency heal comes first.
#[test]
fn next_heal_buffs_wait_for_a_hurt_not_dying_ally() {
    for (healer, buff, emergency) in [
        (
            "spec:shaman.restoration",
            "ability:shaman.natures_swiftness",
            "ability:shaman.lesser_healing_wave",
        ),
        (
            "spec:paladin.holy",
            "ability:paladin.divine_favor",
            "ability:paladin.flash_of_light",
        ),
    ] {
        let mut w = healer_world(healer);
        // The party buffs are up, so only the HP rules are in play.
        for a in [
            "aura:paladin.blessing_of_kings",
            "aura:paladin.blessing_of_wisdom",
            "aura:shaman.mana_spring_totem",
            // Pool abilities since issue #68 (task I68.5).
            "aura:paladin.devotion_aura",
            "aura:shaman.grace_of_air_totem",
        ] {
            let a = aura(&w.db, a);
            for u in PARTY {
                crate::abilities::auras::apply(&mut w.ctx(), u, a, 1, None, Some(HEALER), 1)
                    .unwrap();
            }
        }
        w.drain();
        let max = w.unit(MAGE.0).hp_max();
        set_hp(&mut w, MAGE, max * 2500 / 10_000);
        assert_eq!(healer_pick(&mut w), (emergency.to_owned(), vec![MAGE]));
        set_hp(&mut w, MAGE, max * 5000 / 10_000);
        assert_eq!(healer_pick(&mut w), (buff.to_owned(), vec![HEALER]));
        set_hp(&mut w, MAGE, max * 7000 / 10_000);
        assert_ne!(healer_pick(&mut w).0, buff, "{healer} at 70%");
    }
}

/// The Holy Priest's training party with every rule above Dispel Magic's at
/// rest: all at full HP, Power Word: Fortitude up. Nothing is on the party
/// but that.
fn dispel_world() -> World {
    let mut w = World::new(7);
    let db = w.db.clone();
    w.start(
        &training_party(&db, "spec:priest.holy"),
        "pack:test.training",
    );
    let fort = aura(&db, "aura:priest.power_word_fortitude");
    let party: Vec<UnitId> = w
        .combat
        .units
        .iter()
        .filter(|u| u.team == Team::Party)
        .map(|u| u.id)
        .collect();
    for u in party {
        crate::abilities::auras::apply(&mut w.ctx(), u, fort, 1, None, None, 1).unwrap();
        let hp_max = w.combat.unit(u).unwrap().hp_max();
        set_hp(&mut w, u, hp_max);
    }
    w.drain();
    w
}

fn debuff(w: &mut World, unit: UnitId, aura_id: &str) {
    let a = aura(&w.db, aura_id);
    crate::abilities::auras::apply(&mut w.ctx(), unit, a, 1, None, None, 1).unwrap();
}

const DISPEL: &str = "ability:priest.dispel_magic";
/// Dispellable, and not, per `content/base`.
const IMMOLATE: &str = "aura:creature.immolate";
const SUNDER: &str = "aura:warrior.sunder_armor";

// [COMBAT-070] ADR-0039 (2): Holy Priest's default list dispels a dispellable
// debuff on the tank or on itself, and ignores a non-dispellable one. The
// wand is what it does otherwise.
#[test]
fn holy_priest_dispels_a_dispellable_debuff_and_not_another() {
    let wand = "ability:priest.smite_wand".to_owned();
    assert_eq!(
        healer_pick(&mut dispel_world()).0,
        wand,
        "nothing on anyone"
    );
    for unit in [TANK, HEALER] {
        let mut w = dispel_world();
        debuff(&mut w, unit, IMMOLATE);
        assert_eq!(healer_pick(&mut w), (DISPEL.to_owned(), vec![unit]));

        let mut w = dispel_world();
        debuff(&mut w, unit, SUNDER);
        assert_eq!(healer_pick(&mut w).0, wand, "{unit:?}: not dispellable");
    }
}

// The list has no selector for "the ally with the debuff", so a debuff on a
// DPS waits (ADR-0039 (2), spec 05 change log).
#[test]
fn holy_priest_leaves_a_dps_debuff_alone() {
    let mut w = dispel_world();
    debuff(&mut w, MAGE, IMMOLATE);
    assert_ne!(healer_pick(&mut w).0, DISPEL);
}

// [ABIL-062] Since issue #68 `unlock_level` no longer gates a pool ability:
// a priest who knows Dispel Magic uses it at any level (it unlocked at 18).
#[test]
fn holy_priest_dispels_at_any_level_once_learned() {
    for level in [1, 17, 18] {
        let mut w = dispel_world();
        w.combat.unit_mut(HEALER).unwrap().level = level;
        debuff(&mut w, TANK, IMMOLATE);
        assert_eq!(healer_pick(&mut w).0, DISPEL, "level {level}");
    }
}

// [ABIL-010] [COMBAT-070] The rule's whole path in a fight: one cast takes the
// dispellable debuff off the tank and leaves the other debuff on it. The other
// is the older, so it is the one `max: 1` would take were the shipped filter not
// to skip it.
#[test]
fn dispel_magic_takes_off_the_debuff_it_fired_on() {
    let mut w = dispel_world();
    debuff(&mut w, TANK, SUNDER);
    debuff(&mut w, TANK, IMMOLATE);
    let (immolate, sunder) = (aura(&w.db, IMMOLATE), aura(&w.db, SUNDER));
    let holds = |w: &World, a| {
        w.combat
            .unit(TANK)
            .unwrap()
            .auras
            .iter()
            .any(|i| i.def == a)
    };
    let mut left = FIGHT_LIMIT;
    while holds(&w, immolate) && left > 0 {
        w.now = w.now.next();
        tick(&mut w.ctx()).unwrap();
        left -= 1;
    }
    assert!(!holds(&w, immolate), "dispelled");
    assert!(holds(&w, sunder), "the other debuff stays");
    let casts = uses(&w.drain(), HEALER, DISPEL);
    assert_eq!(casts.len(), 1, "one cast: {casts:?}");
}
