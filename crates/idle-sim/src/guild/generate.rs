//! Hero generation: spec 07 §3.4. Tags: GUILD-003, GUILD-010..015,
//! PROG-042.
//!
//! [`generate_heroes`] makes every non-created hero (run randoms, and so
//! invite candidates) from the `hero_gen` stream only, in the fixed step
//! order of §3.4 (`[GUILD-010]`).

use std::collections::BTreeSet;

use idle_content::ContentDb;
use idle_content::common::{Faction, Rarity, Resource, Role};
use idle_content::guild::{RaceDef, TraitDef, TraitPool};
use idle_content::id::{ClassId, kind};
use idle_content::key::{SpecKey, TraitKey};

use crate::loot::gear::{self, GearFor};
use crate::rng::{Rng, Stream};
use crate::state::{Appearance, Hero, HeroStats, IdCounters, Origin, RunId, TalentPick, Tick};

/// Draws for a name before the suffix rule takes over (spec 07 §3.4 step 10).
const NAME_TRIES: usize = 8;

/// What generation depends on (spec 07 §3.4 `GenContext`).
pub(crate) struct GenContext<'a> {
    /// Every generated hero shares it (`[GUILD-003]`).
    pub faction: Faction,
    /// The guild heroes already in the party.
    pub chosen: &'a [&'a Hero],
    /// The level base when `chosen` is empty: the Created hero's level.
    pub fallback_level: u8,
    /// The `[lo, hi]` a generated level is clamped to: the dungeon's
    /// `level_range` for a run, `[min_level, level_cap]` for a mission
    /// recruit (spec 07 §3.10).
    pub level_range: [u8; 2],
    /// Lower-cased names of the roster and the party so far; generated
    /// names are added as they are made (`[GUILD-015]`).
    pub taken_names: BTreeSet<String>,
    /// The origin every generated hero gets: `Origin::Random { run }` for a
    /// run's randoms, `Origin::Mission` for a mission recruit.
    pub origin: Origin,
    pub tick: Tick,
    /// Specs for the first heroes, in order (the mass-simulation harness's
    /// fixed compositions, spec 12 §3.5): each skips the role and spec
    /// draws of steps 1–2. Empty for every hero the game itself makes.
    pub forced_specs: &'a [SpecKey],
}

/// `count` heroes, one after another, each by §3.4 steps 1–10. A hero
/// generated earlier counts toward the role fill and the taken names of
/// the next; the level base is the chosen heroes' only.
pub(crate) fn generate_heroes(
    content: &ContentDb,
    rng: &mut Rng,
    ids: &mut IdCounters,
    mut gx: GenContext<'_>,
    count: u8,
) -> Vec<Hero> {
    let mut roles: Vec<Role> = gx
        .chosen
        .iter()
        .filter_map(|h| content.by_id(&h.spec).map(|s| s.role))
        .collect();
    // `base` is the floor of the chosen heroes' mean; `floor_level` is the
    // lowest level within `level_jitter` of the mean itself
    // (`ceil(mean) - jitter`), so a fractional mean never lets `base -
    // jitter` fall further than that (`[GUILD-012]`).
    let jitter = i16::from(content.tuning().guild.level_jitter);
    let (base, floor_level) = if gx.chosen.is_empty() {
        let b = gx.fallback_level;
        (b, i16::from(b) - jitter)
    } else {
        let sum: u32 = gx.chosen.iter().map(|h| u32::from(h.level)).sum();
        let n = u32::try_from(gx.chosen.len()).unwrap_or(u32::MAX);
        let ceil = i16::try_from(sum.div_ceil(n)).unwrap_or(i16::MAX);
        (u8::try_from(sum / n).unwrap_or(u8::MAX), ceil - jitter)
    };
    let mut out = Vec::with_capacity(usize::from(count));
    for i in 0..usize::from(count) {
        let forced = gx.forced_specs.get(i).copied();
        let hero = one(
            content,
            rng,
            ids,
            &mut gx,
            &roles,
            base,
            floor_level,
            forced,
        );
        if let Some(spec) = content.by_id(&hero.spec) {
            roles.push(spec.role);
        }
        gx.taken_names.insert(hero.name.to_lowercase());
        out.push(hero);
    }
    out
}

