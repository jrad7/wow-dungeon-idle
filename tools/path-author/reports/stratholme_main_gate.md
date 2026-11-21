# Stratholme: Main Gate: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 4 WMO placement(s), 36654 WMO faces, 2548 doodads (668 with no collision hull), 36964 hull faces, 67137 terrain faces over 4 tile(s), 0 water faces swum 1.0 yards under the surface; 1300895 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | entrance | kings_square | config | 0–2 | 60.3 | 0.0 | 75 | 8.0 | 75 | 0 |
| 1 | kings_square | kings_square | config | 2–11 | 246.3 | 0.0 | 308 | 8.0 | 308 | 6 |
| 2 | unforgiven_market | kings_square | boss The Unforgiven | 11–14 | 84.2 | 0.0 | 105 | 8.0 | 105 | 1 |
| 3 | market_row | kings_square | config | 14–17 | 55.3 | 0.0 | 69 | 8.0 | 69 | 2 |
| 4 | hearthsinger_street | kings_square | boss Hearthsinger Forresten | 17–19 | 17.0 | 0.0 | 21 | 8.1 | 21 | 1 |
| 5 | crusaders_square | crusaders_square | config | 19–28 | 173.3 | 0.0 | 217 | 8.0 | 217 | 5 |
| 6 | timmy_square | crusaders_square | boss Timmy the Cruel | 28–30 | 57.2 | 0.0 | 72 | 7.9 | 72 | 1 |
| 7 | bastion_gate | scarlet_bastion | config | 30–40 | 150.4 | 0.0 | 188 | 8.0 | 188 | 4 |
| 8 | malor_hall | scarlet_bastion | boss Malor the Zealous | 40–45 | 57.2 | 0.0 | 72 | 7.9 | 72 | 1 |
| 9 | bastion_court | scarlet_bastion | config | 45–55 | 194.3 | 0.0 | 243 | 8.0 | 243 | 4 |
| 10 | willey_court | scarlet_bastion | boss Cannon Master Willey | 55–58 | 70.5 | 0.0 | 88 | 8.0 | 88 | 1 |
| 11 | bastion_halls | scarlet_bastion | config | 58–70 | 253.7 | 0.0 | 317 | 8.0 | 317 | 6 |
| 12 | galford_archive | scarlet_bastion | boss Archivist Galford | 70–78 | 82.6 | 0.0 | 103 | 8.0 | 103 | 1 |
| 13 | bastion_inner | scarlet_bastion | config | 78–85 | 55.8 | 0.0 | 70 | 8.0 | 70 | 2 |
| 14 | dathrohan_hall | scarlet_bastion | boss Grand Crusader Dathrohan | 85–86 | 16.6 | 0.0 | 21 | 7.9 | 21 | 1 |
| 15 | exit | scarlet_bastion | exit leg | 86–87 | 9.9 | 0.0 | 12 | 8.3 | 12 | 0 |
| | **total** | | | 88 | 1584.6 | 0.0 | 1981 | 8.0 | 1981 | 36 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| kings_square | [3491.09, -3382.35, 135.40] | 0.0 | 0.90 | — | 4.5 | in |
| kings_square | [3534.09, -3377.85, 132.40] | 45.0 | 0.40 | — | 4.5 | in |
| kings_square | [3536.09, -3375.85, 132.40] | 45.0 | 0.40 | — | 4.5 | in |
| kings_square | [3582.09, -3343.35, 128.60] | 45.0 | 2.10 | — | 4.5 | in |
| kings_square | [3640.09, -3338.85, 124.10] | 0.0 | 2.10 | — | 4.5 | in |
| kings_square | [3668.09, -3361.85, 126.00] | 270.0 | 1.50 | — | 4.5 | in |
| unforgiven_market | [3714.09, -3426.35, 131.40] | 340.0 | 0.70 | 2.9 | 3.0 | in |
| market_row | [3700.59, -3394.85, 132.00] | 135.0 | 0.70 | — | 4.5 | in |
| market_row | [3699.59, -3392.85, 132.00] | 135.0 | 0.80 | — | 4.5 | in |
| hearthsinger_street | [3691.59, -3371.85, 130.60] | 102.9 | 2.00 | 5.3 | 3.0 | in |
| crusaders_square | [3673.09, -3333.35, 124.30] | 45.0 | 1.30 | — | 4.5 | in |
| crusaders_square | [3682.59, -3291.35, 128.00] | 90.0 | 0.70 | — | 4.5 | in |
| crusaders_square | [3685.59, -3261.35, 127.50] | 45.0 | 0.80 | — | 4.5 | in |
| crusaders_square | [3683.59, -3233.35, 127.30] | 110.0 | 0.20 | — | 4.5 | in |
| crusaders_square | [3670.09, -3208.85, 126.80] | 180.0 | 1.10 | — | 3.0 | in |
| timmy_square | [3621.59, -3189.85, 130.90] | 144.1 | 1.80 | 4.6 | 4.5 | in |
| bastion_gate | [3620.09, -3184.35, 130.80] | 90.0 | 1.40 | — | 4.5 | in |
| bastion_gate | [3656.09, -3168.85, 127.50] | 20.0 | 1.50 | — | 4.5 | in |
| bastion_gate | [3645.59, -3105.85, 134.20] | 70.0 | 0.60 | — | 3.0 | in |
| bastion_gate | [3640.09, -3085.35, 134.20] | 180.0 | 0.00 | — | 3.0 | in |
| malor_hall | [3606.09, -3107.85, 134.20] | 328.3 | 0.00 | 21.5 | 4.5 | in |
| bastion_court | [3607.09, -3104.35, 134.20] | 155.0 | 0.00 | — | 4.5 | in |
| bastion_court | [3572.59, -3056.35, 135.00] | 205.0 | 0.00 | — | 3.0 | in |
| bastion_court | [3564.59, -3006.35, 125.10] | 45.0 | 0.10 | — | 4.5 | in |
| bastion_court | [3559.59, -2980.35, 125.10] | 180.0 | 0.00 | — | 3.0 | in |
| willey_court | [3568.59, -2939.85, 125.10] | 46.6 | 0.00 | 3.0 | 4.5 | in |
| bastion_halls | [3568.09, -2942.85, 125.10] | 205.0 | 0.10 | — | 4.5 | in |
| bastion_halls | [3555.59, -2980.35, 125.10] | 20.0 | 0.00 | — | 4.5 | in |
| bastion_halls | [3577.59, -2991.35, 125.10] | 295.0 | 0.10 | — | 3.0 | in |
| bastion_halls | [3550.59, -3020.35, 125.10] | 245.0 | 0.00 | — | 3.0 | in |
| bastion_halls | [3551.59, -3069.35, 135.00] | 205.0 | 0.00 | — | 3.0 | in |
| bastion_halls | [3526.59, -3057.85, 135.00] | 225.0 | 0.00 | — | 3.0 | in |
| galford_archive | [3446.09, -3088.35, 135.10] | 323.7 | 0.00 | 15.3 | 4.5 | in |
| bastion_inner | [3444.59, -3087.85, 135.10] | 155.0 | 0.00 | — | 4.5 | in |
| bastion_inner | [3423.09, -3059.85, 136.50] | 155.0 | 0.00 | — | 4.5 | in |
| dathrohan_hall | [3417.09, -3047.85, 136.50] | 113.2 | 0.10 | 0.8 | 4.5 | in |
