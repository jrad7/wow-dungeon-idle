# Blackrock Depths: Detention Block: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 62703 WMO faces, 2268 doodads (723 with no collision hull), 54959 hull faces, 0 terrain faces over 0 tile(s), 0 water faces swum 1.0 yards under the surface; 1550178 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | portal_hall | detention_block | shared | 0–2 | 53.5 | 0.0 | 67 | 8.0 | 67 | 0 |
| 1 | detention_block | detention_block | shared | 2–9 | 203.1 | 0.0 | 252 | 8.1 | 254 | 4 |
| 2 | gerstahn_cell | detention_block | boss High Interrogator Gerstahn | 9–14 | 57.2 | 0.0 | 73 | 7.8 | 71 | 1 |
| 3 | ring_approach | shadowforge_city | shared | 14–30 | 315.8 | 0.0 | 396 | 8.0 | 395 | 7 |
| 4 | roccor_hall | shadowforge_city | boss Lord Roccor | 30–33 | 97.9 | 0.0 | 121 | 8.1 | 122 | 1 |
| 5 | grebmar_passage | shadowforge_city | shared | 33–36 | 58.5 | 0.0 | 74 | 7.9 | 73 | 1 |
| 6 | grebmar_kennel | shadowforge_city | boss Houndmaster Grebmar | 36–37 | 37.6 | 0.0 | 46 | 8.2 | 47 | 1 |
| 7 | arena_stairs | shadowforge_city | shared | 37–46 | 213.7 | 0.0 | 265 | 8.1 | 267 | 6 |
| 8 | ring_of_law | shadowforge_city | config | 46–48 | 70.9 | 0.0 | 90 | 7.9 | 89 | 0 |
| 9 | bridge_passage | shadowforge_city | shared | 48–60 | 297.0 | 0.0 | 372 | 8.0 | 371 | 6 |
| 10 | loregrain_bridge | shadowforge_city | boss Pyromancer Loregrain | 60–64 | 90.4 | 0.0 | 112 | 8.1 | 113 | 1 |
| 11 | vault_passage | shadowforge_city | shared | 64–73 | 357.3 | 0.0 | 446 | 8.0 | 447 | 8 |
| 12 | vault | shadowforge_city | boss Warder Stilgiss and Verek | 73–75 | 105.9 | 0.0 | 133 | 8.0 | 132 | 1 |
| 13 | crafting_hall | shadowforge_city | shared | 75–84 | 221.2 | 0.0 | 276 | 8.0 | 277 | 5 |
| 14 | fineous_hall | shadowforge_city | boss Fineous Darkvire | 84–89 | 64.8 | 0.0 | 82 | 7.9 | 81 | 1 |
| 15 | black_anvil_passage | shadowforge_city | shared | 89–90 | 73.6 | 0.0 | 90 | 8.2 | 92 | 2 |
| 16 | black_anvil | shadowforge_city | boss Lord Incendius | 90–91 | 29.9 | 0.0 | 39 | 7.7 | 37 | 1 |
| 17 | dark_iron_highway | dark_iron_highway | shared | 91–99 | 474.3 | 0.0 | 588 | 8.1 | 593 | 11 |
| 18 | baelgar_gate | dark_iron_highway | boss Bael'Gar | 99–101 | 97.0 | 0.0 | 126 | 7.7 | 121 | 1 |
| 19 | exit | dark_iron_highway | exit leg | 101–102 | 12.1 | 0.0 | 15 | 8.1 | 15 | 0 |
| | **total** | | | 103 | 2931.6 | 0.0 | 3663 | 8.0 | 3664 | 58 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| detention_block | [474.70, -56.64, -61.50] | 250.0 | 1.10 | — | 4.5 | in |
| detention_block | [471.20, -83.64, -63.00] | 180.0 | 1.00 | — | 4.5 | in |
| detention_block | [427.20, -119.14, -65.50] | 270.0 | 0.40 | — | 4.5 | in |
| detention_block | [423.20, -123.14, -65.60] | 225.0 | 0.50 | — | 4.5 | in |
| gerstahn_cell | [311.20, -144.64, -70.30] | 296.6 | 0.00 | 2.2 | 4.5 | in |
| ring_approach | [311.20, -144.64, -70.30] | 110.0 | 0.00 | — | 4.5 | in |
| ring_approach | [419.70, -124.64, -65.60] | 0.0 | 0.50 | — | 4.5 | in |
| ring_approach | [424.70, -124.14, -65.60] | 45.0 | 0.50 | — | 4.5 | in |
| ring_approach | [476.70, -127.14, -61.90] | 270.0 | 0.50 | — | 4.5 | in |
| ring_approach | [510.70, -179.14, -59.90] | 270.0 | 1.90 | — | 4.5 | in |
| ring_approach | [516.70, -191.14, -59.10] | 295.0 | 0.60 | — | 4.5 | in |
| ring_approach | [519.70, -223.14, -60.80] | 335.0 | 3.00 | — | 3.0 | outside |
| roccor_hall | [612.70, -268.14, -83.50] | 9.5 | 0.90 | 0.0 | 4.5 | in |
| grebmar_passage | [618.70, -264.14, -83.40] | 45.0 | 0.80 | — | 4.5 | in |
| grebmar_kennel | [608.70, -177.14, -84.40] | 111.8 | 0.00 | 0.3 | 4.5 | in |
| arena_stairs | [607.70, -177.14, -84.40] | 270.0 | 0.00 | — | 4.5 | in |
| arena_stairs | [620.70, -254.14, -83.40] | 250.0 | 1.40 | — | 3.0 | in |
| arena_stairs | [607.70, -265.14, -83.30] | 180.0 | 0.90 | — | 3.0 | in |
| arena_stairs | [549.70, -251.64, -70.40] | 65.0 | 2.00 | — | 4.5 | in |
| arena_stairs | [536.70, -243.64, -67.10] | 155.0 | 3.00 | — | 3.0 | in |
| arena_stairs | [530.20, -213.64, -58.00] | 70.0 | 2.40 | — | 3.0 | in |
| bridge_passage | [595.70, -188.14, -54.10] | 135.0 | 0.10 | — | 4.5 | in |
| bridge_passage | [584.20, -132.14, -51.50] | 90.0 | 2.50 | — | 3.0 | in |
| bridge_passage | [589.20, -98.14, -45.40] | 0.0 | 0.00 | — | 3.0 | in |
| bridge_passage | [590.20, -136.64, -38.40] | 250.0 | 0.10 | — | 3.0 | in |
| bridge_passage | [561.20, -216.14, -38.30] | 315.0 | 0.00 | — | 3.0 | in |
| bridge_passage | [582.20, -232.64, -38.30] | 335.0 | 0.00 | — | 4.5 | in |
| loregrain_bridge | [533.20, -245.64, -43.10] | 153.4 | 0.00 | 0.4 | 4.5 | in |
| vault_passage | [534.70, -248.64, -43.10] | 315.0 | 0.00 | — | 4.5 | in |
| vault_passage | [601.70, -279.14, -43.10] | 0.0 | 0.00 | — | 3.0 | in |
| vault_passage | [612.70, -279.14, -43.10] | 0.0 | 0.00 | — | 4.5 | in |
| vault_passage | [654.70, -283.14, -43.20] | 0.0 | 0.10 | — | 4.5 | in |
| vault_passage | [721.70, -280.14, -42.80] | 0.0 | 0.00 | — | 4.5 | in |
| vault_passage | [772.20, -256.14, -43.30] | 115.0 | 0.10 | — | 4.5 | in |
| vault_passage | [790.70, -237.14, -43.20] | 45.0 | 0.10 | — | 4.5 | in |
| vault_passage | [833.70, -246.14, -49.30] | 315.0 | 0.00 | — | 4.5 | in |
| vault | [815.70, -346.14, -50.50] | 45.0 | 0.40 | 5.5 | 4.5 | in |
| crafting_hall | [838.20, -326.64, -50.60] | 45.0 | 0.40 | — | 4.5 | in |
| crafting_hall | [888.20, -318.64, -50.00] | 0.0 | 0.30 | — | 4.5 | in |
| crafting_hall | [898.70, -348.14, -49.90] | 270.0 | 0.00 | — | 4.5 | in |
| crafting_hall | [899.20, -364.14, -50.00] | 270.0 | 0.20 | — | 3.0 | in |
| crafting_hall | [940.20, -411.64, -55.20] | 0.0 | 2.60 | — | 4.5 | in |
| fineous_hall | [964.70, -345.64, -71.70] | 126.9 | 0.70 | 0.5 | 4.5 | in |
| black_anvil_passage | [935.70, -314.14, -71.70] | 135.0 | 0.00 | — | 4.5 | in |
| black_anvil_passage | [932.70, -311.14, -71.70] | 135.0 | 0.00 | — | 4.5 | in |
| black_anvil | [895.20, -270.14, -71.90] | 116.6 | 0.10 | 0.4 | 4.5 | in |
| dark_iron_highway | [863.70, -239.14, -71.70] | 135.0 | 0.00 | — | 4.5 | in |
| dark_iron_highway | [860.70, -236.14, -71.70] | 135.0 | 0.00 | — | 4.5 | in |
| dark_iron_highway | [828.70, -204.14, -72.50] | 135.0 | 0.30 | — | 4.5 | in |
| dark_iron_highway | [784.70, -160.14, -73.20] | 135.0 | 0.20 | — | 4.5 | in |
| dark_iron_highway | [734.70, -112.14, -71.80] | 180.0 | 0.30 | — | 4.5 | in |
| dark_iron_highway | [725.70, -111.64, -71.70] | 180.0 | 0.10 | — | 4.5 | in |
| dark_iron_highway | [712.20, -76.14, -71.40] | 135.0 | 0.40 | — | 4.5 | in |
| dark_iron_highway | [668.20, -32.14, -73.30] | 155.0 | 0.10 | — | 4.5 | in |
| dark_iron_highway | [636.20, 13.86, -73.20] | 115.0 | 0.60 | — | 3.0 | in |
| dark_iron_highway | [639.70, 57.86, -73.20] | 90.0 | 0.60 | — | 4.5 | in |
| dark_iron_highway | [646.70, 77.86, -73.20] | 90.0 | 0.60 | — | 4.5 | in |
| baelgar_gate | [701.20, 181.86, -72.00] | 68.2 | 0.10 | 0.3 | 4.5 | in |