/// One hero, §3.4 steps 1–10 in order; with `forced`, steps 1–2 take
/// that spec instead of drawing.
#[allow(clippy::too_many_arguments, reason = "the §3.4 inputs, one each")]
fn one(
    content: &ContentDb,
    rng: &mut Rng,
    ids: &mut IdCounters,
    gx: &mut GenContext<'_>,
    roles: &[Role],
    base: u8,
    floor_level: i16,
    forced: Option<SpecKey>,
) -> Hero {
    let gt = &content.tuning().guild;
    let races: Vec<&RaceDef> = content
        .table::<kind::Race>()
        .iter()
        .map(|(_, r)| r)
        .filter(|r| r.faction == gx.faction)
        .collect();
    let spec_key = match forced {
        Some(k) => k,
        None => draw_spec(content, rng, &races, roles),
    };
    let spec = content.get(spec_key);
    let role = spec.role;
    let class = content.get(content.spec_class(spec_key));
    // 3. Race: uniform among the faction's races that allow the class.
    let fits: Vec<&RaceDef> = races
        .iter()
        .copied()
        .filter(|r| r.allowed_classes.contains(&class.id))
        .collect();
    let race = fits[rng.range(Stream::HeroGen, "race", 0..=fits.len() - 1)];
    // 4. Level: the base ± `level_jitter`, no lower than `floor_level`,
    //    then inside the dungeon's range (`[GUILD-012]`).
    let [lo, hi] = gx.level_range;
    let j = i16::from(gt.level_jitter);
    let jitter = rng.range(Stream::HeroGen, "level", -j..=j);
    let level = u8::try_from(
        (i16::from(base) + jitter)
            .max(floor_level)
            .clamp(i16::from(lo), i16::from(hi)),
    )
    .expect("clamped to u8 bounds");
    // 5. Rarity.
    let rw = &gt.rarity_weights_bp;
    let rarity = rng
        .weighted(Stream::HeroGen, "rarity", &Rarity::ALL.map(|r| *rw.get(r)))
        .map_or(Rarity::Common, |i| Rarity::ALL[i]);
    // 6. Traits (`[GUILD-013]`).
    let resource = spec.resource.unwrap_or(class.resource);
    let mut traits: Vec<TraitKey> = race
        .racial_trait
        .as_ref()
        .and_then(|t| content.key(t))
        .into_iter()
        .collect();
    for pick in 0..*gt.traits_by_rarity.get(rarity) {
        let pool_ok = |p: TraitPool| match (rarity, pick, p) {
            (_, _, TraitPool::Racial) => false,
            (Rarity::Epic, 0, p) => p == TraitPool::Rare,
            (Rarity::Rare | Rarity::Epic, _, _) => true,
            (_, _, p) => p == TraitPool::Common,
        };
        let candidates: Vec<(TraitKey, u32)> = content
            .table::<kind::Trait>()
            .iter()
            .filter(|&(k, t)| {
                pool_ok(t.pool)
                    && t.gen_weight > 0
                    && trait_fits(t, role, &class.id, resource)
                    && !traits.contains(&k)
                    && !traits
                        .iter()
                        .any(|&h| content.get(h).exclusive_group == t.exclusive_group)
            })
            .map(|(k, t)| (k, t.gen_weight))
            .collect();
        let weights: Vec<u32> = candidates.iter().map(|c| c.1).collect();
        // Content invariants keep the pools deep enough (spec 07 §5.1).
        if let Some(i) = rng.weighted(Stream::HeroGen, "trait", &weights) {
            traits.push(candidates[i].0);
        }
    }
    // 7. The stat multiplier is the rarity itself: combat applies the
    //    permanent aura `aura:rarity.<rarity>` (`[GUILD-014]`).
    let id = ids.hero();
    // 8. Starter gear (`[PROG-042]`).
    let equipment = gear::roll_random_gear(
        content,
        rng,
        ids,
        &GearFor {
            spec: spec_key,
            level,
            rarity,
            obtained: (obtained_run(&gx.origin), gx.tick),
        },
    );
    // 9. Appearance.
    let r = &race.appearance_ranges;
    let mut draw = |purpose, n: u8| {
        if n == 0 {
            0
        } else {
            rng.range(Stream::HeroGen, purpose, 0..=n - 1)
        }
    };
    // Gender first, then each field within that gender's counts (`[GUILD-032]`).
    let gender = draw("gender", r.gender());
    let g = r.for_gender(gender);
    let appearance = Appearance {
        gender,
        skin: draw("skin", g.skin),
        face: draw("face", g.face),
        hair_style: draw("hair_style", g.hair_style),
        hair_color: draw("hair_color", g.hair_color),
        facial_feature: draw("facial_feature", g.facial_feature),
    };
    // 10. Name (`[GUILD-015]`).
    let name = name(content, rng, race, appearance.gender, &gx.taken_names);
    // Step 11 (issue #68): on its own stream, so steps 1-10 draw as before.
    let abilities = crate::progression::abilities::roll_start(content, rng, &spec.id, level);
    // Randoms get the spec's default talents for the tiers they have
    // reached, so they are not weaker than guild heroes (spec 07 §3.4).
    let talents = spec
        .default_talents
        .iter()
        .filter_map(|t| content.by_id(t).map(|d| (t, d.tier)))
        .filter(|&(_, tier)| tier <= level)
        .map(|(t, tier)| TalentPick {
            tier,
            talent: t.clone(),
        })
        .collect();
    Hero {
        id,
        name,
        race: race.id.clone(),
        class: class.id.clone(),
        spec: spec.id.clone(),
        faction: gx.faction,
        level,
        xp: 0,
        rarity,
        traits: traits.iter().map(|&t| content.get(t).id.clone()).collect(),
        gambit_overrides: None,
        talents,
        pending_talent_tiers: Vec::new(),
        abilities,
        equipment,
        inventory: Vec::new(),
        appearance,
        origin: gx.origin.clone(),
        lifetime: HeroStats::default(),
    }
}

