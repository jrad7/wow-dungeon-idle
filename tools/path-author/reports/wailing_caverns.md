# Wailing Caverns: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 45827 WMO faces, 3381 doodads (2332 with no collision hull), 25778 hull faces, 0 terrain faces over 0 tile(s), 4272 water faces swum 1.0 yards under the surface; 847111 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | entrance | entry | shared | 0–5 | 125.8 | 0.0 | 155 | 8.1 | 157 | 0 |
| 1 | winding_tunnels | caverns | shared | 5–12 | 101.0 | 0.0 | 128 | 7.9 | 126 | 3 |
| 2 | anacondra_approach | caverns | boss Lady Anacondra | 12–16 | 61.8 | 0.0 | 77 | 8.0 | 77 | 1 |
| 3 | deviate_pools | pools | shared | 16–24 | 164.2 | 0.0 | 204 | 8.1 | 205 | 4 |
| 4 | kresh_approach | pools | boss Kresh | 24–26 | 65.2 | 0.0 | 83 | 7.9 | 82 | 1 |
| 5 | cobrahn_den | caverns | shared | 26–50 | 452.9 | 0.0 | 570 | 7.9 | 566 | 10 |
| 6 | cobrahn_approach | caverns | boss Lord Cobrahn | 50–60 | 219.2 | 0.0 | 270 | 8.1 | 274 | 1 |
| 7 | druid_grove | druids | shared | 60–111 | 1227.3 | 0.0 | 1532 | 8.0 | 1534 | 27 |
| 8 | pythas_approach | druids | boss Lord Pythas | 111–139 | 633.2 | 0.0 | 793 | 8.0 | 792 | 1 |
| 9 | skum_tunnel | pools | shared | 139–156 | 273.0 | 0.0 | 341 | 8.0 | 341 | 6 |
| 10 | skum_approach | pools | boss Skum | 156–161 | 108.0 | 0.0 | 135 | 8.0 | 135 | 1 |
| 11 | serpentis_platform | druids | shared | 161–181 | 408.2 | 0.0 | 513 | 8.0 | 510 | 10 |
| 12 | serpentis_approach | druids | boss Lord Serpentis | 181–191 | 188.4 | 0.0 | 233 | 8.1 | 236 | 1 |
| 13 | verdan_approach | druids | boss Verdan the Everliving | 191–194 | 69.0 | 0.0 | 86 | 8.0 | 86 | 1 |
| 14 | dreamers_rock_approach | nightmare | shared | 194–267 | 1335.5 | 0.0 | 1680 | 7.9 | 1669 | 0 |
| 15 | dreamers_rock | nightmare | boss Mutanus the Devourer | 267–289 | 625.5 | 0.0 | 772 | 8.1 | 782 | 1 |
| 16 | exit | nightmare | exit leg | 289–291 | 8.2 | 0.0 | 10 | 8.2 | 10 | 0 |
| | **total** | | | 292 | 6066.4 | 0.0 | 7582 | 8.0 | 7582 | 68 |

Every segment with fights has an arena.

