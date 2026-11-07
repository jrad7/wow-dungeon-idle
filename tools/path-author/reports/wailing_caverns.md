# Wailing Caverns: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 45827 WMO faces, 3381 doodads (2332 with no collision hull), 25778 hull faces, 0 terrain faces over 0 tile(s), 4272 water faces swum 1.0 yards under the surface; 847111 nav nodes.

`length_ticks` at 8.0 yards a second is what task 4.7.2 writes into `dungeon.json` (ADR-0047 D6).

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | entrance | entry | shared | 0–5 | 115.2 | 0.0 | 150 | 7.7 | 144 | 0 |
| 1 | winding_tunnels | caverns | shared | 5–13 | 112.1 | 0.0 | 150 | 7.5 | 140 | 2 |
| 2 | anacondra_approach | caverns | boss Lady Anacondra | 13–17 | 60.8 | 0.0 | 80 | 7.6 | 76 | 1 |
| 3 | deviate_pools | pools | shared | 17–25 | 157.6 | 0.0 | 150 | 10.5 | 197 | 4 |
| 4 | kresh_approach | pools | boss Kresh | 25–28 | 71.8 | 0.0 | 70 | 10.3 | 90 | 1 |
| 5 | cobrahn_den | caverns | shared | 28–54 | 476.7 | 0.0 | 150 | 31.8 | 596 | 10 |
| 6 | cobrahn_approach | caverns | boss Lord Cobrahn | 54–62 | 195.7 | 0.0 | 60 | 32.6 | 245 | 1 |
| 7 | druid_grove | druids | shared | 62–112 | 1215.1 | 0.0 | 150 | 81.0 | 1519 | 27 |
| 8 | pythas_approach | druids | boss Lord Pythas | 112–140 | 645.2 | 0.0 | 80 | 80.6 | 806 | 0 |
| 9 | skum_tunnel | pools | shared | 140–157 | 272.5 | 0.0 | 150 | 18.2 | 341 | 6 |
| 10 | skum_approach | pools | boss Skum | 157–163 | 108.3 | 0.0 | 60 | 18.1 | 135 | 1 |
| 11 | serpentis_platform | druids | shared | 163–183 | 424.3 | 0.0 | 150 | 28.3 | 530 | 11 |
| 12 | serpentis_approach | druids | boss Lord Serpentis | 183–192 | 173.5 | 0.0 | 60 | 28.9 | 217 | 1 |
| 13 | verdan_approach | druids | boss Verdan the Everliving | 192–195 | 69.0 | 0.0 | 90 | 7.7 | 86 | 1 |
| 14 | dreamers_rock_approach | nightmare | shared | 195–270 | 1392.9 | 0.0 | 150 | 92.9 | 1741 | 0 |
| 15 | dreamers_rock | nightmare | boss Mutanus the Devourer | 270–290 | 568.2 | 0.0 | 60 | 94.7 | 710 | 1 |
| 16 | exit | nightmare | exit leg | 290–292 | 8.2 | 0.0 | 30 | 2.7 | 10 | 0 |
| | **total** | | | 293 | 6067.1 | 0.0 | 1790 | 33.9 | 7583 | 67 |

**Segments with fights and no clear arena** (they stage where the party is): pythas_approach.

