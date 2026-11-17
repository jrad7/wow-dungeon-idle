# Razorfen Downs: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 30902 WMO faces, 1265 doodads (603 with no collision hull), 29804 hull faces, 47693 terrain faces over 2 tile(s), 0 water faces swum 1.0 yards under the surface; 1187243 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | barrow_entrance | entrance_warrens | shared | 0–3 | 67.4 | 0.0 | 80 | 8.4 | 84 | 0 |
| 1 | entrance_warrens | entrance_warrens | shared | 3–8 | 76.9 | 0.0 | 96 | 8.0 | 96 | 2 |
| 2 | warren_burrows | entrance_warrens | shared | 8–12 | 57.2 | 0.0 | 73 | 7.8 | 71 | 2 |
| 3 | tunnel_mouth | quilboar_tunnels | shared | 12–15 | 49.5 | 0.0 | 63 | 7.9 | 62 | 1 |
| 4 | quilboar_tunnels | quilboar_tunnels | shared | 15–19 | 70.6 | 0.0 | 89 | 7.9 | 88 | 2 |
| 5 | the_gong | quilboar_tunnels | boss Tuten'kash | 19–23 | 27.4 | 0.0 | 35 | 7.8 | 34 | 1 |
| 6 | south_tunnels | quilboar_tunnels | shared | 23–32 | 182.6 | 0.0 | 228 | 8.0 | 228 | 4 |
| 7 | the_bone_pile | quilboar_tunnels | boss Mordresh Fire Eye | 32–38 | 91.4 | 0.0 | 114 | 8.0 | 114 | 1 |
| 8 | descent | lower_halls | shared | 38–47 | 139.0 | 0.0 | 175 | 7.9 | 174 | 3 |
| 9 | lower_halls | lower_halls | shared | 47–56 | 202.4 | 0.0 | 253 | 8.0 | 253 | 4 |
| 10 | gluttons_hall | lower_halls | boss Glutton | 56–59 | 88.5 | 0.0 | 109 | 8.1 | 111 | 1 |
| 11 | west_halls_passage | lower_halls | shared | 59–62 | 71.5 | 0.0 | 89 | 8.0 | 89 | 2 |
| 12 | west_halls | lower_halls | boss Plaguemaw the Rotting | 62–65 | 86.1 | 0.0 | 108 | 8.0 | 108 | 1 |
| 13 | bone_spiral | bone_spiral | shared | 65–81 | 426.7 | 0.0 | 533 | 8.0 | 533 | 10 |
| 14 | spiral_top_passage | bone_spiral | shared | 81–85 | 90.4 | 0.0 | 112 | 8.1 | 113 | 3 |
| 15 | spiral_top | bone_spiral | boss Amnennar the Coldbringer | 85–88 | 69.8 | 0.0 | 87 | 8.0 | 87 | 1 |
| 16 | exit | bone_spiral | exit leg | 88–89 | 12.2 | 0.0 | 15 | 8.2 | 15 | 0 |
| | **total** | | | 90 | 1809.5 | 0.0 | 2259 | 8.0 | 2260 | 38 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| entrance_warrens | [2594.05, 1042.71, 52.40] | 250.0 | 2.90 | — | 4.5 | in |
| entrance_warrens | [2574.55, 1005.71, 53.00] | 290.0 | 1.70 | — | 4.5 | in |
| warren_burrows | [2570.05, 964.71, 51.50] | 180.0 | 1.30 | — | 4.5 | in |
| warren_burrows | [2566.05, 965.21, 51.40] | 160.0 | 1.20 | — | 4.5 | in |
| tunnel_mouth | [2528.55, 949.71, 49.40] | 250.0 | 1.70 | — | 3.0 | in |
| quilboar_tunnels | [2533.05, 915.21, 46.00] | 335.0 | 1.20 | — | 4.5 | in |
| quilboar_tunnels | [2545.55, 889.21, 47.90] | 250.0 | 1.10 | — | 3.0 | in |
| the_gong | [2548.05, 854.21, 51.30] | 36.9 | 1.30 | 2.0 | 3.0 | in |
| south_tunnels | [2515.55, 846.21, 47.70] | 180.0 | 0.50 | — | 4.5 | in |
| south_tunnels | [2511.55, 846.21, 47.70] | 180.0 | 0.70 | — | 4.5 | in |
| south_tunnels | [2509.55, 755.21, 39.50] | 335.0 | 1.10 | — | 4.5 | in |
| south_tunnels | [2520.55, 737.21, 40.30] | 270.0 | 0.30 | — | 3.0 | in |
| the_bone_pile | [2472.05, 660.71, 55.60] | 197.9 | 2.20 | 6.7 | 3.0 | in |
| descent | [2492.05, 680.21, 54.40] | 45.0 | 0.50 | — | 4.5 | in |
| descent | [2497.05, 685.21, 54.40] | 45.0 | 1.50 | — | 4.5 | in |
| descent | [2520.55, 737.21, 40.30] | 90.0 | 0.30 | — | 3.0 | in |
| lower_halls | [2473.55, 757.71, 46.10] | 135.0 | 0.10 | — | 4.5 | in |
| lower_halls | [2447.05, 789.71, 42.90] | 115.0 | 1.50 | — | 3.0 | in |
| lower_halls | [2444.05, 836.71, 42.00] | 70.0 | 1.80 | — | 3.0 | in |
| lower_halls | [2467.05, 912.71, 26.70] | 110.0 | 1.70 | — | 3.0 | in |
| gluttons_hall | [2470.05, 999.21, 23.80] | 81.3 | 1.50 | 4.9 | 4.5 | in |
| west_halls_passage | [2467.05, 1008.21, 24.00] | 90.0 | 1.40 | — | 4.5 | in |
| west_halls_passage | [2427.05, 1040.21, 25.10] | 155.0 | 1.60 | — | 3.0 | in |
| west_halls | [2339.55, 1002.21, 26.20] | 205.0 | 1.30 | 1.2 | 4.5 | in |
| bone_spiral | [2338.05, 1000.21, 26.20] | 225.0 | 1.20 | — | 4.5 | in |
| bone_spiral | [2387.05, 911.21, 30.30] | 340.0 | 2.70 | — | 3.0 | in |
| bone_spiral | [2408.05, 909.71, 32.30] | 0.0 | 2.80 | — | 3.0 | in |
| bone_spiral | [2437.05, 943.21, 36.10] | 90.0 | 1.20 | — | 4.5 | in |
| bone_spiral | [2445.05, 972.21, 36.60] | 65.0 | 1.50 | — | 3.0 | in |
| bone_spiral | [2405.55, 1013.71, 37.60] | 180.0 | 1.40 | — | 4.5 | in |
| bone_spiral | [2383.55, 1013.71, 38.20] | 180.0 | 1.40 | — | 4.5 | in |
| bone_spiral | [2357.55, 985.71, 39.40] | 245.0 | 1.60 | — | 4.5 | in |
| bone_spiral | [2361.05, 947.71, 41.90] | 0.0 | 1.50 | — | 4.5 | in |
| bone_spiral | [2387.05, 932.71, 42.10] | 20.0 | 2.20 | — | 3.0 | in |
| spiral_top_passage | [2413.05, 929.71, 44.10] | 0.0 | 2.00 | — | 4.5 | in |
| spiral_top_passage | [2426.55, 985.71, 48.80] | 90.0 | 1.40 | — | 3.0 | in |
| spiral_top_passage | [2424.05, 992.71, 49.30] | 155.0 | 1.00 | — | 3.0 | in |
| spiral_top | [2400.05, 966.21, 55.50] | 302.5 | 0.60 | 3.5 | 4.5 | in |
