//! `CreateHero` and the starter trait: spec 07 §3.2. Tags: GUILD-001,
//! GUILD-002, GUILD-003, GUILD-013, PROG-042.
//!
//! [`create_hero`] validates everything first (`[SIM-003]`), then founds
//! the guild with the created hero and asks the `StarterTrait` choice;
//! [`resolve_starter_trait`] gives the picked trait.

use idle_content::common::{ChoiceKind, Rarity};
use idle_content::guild::{TraitPool, default_guild_name, is_valid_name};
use idle_content::id::{ClassId, RaceId, SpecId, TraitId, kind};
use idle_content::key::TraitKey;

use super::generate::trait_fits;
use crate::Ctx;
use crate::commands::CommandError;
use crate::events::EventKind;
use crate::loot::gear::{self, GearFor};
use crate::policy;
use crate::rng::Stream;
use crate::state::{
    Appearance, ChoiceOption, Guild, Hero, HeroStats, HubOffer, OptionFacts, Origin, RunId,
};

/// `CreateHero` (spec 07 §3.2). The command matrix allows it only before
/// the guild exists, so it is accepted once per save (`[GUILD-001]`).
///
/// Rejected, with nothing changed, when the race, class or spec is not in
/// content, the class is not in `race.allowed_classes`, the spec is not
/// the class's (`[GUILD-001]`), the name breaks the rules (`[GUILD-002]`,
/// `name_rules`), or an appearance value is outside the race's range for
/// the hero's gender (a range of `n` allows `0..n`; a range of 0 allows only 0).
///
/// Then: the name is stored capitalized (first letter upper case, the rest
/// lower case); the guild `"<Name>'s Company"` is founded at level 0 with
/// the race's faction (`[GUILD-003]`); the hero is `Created`, Rare, at
/// `starting_level`, with the racial trait, every `talent_tiers` tier at
/// or below that level pending, and a starter kit rolled like a Rare
/// random's (`hero_gen`, `[PROG-042]`; the instances are stamped run 0,
/// no run). `HeroCreated` follows, then a `StarterTrait` choice over up
/// to `starter_trait_slate` (3) `common`-pool traits the hero's filter admits, drawn by
/// `gen_weight` without replacement from `hero_gen` (none if the pool is
/// empty).
pub(crate) fn create_hero(
    ctx: &mut Ctx<'_>,
    name: &str,
    race: &RaceId,
    class: &ClassId,
    spec: &SpecId,
    appearance: Appearance,
) -> Result<(), CommandError> {
    let content = ctx.content;
    let unknown = |id: &str| CommandError::UnknownContent(id.to_owned());
    let race_def = content.by_id(race).ok_or_else(|| unknown(race.as_str()))?;
    let class_def = content
        .by_id(class)
        .ok_or_else(|| unknown(class.as_str()))?;
    let spec_key = content.key(spec).ok_or_else(|| unknown(spec.as_str()))?;
    if !race_def.allowed_classes.contains(class) {
        return Err(CommandError::ClassNotAllowed {
            race: race.as_str().to_owned(),
            class: class.as_str().to_owned(),
        });
    }
    if !class_def.specs.iter().any(|s| &s.id == spec) {
        return Err(CommandError::SpecNotOfClass {
            spec: spec.as_str().to_owned(),
            class: class.as_str().to_owned(),
        });
    }
    let gt = &content.tuning().guild;
    // The stored (capitalized) form must pass too: case mapping can change
    // the length (`ß` upper-cases to `SS`), and the stored name is what
    // `[GUILD-002]` constrains.
    let stored = capitalize(name);
    if !is_valid_name(name, &gt.name_rules) || !is_valid_name(&stored, &gt.name_rules) {
        return Err(CommandError::InvalidName(name.to_owned()));
    }
    // The gender, then each field within that gender's counts (`[GUILD-032]`).
    let ranges = &race_def.appearance_ranges;
    let r = ranges.for_gender(appearance.gender);
    for (field, value, range) in [
        ("gender", appearance.gender, ranges.gender()),
        ("skin", appearance.skin, r.skin),
        ("face", appearance.face, r.face),
        ("hair_style", appearance.hair_style, r.hair_style),
        ("hair_color", appearance.hair_color, r.hair_color),
        (
            "facial_feature",
            appearance.facial_feature,
            r.facial_feature,
        ),
    ] {
        if value >= range.max(1) {
            return Err(CommandError::InvalidAppearance {
                field,
                value,
                range,
            });
        }
    }

    // Validated; from here on nothing fails.
    let now = ctx.state.tick;
    let name = stored;
    let level = gt.starting_level;
    let rarity = Rarity::Rare;
    let id = ctx.state.ids.hero();
    let equipment = gear::roll_random_gear(
        content,
        &mut ctx.state.rng,
        &mut ctx.state.ids,
        &GearFor {
            spec: spec_key,
            level,
            rarity,
            obtained: (RunId(0), now),
        },
    );
    let spec_def = content.get(spec_key);
    // Spec 07 §3.2 / §3.4 step 11 (issue #68): 2 at the starting level.
    let abilities =
        crate::progression::abilities::roll_start(content, &mut ctx.state.rng, &spec_def.id, level);
    let hero = Hero {
        id,
        name: name.clone(),
        race: race.clone(),
        class: class.clone(),
        spec: spec.clone(),
        faction: race_def.faction,
        level,
        xp: 0,
        rarity,
        traits: race_def.racial_trait.iter().cloned().collect(),
        gambit_overrides: None,
        talents: Vec::new(),
        pending_talent_tiers: content
            .tuning()
            .progression
            .talent_tiers
            .iter()
            .copied()
            .filter(|&t| t <= level)
            .collect(),
        abilities,
        equipment,
        inventory: Vec::new(),
        appearance,
        origin: Origin::Created,
        lifetime: HeroStats::default(),
    };

    // The slate: the common pool, filtered for this hero, no exclusive
    // group it already has (the racial's), by weight without replacement.
    let resource = spec_def.resource.unwrap_or(class_def.resource);
    let held: Vec<&str> = hero
        .traits
        .iter()
        .filter_map(|t| content.by_id(t))
        .map(|t| t.exclusive_group.as_str())
        .collect();
    let mut pool: Vec<(TraitKey, u32)> = content
        .table::<kind::Trait>()
        .iter()
        .filter(|(_, t)| {
            t.pool == TraitPool::Common
                && t.gen_weight > 0
                && trait_fits(t, spec_def.role, class, resource)
                && !held.contains(&t.exclusive_group.as_str())
        })
        .map(|(k, t)| (k, t.gen_weight))
        .collect();
    let slate_size = usize::from(gt.starter_trait_slate);
    let mut slate: Vec<TraitId> = Vec::with_capacity(slate_size);
    while slate.len() < slate_size {
        let weights: Vec<u32> = pool.iter().map(|p| p.1).collect();
        let Some(i) = ctx
            .state
            .rng
            .weighted(Stream::HeroGen, "starter_trait", &weights)
        else {
            break;
        };
        slate.push(content.get(pool.remove(i).0).id.clone());
    }

    let mut guild = Guild::new(default_guild_name(&name), race_def.faction, now);
    guild.roster.push(id);
    guild.heroes.insert(id, hero);
    ctx.state.guild = Some(guild);
    ctx.events.emit(
        now,
        EventKind::HeroCreated {
            hero: id,
            name,
            guild: ctx
                .state
                .guild
                .as_ref()
                .map(|g| g.name.clone())
                .unwrap_or_default(),
        },
    );
    if !slate.is_empty() {
        let options = slate
            .iter()
            .filter_map(|t| content.by_id(t))
            .map(|t| ChoiceOption {
                label: t.name.clone(),
                enabled: true,
                facts: OptionFacts {
                    weight: t.gen_weight,
                    ..OptionFacts::default()
                },
            })
            .collect();
        if let Some(g) = ctx.state.guild.as_mut() {
            g.offer = Some(HubOffer::StarterTrait {
                hero: id,
                traits: slate,
            });
        }
        policy::request(ctx, ChoiceKind::StarterTrait, options, None);
    }
    Ok(())
}

/// `StarterTrait` resolved: the hero gains the trait at `option`
/// (`TraitGained`) and the offer is cleared.
pub(crate) fn resolve_starter_trait(ctx: &mut Ctx<'_>, option: u8) {
    let Some(guild) = ctx.state.guild.as_mut() else {
        return;
    };
    let Some(HubOffer::StarterTrait { hero, traits }) = guild.offer.take() else {
        return;
    };
    let (Some(t), Some(h)) = (traits.get(usize::from(option)), guild.heroes.get_mut(&hero)) else {
        return;
    };
    h.traits.push(t.clone());
    ctx.events.emit(
        ctx.state.tick,
        EventKind::TraitGained {
            hero,
            r#trait: t.as_str().to_owned(),
        },
    );
}

/// The first character upper case, the rest lower case (spec 07 §3.2
/// "stored capitalized").
fn capitalize(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |first| {
        first
            .to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect()
    })
}
