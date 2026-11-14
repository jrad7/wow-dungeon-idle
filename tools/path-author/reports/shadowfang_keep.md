# Shadowfang Keep: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 17 WMO placement(s), 61067 WMO faces, 3223 doodads (1566 with no collision hull), 22949 hull faces, 21608 terrain faces over 2 tile(s), 1838 water faces swum 1.0 yards under the surface; 369597 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | courtyard_gate | entry | shared | 0–19 | 100.9 | 0.0 | 125 | 8.1 | 126 | 0 |
| 1 | rethilgore_cells | courtyard | boss Rethilgore | 19–29 | 69.4 | 0.0 | 88 | 7.9 | 87 | 1 |
| 2 | courtyard | courtyard | shared | 29–42 | 91.4 | 0.0 | 114 | 8.0 | 114 | 0 |
| 3 | stables | keep | shared | 42–48 | 77.1 | 0.0 | 96 | 8.0 | 96 | 2 |
| 4 | razorclaw_approach | keep | boss Razorclaw the Butcher | 48–50 | 31.1 | 0.0 | 39 | 8.0 | 39 | 1 |
| 5 | dining_hall | keep | shared | 50–59 | 64.4 | 0.0 | 80 | 8.0 | 80 | 0 |
| 6 | silverlaine_approach | keep | boss Baron Silverlaine | 59–64 | 24.3 | 0.0 | 30 | 8.1 | 30 | 1 |
| 7 | inner_courtyard | ramparts | shared | 64–79 | 125.7 | 0.0 | 157 | 8.0 | 157 | 1 |
| 8 | springvale_approach | ramparts | boss Commander Springvale | 79–85 | 43.1 | 0.0 | 54 | 8.0 | 54 | 1 |
| 9 | rampart_walk | ramparts | shared | 85–105 | 153.2 | 0.0 | 191 | 8.0 | 191 | 1 |
| 10 | odo_approach | ramparts | boss Odo the Blindwatcher | 105–114 | 55.7 | 0.0 | 70 | 8.0 | 70 | 1 |
| 11 | tower_stairs | tower | shared | 114–139 | 338.8 | 0.0 | 420 | 8.1 | 423 | 3 |
| 12 | fenrus_approach | tower | boss Fenrus the Devourer | 139–148 | 95.3 | 0.0 | 122 | 7.8 | 119 | 1 |
| 13 | nandos_passage | tower | shared | 148–165 | 228.1 | 0.0 | 285 | 8.0 | 285 | 0 |
| 14 | nandos_approach | tower | boss Wolf Master Nandos | 165–170 | 71.3 | 0.0 | 89 | 8.0 | 89 | 1 |
| 15 | arugals_study | tower | boss Archmage Arugal | 170–179 | 97.4 | 0.0 | 122 | 8.0 | 122 | 1 |
| 16 | exit | tower | exit leg | 179–180 | 8.3 | 0.0 | 10 | 8.3 | 10 | 0 |
| | **total** | | | 181 | 1675.4 | 0.0 | 2092 | 8.0 | 2092 | 15 |

**Segments with fights and no clear arena** (they stage where the party is): courtyard, dining_hall, nandos_passage.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

**Where the walk leaves the floor** (the party slides between the two points; drops are the only way the grid found, links are the config's):

- stables: drop from [-177.75, 2221.41, 79.80] to [-177.75, 2225.41, 78.80], 1.0 yards down
- rampart_walk: link from [-233.25, 2228.91, 93.60] to [-232.25, 2226.41, 93.60], 0.0 yards up
- tower_stairs: link from [-128.25, 2162.91, 94.80] to [-125.75, 2162.41, 101.60], 6.8 yards up

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| rethilgore_cells | [-253.25, 2123.41, 81.20] | 250.0 | 0.00 | 1.3 | 1.5 | in |
| stables | [-212.75, 2204.41, 79.80] | 45.0 | 0.00 | — | 4.5 | in |
| stables | [-193.75, 2217.91, 79.80] | 0.0 | 0.00 | — | 4.5 | in |
| razorclaw_approach | [-197.75, 2255.41, 76.30] | 153.4 | 0.40 | 2.6 | 4.5 | in |
| silverlaine_approach | [-258.25, 2294.41, 75.00] | 190.0 | 1.30 | 14.5 | 3.0 | in |
| inner_courtyard | [-298.75, 2285.41, 95.90] | 315.0 | 1.90 | — | 3.0 | in |
| springvale_approach | [-241.75, 2254.41, 100.90] | 14.7 | 0.00 | 16.8 | 4.5 | in |
| rampart_walk | [-241.75, 2253.91, 100.90] | 200.0 | 0.00 | — | 4.5 | in |
| odo_approach | [-244.75, 2146.91, 100.10] | 352.9 | 0.10 | 5.1 | 1.5 | in |
| tower_stairs | [-245.25, 2141.41, 100.10] | 180.0 | 0.50 | — | 3.0 | in |
| tower_stairs | [-203.25, 2105.41, 97.40] | 65.0 | 0.00 | — | 3.0 | in |
| tower_stairs | [-134.25, 2162.41, 94.10] | 45.0 | 0.10 | — | 3.0 | in |
| fenrus_approach | [-142.75, 2173.91, 128.30] | 321.8 | 0.70 | 5.9 | 4.5 | in |
| nandos_approach | [-126.25, 2164.41, 155.70] | 335.6 | 0.00 | 3.0 | 4.5 | in |
| arugals_study | [-78.75, 2153.41, 155.80] | 353.4 | 0.50 | 1.2 | 4.5 | in |
