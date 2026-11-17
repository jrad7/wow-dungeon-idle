# Scarlet Monastery: Cathedral: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 31440 WMO faces, 610 doodads (267 with no collision hull), 6276 hull faces, 22410 terrain faces over 2 tile(s), 424 water faces swum 1.0 yards under the surface; 504835 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | cathedral_gate | courtyard | shared | 0–3 | 49.0 | 0.0 | 62 | 7.9 | 61 | 0 |
| 1 | lower_courtyard | courtyard | shared | 3–6 | 80.6 | 0.0 | 99 | 8.1 | 101 | 2 |
| 2 | courtyard_garden | courtyard | shared | 6–9 | 69.8 | 0.0 | 85 | 8.2 | 87 | 2 |
| 3 | cathedral_steps | upper_courtyard | shared | 9–13 | 40.6 | 0.0 | 51 | 8.0 | 51 | 1 |
| 4 | upper_courtyard | upper_courtyard | shared | 13–15 | 62.4 | 0.0 | 80 | 7.8 | 78 | 2 |
| 5 | cathedral_door | upper_courtyard | shared | 15–16 | 43.1 | 0.0 | 53 | 8.1 | 54 | 1 |
| 6 | nave | nave | shared | 16–19 | 72.7 | 0.0 | 91 | 8.0 | 91 | 2 |
| 7 | fairbanks_approach | nave | boss High Inquisitor Fairbanks | 19–24 | 28.3 | 0.0 | 37 | 7.6 | 35 | 1 |
| 8 | north_aisle | nave | shared | 24–31 | 58.5 | 0.0 | 73 | 8.0 | 73 | 2 |
| 9 | the_dais | nave | boss Scarlet Commander Mograine and High Inquisitor Whitemane | 31–33 | 36.0 | 0.0 | 45 | 8.0 | 45 | 1 |
| 10 | exit | nave | exit leg | 33–34 | 12.1 | 0.0 | 15 | 8.1 | 15 | 0 |
| | **total** | | | 35 | 553.2 | 0.0 | 691 | 8.0 | 691 | 14 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| lower_courtyard | [872.43, 1368.43, 18.10] | 90.0 | 0.00 | — | 3.0 | in |
| lower_courtyard | [907.93, 1392.93, 18.10] | 315.0 | 0.00 | — | 4.5 | in |
| courtyard_garden | [913.43, 1387.43, 18.10] | 295.0 | 0.00 | — | 4.5 | in |
| courtyard_garden | [960.43, 1380.43, 18.40] | 20.0 | 1.20 | — | 3.0 | in |
| cathedral_steps | [1011.43, 1366.43, 27.40] | 20.0 | 1.50 | — | 4.5 | in |
| upper_courtyard | [1020.43, 1366.43, 27.40] | 0.0 | 0.00 | — | 4.5 | in |
| upper_courtyard | [1048.93, 1388.43, 27.40] | 25.0 | 0.90 | — | 3.0 | in |
| cathedral_door | [1081.93, 1394.93, 30.40] | 0.0 | 0.10 | — | 4.5 | in |
| nave | [1122.93, 1381.93, 30.40] | 315.0 | 0.10 | — | 4.5 | in |
| nave | [1145.43, 1350.43, 30.40] | 270.0 | 0.00 | — | 4.5 | in |
| fairbanks_approach | [1144.93, 1357.43, 30.40] | 347.9 | 0.00 | 11.3 | 4.5 | in |
| north_aisle | [1145.93, 1348.93, 30.40] | 115.0 | 0.00 | — | 3.0 | outside |
| north_aisle | [1145.43, 1350.93, 30.40] | 90.0 | 0.00 | — | 4.5 | in |
| the_dais | [1148.43, 1389.93, 32.00] | 57.1 | 1.00 | 7.1 | 3.0 | in |
