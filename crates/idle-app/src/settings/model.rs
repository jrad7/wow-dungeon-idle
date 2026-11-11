//! The policy editor's data, with no Bevy (spec 10 §3.7, `[PRES-052]`, spec 03 §6).
//!
//! The editor works on `Policy` as serde data: it reads the player's rules for a choice kind, or
//! content's defaults when the player has none, makes one edit, and hands back the whole `Policy` for
//! `SetPolicy`. It never decides what a rule means. What a rule says on screen comes from the display
//! table below, [`rule_label`], built from each predicate field and preference by an exhaustive match,
//! so a field content adds cannot go unlabelled.
//!
//! Which preferences a kind is offered is content's own check, `Preference::fits`, the one `SetPolicy`
//! applies, so the editor offers nothing the sim would refuse.

use idle_content::ContentDb;
use idle_content::common::{ChoiceKind, Rarity, Role};
use idle_content::id::kind;
use idle_content::policy::{PolicyRule, Predicate, Preference};
use idle_content::run::{BoonCategory, Risk};
use idle_sim::state::{KindPolicy, Policy};

use crate::ui::theme;

/// The kinds the editor lists, in its order.
pub const KINDS: [ChoiceKind; 8] = [
    ChoiceKind::BoonPick,
    ChoiceKind::EventDecision,
    ChoiceKind::Vendor,
    ChoiceKind::TalentPick,
    ChoiceKind::LootRoll,
    ChoiceKind::Invite,
    ChoiceKind::OfflineRecruit,
    ChoiceKind::StarterTrait,
];

const CATEGORIES: [BoonCategory; 5] = [
    BoonCategory::Offense,
    BoonCategory::Defense,
    BoonCategory::Healing,
    BoonCategory::Utility,
    BoonCategory::Cursed,
];

pub fn kind_label(kind: ChoiceKind) -> &'static str {
    match kind {
        ChoiceKind::BoonPick => "Boons",
        ChoiceKind::EventDecision => "Events",
        ChoiceKind::Vendor => "Vendors",
        ChoiceKind::StarterTrait => "Starter trait",
        ChoiceKind::Invite => "Invites",
        ChoiceKind::OfflineRecruit => "Queued recruits",
        ChoiceKind::TalentPick => "Talents",
        ChoiceKind::LootRoll => "Boss loot",
    }
}

fn category_label(category: BoonCategory) -> &'static str {
    match category {
        BoonCategory::Offense => "offense",
        BoonCategory::Defense => "defense",
        BoonCategory::Healing => "healing",
        BoonCategory::Utility => "utility",
        BoonCategory::Cursed => "cursed",
    }
}

fn role_label(role: Role) -> &'static str {
    match role {
        Role::Tank => "tank",
        Role::Healer => "healer",
        Role::Dps => "damage dealer",
    }
}

fn risk_label(risk: Risk) -> &'static str {
    match risk {
        Risk::None => "none",
        Risk::Low => "low",
        Risk::Medium => "medium",
        Risk::High => "high",
    }
}

fn rarity_label(rarity: Rarity) -> &'static str {
    theme::rarity_label(rarity)
}

/// A bp share as a percentage: 6000 is "60%", 5050 "50.5%".
pub fn percent(bp: u32) -> String {
    let (whole, rest) = (bp / 100, bp % 100);
    match rest {
        0 => format!("{whole}%"),
        r if r % 10 == 0 => format!("{whole}.{}%", r / 10),
        r => format!("{whole}.{r:02}%"),
    }
}

/// What a preference does, in words.
pub fn preference_label(prefer: &Preference) -> String {
    match prefer {
        Preference::Avoid => "avoid those options".to_owned(),
        Preference::HighestWeight => "take the highest weighted".to_owned(),
        Preference::FirstOption => "take the first option".to_owned(),
        Preference::Decline => "decline".to_owned(),
        Preference::AcceptBest => "accept the best candidate".to_owned(),
        Preference::QueueBest => "queue the best candidate".to_owned(),
        Preference::Category(category) => format!("prefer {} boons", category_label(*category)),
        Preference::OptionTag(tag) => format!("prefer options tagged {tag}"),
    }
}

