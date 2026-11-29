//! Learned abilities: spec 05 §5.3, spec 08 §3.2 step 4 (issue #68). Tags:
//! ABIL-063, PROG-071, GUILD-013.
//!
//! A hero knows `start_count` abilities plus one per `learn_levels` entry it
//! has reached, at most `ability_max`. The first is drawn from its spec's
//! `core` (role safety, issue #68 D3 (a)), every later one uniformly from the
//! spec's pool less what it knows, in pool order. Each slot draws the ability
//! and then its quality by `quality_weights_bp`, on the `ability` stream
//! only, so generation's `hero_gen` draws are untouched.
//!
//! [`roll_start`] makes a new hero's list (spec 07 §3.4 step 11), [`refill`]
//! tops up a loaded hero (spec 11 §3.6), and [`learn_at`] is the level-up
//! step (`[PROG-071]`). [`apply_book`] is the `ApplyBook` command
//! (`[PROG-073]`).

use idle_content::ContentDb;
use idle_content::classes::SpecDef;
use idle_content::common::Rarity;
use idle_content::id::{AbilityId, SpecId};
use idle_content::tuning::AbilityTuning;

use crate::Ctx;
use crate::commands::CommandError;
use crate::events::EventKind;
use crate::rng::{Rng, Stream};
use crate::state::{Hero, HeroId, ItemInstanceId, LearnedAbility};

/// How many abilities a hero at `level` knows (`[ABIL-063]`):
/// `start_count` plus each `learn_levels` entry at or below `level`, capped
/// at `ability_max`.
pub(crate) fn count_at(t: &AbilityTuning, level: u8) -> usize {
    let reached = t.learn_levels.iter().filter(|&&l| l <= level).count();
    (usize::from(t.start_count) + reached).min(usize::from(t.ability_max))
}

/// A new hero's list for `spec` at `level` (spec 07 §3.4 step 11). Empty
/// when content lacks the spec.
pub(crate) fn roll_start(
    content: &ContentDb,
    rng: &mut Rng,
    spec: &SpecId,
    level: u8,
) -> Vec<LearnedAbility> {
    let mut known = Vec::new();
    if let Some(def) = content.by_id(spec) {
        fill(content, rng, def, level, &mut known);
    }
    known
}

/// Learns what `hero` is missing for its level, silently (spec 11 §3.6
/// refill): a format-14 hero, or one whose ability content dropped. A hero
/// that knows more than its level gives keeps them.
pub(crate) fn refill(content: &ContentDb, rng: &mut Rng, hero: &mut Hero) {
    if let Some(def) = content.by_id(&hero.spec) {
        fill(content, rng, def, hero.level, &mut hero.abilities);
    }
}

fn fill(
    content: &ContentDb,
    rng: &mut Rng,
    def: &SpecDef,
    level: u8,
    known: &mut Vec<LearnedAbility>,
) {
    let want = count_at(&content.tuning().abilities, level);
    while known.len() < want {
        let Some(learned) = draw(content, rng, def, known) else {
            break;
        };
        known.push(learned);
    }
}

/// The level-up step (spec 08 §3.2 step 4, `[PROG-071]`): at a
/// `learn_levels` level, a hero below `ability_max` learns one. Returns what
/// it learned, for `AbilityLearned`.
pub(crate) fn learn_at(
    content: &ContentDb,
    rng: &mut Rng,
    hero: &mut Hero,
    level: u8,
) -> Option<LearnedAbility> {
    let t = &content.tuning().abilities;
    if !t.learn_levels.contains(&level) || hero.abilities.len() >= usize::from(t.ability_max) {
        return None;
    }
    let def = content.by_id(&hero.spec)?;
    let learned = draw(content, rng, def, &hero.abilities)?;
    hero.abilities.push(learned.clone());
    Some(learned)
}

