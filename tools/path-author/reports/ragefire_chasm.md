# Ragefire Chasm: path report

Baked by `path-author --from-recorded` over a recorded walk (ADR-0048 D9): the waypoints are the
recording's, arenas the file had are kept, the rest placed as for a generated walk. Do not edit:
re-record, or edit `path.json` (by hand or with `just record-win --edit`), and run it again.

Scene: 1 WMO placement(s), 21904 WMO faces, 450 doodads (303 with no collision hull), 1394 hull faces, 0 terrain faces over 0 tile(s), 0 water faces swum 1.0 yards under the surface; 320266 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | entrance | entry | shared | 0–8 | 137.2 | 0.0 | 171 | 8.0 | 171 | 1 |
| 1 | trogg_caves | troggs | shared | 8–21 | 201.9 | 0.0 | 250 | 8.1 | 252 | 4 |
| 2 | lava_bridge | troggs | shared | 21–27 | 116.7 | 0.0 | 147 | 7.9 | 146 | 1 |
| 3 | oggleflint_approach | troggs | boss Oggleflint | 27–30 | 46.1 | 0.0 | 59 | 7.8 | 58 | 1 |
| 4 | earthborer_tunnels | troggs | shared | 30–50 | 361.7 | 0.0 | 451 | 8.0 | 452 | 4 |
| 5 | lava_platform | cultists | shared | 50–61 | 218.5 | 0.0 | 273 | 8.0 | 273 | 6 |
| 6 | taragaman_approach | cultists | boss Taragaman the Hungerer | 61–66 | 94.2 | 0.0 | 119 | 7.9 | 118 | 1 |
| 7 | searing_blade_camp | cultists | shared | 66–73 | 99.3 | 0.0 | 123 | 8.1 | 124 | 3 |
| 8 | lower_cave | cultists | shared | 73–77 | 60.8 | 0.0 | 77 | 7.9 | 76 | 2 |
| 9 | jergosh_approach | cultists | boss Jergosh the Invoker | 77–78 | 24.6 | 0.0 | 31 | 7.9 | 31 | 1 |
| 10 | lava_flow | cultists | shared | 78–86 | 137.0 | 0.0 | 174 | 7.9 | 171 | 2 |
| 11 | bazzalan_approach | cultists | boss Bazzalan | 86–90 | 99.2 | 0.0 | 122 | 8.1 | 124 | 1 |
| 12 | exit | cultists | exit leg | 90–91 | 12.2 | 0.0 | 15 | 8.1 | 15 | 0 |
| | **total** | | | 92 | 1609.2 | 0.0 | 2012 | 8.0 | 2011 | 27 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

Every recorded waypoint stands within 1.5 yards of open floor.

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| entrance | [-1.24, -29.00, -21.62] | 249.0 | 1.70 | — | 3.0 | in |
| trogg_caves | [-105.24, -34.80, -29.97] | 180.3 | 2.10 | — | 4.5 | in |
| trogg_caves | [-183.28, -30.95, -44.62] | 182.3 | 1.70 | — | 4.5 | in |
| trogg_caves | [-229.33, -36.47, -56.33] | 180.9 | 1.40 | — | 4.5 | in |
| trogg_caves | [-265.25, -44.92, -60.93] | 203.2 | 0.30 | — | 4.5 | in |
| lava_bridge | [-217.11, -6.14, -61.80] | 45.0 | 0.10 | — | 4.5 | in |
| oggleflint_approach | [-148.61, 35.86, -38.80] | 71.6 | 0.30 | 0.2 | 4.5 | in |
| earthborer_tunnels | [-215.11, -6.14, -61.80] | 160.0 | 0.20 | — | 4.5 | in |
| earthborer_tunnels | [-295.11, -42.14, -60.70] | 180.0 | 0.70 | — | 4.5 | in |
| earthborer_tunnels | [-288.61, 5.36, -46.20] | 0.0 | 2.50 | — | 3.0 | in |
| earthborer_tunnels | [-232.61, 7.36, -44.40] | 0.0 | 1.30 | — | 4.5 | in |
| lava_platform | [-187.61, 9.36, -32.90] | 20.0 | 1.80 | — | 4.5 | in |
| lava_platform | [-140.61, 11.36, -21.20] | 0.0 | 1.90 | — | 3.0 | in |
| lava_platform | [-127.61, 62.36, -21.60] | 155.0 | 2.20 | — | 4.5 | in |
| lava_platform | [-142.61, 73.86, -21.60] | 180.0 | 1.30 | — | 4.5 | in |
| lava_platform | [-194.11, 98.86, -24.70] | 90.0 | 1.50 | — | 4.5 | in |
| lava_platform | [-197.11, 104.86, -24.70] | 135.0 | 1.50 | — | 4.5 | in |
| taragaman_approach | [-241.61, 150.36, -18.70] | 189.5 | 0.30 | 0.0 | 4.5 | in |
| searing_blade_camp | [-247.11, 149.86, -18.70] | 180.0 | 0.10 | — | 4.5 | in |
| searing_blade_camp | [-291.11, 156.86, -25.30] | 180.0 | 2.50 | — | 4.5 | in |
| searing_blade_camp | [-297.61, 197.36, -25.00] | 110.0 | 1.50 | — | 4.5 | in |
| lower_cave | [-331.61, 217.86, -20.40] | 200.0 | 1.00 | — | 4.5 | in |
| lower_cave | [-351.61, 211.36, -21.70] | 180.0 | 0.90 | — | 4.5 | in |
| jergosh_approach | [-374.11, 210.36, -21.80] | 201.8 | 0.00 | 0.3 | 4.5 | in |
| lava_flow | [-369.11, 210.36, -21.80] | 45.0 | 0.10 | — | 4.5 | in |
| lava_flow | [-381.11, 237.86, -4.60] | 205.0 | 1.20 | — | 3.0 | in |
| bazzalan_approach | [-386.11, 148.36, 7.80] | 291.8 | 0.00 | 0.3 | 4.5 | in |
