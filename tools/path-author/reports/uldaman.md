# Uldaman: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 65332 WMO faces, 1835 doodads (829 with no collision hull), 36008 hull faces, 0 terrain faces over 0 tile(s), 0 water faces swum 1.0 yards under the surface; 299738 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | vault_entrance | stonevault_caves | shared | 0–5 | 60.9 | 0.0 | 76 | 8.0 | 76 | 0 |
| 1 | stonevault_caves | stonevault_caves | shared | 5–11 | 93.2 | 0.0 | 116 | 8.0 | 116 | 1 |
| 2 | cave_tunnels | stonevault_caves | shared | 11–15 | 73.9 | 0.0 | 92 | 8.0 | 92 | 2 |
| 3 | revelosh_cave | stonevault_caves | boss Revelosh | 15–17 | 30.3 | 0.0 | 39 | 7.8 | 38 | 1 |
| 4 | west_caves | stonevault_caves | shared | 17–23 | 109.3 | 0.0 | 137 | 8.0 | 137 | 3 |
| 5 | baelogs_chest | stonevault_caves | boss The Lost Dwarves | 23–31 | 61.5 | 0.0 | 77 | 8.0 | 77 | 1 |
| 6 | excavation | excavation | shared | 31–49 | 231.6 | 0.0 | 290 | 8.0 | 290 | 6 |
| 7 | seal_of_khazmul | excavation | boss Ironaya | 49–57 | 97.1 | 0.0 | 121 | 8.0 | 121 | 1 |
| 8 | upper_excavation | excavation | shared | 57–66 | 144.5 | 0.0 | 181 | 8.0 | 181 | 4 |
| 9 | hall_of_the_crafters | hall_of_the_crafters | shared | 66–80 | 191.0 | 0.0 | 236 | 8.1 | 239 | 5 |
| 10 | crafters_dais | hall_of_the_crafters | boss Ancient Stone Keeper | 80–86 | 62.2 | 0.0 | 80 | 7.8 | 78 | 1 |
| 11 | shadowforge_dig | shadowforge_dig | shared | 86–97 | 175.7 | 0.0 | 220 | 8.0 | 220 | 2 |
| 12 | galganns_camp | shadowforge_dig | boss Galgann Firehammer | 97–103 | 73.1 | 0.0 | 91 | 8.0 | 91 | 1 |
| 13 | north_dig_passage | shadowforge_dig | shared | 103–111 | 91.6 | 0.0 | 115 | 8.0 | 115 | 3 |
| 14 | north_dig | shadowforge_dig | boss Grimlok | 111–118 | 119.4 | 0.0 | 149 | 8.0 | 149 | 1 |
| 15 | chamber_approach | hall_of_the_crafters | shared | 118–143 | 435.8 | 0.0 | 544 | 8.0 | 545 | 11 |
| 16 | chamber_of_khazmul_passage | hall_of_the_crafters | shared | 143–150 | 119.9 | 0.0 | 150 | 8.0 | 150 | 1 |
| 17 | chamber_of_khazmul | hall_of_the_crafters | boss Archaedas | 150–153 | 67.3 | 0.0 | 85 | 7.9 | 84 | 1 |
| 18 | exit | hall_of_the_crafters | exit leg | 153–154 | 12.2 | 0.0 | 15 | 8.1 | 15 | 0 |
| | **total** | | | 155 | 2250.5 | 0.0 | 2814 | 8.0 | 2814 | 45 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| stonevault_caves | [-272.08, 91.35, -48.70] | 0.0 | 0.00 | — | 3.0 | in |
| cave_tunnels | [-267.08, 138.85, -47.40] | 180.0 | 0.00 | — | 3.0 | in |
| cave_tunnels | [-277.08, 165.35, -47.40] | 45.0 | 0.00 | — | 3.0 | in |
| revelosh_cave | [-227.08, 161.85, -44.60] | 341.6 | 0.00 | 1.4 | 4.5 | in |
| west_caves | [-229.08, 161.35, -44.60] | 180.0 | 0.00 | — | 4.5 | in |
| west_caves | [-281.08, 161.35, -47.40] | 270.0 | 0.00 | — | 4.5 | in |
| west_caves | [-307.58, 124.85, -46.90] | 245.0 | 1.30 | — | 3.0 | in |
| baelogs_chest | [-353.08, 118.85, -44.70] | 290.0 | 3.00 | 1.7 | 3.0 | outside |
| excavation | [-334.58, 120.85, -53.40] | 335.0 | 2.20 | — | 3.0 | in |
| excavation | [-304.58, 133.35, -46.50] | 70.0 | 1.00 | — | 3.0 | in |
| excavation | [-272.58, 168.85, -47.40] | 0.0 | 0.00 | — | 3.0 | in |
| excavation | [-271.58, 168.85, -47.40] | 0.0 | 0.00 | — | 3.0 | in |
| excavation | [-231.08, 219.35, -49.50] | 90.0 | 0.80 | — | 4.5 | in |
| excavation | [-231.08, 220.35, -49.50] | 90.0 | 0.80 | — | 4.5 | in |
| seal_of_khazmul | [-235.08, 310.35, -47.50] | 71.6 | 0.00 | 1.4 | 4.5 | in |
| upper_excavation | [-234.58, 311.35, -47.50] | 270.0 | 0.00 | — | 4.5 | in |
| upper_excavation | [-233.08, 265.85, -50.30] | 0.0 | 0.20 | — | 4.5 | in |
| upper_excavation | [-231.08, 265.85, -50.30] | 290.0 | 0.40 | — | 4.5 | in |
| upper_excavation | [-191.08, 273.35, -48.90] | 65.0 | 1.60 | — | 3.0 | in |
| hall_of_the_crafters | [-180.08, 314.35, -53.00] | 90.0 | 1.10 | — | 3.0 | in |
| hall_of_the_crafters | [-136.58, 327.85, -44.30] | 0.0 | 1.60 | — | 3.0 | in |
| hall_of_the_crafters | [-128.58, 320.85, -44.00] | 335.0 | 1.90 | — | 3.0 | in |
| hall_of_the_crafters | [-88.58, 280.35, -47.60] | 270.0 | 0.00 | — | 4.5 | in |
| hall_of_the_crafters | [-88.58, 270.35, -47.60] | 270.0 | 0.00 | — | 4.5 | in |
| crafters_dais | [-42.58, 223.35, -48.30] | 333.4 | 0.00 | 1.5 | 4.5 | in |
| shadowforge_dig | [-41.58, 259.35, -49.00] | 90.0 | 0.00 | — | 3.0 | in |
| shadowforge_dig | [-41.58, 265.35, -49.00] | 90.0 | 0.50 | — | 3.0 | in |
| galganns_camp | [-7.08, 411.35, -47.70] | 135.0 | 1.50 | 2.1 | 3.0 | in |
| north_dig_passage | [-6.08, 410.35, -47.80] | 315.0 | 1.30 | — | 3.0 | outside |
| north_dig_passage | [28.92, 358.85, -42.10] | 20.0 | 2.40 | — | 3.0 | in |
| north_dig_passage | [29.92, 359.35, -42.20] | 20.0 | 1.90 | — | 3.0 | in |
| north_dig | [54.42, 449.85, -41.00] | 65.6 | 0.00 | 3.0 | 4.5 | in |
| chamber_approach | [51.92, 447.85, -41.00] | 245.0 | 0.00 | — | 4.5 | in |
| chamber_approach | [69.42, 390.85, -38.20] | 225.0 | 0.00 | — | 4.5 | in |
| chamber_approach | [43.92, 356.85, -43.10] | 225.0 | 1.40 | — | 4.5 | in |
| chamber_approach | [25.92, 314.35, -39.20] | 270.0 | 1.10 | — | 4.5 | in |
| chamber_approach | [23.42, 296.35, -40.10] | 225.0 | 1.00 | — | 3.0 | in |
| chamber_approach | [6.42, 268.35, -35.70] | 290.0 | 1.20 | — | 3.0 | in |
| chamber_approach | [40.42, 240.85, -26.50] | 20.0 | 0.50 | — | 4.5 | in |
| chamber_approach | [99.42, 264.85, -26.50] | 340.0 | 0.00 | — | 4.5 | in |
| chamber_approach | [103.42, 264.85, -26.50] | 0.0 | 0.00 | — | 4.5 | in |
| chamber_approach | [137.42, 284.35, -26.50] | 45.0 | 0.00 | — | 3.0 | in |
| chamber_approach | [168.42, 247.35, -29.30] | 250.0 | 0.00 | — | 4.5 | in |
| chamber_of_khazmul_passage | [81.92, 208.35, -54.90] | 155.0 | 0.00 | — | 3.0 | in |
| chamber_of_khazmul | [102.92, 271.85, -51.70] | 18.4 | 0.40 | 1.4 | 4.5 | in |
