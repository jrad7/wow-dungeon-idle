# Dire Maul: West: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 14369 WMO faces, 3541 doodads (971 with no collision hull), 47339 hull faces, 0 terrain faces over 0 tile(s), 0 water faces swum 1.0 yards under the surface; 1080445 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | entrance_garden | capital_gardens | shared | 0–2 | 20.4 | 0.0 | 26 | 7.9 | 26 | 0 |
| 1 | capital_gardens | capital_gardens | shared | 2–14 | 273.0 | 0.0 | 341 | 8.0 | 341 | 5 |
| 2 | tendris_grove | capital_gardens | boss Tendris Warpwood | 14–16 | 37.3 | 0.0 | 47 | 7.9 | 47 | 1 |
| 3 | court_of_the_highborne | court_of_the_highborne | shared | 16–28 | 391.1 | 0.0 | 490 | 8.0 | 489 | 7 |
| 4 | illyanna_terrace | court_of_the_highborne | boss Illyanna Ravenoak and Ferra | 28–30 | 81.0 | 0.0 | 100 | 8.1 | 101 | 1 |
| 5 | kalendris_hall_passage | court_of_the_highborne | shared | 30–38 | 259.8 | 0.0 | 326 | 8.0 | 325 | 6 |
| 6 | kalendris_hall | court_of_the_highborne | boss Magister Kalendris | 38–41 | 83.2 | 0.0 | 102 | 8.2 | 104 | 1 |
| 7 | prison_of_immolthar | prison_of_immolthar | shared | 41–59 | 644.1 | 0.0 | 807 | 8.0 | 805 | 13 |
| 8 | immolthar_prison | prison_of_immolthar | boss Immol'thar | 59–66 | 113.1 | 0.0 | 140 | 8.1 | 141 | 1 |
| 9 | library_halls | court_of_the_highborne | shared | 66–81 | 404.3 | 0.0 | 505 | 8.0 | 505 | 10 |
| 10 | tortheldrin_library | court_of_the_highborne | boss Prince Tortheldrin | 81–82 | 73.0 | 0.0 | 91 | 8.0 | 91 | 1 |
| 11 | exit | court_of_the_highborne | exit leg | 82–83 | 12.2 | 0.0 | 15 | 8.1 | 15 | 0 |
| | **total** | | | 84 | 2392.5 | 0.0 | 2990 | 8.0 | 2990 | 46 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

