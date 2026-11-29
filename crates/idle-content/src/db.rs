//! The frozen content database: spec 09 §5 stage 5 (`[CONTENT-021]`,
//! `[DOM-002]`).
//!
//! One dense [`Table`] per kind, indexed by [`Key`] in sorted id order. The
//! definitions keep their `Id<K>` reference fields; the loader has checked
//! that every one resolves, so [`ContentDb::key`] on an id taken from a
//! definition in this database always returns `Some`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::abilities::{AbilityDef, AuraDef};
use crate::classes::{ClassDef, SpecDef};
use crate::combat::GambitListDef;
use crate::error::ContentError;
use crate::file::PackManifest;
use crate::guild::{NamesDef, RaceDef, TraitDef};
use crate::id::{Id, Kind, kind};
use crate::key::{ClassKey, Key, SpecKey};
use crate::missions::MissionDef;
use crate::policy::PolicyDef;
use crate::progression::{ItemDef, LootTableDef, TalentDef};
use crate::refs::HasRefs;
use crate::run::{BoonDef, CreatureDef, DungeonDef, EventDef, ModifierDef, PackDef};
use crate::tuning::{
    AbilityTuning, CombatTuning, GearPresetsTuning, GuildTuning, LootTuning, ProgressionTuning,
    RunTuning, SaveTuning, StatConversionTuning, TagsTuning,
};

/// Invokes `$m!` with every item kind that has its own file `kind` and
/// table: `field: Marker => DefType;`. Specs (inline in classes) and tuning
/// tables are handled separately.
macro_rules! for_each_table_kind {
    ($m:ident) => {
        $m! {
            classes: Class => ClassDef;
            races: Race => RaceDef;
            abilities: Ability => AbilityDef;
            auras: Aura => AuraDef;
            gambits: GambitList => GambitListDef;
            traits: Trait => TraitDef;
            boons: Boon => BoonDef;
            modifiers: Modifier => ModifierDef;
            talents: Talent => TalentDef;
            policies: Policy => PolicyDef;
            names: Names => NamesDef;
            dungeons: Dungeon => DungeonDef;
            packs: Pack => PackDef;
            events: Event => EventDef;
            creatures: Creature => CreatureDef;
            loot: Loot => LootTableDef;
            items: Item => ItemDef;
            missions: Mission => MissionDef;
        }
    };
}
pub(crate) use for_each_table_kind;

/// A kind marker with a table in [`ContentDb`].
pub trait DefOf: Kind + Sized {
    type Def;
    fn table(tables: &Tables) -> &Table<Self>;
}

/// The definitions of one kind, in key (sorted id) order.
pub struct Table<K: DefOf> {
    defs: Vec<K::Def>,
    ids: Vec<String>,
    index: BTreeMap<String, u32>,
}

impl<K: DefOf> Table<K> {
    /// Builds a table from `(id, def)` pairs with distinct ids.
    pub(crate) fn from_sorted(entries: BTreeMap<String, K::Def>) -> Self {
        let mut defs = Vec::with_capacity(entries.len());
        let mut ids = Vec::with_capacity(entries.len());
        let mut index = BTreeMap::new();
        for (i, (id, def)) in (0u32..).zip(entries) {
            index.insert(id.clone(), i);
            ids.push(id);
            defs.push(def);
        }
        Self { defs, ids, index }
    }

    pub fn len(&self) -> usize {
        self.defs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.defs.is_empty()
    }

    /// The definition behind `key`. Keys come from this database, so this
    /// does not fail for them.
    pub fn get(&self, key: Key<K>) -> &K::Def {
        &self.defs[key.usize()]
    }

    /// The content id string of `key`.
    pub fn id_of(&self, key: Key<K>) -> &str {
        &self.ids[key.usize()]
    }

    pub fn key(&self, id: &Id<K>) -> Option<Key<K>> {
        self.key_str(id.as_str())
    }

    /// Resolves a full id string (`"ability:warrior.heroic_strike"`).
    pub fn key_str(&self, id: &str) -> Option<Key<K>> {
        self.index.get(id).map(|&i| Key::new(i))
    }

    /// Looks a definition up by id.
    pub fn by_id(&self, id: &Id<K>) -> Option<&K::Def> {
        self.key(id).map(|k| self.get(k))
    }

    pub fn contains(&self, id: &str) -> bool {
        self.index.contains_key(id)
    }

    /// Every `(key, def)` in key order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (Key<K>, &K::Def)> {
        self.defs
            .iter()
            .enumerate()
            .map(|(i, d)| (Key::new(i as u32), d))
    }

    /// Every content id in key order.
    pub fn ids(&self) -> impl ExactSizeIterator<Item = &str> {
        self.ids.iter().map(String::as_str)
    }
}

macro_rules! make_tables {
    ($($field:ident: $marker:ident => $def:ty;)*) => {
        /// Every table of a pack (or a partially loaded one, while
        /// validating).
        pub struct Tables {
            $(pub(crate) $field: Table<kind::$marker>,)*
            pub(crate) specs: Table<kind::Spec>,
            /// The class that holds each spec, by `SpecKey` index.
            pub(crate) spec_class: Vec<ClassKey>,
        }

        $(
            impl DefOf for kind::$marker {
                type Def = $def;
                fn table(tables: &Tables) -> &Table<Self> {
                    &tables.$field
                }
            }
        )*
    };
}
for_each_table_kind!(make_tables);