**Where the walk leaves the floor** (the party slides between the two points; drops are the only way the grid found, links are the config's):

- serpentis_platform: drop from [-290.25, -4.20, -58.30] to [-284.75, 1.30, -63.90], 5.6 yards down
- dreamers_rock_approach: link from [-286.75, 1.80, -64.00] to [-288.75, -5.20, -58.60], 5.4 yards up
- dreamers_rock_approach: drop from [-115.75, -128.20, -66.90] to [-110.75, -123.20, -72.40], 5.5 yards down
- dreamers_rock_approach: drop from [-115.25, -114.70, -74.40] to [-117.75, -112.20, -75.80], 1.4 yards down

## Arenas

Each arena's places are §3.6's four rows by nine across, 3 yards either side of the middle; a narrow arena has only the middle 1.5 either side clear, all a row of three needs, and its outer places take the nearest clear height. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| winding_tunnels | [-75.75, 217.30, -93.80] | 335.0 | 0.60 | — | all | in |
| winding_tunnels | [-68.75, 211.30, -93.40] | 295.0 | 0.50 | — | all | in |
| winding_tunnels | [-43.75, 183.80, -96.30] | 270.0 | 0.00 | — | all | in |
| anacondra_approach | [-65.75, 125.80, -90.00] | 236.3 | 1.20 | 0.6 | all | in |
| deviate_pools | [-64.25, 128.30, -90.20] | 45.0 | 1.10 | — | all | in |
| deviate_pools | [-33.25, 174.80, -96.30] | 90.0 | 0.10 | — | all | in |
| deviate_pools | [-28.75, 200.80, -97.30] | 45.0 | 2.70 | — | all | in |
| deviate_pools | [-19.75, 236.80, -104.40] | 90.0 | 1.30 | — | all | in |
| kresh_approach | [-62.75, 318.80, -106.70] | 141.6 | 0.40 | 1.6 | all | in |
| cobrahn_den | [-64.75, 319.30, -106.60] | 135.0 | 0.50 | — | all | in |
| cobrahn_den | [-70.75, 374.80, -105.10] | 110.0 | 0.30 | — | all | in |
| cobrahn_den | [-55.75, 424.80, -105.80] | 90.0 | 0.50 | — | all | in |
| cobrahn_den | [14.75, 470.80, -88.40] | 340.0 | 1.30 | — | all | in |
| cobrahn_den | [26.75, 455.80, -86.40] | 295.0 | 2.00 | — | all | in |
| cobrahn_den | [-6.75, 418.30, -65.50] | 295.0 | 2.10 | — | all | in |
| cobrahn_den | [-10.75, 400.30, -59.90] | 0.0 | 0.60 | — | all | in |
| cobrahn_den | [18.25, 401.30, -59.70] | 0.0 | 0.70 | — | all | in |
| cobrahn_den | [57.75, 435.80, -64.80] | 135.0 | 0.70 | — | all | in |
| cobrahn_den | [37.75, 471.80, -66.20] | 135.0 | 0.80 | — | all | in |
| cobrahn_approach | [-147.25, 416.30, -72.70] | 186.6 | 0.10 | 1.9 | all | in |
| druid_grove | [-119.75, 428.80, -72.70] | 90.0 | 0.10 | — | all | in |
| druid_grove | [-117.75, 434.80, -72.70] | 45.0 | 0.10 | — | all | in |
| druid_grove | [-85.75, 466.80, -68.70] | 65.0 | 2.90 | — | all | in |
| druid_grove | [-29.75, 487.80, -53.60] | 70.0 | 0.70 | — | all | in |
| druid_grove | [-8.75, 492.30, -56.20] | 45.0 | 1.60 | — | all | in |
| druid_grove | [55.25, 454.30, -65.10] | 270.0 | 1.40 | — | all | in |
| druid_grove | [56.75, 441.30, -64.80] | 270.0 | 0.50 | — | all | in |
| druid_grove | [15.75, 400.80, -59.60] | 180.0 | 0.70 | — | all | outside |
| druid_grove | [-11.25, 399.80, -59.90] | 180.0 | 0.30 | — | all | in |
| druid_grove | [-6.25, 418.80, -65.60] | 90.0 | 2.10 | — | all | in |
| druid_grove | [26.75, 458.30, -86.40] | 115.0 | 1.60 | — | all | in |
| druid_grove | [-50.75, 431.30, -105.80] | 225.0 | 0.50 | — | all | in |
| druid_grove | [-55.75, 423.30, -105.80] | 270.0 | 0.50 | — | all | in |
| druid_grove | [-69.75, 375.30, -105.10] | 270.0 | 0.30 | — | all | in |
| druid_grove | [-72.75, 343.30, -106.10] | 270.0 | 0.00 | — | all | in |
| druid_grove | [-21.75, 266.30, -105.40] | 250.0 | 2.40 | — | all | in |
| druid_grove | [-19.75, 241.30, -104.40] | 290.0 | 1.60 | — | all | in |
| druid_grove | [-21.75, 180.30, -104.10] | 270.0 | 1.60 | — | all | in |
| druid_grove | [-21.75, 136.30, -106.10] | 270.0 | 0.00 | — | all | in |
| druid_grove | [-34.75, 119.30, -106.10] | 225.0 | 0.00 | — | all | in |
| druid_grove | [-97.75, 66.80, -106.10] | 160.0 | 0.30 | — | all | in |
| druid_grove | [-103.75, 66.80, -106.30] | 180.0 | 0.60 | — | all | in |
| druid_grove | [-167.75, 50.80, -105.60] | 225.0 | 0.40 | — | all | in |
| druid_grove | [-204.25, 23.80, -105.50] | 225.0 | 0.10 | — | all | in |
| druid_grove | [-250.25, 9.80, -106.70] | 180.0 | 0.00 | — | all | in |
| druid_grove | [-255.25, 9.80, -106.70] | 180.0 | 0.00 | — | all | in |
| druid_grove | [-300.25, 13.80, -106.00] | 135.0 | 0.70 | — | all | in |
| pythas_approach | [27.75, -232.20, -79.60] | 245.0 | 2.60 | 12.0 | all | outside |
| skum_tunnel | [-46.75, -232.70, -68.00] | 160.0 | 1.80 | — | all | in |
| skum_tunnel | [-55.75, -226.70, -68.00] | 135.0 | 0.70 | — | all | in |
| skum_tunnel | [-90.75, -206.70, -69.00] | 115.0 | 0.90 | — | all | in |
| skum_tunnel | [-150.75, -220.70, -71.00] | 290.0 | 1.70 | — | all | in |
| skum_tunnel | [-155.75, -225.70, -71.60] | 245.0 | 1.10 | — | all | in |
| skum_tunnel | [-187.25, -244.20, -69.70] | 245.0 | 2.00 | — | all | in |
| skum_approach | [-282.25, -311.20, -69.20] | 215.5 | 0.90 | 1.3 | all | in |
| serpentis_platform | [-281.25, -309.20, -69.00] | 25.0 | 1.20 | — | all | in |
| serpentis_platform | [-264.75, -273.20, -65.10] | 90.0 | 1.60 | — | all | in |
| serpentis_platform | [-268.25, -213.20, -64.10] | 45.0 | 0.50 | — | all | in |
| serpentis_platform | [-285.25, -167.20, -63.00] | 90.0 | 0.90 | — | all | in |
| serpentis_platform | [-296.75, -149.20, -60.80] | 135.0 | 1.00 | — | all | in |
| serpentis_platform | [-314.75, -103.20, -64.40] | 115.0 | 1.10 | — | all | in |
| serpentis_platform | [-316.25, -70.20, -64.10] | 110.0 | 1.30 | — | all | in |
| serpentis_platform | [-294.75, -20.20, -60.00] | 70.0 | 0.80 | — | all | in |
| serpentis_platform | [-281.75, 8.30, -62.70] | 110.0 | 1.80 | — | all | in |
| serpentis_platform | [-271.75, 27.30, -59.60] | 90.0 | 2.10 | — | all | in |
| serpentis_approach | [-123.75, -12.70, -28.40] | 331.3 | 0.00 | 10.6 | all | in |
| verdan_approach | [-82.75, 29.80, -31.00] | 68.2 | 0.00 | 0.3 | all | in |
| dreamers_rock | [111.25, 239.30, -96.00] | 297.1 | 0.40 | 4.2 | all | in |