**Where the walk leaves the floor** (the party slides between the two points; drops are the only way the grid found, links are the config's):

- immolthar_prison: drop from [-35.82, 764.73, -31.50] to [-35.82, 767.73, -33.00], 1.5 yards down
- library_halls: link from [-9.82, 777.23, -33.00] to [-8.82, 775.73, -31.70], 1.3 yards up

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| capital_gardens | [34.68, 207.23, -4.90] | 90.0 | 0.00 | — | 4.5 | in |
| capital_gardens | [34.68, 223.23, -4.90] | 90.0 | 0.00 | — | 4.5 | in |
| capital_gardens | [30.18, 282.73, -8.50] | 90.0 | 0.40 | — | 4.5 | in |
| capital_gardens | [23.18, 320.73, -4.90] | 90.0 | 0.00 | — | 4.5 | in |
| capital_gardens | [20.18, 362.73, -3.50] | 90.0 | 0.10 | — | 4.5 | in |
| tendris_grove | [13.68, 475.73, -23.20] | 90.0 | 0.10 | 0.5 | 4.5 | in |
| court_of_the_highborne | [13.68, 465.73, -23.30] | 270.0 | 0.00 | — | 4.5 | in |
| court_of_the_highborne | [19.68, 378.73, -3.60] | 290.0 | 0.00 | — | 3.0 | in |
| court_of_the_highborne | [51.68, 393.73, -3.60] | 45.0 | 0.00 | — | 4.5 | in |
| court_of_the_highborne | [82.18, 440.73, -3.50] | 25.0 | 0.00 | — | 4.5 | in |
| court_of_the_highborne | [99.68, 458.23, -4.40] | 45.0 | 0.10 | — | 4.5 | in |
| court_of_the_highborne | [113.68, 542.73, 28.70] | 180.0 | 0.00 | — | 4.5 | in |
| court_of_the_highborne | [110.68, 542.73, 28.70] | 180.0 | 0.00 | — | 4.5 | in |
| illyanna_terrace | [-8.82, 544.23, 28.70] | 180.0 | 0.00 | 0.0 | 4.5 | in |
| kalendris_hall_passage | [-11.32, 544.23, 28.70] | 0.0 | 0.00 | — | 4.5 | in |
| kalendris_hall_passage | [33.18, 543.23, 28.70] | 0.0 | 0.00 | — | 4.5 | in |
| kalendris_hall_passage | [78.18, 543.23, 28.70] | 0.0 | 0.00 | — | 4.5 | in |
| kalendris_hall_passage | [122.68, 543.23, 28.70] | 0.0 | 0.10 | — | 4.5 | in |
| kalendris_hall_passage | [116.18, 483.23, -4.30] | 115.0 | 0.80 | — | 3.0 | in |
| kalendris_hall_passage | [110.18, 489.23, -4.30] | 135.0 | 0.00 | — | 4.5 | in |
| kalendris_hall | [49.68, 568.73, -4.30] | 131.6 | 0.00 | 9.1 | 4.5 | in |
| prison_of_immolthar | [54.68, 561.23, -4.30] | 315.0 | 0.00 | — | 4.5 | in |
| prison_of_immolthar | [71.68, 544.23, -4.30] | 315.0 | 0.00 | — | 4.5 | in |
| prison_of_immolthar | [82.18, 441.23, -3.50] | 205.0 | 0.00 | — | 4.5 | in |
| prison_of_immolthar | [52.68, 394.23, -3.60] | 225.0 | 0.00 | — | 4.5 | in |
| prison_of_immolthar | [50.68, 392.23, -3.60] | 245.0 | 0.00 | — | 4.5 | in |
| prison_of_immolthar | [21.68, 460.23, -23.30] | 90.0 | 0.00 | — | 4.5 | in |
| prison_of_immolthar | [21.68, 464.23, -23.30] | 90.0 | 0.00 | — | 4.5 | in |
| prison_of_immolthar | [49.18, 533.23, -23.30] | 90.0 | 0.10 | — | 4.5 | in |
| prison_of_immolthar | [33.68, 551.23, -23.30] | 135.0 | 0.00 | — | 4.5 | in |
| prison_of_immolthar | [-21.32, 564.73, -23.30] | 160.0 | 0.10 | — | 3.0 | in |
| prison_of_immolthar | [-31.82, 577.23, -23.30] | 90.0 | 0.10 | — | 3.0 | in |
| prison_of_immolthar | [-33.82, 625.23, -24.60] | 90.0 | 0.00 | — | 4.5 | in |
| prison_of_immolthar | [-33.82, 663.23, -24.60] | 90.0 | 0.00 | — | 4.5 | in |
| immolthar_prison | [-38.32, 809.23, -29.50] | 90.0 | 0.00 | 0.0 | 4.5 | in |
| library_halls | [-37.82, 811.73, -29.50] | 315.0 | 0.00 | — | 4.5 | in |
| library_halls | [-7.32, 764.73, -29.70] | 225.0 | 2.20 | — | 4.5 | in |
| library_halls | [4.68, 713.73, -24.50] | 315.0 | 0.00 | — | 4.5 | in |
| library_halls | [16.68, 701.73, -24.50] | 315.0 | 0.00 | — | 4.5 | in |
| library_halls | [48.68, 669.73, -24.50] | 315.0 | 0.00 | — | 4.5 | in |
| library_halls | [112.18, 620.73, -27.30] | 295.0 | 1.60 | — | 3.0 | outside |
| library_halls | [115.18, 592.73, -27.90] | 270.0 | 0.00 | — | 3.0 | in |
| library_halls | [126.68, 572.73, -27.90] | 315.0 | 1.50 | — | 3.0 | in |
| library_halls | [136.18, 519.73, -48.40] | 0.0 | 0.50 | — | 3.0 | in |
| library_halls | [141.18, 550.73, -48.40] | 70.0 | 0.00 | — | 3.0 | in |
| tortheldrin_library | [134.68, 621.73, -48.40] | 116.6 | 0.00 | 1.5 | 4.5 | in |
