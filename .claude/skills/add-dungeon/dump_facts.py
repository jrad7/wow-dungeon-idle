#!/usr/bin/env python3
"""Facts about one dungeon from the pinned vmangos dump, for /add-dungeon.

    python3 -I dump_facts.py --dump data/vmangos/mysql-dump/mangos.sql --map 33 \
        [--name "Shadowfang"] [--loot 4275,3914]
    python3 -I dump_facts.py --dump ... --dungeon scarlet_monastery_library

`--dungeon <slug>` takes the map and `spawn_bounds` of that row of
tools/vmangos-export/dungeons.json and keeps only the spawns its boxes hold, with the
exporter's rule, so a census of one part of a split map matches what the export takes.

Prints Markdown: the map's (or part's) spawned creatures (entry, name, levels, rank, spawn count,
loot id), the areatrigger_teleport rows into the map (the entrance) and those whose name
matches --name (the exit is usually one), and, for each --loot entry, its loot table with
item names, quality and required level (reference tables followed one level).

Reads only; patch-filtered as the exporter is (patch 10, tools/vmangos-export/src/source.rs):
the highest `patch` <= 10 per template, spawns and loot rows whose patch range holds 10.
"""

import argparse
import json
import re
import sys
from collections import defaultdict
from decimal import Decimal
from pathlib import Path

TARGET_PATCH = 10
# The exporter's rows: --dungeon reads a dungeon's map and spawn boxes from here.
DUNGEONS_JSON = Path(__file__).resolve().parents[3] / "tools" / "vmangos-export" / "dungeons.json"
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


def coordinate(value):
    """A dump position as an exact decimal. `repr` of the float the dump's text parsed to
    is that text again, so this compares as the exporter's micro-yard integers do."""
    return Decimal(repr(value)) if isinstance(value, float) else Decimal(value)


def read_boxes(spawn_bounds):
    """A `dungeons.json` row's `spawn_bounds` (one box or a list; each box `[x0, y0, x1,
    y1]` for every z or `[x0, y0, z0, x1, y1, z1]`) as (x0, y0, x1, y1, z-range-or-None)."""
    if not spawn_bounds:
        return None
    if not all(isinstance(b, list) for b in spawn_bounds):
        spawn_bounds = [spawn_bounds]
    boxes = []
    for b in spawn_bounds:
        if len(b) == 4:
            boxes.append((b[0], b[1], b[2], b[3], None))
        elif len(b) == 6:
            boxes.append((b[0], b[1], b[3], b[4], (b[2], b[5])))
        else:
            sys.exit(f"spawn_bounds: a box has 4 or 6 numbers, not {len(b)}")
    return boxes


def dungeon_row(path, slug):
    """The map id and boxes of `slug`'s row in tools/vmangos-export/dungeons.json, read
    with the exporter's rule: inclusive edges, a 2D box spans every z, no boxes is the
    whole map (tools/vmangos-export/src/inputs.rs `DungeonDef::holds`)."""
    with open(path, encoding="utf-8") as f:
        rows = json.load(f, parse_float=Decimal, parse_int=Decimal)["dungeons"]
    for row in rows:
        if row["slug"] == slug:
            return int(row["map_id"]), read_boxes(row.get("spawn_bounds"))
    sys.exit(f"{path}: no row for {slug}")


def holds(boxes, r):
    if boxes is None:
        return True
    x, y, z = (coordinate(r[k]) for k in ("position_x", "position_y", "position_z"))
    return any(
        x0 <= x <= x1 and y0 <= y <= y1 and (zr is None or zr[0] <= z <= zr[1])
        for x0, y0, x1, y1, zr in boxes
    )


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--dump", required=True)
    where = ap.add_mutually_exclusive_group(required=True)
    where.add_argument("--map", type=int, help="every spawn on a map no dungeons.json row splits")
    where.add_argument("--dungeon", help="a dungeons.json slug: its map, only inside its boxes")
    ap.add_argument("--dungeons", default=str(DUNGEONS_JSON), help="path to dungeons.json")
    ap.add_argument("--name", default="")
    ap.add_argument("--loot", default="")
    a = ap.parse_args()
    boxes = None
    if a.dungeon:
        a.map, boxes = dungeon_row(a.dungeons, a.dungeon)
    d = read(a.dump)
    tmpl = highest_patch(d["creature_template"], "entry")
    items = highest_patch(d["item_template"], "entry")

    spawns = defaultdict(int)
    rows = 0
    for r in d["creature"]:
        if r["map"] == a.map and in_patch(r) and holds(boxes, r):
            rows += 1
            for k in ("id", "id2", "id3", "id4", "id5"):
                if r.get(k):
                    spawns[r[k]] += 1
    part = f" ({a.dungeon}'s boxes)" if a.dungeon and boxes else ""
    print(f"## Map {a.map}{part}: spawned creatures ({len(spawns)} entries, {rows} spawns)\n")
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