impl DefOf for kind::Spec {
    type Def = SpecDef;
    fn table(tables: &Tables) -> &Table<Self> {
        &tables.specs
    }
}

impl Tables {
    pub fn table<K: DefOf>(&self) -> &Table<K> {
        K::table(self)
    }

    pub fn get<K: DefOf>(&self, key: Key<K>) -> &K::Def {
        K::table(self).get(key)
    }

    pub fn key<K: DefOf>(&self, id: &Id<K>) -> Option<Key<K>> {
        K::table(self).key(id)
    }

    pub fn by_id<K: DefOf>(&self, id: &Id<K>) -> Option<&K::Def> {
        K::table(self).by_id(id)
    }

    /// The class a spec belongs to.
    pub fn spec_class(&self, spec: SpecKey) -> ClassKey {
        self.spec_class[spec.usize()]
    }
}

/// Every `tuning:*` table, one each (spec 09 §9).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tuning {
    pub combat: CombatTuning,
    pub progression: ProgressionTuning,
    pub guild: GuildTuning,
    pub run: RunTuning,
    pub stat_conversion: StatConversionTuning,
    pub loot: LootTuning,
    pub tags: TagsTuning,
    pub save: SaveTuning,
    pub gear_presets: GearPresetsTuning,
    pub abilities: AbilityTuning,
}

/// The tuning tables found while loading; any may be missing.
#[derive(Clone, Debug, Default)]
pub(crate) struct PartialTuning {
    pub(crate) combat: Option<CombatTuning>,
    pub(crate) progression: Option<ProgressionTuning>,
    pub(crate) guild: Option<GuildTuning>,
    pub(crate) run: Option<RunTuning>,
    pub(crate) stat_conversion: Option<StatConversionTuning>,
    pub(crate) loot: Option<LootTuning>,
    pub(crate) tags: Option<TagsTuning>,
    pub(crate) save: Option<SaveTuning>,
    pub(crate) gear_presets: Option<GearPresetsTuning>,
    pub(crate) abilities: Option<AbilityTuning>,
}

impl PartialTuning {
    pub(crate) fn complete(self) -> Option<Tuning> {
        Some(Tuning {
            combat: self.combat?,
            progression: self.progression?,
            guild: self.guild?,
            run: self.run?,
            stat_conversion: self.stat_conversion?,
            loot: self.loot?,
            tags: self.tags?,
            save: self.save?,
            gear_presets: self.gear_presets?,
            abilities: self.abilities?,
        })
    }
}

/// blake3 over the canonical JSON of every definition (spec 09 §5 stage 5).
/// Saves and replays record it (spec 09 §8).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentHash(pub [u8; 32]);

impl ContentHash {
    /// Lowercase hex, 64 characters.
    pub fn to_hex(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ContentHash({self})")
    }
}

/// A loaded, validated content pack (or stack of packs). Immutable; share
/// it with `Arc<ContentDb>` (`[CONTENT-021]`).
pub struct ContentDb {
    pub(crate) tables: Tables,
    pub(crate) tuning: Tuning,
    pub(crate) packs: Vec<PackManifest>,
    pub(crate) hash: ContentHash,
    pub(crate) warnings: Vec<ContentError>,
}

impl ContentDb {
    pub fn tables(&self) -> &Tables {
        &self.tables
    }

    pub fn table<K: DefOf>(&self) -> &Table<K> {
        K::table(&self.tables)
    }

    pub fn get<K: DefOf>(&self, key: Key<K>) -> &K::Def {
        self.tables.get(key)
    }

    pub fn key<K: DefOf>(&self, id: &Id<K>) -> Option<Key<K>> {
        self.tables.key(id)
    }

    pub fn by_id<K: DefOf>(&self, id: &Id<K>) -> Option<&K::Def> {
        self.tables.by_id(id)
    }

    pub fn spec_class(&self, spec: SpecKey) -> ClassKey {
        self.tables.spec_class(spec)
    }

    pub fn tuning(&self) -> &Tuning {
        &self.tuning
    }

    /// The manifests of the loaded packs, base first.
    pub fn packs(&self) -> &[PackManifest] {
        &self.packs
    }

    pub fn content_hash(&self) -> ContentHash {
        self.hash
    }

    /// Warnings found while loading (`[CONTENT-023]`); `--strict` callers
    /// treat a non-empty list as failure.
    pub fn warnings(&self) -> &[ContentError] {
        &self.warnings
    }

    /// For each id of kind `K` that something refers to, the ids of the definitions
    /// referring to it (spec 09 §7's `content stats`). A spec's references count as its
    /// class's.
    pub fn referrers<K: Kind>(&self) -> BTreeMap<String, BTreeSet<String>> {
        let t = &self.tables;
        let mut referrers: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        macro_rules! collect {
            ($($field:ident: $marker:ident => $def:ty;)*) => {
                $( for (key, def) in t.$field.iter() {
                    for r in def.collect_refs().list {
                        if r.kind == K::PREFIX {
                            referrers
                                .entry(r.id)
                                .or_default()
                                .insert(t.$field.id_of(key).to_owned());
                        }
                    }
                } )*
            };
        }
        for_each_table_kind!(collect);
        referrers
    }
}

impl fmt::Debug for ContentDb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ContentDb")
            .field("packs", &self.packs)
            .field("hash", &self.hash)
            .field("warnings", &self.warnings.len())
            .finish_non_exhaustive()
    }
}
