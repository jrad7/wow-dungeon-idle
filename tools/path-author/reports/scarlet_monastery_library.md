# Scarlet Monastery: Library: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 39682 WMO faces, 593 doodads (215 with no collision hull), 6971 hull faces, 17980 terrain faces over 1 tile(s), 0 water faces swum 1.0 yards under the surface; 376483 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | entrance_hall | gallery | shared | 0–4 | 34.2 | 0.0 | 43 | 8.0 | 43 | 0 |
| 1 | gallery_of_treasures | gallery | shared | 4–5 | 56.5 | 0.0 | 68 | 8.3 | 71 | 2 |
| 2 | kennel_passage | huntsmans_cloister | shared | 5–7 | 47.9 | 0.0 | 59 | 8.1 | 60 | 1 |
| 3 | huntsmans_cloister | huntsmans_cloister | shared | 7–12 | 44.0 | 0.0 | 57 | 7.7 | 55 | 0 |
| 4 | loksey_approach | huntsmans_cloister | boss Houndmaster Loksey | 12–14 | 19.1 | 0.0 | 25 | 7.7 | 24 | 1 |
| 5 | chapel_halls | chapel_halls | shared | 14–21 | 88.7 | 0.0 | 115 | 7.7 | 111 | 1 |
| 6 | chaplains_hall | chapel_halls | shared | 21–26 | 86.2 | 0.0 | 109 | 7.9 | 108 | 3 |
| 7 | athenaeum_stacks | athenaeum | shared | 26–30 | 101.7 | 0.0 | 124 | 8.2 | 127 | 1 |
| 8 | far_stacks | athenaeum | shared | 30–34 | 83.0 | 0.0 | 102 | 8.1 | 104 | 2 |
| 9 | doan_approach | athenaeum | boss Arcanist Doan | 34–35 | 38.0 | 0.0 | 46 | 8.3 | 48 | 1 |
| 10 | exit | athenaeum | exit leg | 35–36 | 12.2 | 0.0 | 15 | 8.1 | 15 | 0 |
| | **total** | | | 37 | 611.6 | 0.0 | 763 | 8.0 | 766 | 12 |

**Segments with fights and no clear arena** (they stage where the party is): huntsmans_cloister.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| gallery_of_treasures | [232.19, -226.79, 18.60] | 180.0 | 0.00 | — | 3.0 | in |
| gallery_of_treasures | [216.19, -226.79, 18.60] | 180.0 | 0.00 | — | 3.0 | in |
| kennel_passage | [206.19, -228.79, 18.60] | 180.0 | 0.00 | — | 3.0 | in |
| loksey_approach | [127.19, -257.29, 18.60] | 185.0 | 0.30 | 5.6 | 3.0 | in |
| chapel_halls | [128.19, -256.29, 18.60] | 45.0 | 0.70 | — | 3.0 | in |
| chaplains_hall | [181.19, -307.29, 18.60] | 0.0 | 0.00 | — | 4.5 | in |
| chaplains_hall | [241.19, -330.29, 18.60] | 0.0 | 0.00 | — | 4.5 | in |
| chaplains_hall | [245.19, -330.29, 18.60] | 0.0 | 0.00 | — | 4.5 | in |
| athenaeum_stacks | [245.69, -330.29, 18.60] | 0.0 | 0.00 | — | 4.5 | in |
| far_stacks | [231.19, -428.29, 18.60] | 180.0 | 0.20 | — | 4.5 | in |
| far_stacks | [221.19, -428.29, 18.60] | 180.0 | 0.00 | — | 3.0 | in |
| doan_approach | [150.19, -429.29, 18.50] | 166.0 | 0.00 | 0.9 | 4.5 | in |