/// One phrase per field a predicate sets, in the struct's order.
pub fn predicate_phrases(predicate: &Predicate) -> Vec<String> {
    // Destructured whole: a field added to `Predicate` is a compile error here until it has words.
    let Predicate {
        option_has_tag,
        party_lacks_role,
        party_avg_hp_below_bp,
        option_risk_at_least,
        option_requires_gold_above_bp_of_balance,
        roster_full,
        candidate_rarity_at_least,
        candidate_role_needed,
        offline,
    } = predicate;
    let mut out = Vec::new();
    if let Some(tag) = option_has_tag {
        out.push(format!("the option is tagged {tag}"));
    }
    if let Some(role) = party_lacks_role {
        out.push(format!("the party has no {}", role_label(*role)));
    }
    if let Some(bp) = party_avg_hp_below_bp {
        out.push(format!(
            "the party's health averages under {}",
            percent(*bp)
        ));
    }
    if let Some(risk) = option_risk_at_least {
        out.push(format!(
            "the option's risk is {} or more",
            risk_label(*risk)
        ));
    }
    if let Some(bp) = option_requires_gold_above_bp_of_balance {
        out.push(format!(
            "the option costs over {} of the gold",
            percent(*bp)
        ));
    }
    if let Some(full) = roster_full {
        out.push(
            if *full {
                "the roster is full"
            } else {
                "the roster has room"
            }
            .to_owned(),
        );
    }
    if let Some(rarity) = candidate_rarity_at_least {
        out.push(format!(
            "the candidate is {} or better",
            rarity_label(*rarity)
        ));
    }
    if let Some(needed) = candidate_role_needed {
        out.push(
            if *needed {
                "the guild needs the candidate's role"
            } else {
                "the guild has enough of the candidate's role"
            }
            .to_owned(),
        );
    }
    if let Some(away) = offline {
        out.push(
            if *away {
                "playing offline"
            } else {
                "playing online"
            }
            .to_owned(),
        );
    }
    out
}

/// How many fields a predicate sets, read from its serde form so that it does not lean on the
/// display table it checks.
#[cfg(test)]
fn fields_set(predicate: &Predicate) -> usize {
    match serde_json::to_value(predicate) {
        Ok(serde_json::Value::Object(map)) => map.len(),
        _ => 0,
    }
}

/// A rule, in words: "When A and B, unless C: prefer D".
pub fn rule_label(rule: &PolicyRule) -> String {
    let when = rule
        .when
        .as_ref()
        .map(predicate_phrases)
        .unwrap_or_default();
    let unless = rule
        .unless
        .as_ref()
        .map(predicate_phrases)
        .unwrap_or_default();
    let prefer = preference_label(&rule.prefer);
    let head = match (when.is_empty(), unless.is_empty()) {
        (true, true) => "Always".to_owned(),
        (false, true) => format!("When {}", when.join(" and ")),
        (true, false) => format!("Unless {}", unless.join(" and ")),
        (false, false) => format!(
            "When {}, unless {}",
            when.join(" and "),
            unless.join(" and ")
        ),
    };
    format!("{head}: {prefer}")
}

/// Content's default rules for a kind (`policy_defaults.json`).
pub fn defaults(db: &ContentDb, kind: ChoiceKind) -> Vec<PolicyRule> {
    db.table::<kind::Policy>()
        .iter()
        .find(|(_, def)| def.choice == kind)
        .map(|(_, def)| def.rules.clone())
        .unwrap_or_default()
}

/// The rules auto-pick uses for a kind, and whether they are the player's own (spec 03 §6: a kind the
/// player's policy lists replaces content's default for it as a whole).
pub fn rules(db: &ContentDb, policy: &Policy, kind: ChoiceKind) -> (Vec<PolicyRule>, bool) {
    match policy.kinds.iter().find(|k| k.choice == kind) {
        Some(own) => (own.rules.clone(), true),
        None => (defaults(db, kind), false),
    }
}

