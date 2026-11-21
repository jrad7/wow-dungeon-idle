# Stratholme: Service Entrance: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 3 WMO placement(s), 18475 WMO faces, 2471 doodads (667 with no collision hull), 32807 hull faces, 68040 terrain faces over 4 tile(s), 0 water faces swum 1.0 yards under the surface; 1499985 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | entrance | elders_square | config | 0–2 | 15.5 | 0.0 | 19 | 8.2 | 19 | 0 |
| 1 | elders_square | elders_square | config | 2–4 | 52.1 | 0.0 | 65 | 8.0 | 65 | 2 |
| 2 | barthilas_square | elders_square | boss Magistrate Barthilas | 4–6 | 19.8 | 0.0 | 25 | 7.9 | 25 | 1 |
| 3 | square_gate | elders_square | config | 6–11 | 122.6 | 0.0 | 153 | 8.0 | 153 | 3 |
| 4 | the_gauntlet | the_gauntlet | config | 11–16 | 86.3 | 0.0 | 108 | 8.0 | 108 | 3 |
| 5 | nerubenkan_ziggurat | ziggurats | boss Nerub'enkan | 16–20 | 69.0 | 0.0 | 86 | 8.0 | 86 | 0 |
| 6 | ziggurat_road | ziggurats | config | 20–26 | 143.8 | 0.0 | 180 | 8.0 | 180 | 4 |
| 7 | anastari_ziggurat | ziggurats | boss Baroness Anastari | 26–29 | 56.2 | 0.0 | 70 | 8.0 | 70 | 0 |
| 8 | gauntlet_east | ziggurats | config | 29–39 | 154.0 | 0.0 | 193 | 8.0 | 193 | 4 |
| 9 | maleki_ziggurat | ziggurats | boss Maleki the Pallid | 39–43 | 62.4 | 0.0 | 78 | 8.0 | 78 | 1 |
| 10 | slaughterhouse | slaughterhouse | config | 43–50 | 185.0 | 0.0 | 231 | 8.0 | 231 | 5 |
| 11 | ramstein_door | slaughterhouse | boss Ramstein the Gorger | 50–53 | 76.4 | 0.0 | 96 | 8.0 | 96 | 1 |
| 12 | rivendare_hall | slaughterhouse | boss Baron Rivendare | 53–61 | 77.2 | 0.0 | 96 | 8.0 | 96 | 1 |
| 13 | exit | slaughterhouse | exit leg | 61–62 | 11.9 | 0.0 | 15 | 7.9 | 15 | 0 |
| | **total** | | | 63 | 1132.3 | 0.0 | 1415 | 8.0 | 1415 | 25 |

**Segments with fights and no clear arena** (they stage where the party is): nerubenkan_ziggurat, anastari_ziggurat.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| elders_square | [3637.12, -3634.12, 138.20] | 45.0 | 0.50 | — | 4.5 | in |
| elders_square | [3639.12, -3632.12, 138.20] | 45.0 | 0.60 | — | 4.5 | in |
| barthilas_square | [3654.12, -3620.62, 137.50] | 54.5 | 0.60 | 7.3 | 3.0 | in |
| square_gate | [3683.12, -3609.12, 138.10] | 45.0 | 1.30 | — | 4.5 | in |
| square_gate | [3713.12, -3604.12, 141.40] | 65.0 | 1.50 | — | 4.5 | in |
| square_gate | [3769.12, -3584.12, 142.40] | 20.0 | 0.40 | — | 3.0 | in |
| the_gauntlet | [3795.62, -3607.12, 145.40] | 315.0 | 0.80 | — | 3.0 | in |
| the_gauntlet | [3835.62, -3599.62, 145.10] | 90.0 | 1.80 | — | 4.5 | in |
| the_gauntlet | [3843.12, -3590.62, 143.60] | 90.0 | 1.70 | — | 4.5 | in |
| ziggurat_road | [3859.12, -3550.12, 138.40] | 290.0 | 2.00 | — | 4.5 | in |
| ziggurat_road | [3857.12, -3591.12, 142.60] | 315.0 | 0.80 | — | 4.5 | in |
| ziggurat_road | [3837.12, -3631.12, 146.30] | 245.0 | 0.90 | — | 4.5 | in |
| ziggurat_road | [3836.62, -3650.12, 145.70] | 290.0 | 0.80 | — | 4.5 | in |
| gauntlet_east | [3875.62, -3688.12, 142.80] | 45.0 | 0.70 | — | 4.5 | in |
| gauntlet_east | [3883.62, -3683.62, 142.30] | 0.0 | 1.10 | — | 4.5 | in |
| gauntlet_east | [3929.62, -3658.62, 139.60] | 45.0 | 2.10 | — | 4.5 | in |
| gauntlet_east | [3965.62, -3643.12, 133.50] | 0.0 | 2.30 | — | 4.5 | in |
| maleki_ziggurat | [4031.62, -3644.62, 135.70] | 323.1 | 2.60 | 2.0 | 1.5 | in |
| slaughterhouse | [4011.12, -3615.12, 130.30] | 135.0 | 1.40 | — | 4.5 | in |
| slaughterhouse | [4006.62, -3602.12, 130.40] | 90.0 | 1.30 | — | 4.5 | in |
| slaughterhouse | [4028.12, -3537.12, 123.00] | 45.0 | 1.50 | — | 4.5 | in |
| slaughterhouse | [4036.12, -3500.12, 121.80] | 70.0 | 0.60 | — | 4.5 | in |
| slaughterhouse | [4036.12, -3482.12, 121.80] | 90.0 | 0.20 | — | 4.5 | in |
| ramstein_door | [4033.62, -3406.62, 115.60] | 146.3 | 0.80 | 2.2 | 4.5 | in |
| rivendare_hall | [4032.62, -3343.12, 115.10] | 66.8 | 0.00 | 4.6 | 4.5 | in |
