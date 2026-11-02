//! `ability` and `aura`: a definition's resolved numbers against a synthetic
//! unit, so content authors can check them without a full run. Implements
//! spec 01 §4.6 and spec 05 `[ABIL-051]`.
//!
//! The units wear nothing and hold no auras: a class's base row at a level, or
//! a creature's authored stats. The numbers come from the fight's own formulas
//! (`idle_sim::harness::hit_range`).

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use idle_content::abilities::Effect;
use idle_content::common::BaseStats;
use idle_content::id::{AbilityId, AuraId, ClassId, CreatureId, kind};
use idle_content::{ContentDb, Modifier};
use idle_sim::harness::hit_range;
use idle_sim::stats::{self, StatAdds, StatBlock};

use crate::run::load_content;

#[derive(Default)]
struct Flags {
    id: Option<String>,
    vs: Option<String>,
    class: Option<String>,
    level: Option<u8>,
    explain: bool,
    content: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<Flags> {
    let mut flags = Flags::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().with_context(|| format!("`{arg}` needs a value"));
        match arg.as_str() {
            "--vs" => flags.vs = Some(value()?.clone()),
            "--class" => flags.class = Some(value()?.clone()),
            "--level" => flags.level = Some(value()?.parse().context("--level")?),
            "--content" => flags.content = Some(PathBuf::from(value()?)),
            "--explain" => flags.explain = true,
            other if other.starts_with("--") => bail!("unknown flag `{other}`"),
            other if flags.id.is_none() => flags.id = Some(other.to_owned()),
            other => bail!("unexpected argument `{other}`"),
        }
    }
    Ok(flags)
}

fn load(flags: &Flags) -> Result<std::sync::Arc<ContentDb>> {
    let dir = flags
        .content
        .clone()
        .unwrap_or_else(|| "content/base".into());
    load_content(&dir)
}

/// A synthetic unit: its label, stats, and level.
struct Synthetic {
    label: String,
    stats: StatBlock,
    level: u8,
}

fn compose(db: &ContentDb, base: &BaseStats, modifiers: &[Modifier]) -> StatBlock {
    stats::compose(base, &StatAdds::default(), modifiers, &db.tuning().combat)
}

fn class_unit(db: &ContentDb, id: &str, level: Option<u8>) -> Result<Synthetic> {
    let class = ClassId::new(id)
        .ok()
        .and_then(|c| db.by_id(&c))
        .with_context(|| format!("no class `{id}`"))?;
    let lowest = class.base_stats.iter().map(|r| r.level).min().unwrap_or(1);
    let level = level.unwrap_or(lowest);
    Ok(Synthetic {
        label: id.to_owned(),
        stats: compose(db, &stats::class_base(class, level), &[]),
        level,
    })
}

fn creature_unit(db: &ContentDb, id: &str) -> Result<Synthetic> {
    let def = CreatureId::new(id)
        .ok()
        .and_then(|c| db.by_id(&c))
        .with_context(|| format!("no creature `{id}`"))?;
    let level = def.level[0];
    Ok(Synthetic {
        label: id.to_owned(),
        stats: compose(db, &stats::creature_base(def, level), &[]),
        level,
    })
}

fn describe(unit: &Synthetic) -> String {
    let s = &unit.stats;
    format!(
        "{} level {}: health {}, attack power {}, spell power {}, armor {}, crit {} bp",
        unit.label, unit.level, s.health, s.attack_power, s.spell_power, s.armor, s.crit_bp
    )
}

/// One effect as a line: numbers for `Damage` and `Heal`, the data otherwise.
fn effect_line(db: &ContentDb, effect: &Effect, source: &Synthetic, target: &Synthetic) -> String {
    let name = match effect {
        Effect::Damage { school, kind, .. } => {
            format!("damage ({school:?}, {kind:?})")
        }
        _ => "heal".to_owned(),
    };
    match hit_range(db, effect, &source.stats, source.level, &target.stats) {
        Some(r) => format!(
            "{name}: {}..{} (mid {}), crit {}..{} at {} bp",
            r.low, r.high, r.mid, r.crit_low, r.crit_high, r.crit_chance_bp
        ),
        None => serde_json::to_string(effect).unwrap_or_else(|e| e.to_string()),
    }
}