/// One change to a kind's rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    /// A new last rule that always holds and takes the first option.
    Add,
    Remove(usize),
    Up(usize),
    Down(usize),
    Prefer(usize, Preference),
    /// Back to content's default: the kind leaves the player's policy.
    Reset,
}

/// The whole policy after `edit` to `kind`'s rules, or `None` when the edit changes nothing or would
/// leave the kind with no rule (`[SIM-041]`). Every other kind is kept as it was, in its place.
pub fn edited(db: &ContentDb, policy: &Policy, kind: ChoiceKind, edit: &Edit) -> Option<Policy> {
    let (mut list, own) = rules(db, policy, kind);
    match edit {
        Edit::Reset => {
            if !own {
                return None;
            }
            let mut out = policy.clone();
            out.kinds.retain(|k| k.choice != kind);
            return Some(out);
        }
        Edit::Add => list.push(PolicyRule {
            when: None,
            unless: None,
            prefer: Preference::FirstOption,
        }),
        Edit::Remove(at) => {
            if *at >= list.len() || list.len() == 1 {
                return None;
            }
            list.remove(*at);
        }
        Edit::Up(at) => {
            if *at == 0 || *at >= list.len() {
                return None;
            }
            list.swap(*at - 1, *at);
        }
        Edit::Down(at) => {
            if *at + 1 >= list.len() {
                return None;
            }
            list.swap(*at, *at + 1);
        }
        Edit::Prefer(at, prefer) => {
            let rule = list.get_mut(*at)?;
            if rule.prefer == *prefer {
                return None;
            }
            rule.prefer = prefer.clone();
        }
    }
    let mut out = policy.clone();
    match out.kinds.iter_mut().find(|k| k.choice == kind) {
        Some(entry) => entry.rules = list,
        None => out.kinds.push(KindPolicy {
            choice: kind,
            rules: list,
        }),
    }
    Some(out)
}

