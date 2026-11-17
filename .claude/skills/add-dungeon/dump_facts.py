#!/usr/bin/env python3
"""Facts about one dungeon from the pinned vmangos dump, for /add-dungeon.

    python3 -I dump_facts.py --dump data/vmangos/mysql-dump/mangos.sql --map 33 \
        [--name "Shadowfang"] [--loot 4275,3914]

Prints Markdown: the map's spawned creatures (entry, name, levels, rank, spawn count,
loot id), the areatrigger_teleport rows into the map (the entrance) and those whose name
matches --name (the exit is usually one), and, for each --loot entry, its loot table with
item names, quality and required level (reference tables followed one level).

Reads only; patch-filtered as the exporter is (patch 10, tools/vmangos-export/src/source.rs):
the highest `patch` <= 10 per template, spawns and loot rows whose patch range holds 10.
"""

import argparse
import re
import sys
from collections import defaultdict

TARGET_PATCH = 10
TABLES = {
    "creature",
    "creature_template",
    "creature_loot_template",
    "reference_loot_template",
    "item_template",
    "areatrigger_teleport",
}
QUALITY = ["Poor", "Common", "Uncommon", "Rare", "Epic", "Legendary"]
RANK = {0: "normal", 1: "elite", 2: "rare elite", 3: "boss", 4: "rare"}


def tuples(values):
    """Split `(..),(..)` of a MySQL extended insert into rows of Python values."""
    rows, row, i, n = [], None, 0, len(values)
    while i < n:
        c = values[i]
        if c == "(":
            row, field, i = [], [], i + 1
            while True:
                c = values[i]
                if c == "'":
                    i += 1
                    s = []
                    while values[i] != "'":
                        if values[i] == "\\":
                            i += 1
                        s.append(values[i])
                        i += 1
                    field = "".join(s)
                    i += 1
                elif c in ",)":
                    if isinstance(field, list):
                        tok = "".join(field).strip()
                        # Exponents such as -1e17 (spell_template) are floats too.
                        field = None if tok == "NULL" else (float(tok) if any(ch in tok for ch in ".eE") else int(tok)) if tok else ""
                    row.append(field)
                    field = []
                    i += 1
                    if c == ")":
                        rows.append(row)
                        break
                else:
                    field.append(c)
                    i += 1
        else:
            i += 1
    return rows


def read(path):
    cols, data, current = {}, defaultdict(list), None
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            m = re.match(r"CREATE TABLE `(\w+)` \(", line)
            if m:
                current = m.group(1) if m.group(1) in TABLES else None
                if current:
                    cols[current] = []
                continue
            if current and line.startswith("  `"):
                cols[current].append(line.split("`")[1])
                continue
            if current and line.startswith(")"):
                current = None
                continue
            m = re.match(r"INSERT INTO `(\w+)` VALUES ", line)
            if m and m.group(1) in TABLES:
                t = m.group(1)
                for r in tuples(line[m.end():]):
                    data[t].append(dict(zip(cols[t], r)))
    return data


def in_patch(row):
    lo, hi = row.get("patch_min", 0), row.get("patch_max", 10)
    return lo <= TARGET_PATCH <= hi


def highest_patch(rows, key):
    best = {}
    for r in rows:
        if r["patch"] <= TARGET_PATCH and (r[key] not in best or r["patch"] > best[r[key]]["patch"]):
            best[r[key]] = r
    return best


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--dump", required=True)
    ap.add_argument("--map", type=int, required=True)
    ap.add_argument("--name", default="")
    ap.add_argument("--loot", default="")
    a = ap.parse_args()
    d = read(a.dump)
    tmpl = highest_patch(d["creature_template"], "entry")
    items = highest_patch(d["item_template"], "entry")

    spawns = defaultdict(int)
    for r in d["creature"]:
        if r["map"] == a.map and in_patch(r):
            for k in ("id", "id2", "id3", "id4", "id5"):
                if r.get(k):
                    spawns[r[k]] += 1
    print(f"## Map {a.map}: spawned creatures ({len(spawns)} entries)\n")
    print("| entry | name | levels | rank | spawns | loot_id |\n|---|---|---|---|---|---|")
    order = sorted(spawns, key=lambda e: (-(tmpl.get(e, {}).get("level_max") or 0), e))
    for e in order:
        t = tmpl.get(e, {})
        print(f"| {e} | {t.get('name', '?')} | {t.get('level_min')}-{t.get('level_max')} | "
              f"{RANK.get(t.get('rank'), t.get('rank'))} | {spawns[e]} | {t.get('loot_id')} |")

    print("\n## areatrigger_teleport\n")
    print("| id | name | target_map | target x, y, z |\n|---|---|---|---|")
    seen = set()
    for r in highest_patch(d["areatrigger_teleport"], "id").values():
        if r["target_map"] == a.map or (a.name and a.name.lower() in r["name"].lower()):
            if r["id"] in seen:
                continue
            seen.add(r["id"])
            print(f"| {r['id']} | {r['name']} | {r['target_map']} | "
                  f"{r['target_position_x']}, {r['target_position_y']}, {r['target_position_z']} |")

    refs = defaultdict(list)
    for r in d["reference_loot_template"]:
        if in_patch(r):
            refs[r["entry"]].append(r)
    loot = defaultdict(list)
    for r in d["creature_loot_template"]:
        if in_patch(r):
            loot[r["entry"]].append(r)

    def item_line(r, indent):
        it = items.get(r["item"], {})
        q = it.get("quality")
        q = QUALITY[q] if isinstance(q, int) and q < len(QUALITY) else q
        return (f"{indent}- {r['item']} {it.get('name', '?')} ({q}, req {it.get('required_level')}, "
                f"ilvl {it.get('item_level')}) chance {r['ChanceOrQuestChance']} group {r['groupid']}")

    for e in [int(x) for x in a.loot.split(",") if x.strip()]:
        t = tmpl.get(e, {})
        lid = t.get("loot_id") or e
        print(f"\n## Loot of {e} {t.get('name', '?')} (loot_id {lid})\n")
        for r in loot.get(lid, []):
            if r["mincountOrRef"] < 0:
                ref = -r["mincountOrRef"]
                print(f"- reference {ref} (chance {r['ChanceOrQuestChance']}):")
                for rr in refs.get(ref, []):
                    if rr["mincountOrRef"] >= 0:
                        print(item_line(rr, "  "))
            elif r["ChanceOrQuestChance"] >= 0:
                print(item_line(r, ""))


if __name__ == "__main__":
    sys.exit(main())
