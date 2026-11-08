# Ragefire Chasm: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 21900 WMO faces, 450 doodads (303 with no collision hull), 1386 hull faces, 0 terrain faces over 0 tile(s), 0 water faces swum 1.0 yards under the surface; 320267 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | entrance | entry | shared | 0–8 | 137.2 | 0.0 | 171 | 8.0 | 171 | 0 |
| 1 | trogg_caves | troggs | shared | 8–21 | 201.9 | 0.0 | 250 | 8.1 | 252 | 4 |
| 2 | lava_bridge | troggs | shared | 21–27 | 116.7 | 0.0 | 147 | 7.9 | 146 | 1 |
| 3 | oggleflint_approach | troggs | boss Oggleflint | 27–30 | 46.1 | 0.0 | 59 | 7.8 | 58 | 1 |
| 4 | earthborer_tunnels | troggs | shared | 30–50 | 361.7 | 0.0 | 451 | 8.0 | 452 | 5 |
| 5 | lava_platform | cultists | shared | 50–61 | 218.5 | 0.0 | 273 | 8.0 | 273 | 6 |
| 6 | taragaman_approach | cultists | boss Taragaman the Hungerer | 61–66 | 94.2 | 0.0 | 119 | 7.9 | 118 | 1 |
| 7 | searing_blade_camp | cultists | shared | 66–73 | 99.3 | 0.0 | 123 | 8.1 | 124 | 3 |
| 8 | lower_cave | cultists | shared | 73–77 | 60.8 | 0.0 | 77 | 7.9 | 76 | 2 |
| 9 | jergosh_approach | cultists | boss Jergosh the Invoker | 77–78 | 24.6 | 0.0 | 31 | 7.9 | 31 | 1 |
| 10 | lava_flow | cultists | shared | 78–86 | 137.0 | 0.0 | 174 | 7.9 | 171 | 3 |
| 11 | bazzalan_approach | cultists | boss Bazzalan | 86–90 | 99.2 | 0.0 | 122 | 8.1 | 124 | 1 |
| 12 | exit | cultists | exit leg | 90–91 | 12.2 | 0.0 | 15 | 8.1 | 15 | 0 |
| | **total** | | | 92 | 1609.2 | 0.0 | 2012 | 8.0 | 2011 | 28 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by nine across, 3 yards either side of the middle; a narrow arena has only the middle 1.5 either side clear, all a row of three needs, and its outer places take the nearest clear height. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| trogg_caves | [-133.11, -32.14, -33.00] | 180.0 | 0.80 | — | all | in |
| trogg_caves | [-186.11, -32.14, -44.80] | 250.0 | 1.10 | — | all | in |
| trogg_caves | [-229.11, -32.64, -56.10] | 180.0 | 1.50 | — | all | in |
| trogg_caves | [-255.11, -28.64, -59.80] | 135.0 | 1.50 | — | all | in |
| lava_bridge | [-213.11, -6.14, -61.80] | 0.0 | 0.30 | — | all | in |
| oggleflint_approach | [-148.61, 35.86, -38.80] | 71.6 | 0.20 | 0.2 | all | in |
| earthborer_tunnels | [-148.61, 33.36, -38.80] | 270.0 | 0.30 | — | all | in |
| earthborer_tunnels | [-214.11, -6.14, -61.80] | 180.0 | 0.20 | — | all | in |
| earthborer_tunnels | [-297.11, -41.14, -60.80] | 135.0 | 0.70 | — | all | in |
| earthborer_tunnels | [-289.61, 5.36, -46.30] | 0.0 | 2.20 | — | all | in |
| earthborer_tunnels | [-231.61, 7.36, -44.40] | 0.0 | 0.90 | — | all | in |
| lava_platform | [-188.61, 9.36, -33.00] | 45.0 | 1.90 | — | all | in |
| lava_platform | [-140.61, 11.36, -21.20] | 0.0 | 1.80 | — | all | in |
| lava_platform | [-115.61, 32.36, -17.70] | 110.0 | 1.00 | — | all | in |
| lava_platform | [-163.61, 74.86, -21.00] | 180.0 | 0.70 | — | all | in |
| lava_platform | [-193.61, 97.86, -24.60] | 90.0 | 1.00 | — | all | in |
| lava_platform | [-196.61, 103.86, -24.70] | 115.0 | 1.00 | — | all | in |
| taragaman_approach | [-241.61, 150.36, -18.70] | 189.5 | 0.20 | 0.0 | all | in |
| searing_blade_camp | [-247.11, 149.86, -18.70] | 180.0 | 0.10 | — | all | in |
| searing_blade_camp | [-287.11, 153.86, -25.30] | 115.0 | 1.10 | — | all | in |
| searing_blade_camp | [-297.61, 197.36, -25.00] | 110.0 | 0.70 | — | all | in |
| lower_cave | [-300.61, 204.86, -25.00] | 135.0 | 0.80 | — | all | in |
| lower_cave | [-351.61, 211.36, -21.70] | 180.0 | 0.70 | — | all | in |
| jergosh_approach | [-374.11, 210.36, -21.80] | 201.8 | 0.00 | 0.3 | all | in |
| lava_flow | [-369.11, 210.36, -21.80] | 45.0 | 0.10 | — | all | in |
| lava_flow | [-363.11, 249.86, -5.10] | 180.0 | 1.90 | — | all | in |
| lava_flow | [-381.11, 237.86, -4.60] | 205.0 | 1.20 | — | all | in |
| bazzalan_approach | [-386.11, 148.36, 7.80] | 291.8 | 0.00 | 0.3 | all | in |
