# Zul'Farrak: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 59 WMO placement(s), 75476 WMO faces, 868 doodads (46 with no collision hull), 22009 hull faces, 130946 terrain faces over 4 tile(s), 180 water faces swum 1.0 yards under the surface; 1525327 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | zul_farrak_gate | sandfury_gate | shared | 0–4 | 154.5 | 0.0 | 190 | 8.1 | 193 | 0 |
| 1 | lower_city | sandfury_gate | shared | 4–15 | 373.8 | 0.0 | 467 | 8.0 | 467 | 9 |
| 2 | scarab_terrace_passage | sandfury_gate | shared | 15–19 | 74.1 | 0.0 | 95 | 7.8 | 93 | 1 |
| 3 | scarab_terrace | sandfury_gate | boss Theka the Martyr | 19–21 | 71.8 | 0.0 | 90 | 8.0 | 90 | 1 |
| 4 | basin_path | antusul_basin | shared | 21–28 | 137.9 | 0.0 | 171 | 8.1 | 172 | 4 |
| 5 | antusul_basin | antusul_basin | boss Antu'sul | 28–33 | 70.5 | 0.0 | 89 | 7.9 | 88 | 1 |
| 6 | city_heart | troll_city | shared | 33–44 | 279.9 | 0.0 | 350 | 8.0 | 350 | 6 |
| 7 | graveyard | troll_city | boss Witch Doctor Zum'rah | 44–48 | 111.7 | 0.0 | 140 | 8.0 | 140 | 1 |
| 8 | pool_path | troll_city | shared | 48–63 | 270.0 | 0.0 | 337 | 8.0 | 337 | 7 |
| 9 | sacred_pool_passage | troll_city | shared | 63–66 | 72.0 | 0.0 | 89 | 8.1 | 90 | 2 |
| 10 | sacred_pool | troll_city | boss Hydromancer Velratha | 66–70 | 71.3 | 0.0 | 90 | 7.9 | 89 | 1 |
| 11 | gong | troll_city | boss Gahz'rilla | 70–76 | 83.7 | 0.0 | 105 | 8.0 | 105 | 1 |
| 12 | pyramid_climb | troll_city | shared | 76–85 | 262.7 | 0.0 | 326 | 8.1 | 328 | 6 |
| 13 | pyramid_top | temple_steps | config | 85–91 | 99.4 | 0.0 | 127 | 7.8 | 124 | 0 |
| 14 | pyramid_stairs | temple_steps | shared | 91–95 | 63.8 | 0.0 | 81 | 7.9 | 80 | 1 |
| 15 | pyramid_foot | temple_steps | boss Nekrum Gutchewer and Shadowpriest Sezz'ziz | 95–97 | 26.9 | 0.0 | 33 | 8.1 | 34 | 1 |
| 16 | temple_climb | temple_steps | shared | 97–101 | 174.1 | 0.0 | 219 | 8.0 | 218 | 2 |
| 17 | temple_top | temple_steps | boss Chief Ukorz Sandscalp and Ruuzlu | 101–104 | 95.4 | 0.0 | 118 | 8.1 | 119 | 1 |
| 18 | exit | temple_steps | exit leg | 104–105 | 12.0 | 0.0 | 15 | 8.0 | 15 | 0 |
| | **total** | | | 106 | 2505.7 | 0.0 | 3132 | 8.0 | 3132 | 45 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| lower_city | [1372.42, 817.05, 8.90] | 0.0 | 1.50 | — | 3.0 | in |
| lower_city | [1425.42, 811.05, 9.00] | 0.0 | 0.90 | — | 4.5 | in |
| lower_city | [1473.42, 817.05, 8.90] | 0.0 | 0.00 | — | 4.5 | in |
| lower_city | [1509.42, 834.05, 8.90] | 340.0 | 0.10 | — | 4.5 | in |
| lower_city | [1563.42, 847.05, 8.90] | 45.0 | 0.20 | — | 4.5 | in |
| lower_city | [1589.42, 867.05, 8.90] | 0.0 | 0.10 | — | 4.5 | in |
| lower_city | [1629.42, 883.55, 8.90] | 0.0 | 0.10 | — | 4.5 | in |
| lower_city | [1650.42, 886.55, 9.00] | 0.0 | 0.40 | — | 3.0 | in |
| lower_city | [1678.92, 845.55, 8.90] | 250.0 | 1.40 | — | 4.5 | in |
| scarab_terrace_passage | [1674.42, 837.05, 8.90] | 250.0 | 1.00 | — | 4.5 | in |
| scarab_terrace | [1776.42, 859.05, 8.90] | 358.4 | 0.10 | 1.6 | 4.5 | in |
| basin_path | [1780.42, 857.05, 8.90] | 315.0 | 0.10 | — | 4.5 | in |
| basin_path | [1803.42, 799.05, 13.90] | 250.0 | 2.50 | — | 4.5 | in |
| basin_path | [1801.42, 791.05, 14.70] | 250.0 | 2.00 | — | 3.0 | in |
| basin_path | [1804.92, 740.05, 14.80] | 290.0 | 1.40 | — | 4.5 | in |
| antusul_basin | [1812.92, 683.55, 14.20] | 263.0 | 0.90 | 10.6 | 1.5 | in |
| city_heart | [1811.92, 706.05, 15.30] | 90.0 | 1.20 | — | 3.0 | in |
| city_heart | [1808.42, 728.05, 14.50] | 110.0 | 0.70 | — | 4.5 | in |
| city_heart | [1801.42, 795.05, 14.30] | 45.0 | 1.50 | — | 4.5 | in |
| city_heart | [1817.42, 834.05, 8.90] | 70.0 | 0.10 | — | 4.5 | in |
| city_heart | [1817.42, 836.05, 8.90] | 90.0 | 0.00 | — | 4.5 | in |
| city_heart | [1817.42, 886.05, 8.90] | 90.0 | 0.00 | — | 4.5 | in |
| graveyard | [1892.92, 1013.05, 9.10] | 79.0 | 3.20 | 18.6 | 4.5 | in |
| pool_path | [1877.92, 1035.05, 8.90] | 135.0 | 0.00 | — | 4.5 | in |
| pool_path | [1875.92, 1037.05, 8.90] | 135.0 | 0.40 | — | 4.5 | in |
| pool_path | [1869.42, 1109.05, 9.30] | 90.0 | 0.90 | — | 4.5 | in |
| pool_path | [1869.42, 1112.05, 9.30] | 45.0 | 0.90 | — | 4.5 | in |
| pool_path | [1859.92, 1153.05, 13.70] | 110.0 | 2.80 | — | 4.5 | in |
| pool_path | [1807.42, 1167.05, 9.00] | 225.0 | 0.70 | — | 4.5 | in |
| pool_path | [1794.42, 1154.05, 9.00] | 205.0 | 0.10 | — | 3.0 | in |
| sacred_pool_passage | [1757.92, 1145.05, 9.00] | 180.0 | 1.00 | — | 4.5 | in |
| sacred_pool_passage | [1740.92, 1145.05, 9.00] | 180.0 | 0.90 | — | 3.0 | in |
| sacred_pool | [1698.92, 1208.05, 9.10] | 101.3 | 1.50 | 0.5 | 4.5 | in |
| gong | [1642.92, 1161.05, 8.90] | 54.0 | 0.20 | 10.8 | 4.5 | in |
| pyramid_climb | [1680.92, 1168.55, 8.90] | 0.0 | 0.10 | — | 4.5 | in |
| pyramid_climb | [1681.92, 1168.55, 8.90] | 0.0 | 0.00 | — | 4.5 | in |
| pyramid_climb | [1757.92, 1145.05, 9.00] | 0.0 | 1.00 | — | 4.5 | in |
| pyramid_climb | [1762.92, 1145.05, 9.10] | 0.0 | 1.30 | — | 4.5 | in |
| pyramid_climb | [1832.92, 1187.55, 9.00] | 65.0 | 0.20 | — | 4.5 | in |
| pyramid_climb | [1834.92, 1189.55, 9.00] | 45.0 | 0.30 | — | 4.5 | in |
| pyramid_stairs | [1884.42, 1271.55, 41.90] | 270.0 | 1.20 | — | 4.5 | in |
| pyramid_foot | [1885.92, 1224.05, 9.60] | 206.6 | 2.20 | 2.2 | 4.5 | in |
| temple_climb | [1869.42, 1198.05, 8.90] | 270.0 | 0.00 | — | 4.5 | in |
| temple_climb | [1869.42, 1184.05, 8.90] | 270.0 | 0.20 | — | 4.5 | in |
| temple_top | [1732.42, 1025.05, 53.40] | 159.8 | 1.60 | 8.1 | 4.5 | in |
