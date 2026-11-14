# Blackfathom Deeps: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 82276 WMO faces, 1410 doodads (848 with no collision hull), 35017 hull faces, 0 terrain faces over 0 tile(s), 12088 water faces swum 1.0 yards under the surface; 696726 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | entry_tunnel | entry | shared | 0–7 | 132.7 | 0.0 | 166 | 8.0 | 166 | 0 |
| 1 | murloc_grotto | grotto | shared | 7–21 | 209.4 | 94.1 | 264 | 7.9 | 262 | 2 |
| 2 | ghamoo_ra_pool | grotto | boss Ghamoo-ra | 21–24 | 83.9 | 0.0 | 102 | 8.2 | 105 | 1 |
| 3 | naga_ruins | ruins | shared | 24–32 | 183.9 | 105.0 | 229 | 8.0 | 230 | 3 |
| 4 | sarevess_approach | ruins | boss Lady Sarevess | 32–35 | 67.1 | 0.0 | 85 | 7.9 | 84 | 1 |
| 5 | flooded_hall | ruins | shared | 35–55 | 583.3 | 274.5 | 726 | 8.0 | 729 | 9 |
| 6 | gelihast_passage | grotto | shared | 55–63 | 160.9 | 0.0 | 203 | 7.9 | 201 | 4 |
| 7 | gelihast_approach | grotto | boss Gelihast | 63–65 | 70.8 | 0.0 | 90 | 7.9 | 88 | 1 |
| 8 | satyr_passage | ruins | shared | 65–69 | 131.5 | 0.0 | 165 | 8.0 | 164 | 4 |
| 9 | lorgus_jett_approach | moonshrine | boss Lorgus Jett | 69–72 | 50.5 | 0.0 | 63 | 8.0 | 63 | 1 |
| 10 | twilight_camp | moonshrine | shared | 72–92 | 443.4 | 0.0 | 550 | 8.1 | 554 | 7 |
| 11 | kelris_passage | moonshrine | shared | 92–99 | 74.8 | 0.0 | 94 | 8.0 | 93 | 1 |
| 12 | kelris_approach | moonshrine | boss Twilight Lord Kelris | 99–105 | 69.2 | 0.0 | 90 | 7.7 | 86 | 1 |
| 13 | moonshrine_pool | moonshrine | shared | 105–107 | 40.4 | 0.0 | 50 | 8.1 | 51 | 1 |
| 14 | serrakis_approach | moonshrine | boss Old Serra'kis | 107–109 | 16.9 | 0.0 | 22 | 7.7 | 21 | 1 |
| 15 | snapjaw_tunnels | lair | shared | 109–116 | 214.2 | 0.0 | 270 | 7.9 | 268 | 6 |
| 16 | akumai_lair | lair | boss Aku'mai | 116–118 | 103.5 | 0.0 | 127 | 8.1 | 129 | 1 |
| 17 | exit | lair | exit leg | 118–119 | 12.2 | 0.0 | 15 | 8.1 | 15 | 0 |
| | **total** | | | 120 | 2648.5 | 473.6 | 3311 | 8.0 | 3309 | 44 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