/// One slot (`[ABIL-063]`): the ability (from `core` when nothing is known
/// yet, else from the pool less what is known, in content order), then its
/// quality. `None` when nothing is left to learn.
fn draw(
    content: &ContentDb,
    rng: &mut Rng,
    def: &SpecDef,
    known: &[LearnedAbility],
) -> Option<LearnedAbility> {
    let from = if known.is_empty() && !def.core.is_empty() {
        &def.core
    } else {
        &def.kit
    };
    let left: Vec<_> = from
        .iter()
        .filter(|a| !known.iter().any(|k| &k.ability == *a))
        .collect();
    if left.is_empty() {
        return None;
    }
    let i = rng.range(Stream::Ability, "ability", 0..=left.len() - 1);
    let w = &content.tuning().abilities.quality_weights_bp;
    let quality = rng
        .weighted(
            Stream::Ability,
            "ability_quality",
            &Rarity::ALL.map(|r| *w.get(r)),
        )
        .map_or(Rarity::Common, |q| Rarity::ALL[q]);
    Some(LearnedAbility {
        ability: left[i].clone(),
        quality,
    })
}

/// `Command::ApplyBook` (spec 08 §3.8, `[PROG-073]`): `hero` is on the
/// roster (busy on a mission is fine), `ability` is in its learned list
/// below Epic, and `item` is an unquarantined instance in `Guild.bank` whose
/// def has `ability_book`. Takes one from the stack (the instance goes at
/// 0), raises the quality by `ability_book` steps capped at Epic, and emits
/// `AbilityUpgraded`. Every check runs before any change (`[SIM-003]`).
pub(crate) fn apply_book(
    ctx: &mut Ctx<'_>,
    hero: HeroId,
    ability: &AbilityId,
    item: ItemInstanceId,
) -> Result<(), CommandError> {
    let content = ctx.content;
    let guild = ctx
        .state
        .guild
        .as_mut()
        .filter(|g| g.roster.contains(&hero))
        .ok_or(CommandError::NotInRoster(hero))?;
    if content.by_id(ability).is_none() {
        return Err(CommandError::UnknownContent(ability.as_str().to_owned()));
    }
    let at = guild
        .bank
        .items
        .iter()
        .position(|i| i.id == item && !i.quarantined)
        .ok_or(CommandError::NotABankBook(item))?;
    let steps = content
        .by_id(&guild.bank.items[at].def)
        .and_then(|d| d.ability_book)
        .ok_or(CommandError::NotABankBook(item))?;
    let h = guild
        .heroes
        .get_mut(&hero)
        .ok_or(CommandError::NotInRoster(hero))?;
    let learned = h
        .abilities
        .iter_mut()
        .find(|a| &a.ability == ability)
        .ok_or_else(|| CommandError::AbilityNotLearned {
            hero,
            ability: ability.as_str().to_owned(),
        })?;
    if learned.quality == Rarity::Epic {
        return Err(CommandError::AbilityAtMaxQuality {
            hero,
            ability: ability.as_str().to_owned(),
        });
    }
    let now_at = Rarity::ALL
        .iter()
        .position(|&r| r == learned.quality)
        .unwrap_or(0)
        .saturating_add(usize::from(steps))
        .min(Rarity::ALL.len() - 1);
    learned.quality = Rarity::ALL[now_at];
    let quality = learned.quality;
    let stack = &mut guild.bank.items[at];
    stack.count = stack.count.saturating_sub(1);
    if stack.count == 0 {
        guild.bank.items.remove(at);
    }
    ctx.events.emit(
        ctx.state.tick,
        EventKind::AbilityUpgraded {
            hero,
            ability: ability.as_str().to_owned(),
            quality,
        },
    );
    Ok(())
}

/// Test heroes that know their spec's whole pool at Common, so a scenario
/// test plays as it did before issue #68 (every kit ability usable, factor
/// 10000); a load has nothing to refill.
#[cfg(test)]
pub(crate) fn whole_pool(content: &ContentDb, hero: &mut Hero) {
    if let Some(def) = content.by_id(&hero.spec) {
        hero.abilities = def
            .kit
            .iter()
            .map(|a| LearnedAbility {
                ability: a.clone(),
                quality: Rarity::Common,
            })
            .collect();
    }
}