**Where the walk leaves the floor** (the party slides between the two points; drops are the only way the grid found, links are the config's):

- serpentis_platform: drop from [-290.25, -4.20, -58.30] to [-284.75, 1.30, -63.90], 5.6 yards down
- dreamers_rock_approach: link from [-286.75, 1.80, -64.00] to [-288.75, -5.20, -58.60], 5.4 yards up
- dreamers_rock_approach: drop from [-115.75, -128.20, -66.90] to [-110.75, -123.20, -72.40], 5.5 yards down
- dreamers_rock_approach: drop from [-115.25, -114.70, -74.40] to [-117.75, -112.20, -75.80], 1.4 yards down

## Arenas

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) |
|---|---|---|---|---|
| winding_tunnels | [-68.75, 211.30, -93.40] | 295.0 | 0.50 | — |
| winding_tunnels | [-43.75, 183.80, -96.30] | 270.0 | 0.00 | — |
| anacondra_approach | [-65.75, 125.80, -90.00] | 236.3 | 1.20 | 0.6 |
| deviate_pools | [-64.25, 128.30, -90.20] | 45.0 | 1.10 | — |
| deviate_pools | [-33.25, 174.80, -96.30] | 90.0 | 0.10 | — |
| deviate_pools | [-28.75, 200.80, -97.30] | 45.0 | 2.70 | — |
| deviate_pools | [-19.75, 236.80, -104.40] | 90.0 | 1.30 | — |
| kresh_approach | [-62.75, 318.80, -106.70] | 141.6 | 0.40 | 1.6 |
| cobrahn_den | [-64.75, 319.30, -106.60] | 135.0 | 0.50 | — |
| cobrahn_den | [-70.75, 374.80, -105.10] | 110.0 | 0.30 | — |
| cobrahn_den | [-55.75, 424.80, -105.80] | 90.0 | 0.50 | — |
| cobrahn_den | [14.75, 470.80, -88.40] | 340.0 | 1.30 | — |
| cobrahn_den | [26.75, 455.80, -86.40] | 295.0 | 2.00 | — |
| cobrahn_den | [-5.75, 419.30, -65.70] | 270.0 | 2.40 | — |
| cobrahn_den | [-10.75, 400.30, -59.90] | 0.0 | 0.60 | — |
| cobrahn_den | [18.25, 401.30, -59.70] | 0.0 | 0.70 | — |
| cobrahn_den | [56.75, 441.80, -64.80] | 90.0 | 0.60 | — |
| cobrahn_den | [37.75, 471.80, -66.20] | 135.0 | 0.80 | — |
| cobrahn_approach | [-147.25, 416.30, -72.70] | 186.6 | 0.10 | 1.9 |
| druid_grove | [-119.75, 428.80, -72.70] | 90.0 | 0.10 | — |
| druid_grove | [-117.75, 434.80, -72.70] | 45.0 | 0.10 | — |
| druid_grove | [-63.75, 484.30, -59.80] | 90.0 | 2.50 | — |
| druid_grove | [-30.75, 487.80, -53.60] | 340.0 | 0.70 | — |
| druid_grove | [-8.75, 492.30, -56.20] | 45.0 | 1.60 | — |
| druid_grove | [38.25, 471.30, -66.20] | 315.0 | 0.80 | — |
| druid_grove | [56.75, 441.30, -64.80] | 270.0 | 0.50 | — |
| druid_grove | [15.75, 400.80, -59.60] | 180.0 | 0.70 | — |
| druid_grove | [-10.25, 399.80, -59.90] | 180.0 | 0.50 | — |
| druid_grove | [-6.25, 418.80, -65.60] | 90.0 | 2.10 | — |
| druid_grove | [26.75, 458.30, -86.40] | 115.0 | 1.60 | — |
| druid_grove | [-50.75, 431.30, -105.80] | 225.0 | 0.50 | — |
| druid_grove | [-55.25, 424.30, -105.80] | 270.0 | 0.50 | — |
| druid_grove | [-69.75, 375.30, -105.10] | 270.0 | 0.30 | — |
| druid_grove | [-72.75, 343.30, -106.10] | 270.0 | 0.00 | — |
| druid_grove | [-21.75, 273.30, -106.40] | 290.0 | 1.20 | — |
| druid_grove | [-19.75, 241.30, -104.40] | 290.0 | 1.60 | — |
| druid_grove | [-21.75, 180.30, -104.10] | 270.0 | 1.60 | — |
| druid_grove | [-21.75, 136.30, -106.10] | 270.0 | 0.00 | — |
| druid_grove | [-34.75, 119.30, -106.10] | 225.0 | 0.00 | — |
| druid_grove | [-97.75, 66.80, -106.10] | 160.0 | 0.30 | — |
| druid_grove | [-103.75, 66.80, -106.30] | 180.0 | 0.60 | — |
| druid_grove | [-167.75, 50.80, -105.60] | 225.0 | 0.40 | — |
| druid_grove | [-204.25, 23.80, -105.50] | 225.0 | 0.10 | — |
| druid_grove | [-250.25, 9.80, -106.70] | 180.0 | 0.00 | — |
| druid_grove | [-255.25, 9.80, -106.70] | 180.0 | 0.00 | — |
| druid_grove | [-300.25, 13.80, -106.00] | 135.0 | 0.70 | — |
| skum_tunnel | [-46.75, -232.70, -68.00] | 160.0 | 1.80 | — |
| skum_tunnel | [-55.75, -226.70, -68.00] | 135.0 | 0.70 | — |
| skum_tunnel | [-90.75, -206.70, -69.00] | 115.0 | 0.90 | — |
| skum_tunnel | [-150.75, -220.70, -71.00] | 290.0 | 1.70 | — |
| skum_tunnel | [-155.75, -225.70, -71.60] | 245.0 | 1.10 | — |
| skum_tunnel | [-187.25, -244.20, -69.70] | 245.0 | 2.00 | — |
| skum_approach | [-282.25, -311.20, -69.20] | 215.5 | 0.90 | 1.3 |
| serpentis_platform | [-281.25, -309.20, -69.00] | 25.0 | 1.20 | — |
| serpentis_platform | [-264.75, -273.20, -65.10] | 90.0 | 1.60 | — |
| serpentis_platform | [-268.25, -213.20, -64.10] | 45.0 | 0.50 | — |
| serpentis_platform | [-285.25, -167.20, -63.00] | 90.0 | 0.90 | — |
| serpentis_platform | [-296.75, -149.20, -60.80] | 135.0 | 1.00 | — |
| serpentis_platform | [-315.25, -102.20, -64.50] | 90.0 | 1.50 | — |
| serpentis_platform | [-316.25, -70.20, -64.10] | 110.0 | 1.30 | — |
| serpentis_platform | [-294.75, -20.20, -60.00] | 70.0 | 0.80 | — |
| serpentis_platform | [-281.75, 8.30, -62.70] | 110.0 | 1.80 | — |
| serpentis_platform | [-254.75, 52.30, -53.50] | 25.0 | 1.70 | — |
| serpentis_platform | [-244.75, 58.30, -51.50] | 45.0 | 2.40 | — |
| serpentis_approach | [-123.75, -12.70, -28.40] | 331.3 | 0.00 | 10.6 |
| verdan_approach | [-82.75, 29.80, -31.00] | 68.2 | 0.00 | 0.3 |
| dreamers_rock | [111.25, 239.30, -96.00] | 297.1 | 0.40 | 4.2 |