/// The preferences a kind's rule may take, in a fixed order: those content says fit the kind, a
/// category per boon category, and a tag per option tag the rules already name.
pub fn preference_choices(db: &ContentDb, policy: &Policy, kind: ChoiceKind) -> Vec<Preference> {
    let mut out: Vec<Preference> = [
        Preference::FirstOption,
        Preference::HighestWeight,
        Preference::Avoid,
        Preference::Decline,
        Preference::AcceptBest,
        Preference::QueueBest,
    ]
    .into_iter()
    .chain(CATEGORIES.into_iter().map(Preference::Category))
    .collect();
    let mut tags: Vec<String> = Vec::new();
    let mut seen = |rules: &[PolicyRule]| {
        for rule in rules {
            if let Preference::OptionTag(tag) = &rule.prefer {
                tags.push(tag.clone());
            }
            for side in [&rule.when, &rule.unless].into_iter().flatten() {
                tags.extend(side.option_has_tag.iter().cloned());
            }
        }
    };
    for k in KINDS {
        seen(&defaults(db, k));
        seen(&rules(db, policy, k).0);
    }
    tags.sort();
    tags.dedup();
    out.extend(tags.into_iter().map(Preference::OptionTag));
    out.retain(|p| p.fits(kind));
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn db() -> Arc<ContentDb> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        Arc::new(idle_content::load_dir(path).expect("the base pack"))
    }

    // [PRES-052] Every rule in `policy_defaults.json` has a label in the display table: each field
    // its predicates set has a phrase, and its preference has words.
    #[test]
    fn every_default_rule_has_a_label() {
        let db = db();
        let mut seen = 0;
        for (_, def) in db.table::<kind::Policy>().iter() {
            assert!(
                KINDS.contains(&def.choice),
                "{:?} is not in the editor",
                def.choice
            );
            for rule in &def.rules {
                for side in [&rule.when, &rule.unless].into_iter().flatten() {
                    assert_eq!(
                        predicate_phrases(side).len(),
                        fields_set(side),
                        "a field of {side:?} has no words"
                    );
                }
                let label = rule_label(rule);
                assert!(!label.is_empty());
                assert!(!label.contains("{"), "{label}");
                seen += 1;
            }
        }
        assert!(seen > 10, "only {seen} rules");
    }

    #[test]
    fn labels_read_as_sentences() {
        let rule: PolicyRule = serde_json::from_str(
            r#"{ "when": { "option_has_tag": "cursed" }, "unless": { "option_has_tag": "safe" }, "prefer": "avoid" }"#,
        )
        .expect("a rule");
        assert_eq!(
            rule_label(&rule),
            "When the option is tagged cursed, unless the option is tagged safe: avoid those options"
        );
        let rule: PolicyRule = serde_json::from_str(
            r#"{ "when": { "candidate_rarity_at_least": "rare", "candidate_role_needed": true }, "prefer": "accept_best" }"#,
        )
        .expect("a rule");
        assert_eq!(
            rule_label(&rule),
            "When the candidate is Rare or better and the guild needs the candidate's role: accept the best candidate"
        );
        let rule: PolicyRule =
            serde_json::from_str(r#"{ "prefer": { "category": "offense" } }"#).expect("a rule");
        assert_eq!(rule_label(&rule), "Always: prefer offense boons");
        assert_eq!(percent(6000), "60%");
        assert_eq!(percent(5050), "50.5%");
        assert_eq!(percent(5005), "50.05%");
    }

    // [PRES-052] [SIM-041] Edits work on the kind's effective list, keep the other kinds, and never
    // leave a kind empty; Reset hands the kind back to content.
    #[test]
    fn edits_round_trip_as_data() {
        let db = db();
        let start = Policy::default();
        let (defaults, own) = rules(&db, &start, ChoiceKind::Invite);
        assert!(!own);
        let moved = edited(&db, &start, ChoiceKind::Invite, &Edit::Down(0)).expect("a move");
        assert_eq!(moved.kinds.len(), 1);
        assert_eq!(moved.kinds[0].rules[0], defaults[1]);
        assert_eq!(moved.kinds[0].rules[1], defaults[0]);
        // Serde data in and out, as the save keeps it.
        let text = serde_json::to_string(&moved).expect("serialises");
        assert_eq!(serde_json::from_str::<Policy>(&text).expect("reads"), moved);

        let both = edited(&db, &moved, ChoiceKind::Vendor, &Edit::Add).expect("an add");
        assert_eq!(both.kinds[0], moved.kinds[0], "Invite kept in its place");
        assert_eq!(both.kinds[1].choice, ChoiceKind::Vendor);
        assert_eq!(both.kinds[1].rules.len(), 2);
        // Vendor's one default rule left alone cannot go.
        assert_eq!(
            edited(&db, &start, ChoiceKind::Vendor, &Edit::Remove(0)),
            None
        );
        assert_eq!(edited(&db, &start, ChoiceKind::Invite, &Edit::Up(0)), None);
        assert_eq!(edited(&db, &start, ChoiceKind::Invite, &Edit::Reset), None);
        let reset = edited(&db, &both, ChoiceKind::Invite, &Edit::Reset).expect("a reset");
        assert_eq!(reset.kinds.len(), 1);
        assert_eq!(reset.kinds[0].choice, ChoiceKind::Vendor);
    }

    // [SIM-040] The editor offers a kind only what content's check lets it pick by.
    #[test]
    fn choices_fit_their_kind() {
        let db = db();
        for kind in KINDS {
            let offered = preference_choices(&db, &Policy::default(), kind);
            assert!(offered.contains(&Preference::FirstOption));
            assert!(offered.iter().all(|p| p.fits(kind)), "{kind:?}");
            // Every default rule's own preference is on offer, so the editor can show it picked.
            for rule in defaults(&db, kind) {
                assert!(offered.contains(&rule.prefer), "{kind:?} {:?}", rule.prefer);
            }
        }
        let boons = preference_choices(&db, &Policy::default(), ChoiceKind::BoonPick);
        assert!(boons.contains(&Preference::Category(BoonCategory::Healing)));
        assert!(boons.contains(&Preference::OptionTag("safe".to_owned())));
        assert!(!boons.contains(&Preference::QueueBest));
    }
}