/// The run starter gear records as where it was obtained: the run for a
/// run's random, else `RunId(0)` (as for a created hero's gear).
fn obtained_run(origin: &Origin) -> RunId {
    match origin {
        Origin::Random { run } | Origin::Recruited { run, .. } => *run,
        Origin::Created | Origin::Mission { .. } => RunId(0),
    }
}

/// Steps 1–2: the role fill (`[GUILD-011]`): tank, healer, then DPS, with no
/// draw, so randoms never add a second tank or healer (issue #42); then a
/// spec of that role by `gen_weight` among the specs the faction's `races`
/// can play.
fn draw_spec(content: &ContentDb, rng: &mut Rng, races: &[&RaceDef], roles: &[Role]) -> SpecKey {
    // 1. Role fill (`[GUILD-011]`).
    let role = if !roles.contains(&Role::Tank) {
        Role::Tank
    } else if !roles.contains(&Role::Healer) {
        Role::Healer
    } else {
        Role::Dps
    };
    // 2. Class and spec: the faction's specs of that role by `gen_weight`.
    let playable = |s: SpecKey| {
        let class = &content.get(content.spec_class(s)).id;
        races.iter().any(|r| r.allowed_classes.contains(class))
    };
    let mut specs: Vec<SpecKey> = content
        .table::<kind::Spec>()
        .iter()
        .filter(|&(k, s)| s.role == role && s.gen_weight > 0 && playable(k))
        .map(|(k, _)| k)
        .collect();
    if specs.is_empty() {
        // Content guarantees a tank and a healer per faction (spec 07
        // §5.1); a role with no spec falls back to any playable one.
        specs = content
            .table::<kind::Spec>()
            .iter()
            .filter(|&(k, s)| s.gen_weight > 0 && playable(k))
            .map(|(k, _)| k)
            .collect();
    }
    let weights: Vec<u32> = specs.iter().map(|&k| content.get(k).gen_weight).collect();
    rng.weighted(Stream::HeroGen, "spec", &weights)
        .map(|i| specs[i])
        .expect("validated: every faction has a playable spec")
}

/// Whether `t`'s filter admits a hero of this role, class and resource
/// (spec 07 §3.4 step 6, `[GUILD-013]`).
pub(crate) fn trait_fits(t: &TraitDef, role: Role, class: &ClassId, resource: Resource) -> bool {
    let f = &t.filter;
    f.roles.as_ref().is_none_or(|r| r.contains(&role))
        && f.classes.as_ref().is_none_or(|c| c.contains(class))
        && f.resources.as_ref().is_none_or(|r| r.contains(&resource))
}

/// Up to [`NAME_TRIES`] draws from the race's list for `gender` (list 0 if
/// it has none for it); a name in `taken` is redrawn. After the last try
/// the last name drawn takes the first suffix (`b`, `c`, … `z`, then
/// `bb`, …) that is free, so generation never fails. The suffix replaces
/// the name's last letters when appending it would pass `name_rules.max`
/// (ADR-0022 item 3), so a generated name always passes `[GUILD-002]`.
fn name(
    content: &ContentDb,
    rng: &mut Rng,
    race: &RaceDef,
    gender: u8,
    taken: &BTreeSet<String>,
) -> String {
    let lists = content
        .by_id(&race.names)
        .map(|n| n.by_gender.as_slice())
        .unwrap_or_default();
    let list = lists
        .get(usize::from(gender))
        .or_else(|| lists.first())
        .filter(|l| !l.is_empty());
    let mut last = race.name.replace([' ', '\''], "");
    if let Some(list) = list {
        for _ in 0..NAME_TRIES {
            let n = &list[rng.range(Stream::HeroGen, "name", 0..=list.len() - 1)];
            if !taken.contains(&n.to_lowercase()) {
                return n.clone();
            }
            last.clone_from(n);
        }
    }
    let max = usize::from(content.tuning().guild.name_rules.max);
    let mut suffix = String::new();
    loop {
        for c in 'b'..='z' {
            let candidate = suffixed(&last, &format!("{suffix}{c}"), max);
            if !taken.contains(&candidate.to_lowercase()) {
                return candidate;
            }
        }
        suffix.push('b');
    }
}

/// `stem` + `suffix`, with the stem cut (by characters) so the result has
/// at most `max` characters: `"Thaliandrass"` + `b` at 12 is
/// `"Thaliandrasb"` (ADR-0022 item 3, `[GUILD-002]`, `[GUILD-015]`).
pub(crate) fn suffixed(stem: &str, suffix: &str, max: usize) -> String {
    let keep = max.saturating_sub(suffix.chars().count());
    let mut out: String = stem.chars().take(keep).collect();
    out.push_str(suffix);
    out
}
