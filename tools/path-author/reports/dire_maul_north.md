# Dire Maul: North: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 16200 WMO faces, 3541 doodads (971 with no collision hull), 24545 hull faces, 0 terrain faces over 0 tile(s), 0 water faces swum 1.0 yards under the surface; 880824 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | entrance | gordok_commons | shared | 0–1 | 15.1 | 0.0 | 19 | 8.0 | 19 | 0 |
| 1 | commons_gate | gordok_commons | config | 1–5 | 87.0 | 0.0 | 109 | 8.0 | 109 | 2 |
| 2 | moldar_gate | gordok_commons | boss Guard Mol'dar | 5–7 | 53.2 | 0.0 | 66 | 8.1 | 66 | 1 |
| 3 | gordok_commons | gordok_commons | config | 7–10 | 134.4 | 0.0 | 168 | 8.0 | 168 | 4 |
| 4 | kreeg_tavern | gordok_commons | boss Stomper Kreeg | 10–12 | 29.2 | 0.0 | 37 | 7.9 | 37 | 1 |
| 5 | commons_north | gordok_commons | config | 12–20 | 195.9 | 0.0 | 245 | 8.0 | 245 | 5 |
| 6 | fengus_court | gordok_commons | boss Guard Fengus | 20–24 | 77.2 | 0.0 | 96 | 8.0 | 96 | 1 |
| 7 | halls_of_the_ogre_king | halls_of_the_ogre_king | config | 24–37 | 294.7 | 0.0 | 368 | 8.0 | 368 | 7 |
| 8 | slipkik_hall | halls_of_the_ogre_king | boss Guard Slip'kik | 37–39 | 79.6 | 0.0 | 99 | 8.0 | 99 | 1 |
| 9 | kromcrush_passage | halls_of_the_ogre_king | config | 39–53 | 448.1 | 0.0 | 560 | 8.0 | 560 | 9 |
| 10 | kromcrush_hall | halls_of_the_ogre_king | boss Captain Kromcrush | 53–54 | 68.0 | 0.0 | 85 | 8.0 | 85 | 1 |
| 11 | throne_approach | halls_of_the_ogre_king | config | 54–57 | 135.1 | 0.0 | 169 | 8.0 | 169 | 3 |
| 12 | throne_room | halls_of_the_ogre_king | boss King Gordok and Cho'Rush | 57–60 | 68.8 | 0.0 | 86 | 8.0 | 86 | 1 |
| 13 | exit | halls_of_the_ogre_king | exit leg | 60–61 | 12.1 | 0.0 | 15 | 8.1 | 15 | 0 |
| | **total** | | | 62 | 1698.2 | 0.0 | 2122 | 8.0 | 2122 | 36 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| commons_gate | [293.31, -18.66, -3.80] | 0.0 | 0.00 | — | 4.5 | in |
| commons_gate | [308.31, -3.66, -3.80] | 65.0 | 1.30 | — | 3.0 | in |
| moldar_gate | [393.81, -7.66, -25.00] | 338.2 | 0.40 | 0.3 | 4.5 | in |
| gordok_commons | [409.31, -2.16, -24.60] | 45.0 | 0.40 | — | 4.5 | in |
| gordok_commons | [459.31, 23.84, -3.80] | 70.0 | 0.00 | — | 3.0 | in |
| gordok_commons | [459.31, 24.84, -3.80] | 90.0 | 0.00 | — | 4.5 | in |
| gordok_commons | [476.81, 65.84, -3.80] | 90.0 | 0.20 | — | 4.5 | in |
| kreeg_tavern | [490.31, 94.84, -2.50] | 68.2 | 0.00 | 0.3 | 4.5 | in |
| commons_north | [464.81, 119.84, -3.80] | 135.0 | 0.20 | — | 4.5 | in |
| commons_north | [450.81, 133.84, -2.50] | 155.0 | 2.50 | — | 4.5 | in |
| commons_north | [416.31, 169.84, 2.90] | 135.0 | 0.00 | — | 4.5 | in |
| commons_north | [390.31, 203.84, 11.30] | 90.0 | 0.00 | — | 4.5 | in |
| commons_north | [390.31, 218.84, 11.30] | 90.0 | 0.00 | — | 4.5 | in |
| fengus_court | [385.81, 310.34, 11.30] | 90.0 | 0.00 | 3.0 | 4.5 | in |
| halls_of_the_ogre_king | [390.31, 341.84, 2.90] | 70.0 | 0.50 | — | 4.5 | in |
| halls_of_the_ogre_king | [392.81, 383.84, -1.60] | 90.0 | 0.00 | — | 4.5 | in |
| halls_of_the_ogre_king | [392.81, 401.84, -1.60] | 90.0 | 0.00 | — | 4.5 | in |
| halls_of_the_ogre_king | [392.81, 450.84, -7.20] | 90.0 | 0.00 | — | 4.5 | in |
| halls_of_the_ogre_king | [404.31, 509.84, -12.70] | 45.0 | 0.00 | — | 4.5 | in |
| halls_of_the_ogre_king | [432.31, 540.34, -18.30] | 340.0 | 1.90 | — | 4.5 | in |
| halls_of_the_ogre_king | [476.31, 542.34, -25.30] | 0.0 | 0.00 | — | 4.5 | in |
| slipkik_hall | [556.81, 548.34, -25.40] | 21.8 | 0.00 | 0.3 | 4.5 | in |
| kromcrush_passage | [559.31, 549.84, -25.40] | 90.0 | 0.00 | — | 4.5 | in |
| kromcrush_passage | [519.81, 579.84, -25.40] | 180.0 | 0.00 | — | 4.5 | in |
| kromcrush_passage | [491.81, 579.84, -25.40] | 200.0 | 0.00 | — | 4.5 | in |
| kromcrush_passage | [537.81, 583.34, -4.70] | 295.0 | 0.00 | — | 4.5 | in |
| kromcrush_passage | [543.81, 577.34, -4.70] | 315.0 | 0.30 | — | 4.5 | in |
| kromcrush_passage | [515.81, 527.34, 28.00] | 180.0 | 0.00 | — | 4.5 | in |
| kromcrush_passage | [491.81, 511.84, 29.50] | 270.0 | 0.00 | — | 3.0 | in |
| kromcrush_passage | [536.31, 483.34, 29.50] | 0.0 | 0.00 | — | 4.5 | in |
| kromcrush_passage | [544.31, 483.34, 29.50] | 340.0 | 0.00 | — | 4.5 | in |
| kromcrush_hall | [624.81, 482.34, 29.50] | 350.5 | 0.00 | 0.0 | 4.5 | in |
| throne_approach | [628.31, 481.84, 29.50] | 0.0 | 0.00 | — | 4.5 | in |
| throne_approach | [673.31, 481.84, 29.50] | 0.0 | 0.00 | — | 4.5 | in |
| throne_approach | [718.31, 482.34, 28.20] | 0.0 | 0.00 | — | 4.5 | in |
| throne_room | [824.81, 481.34, 37.40] | 0.0 | 0.00 | 2.0 | 4.5 | in |