**Where the walk leaves the floor** (the party slides between the two points; drops are the only way the grid found, links are the config's):

- murloc_grotto: drop from [-351.71, 96.89, -42.50] to [-351.71, 100.89, -45.10], 2.6 yards down
- naga_ruins: link from [-367.21, 283.89, -56.90] to [-355.21, 295.39, -56.90], 0.0 yards up
- flooded_hall: link from [-355.21, 295.39, -56.90] to [-367.21, 283.89, -56.90], 0.0 yards up
- kelris_approach: link from [-818.21, -102.61, -25.80] to [-818.21, -104.61, -25.80], 0.0 yards up

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| murloc_grotto | [-251.21, 38.89, -55.20] | 110.0 | 0.90 | — | 4.5 | in |
| murloc_grotto | [-383.21, 152.89, -56.00] | 65.0 | 2.20 | — | 4.5 | in |
| ghamoo_ra_pool | [-439.21, 210.39, -52.60] | 153.4 | 0.30 | 0.4 | 4.5 | in |
| naga_ruins | [-441.71, 212.39, -52.70] | 45.0 | 0.40 | — | 4.5 | in |
| naga_ruins | [-343.21, 347.39, -53.70] | 110.0 | 0.50 | — | 4.5 | in |
| naga_ruins | [-343.21, 348.39, -53.70] | 90.0 | 0.90 | — | 4.5 | in |
| sarevess_approach | [-307.21, 408.89, -56.90] | 18.4 | 1.60 | 1.4 | 4.5 | in |
| flooded_hall | [-323.71, 390.89, -53.70] | 205.0 | 1.70 | — | 3.0 | in |
| flooded_hall | [-343.21, 346.89, -53.70] | 290.0 | 0.50 | — | 4.5 | in |
| flooded_hall | [-343.21, 335.89, -54.40] | 200.0 | 1.80 | — | 4.5 | in |
| flooded_hall | [-589.21, 218.89, -50.80] | 160.0 | 2.50 | — | 3.0 | in |
| flooded_hall | [-595.21, 218.89, -50.80] | 160.0 | 0.70 | — | 4.5 | in |
| flooded_hall | [-619.71, 194.89, -52.40] | 270.0 | 2.00 | — | 4.5 | in |
| flooded_hall | [-631.71, 141.89, -58.10] | 270.0 | 0.60 | — | 4.5 | in |
| flooded_hall | [-630.21, 109.89, -57.30] | 270.0 | 1.40 | — | 4.5 | in |
| flooded_hall | [-618.21, 67.89, -55.60] | 290.0 | 0.30 | — | 3.0 | in |
| gelihast_passage | [-597.71, 43.39, -53.20] | 295.0 | 2.40 | — | 4.5 | in |
| gelihast_passage | [-558.21, 6.89, -46.10] | 45.0 | 2.30 | — | 3.0 | in |
| gelihast_passage | [-511.21, -4.61, -44.70] | 290.0 | 2.00 | — | 4.5 | in |
| gelihast_passage | [-473.21, 3.39, -48.00] | 20.0 | 1.10 | — | 4.5 | in |
| gelihast_approach | [-423.21, 35.89, -48.20] | 5.5 | 0.20 | 8.9 | 3.0 | in |
| satyr_passage | [-438.21, 20.89, -48.00] | 180.0 | 0.20 | — | 4.5 | in |
| satyr_passage | [-463.21, 6.89, -48.00] | 200.0 | 0.30 | — | 4.5 | in |
| satyr_passage | [-487.21, -3.61, -47.00] | 205.0 | 1.60 | — | 4.5 | in |
| satyr_passage | [-506.21, -31.11, -43.40] | 0.0 | 1.20 | — | 3.0 | in |
| lorgus_jett_approach | [-465.21, -41.11, -35.10] | 51.3 | 3.00 | 7.7 | 1.5 | outside |
| twilight_camp | [-539.71, -40.11, -39.40] | 135.0 | 0.60 | — | 4.5 | in |
| twilight_camp | [-541.71, -40.11, -39.40] | 110.0 | 0.60 | — | 4.5 | in |
| twilight_camp | [-610.71, -31.11, -24.30] | 65.0 | 1.80 | — | 4.5 | in |
| twilight_camp | [-623.71, -29.11, -22.00] | 250.0 | 2.50 | — | 3.0 | in |
| twilight_camp | [-689.71, 27.39, -30.90] | 180.0 | 1.30 | — | 3.0 | outside |
| twilight_camp | [-723.71, 5.39, -30.00] | 315.0 | 1.40 | — | 3.0 | in |
| twilight_camp | [-763.21, -57.61, -29.90] | 200.0 | 0.00 | — | 4.5 | in |
| kelris_passage | [-815.71, -64.61, -29.60] | 270.0 | 0.10 | — | 4.5 | in |
| kelris_approach | [-815.71, -149.11, -25.80] | 245.2 | 0.60 | 4.2 | 4.5 | in |
| moonshrine_pool | [-786.21, -162.61, -25.80] | 0.0 | 0.00 | — | 4.5 | in |
| serrakis_approach | [-776.21, -170.61, -25.80] | 284.0 | 0.00 | 9.0 | 4.5 | in |
| snapjaw_tunnels | [-779.21, -175.11, -25.80] | 160.0 | 0.30 | — | 3.0 | in |
| snapjaw_tunnels | [-817.21, -209.61, -25.80] | 270.0 | 0.00 | — | 4.5 | in |
| snapjaw_tunnels | [-817.21, -226.61, -25.80] | 270.0 | 0.00 | — | 4.5 | in |
| snapjaw_tunnels | [-834.21, -280.61, -27.10] | 290.0 | 1.10 | — | 4.5 | in |
| snapjaw_tunnels | [-841.71, -349.61, -33.90] | 270.0 | 0.90 | — | 4.5 | in |
| snapjaw_tunnels | [-841.71, -350.61, -33.90] | 270.0 | 0.80 | — | 4.5 | in |
| akumai_lair | [-846.71, -451.11, -33.90] | 243.4 | 0.10 | 0.4 | 4.5 | in |
