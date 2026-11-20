# Upper Blackrock Spire: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 53999 WMO faces, 2784 doodads (1111 with no collision hull), 55455 hull faces, 0 terrain faces over 0 tile(s), 0 water faces swum 1.0 yards under the surface; 629333 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | portal_to_dragonspine | dragonspine_hall | config | 0–10 | 141.0 | 0.0 | 176 | 8.0 | 176 | 0 |
| 1 | dragonspine_hall | dragonspine_hall | shared | 10–21 | 183.3 | 0.0 | 228 | 8.0 | 229 | 3 |
| 2 | emberseer_hall | dragonspine_hall | boss Pyroguard Emberseer | 21–23 | 39.8 | 0.0 | 51 | 7.8 | 50 | 1 |
| 3 | rookery_stairs | dragonspine_hall | shared | 23–28 | 87.1 | 0.0 | 108 | 8.1 | 109 | 3 |
| 4 | rookery | dragonspine_hall | config | 28–30 | 24.3 | 0.0 | 31 | 7.8 | 30 | 0 |
| 5 | father_flame | dragonspine_hall | boss Solakar Flamewreath | 30–31 | 10.0 | 0.0 | 13 | 7.7 | 13 | 1 |
| 6 | hall_of_blackhand | hall_of_blackhand | shared | 31–40 | 162.4 | 0.0 | 202 | 8.0 | 203 | 4 |
| 7 | goraluk_forge | hall_of_blackhand | boss Goraluk Anvilcrack | 40–43 | 34.7 | 0.0 | 44 | 7.9 | 43 | 1 |
| 8 | stadium_passage | hall_of_blackhand | shared | 43–54 | 218.2 | 0.0 | 274 | 8.0 | 273 | 5 |
| 9 | stadium | hall_of_blackhand | config | 54–55 | 69.5 | 0.0 | 85 | 8.2 | 87 | 0 |
| 10 | stadium_arena | hall_of_blackhand | boss Gyth | 55–56 | 8.0 | 0.0 | 10 | 8.0 | 10 | 1 |
| 11 | beast_passage | hall_of_blackhand | shared | 56–71 | 250.6 | 0.0 | 312 | 8.0 | 313 | 4 |
| 12 | beast_lair | hall_of_blackhand | boss The Beast | 71–74 | 73.4 | 0.0 | 93 | 7.9 | 92 | 1 |
| 13 | drakkisath_halls | drakkisath_halls | shared | 74–80 | 278.8 | 0.0 | 346 | 8.1 | 348 | 7 |
| 14 | drakkisath_chamber | drakkisath_halls | boss General Drakkisath | 80–83 | 58.4 | 0.0 | 75 | 7.8 | 73 | 1 |
| 15 | exit | drakkisath_halls | exit leg | 83–84 | 12.2 | 0.0 | 15 | 8.1 | 15 | 0 |
| | **total** | | | 85 | 1651.6 | 0.0 | 2063 | 8.0 | 2064 | 32 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| dragonspine_hall | [141.35, -317.55, 71.00] | 0.0 | 0.00 | — | 4.5 | in |
| dragonspine_hall | [192.35, -305.05, 77.00] | 0.0 | 0.00 | — | 4.5 | in |
| dragonspine_hall | [163.85, -259.55, 91.60] | 180.0 | 0.40 | — | 4.5 | in |
| emberseer_hall | [128.85, -275.05, 91.60] | 211.0 | 0.30 | 0.1 | 4.5 | in |
| rookery_stairs | [126.35, -275.05, 91.60] | 45.0 | 0.30 | — | 4.5 | in |
| rookery_stairs | [94.35, -310.55, 91.50] | 155.0 | 0.00 | — | 4.5 | in |
| rookery_stairs | [93.35, -311.55, 91.50] | 205.0 | 0.00 | — | 3.0 | in |
| father_flame | [75.85, -330.05, 91.50] | 270.0 | 0.10 | 2.0 | 4.5 | in |
| hall_of_blackhand | [80.85, -322.05, 91.50] | 90.0 | 0.00 | — | 4.5 | in |
| hall_of_blackhand | [80.85, -291.05, 91.50] | 90.0 | 0.00 | — | 4.5 | in |
| hall_of_blackhand | [62.85, -254.55, 96.60] | 110.0 | 2.80 | — | 3.0 | in |
| hall_of_blackhand | [105.85, -255.55, 106.50] | 290.0 | 0.00 | — | 3.0 | in |
| goraluk_forge | [146.35, -248.05, 110.90] | 74.7 | 0.20 | 2.7 | 3.0 | in |
| stadium_passage | [145.85, -252.05, 110.90] | 225.0 | 0.20 | — | 4.5 | in |
| stadium_passage | [140.85, -311.05, 111.00] | 250.0 | 0.30 | — | 4.5 | in |
| stadium_passage | [140.85, -338.05, 111.00] | 250.0 | 0.00 | — | 4.5 | in |
| stadium_passage | [116.35, -366.05, 116.90] | 180.0 | 0.00 | — | 3.0 | in |
| stadium_passage | [96.85, -417.55, 111.00] | 315.0 | 0.00 | — | 3.0 | outside |
| stadium_arena | [176.35, -420.05, 110.50] | 0.0 | 0.00 | 0.5 | 4.5 | in |
| beast_passage | [176.35, -420.05, 110.50] | 180.0 | 0.00 | — | 4.5 | in |
| beast_passage | [132.35, -420.05, 110.50] | 180.0 | 0.00 | — | 4.5 | in |
| beast_passage | [40.85, -488.55, 111.00] | 270.0 | 0.00 | — | 4.5 | in |
| beast_passage | [48.85, -521.55, 111.00] | 315.0 | 0.00 | — | 4.5 | in |
| beast_lair | [121.35, -564.05, 107.40] | 0.0 | 0.40 | 0.0 | 4.5 | in |
| drakkisath_halls | [113.85, -564.05, 107.40] | 180.0 | 0.40 | — | 4.5 | in |
| drakkisath_halls | [79.85, -542.55, 111.00] | 135.0 | 0.00 | — | 4.5 | in |
| drakkisath_halls | [32.85, -493.05, 111.00] | 45.0 | 0.00 | — | 4.5 | in |
| drakkisath_halls | [32.85, -489.05, 111.00] | 90.0 | 0.00 | — | 4.5 | in |
| drakkisath_halls | [33.85, -429.05, 111.00] | 110.0 | 0.30 | — | 4.5 | in |
| drakkisath_halls | [33.35, -360.05, 110.80] | 90.0 | 0.30 | — | 4.5 | in |
| drakkisath_halls | [32.35, -351.05, 111.00] | 90.0 | 0.00 | — | 4.5 | in |
| drakkisath_chamber | [34.85, -289.05, 111.00] | 63.4 | 0.00 | 0.4 | 4.5 | in |