/// `ability ID --vs CREATURE [--class ID] [--level N] [--content DIR]`.
pub(crate) fn ability(args: &[String]) -> Result<()> {
    let flags = parse(args).context("ability")?;
    let (Some(id), Some(vs)) = (&flags.id, &flags.vs) else {
        bail!("ability: expected `ID --vs CREATURE [--class ID] [--level N] [--content DIR]`");
    };
    let db = load(&flags)?;
    let def = AbilityId::new(id)
        .ok()
        .and_then(|a| db.by_id(&a))
        .with_context(|| format!("no ability `{id}`"))?;
    let target = creature_unit(&db, vs)?;
    let named = id
        .strip_prefix("ability:")
        .and_then(|rest| rest.split('.').next())
        .unwrap_or_default();
    let caster = match &flags.class {
        Some(class) => class_unit(&db, class, flags.level.or(Some(target.level)))?,
        None if named == "creature" => creature_unit(&db, vs)?,
        None if db
            .table::<kind::Class>()
            .contains(&format!("class:{named}")) =>
        {
            class_unit(
                &db,
                &format!("class:{named}"),
                flags.level.or(Some(target.level)),
            )?
        }
        None => bail!("ability: `{id}` names no class; give --class ID"),
    };
    println!(
        "{id} \"{}\": {:?}, cost {}, cast {} ticks, cooldown {} ticks",
        def.name,
        def.school,
        serde_json::to_string(&def.cost)?,
        def.cast_ticks,
        def.cooldown_ticks
    );
    println!("caster {}", describe(&caster));
    println!("target {}", describe(&target));
    for effect in &def.effects {
        println!("{}", effect_line(&db, effect, &caster, &target));
    }
    Ok(())
}

/// `aura ID --explain [--class ID] [--level N] [--content DIR]`.
pub(crate) fn aura(args: &[String]) -> Result<()> {
    let flags = parse(args).context("aura")?;
    let (Some(id), true) = (&flags.id, flags.explain) else {
        bail!("aura: expected `ID --explain [--class ID] [--level N] [--content DIR]`");
    };
    let db = load(&flags)?;
    let def = AuraId::new(id)
        .ok()
        .and_then(|a| db.by_id(&a))
        .with_context(|| format!("no aura `{id}`"))?;
    let class = match &flags.class {
        Some(class) => class.clone(),
        None => db
            .table::<kind::Class>()
            .ids()
            .next()
            .context("no classes in the pack")?
            .to_owned(),
    };
    let unit = class_unit(&db, &class, flags.level)?;
    let class_def = ClassId::new(&class).ok().and_then(|c| db.by_id(&c));
    let base = class_def
        .map(|c| stats::class_base(c, unit.level))
        .unwrap_or_default();
    let held = compose(&db, &base, &def.modifiers);
    let duration = def
        .duration_ticks
        .map_or("until its scope ends".to_owned(), |t| format!("{t} ticks"));
    println!(
        "{id} \"{}\": {:?}, {:?} scope, {duration}, up to {} stacks ({:?})",
        def.name, def.kind, def.scope, def.max_stacks, def.stack_rule
    );
    println!("unit {}", describe(&unit));
    let rows = [
        (
            "health",
            i64::from(unit.stats.health),
            i64::from(held.health),
        ),
        (
            "resource max",
            i64::from(unit.stats.resource_max),
            i64::from(held.resource_max),
        ),
        (
            "attack power",
            i64::from(unit.stats.attack_power),
            i64::from(held.attack_power),
        ),
        (
            "spell power",
            i64::from(unit.stats.spell_power),
            i64::from(held.spell_power),
        ),
        ("armor", i64::from(unit.stats.armor), i64::from(held.armor)),
        (
            "haste bp",
            i64::from(unit.stats.haste_bp),
            i64::from(held.haste_bp),
        ),
        (
            "crit bp",
            i64::from(unit.stats.crit_bp),
            i64::from(held.crit_bp),
        ),
        (
            "speed bp",
            i64::from(unit.stats.speed_bp),
            i64::from(held.speed_bp),
        ),
    ];
    for (name, without, with) in rows {
        if without != with {
            println!("holding one stack: {name} {without} -> {with}");
        }
    }
    for modifier in &def.modifiers {
        println!("modifier {}", serde_json::to_string(modifier)?);
    }
    if let Some(periodic) = &def.periodic {
        println!("every {} ticks, on itself:", periodic.every_ticks);
        for effect in &periodic.effects {
            println!("{}", effect_line(&db, effect, &unit, &unit));
        }
    }
    for trigger in &def.triggers {
        println!("trigger {}", serde_json::to_string(trigger)?);
    }
    Ok(())
}
