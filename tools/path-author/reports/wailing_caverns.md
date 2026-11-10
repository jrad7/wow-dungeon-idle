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
| 6 | cobrahn_passage | caverns | shared | 50–57 | 146.0 | 0.0 | 180 | 8.1 | 183 | 3 |
| 7 | cobrahn_approach | caverns | boss Lord Cobrahn | 57–60 | 72.7 | 0.0 | 90 | 8.1 | 91 | 1 |
| 8 | druid_grove | druids | shared | 60–111 | 1227.3 | 0.0 | 1532 | 8.0 | 1534 | 27 |
| 9 | pythas_passage | druids | shared | 111–136 | 561.2 | 0.0 | 703 | 8.0 | 702 | 13 |
| 10 | pythas_approach | druids | boss Lord Pythas | 136–139 | 72.2 | 0.0 | 90 | 8.0 | 90 | 1 |
| 11 | skum_tunnel | pools | shared | 139–156 | 273.0 | 0.0 | 341 | 8.0 | 341 | 6 |
| 12 | skum_approach | pools | boss Skum | 156–161 | 108.0 | 0.0 | 135 | 8.0 | 135 | 1 |
| 13 | serpentis_platform | druids | shared | 161–181 | 408.2 | 0.0 | 513 | 8.0 | 510 | 10 |
| 14 | serpentis_passage | druids | shared | 181–188 | 116.0 | 0.0 | 143 | 8.1 | 145 | 2 |
| 15 | serpentis_approach | druids | boss Lord Serpentis | 188–192 | 72.6 | 0.0 | 90 | 8.1 | 91 | 1 |
| 16 | verdan_approach | druids | boss Verdan the Everliving | 192–195 | 69.0 | 0.0 | 86 | 8.0 | 86 | 1 |
| 17 | dreamers_rock_approach | nightmare | shared | 195–268 | 1335.5 | 0.0 | 1680 | 7.9 | 1669 | 32 |
| 18 | dreamers_rock_passage | nightmare | shared | 268–285 | 553.1 | 0.0 | 682 | 8.1 | 691 | 13 |
| 19 | dreamers_rock | nightmare | boss Mutanus the Devourer | 285–290 | 72.6 | 0.0 | 90 | 8.1 | 91 | 1 |
| 20 | exit | nightmare | exit leg | 290–292 | 8.2 | 0.0 | 10 | 8.2 | 10 | 0 |
| | **total** | | | 293 | 6066.5 | 0.0 | 7582 | 8.0 | 7582 | 131 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

**Where the walk leaves the floor** (the party slides between the two points; drops are the only way the grid found, links are the config's):

- serpentis_platform: drop from [-290.25, -4.20, -58.30] to [-284.75, 1.30, -63.90], 5.6 yards down
- dreamers_rock_approach: link from [-286.75, 1.80, -64.00] to [-288.75, -5.20, -58.60], 5.4 yards up
- dreamers_rock_approach: drop from [-115.75, -128.20, -66.90] to [-110.75, -123.20, -72.40], 5.5 yards down
- dreamers_rock_approach: drop from [-115.25, -114.70, -74.40] to [-117.75, -112.20, -75.80], 1.4 yards down

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| winding_tunnels | [-75.75, 217.30, -93.80] | 335.0 | 0.60 | — | 3.0 | in |
| winding_tunnels | [-68.75, 211.30, -93.40] | 295.0 | 0.60 | — | 3.0 | in |
| winding_tunnels | [-43.75, 186.80, -96.30] | 290.0 | 0.10 | — | 4.5 | in |
| anacondra_approach | [-65.75, 125.80, -90.00] | 236.3 | 1.50 | 0.6 | 4.5 | in |
| deviate_pools | [-64.25, 128.30, -90.20] | 25.0 | 1.20 | — | 4.5 | in |
| deviate_pools | [-33.25, 169.30, -96.30] | 90.0 | 1.00 | — | 4.5 | in |
| deviate_pools | [-26.75, 202.80, -97.80] | 25.0 | 2.90 | — | 4.5 | in |
| deviate_pools | [-19.75, 236.80, -104.40] | 90.0 | 1.80 | — | 3.0 | in |
| kresh_approach | [-62.75, 318.80, -106.70] | 141.6 | 0.50 | 1.6 | 3.0 | in |
| cobrahn_den | [-64.75, 319.30, -106.60] | 135.0 | 0.60 | — | 4.5 | in |
| cobrahn_den | [-70.75, 374.80, -105.10] | 110.0 | 0.40 | — | 4.5 | in |
| cobrahn_den | [-55.75, 424.80, -105.80] | 90.0 | 0.70 | — | 4.5 | in |
| cobrahn_den | [14.75, 470.80, -88.40] | 340.0 | 1.90 | — | 3.0 | in |
| cobrahn_den | [27.25, 454.80, -86.20] | 290.0 | 2.10 | — | 3.0 | in |
| cobrahn_den | [-6.75, 418.30, -65.50] | 295.0 | 2.50 | — | 3.0 | in |
| cobrahn_den | [15.25, 400.80, -59.60] | 0.0 | 0.90 | — | 4.5 | in |
| cobrahn_den | [18.25, 401.30, -59.70] | 0.0 | 0.90 | — | 3.0 | in |
| cobrahn_den | [57.25, 439.80, -64.70] | 160.0 | 0.80 | — | 4.5 | in |
| cobrahn_den | [51.75, 457.80, -65.60] | 115.0 | 2.00 | — | 4.5 | in |
| cobrahn_passage | [-31.25, 487.80, -53.60] | 110.0 | 1.00 | — | 4.5 | in |
| cobrahn_passage | [-47.25, 485.30, -56.10] | 200.0 | 2.80 | — | 4.5 | in |
| cobrahn_passage | [-94.25, 458.30, -71.20] | 245.0 | 2.80 | — | 4.5 | in |
| cobrahn_approach | [-146.25, 416.80, -72.60] | 186.6 | 0.20 | 3.0 | 4.5 | in |
| druid_grove | [-131.25, 420.80, -72.60] | 0.0 | 0.70 | — | 4.5 | in |
| druid_grove | [-117.75, 434.80, -72.70] | 45.0 | 0.50 | — | 4.5 | in |
| druid_grove | [-85.75, 466.80, -68.70] | 65.0 | 2.90 | — | 3.0 | in |
| druid_grove | [-29.75, 487.80, -53.60] | 70.0 | 1.30 | — | 4.5 | in |
| druid_grove | [-7.75, 492.80, -56.30] | 25.0 | 2.10 | — | 3.0 | in |
| druid_grove | [53.25, 456.30, -65.40] | 270.0 | 1.80 | — | 4.5 | in |
| druid_grove | [56.75, 441.30, -64.80] | 270.0 | 0.80 | — | 4.5 | in |
| druid_grove | [15.75, 400.80, -59.60] | 180.0 | 0.90 | — | 4.5 | outside |
| druid_grove | [-4.25, 399.80, -59.90] | 200.0 | 0.50 | — | 3.0 | in |
| druid_grove | [-7.25, 417.80, -65.40] | 90.0 | 2.80 | — | 4.5 | in |
| druid_grove | [25.75, 459.30, -86.60] | 115.0 | 1.70 | — | 3.0 | in |
| druid_grove | [-50.75, 431.30, -105.80] | 225.0 | 0.70 | — | 3.0 | in |
| druid_grove | [-55.25, 424.30, -105.80] | 290.0 | 0.80 | — | 4.5 | in |
| druid_grove | [-69.75, 374.30, -105.10] | 290.0 | 0.30 | — | 4.5 | in |
| druid_grove | [-72.75, 343.30, -106.10] | 270.0 | 0.00 | — | 3.0 | in |
| druid_grove | [-21.75, 266.30, -105.40] | 225.0 | 2.50 | — | 4.5 | in |
| druid_grove | [-19.75, 241.30, -104.40] | 290.0 | 2.00 | — | 3.0 | in |
| druid_grove | [-21.75, 180.30, -104.10] | 270.0 | 1.70 | — | 3.0 | in |
| druid_grove | [-27.75, 126.30, -106.10] | 225.0 | 0.00 | — | 4.5 | in |
| druid_grove | [-34.75, 119.30, -106.10] | 225.0 | 0.00 | — | 4.5 | in |
| druid_grove | [-97.75, 66.80, -106.10] | 160.0 | 0.30 | — | 3.0 | in |
| druid_grove | [-103.75, 66.80, -106.30] | 160.0 | 0.60 | — | 4.5 | in |
| druid_grove | [-165.75, 50.80, -105.60] | 225.0 | 1.10 | — | 4.5 | in |
| druid_grove | [-204.25, 23.80, -105.50] | 225.0 | 0.50 | — | 4.5 | in |
| druid_grove | [-254.25, 9.80, -106.70] | 180.0 | 0.00 | — | 4.5 | in |
| druid_grove | [-255.25, 9.80, -106.70] | 180.0 | 0.00 | — | 4.5 | in |
| druid_grove | [-299.25, 12.80, -106.00] | 160.0 | 1.20 | — | 4.5 | in |
| pythas_passage | [-269.25, 37.80, -88.00] | 45.0 | 1.60 | — | 4.5 | in |
| pythas_passage | [-224.25, 53.80, -82.30] | 25.0 | 1.00 | — | 4.5 | in |
| pythas_passage | [-221.25, 56.80, -82.30] | 45.0 | 0.80 | — | 3.0 | in |
| pythas_passage | [-159.25, 71.80, -75.90] | 315.0 | 0.30 | — | 4.5 | in |
| pythas_passage | [-148.75, 53.80, -75.80] | 315.0 | 0.90 | — | 4.5 | in |
| pythas_passage | [-155.75, -12.70, -77.70] | 315.0 | 2.20 | — | 4.5 | in |
| pythas_passage | [-161.25, -27.70, -79.90] | 225.0 | 1.00 | — | 4.5 | in |
| pythas_passage | [-160.75, -88.70, -66.70] | 290.0 | 1.90 | — | 3.0 | in |
| pythas_passage | [-141.25, -102.70, -69.40] | 0.0 | 2.10 | — | 4.5 | in |
| pythas_passage | [-85.25, -129.20, -79.10] | 335.0 | 1.40 | — | 3.0 | in |
| pythas_passage | [-69.25, -144.20, -79.20] | 315.0 | 0.40 | — | 4.5 | in |
| pythas_passage | [-31.25, -186.20, -74.00] | 0.0 | 0.70 | — | 4.5 | in |
| pythas_passage | [-21.75, -196.20, -74.90] | 295.0 | 2.90 | — | 3.0 | in |
| pythas_approach | [27.75, -232.20, -79.60] | 245.0 | 2.80 | 12.0 | 3.0 | outside |
| skum_tunnel | [-7.75, -233.20, -72.10] | 135.0 | 2.40 | — | 4.5 | in |
| skum_tunnel | [-54.75, -227.70, -68.00] | 135.0 | 1.70 | — | 3.0 | in |
| skum_tunnel | [-90.75, -206.70, -69.00] | 115.0 | 1.30 | — | 4.5 | in |
| skum_tunnel | [-150.75, -220.70, -71.00] | 290.0 | 2.20 | — | 3.0 | in |
| skum_tunnel | [-154.75, -224.70, -71.60] | 270.0 | 1.50 | — | 4.5 | in |
| skum_tunnel | [-190.25, -247.20, -69.50] | 245.0 | 2.10 | — | 4.5 | in |
| skum_approach | [-282.25, -311.20, -69.20] | 215.5 | 1.10 | 1.3 | 4.5 | in |
| serpentis_platform | [-282.25, -310.20, -69.10] | 45.0 | 1.60 | — | 4.5 | in |
| serpentis_platform | [-264.75, -274.20, -65.00] | 90.0 | 2.30 | — | 4.5 | in |
| serpentis_platform | [-268.25, -213.20, -64.10] | 70.0 | 0.80 | — | 4.5 | in |
| serpentis_platform | [-285.25, -167.20, -63.00] | 65.0 | 1.30 | — | 4.5 | in |
| serpentis_platform | [-287.25, -162.20, -62.80] | 135.0 | 1.60 | — | 4.5 | in |
| serpentis_platform | [-314.75, -103.20, -64.40] | 115.0 | 1.80 | — | 3.0 | in |
| serpentis_platform | [-316.25, -70.20, -64.10] | 110.0 | 1.40 | — | 3.0 | in |
| serpentis_platform | [-294.75, -18.20, -60.00] | 70.0 | 1.10 | — | 4.5 | in |
| serpentis_platform | [-281.25, 10.30, -62.50] | 90.0 | 2.20 | — | 4.5 | in |
| serpentis_platform | [-271.75, 27.30, -59.60] | 90.0 | 2.60 | — | 3.0 | in |
| serpentis_passage | [-234.25, 58.30, -50.00] | 20.0 | 1.90 | — | 3.0 | in |
| serpentis_passage | [-195.25, 57.30, -48.30] | 290.0 | 1.80 | — | 4.5 | in |
| serpentis_approach | [-123.75, -12.70, -28.40] | 331.3 | 0.00 | 10.6 | 3.0 | in |
| verdan_approach | [-82.75, 29.80, -31.00] | 68.2 | 0.00 | 0.3 | 4.5 | in |
| dreamers_rock_approach | [-82.25, 32.30, -31.00] | 180.0 | 0.00 | — | 4.5 | in |
| dreamers_rock_approach | [-135.25, 25.30, -28.20] | 180.0 | 1.00 | — | 3.0 | in |
| dreamers_rock_approach | [-196.25, 57.30, -48.40] | 110.0 | 1.60 | — | 4.5 | in |
| dreamers_rock_approach | [-198.25, 57.30, -48.60] | 135.0 | 1.70 | — | 4.5 | in |
| dreamers_rock_approach | [-255.25, 51.80, -53.60] | 205.0 | 1.80 | — | 3.0 | in |
| dreamers_rock_approach | [-282.75, 9.80, -62.80] | 245.0 | 2.10 | — | 4.5 | in |
| dreamers_rock_approach | [-294.75, -18.20, -60.00] | 250.0 | 1.10 | — | 4.5 | in |
| dreamers_rock_approach | [-316.25, -70.20, -64.10] | 290.0 | 1.40 | — | 3.0 | in |
| dreamers_rock_approach | [-315.25, -102.20, -64.50] | 290.0 | 1.20 | — | 3.0 | in |
| dreamers_rock_approach | [-293.25, -156.20, -61.60] | 315.0 | 2.30 | — | 4.5 | in |
| dreamers_rock_approach | [-285.25, -167.20, -63.00] | 295.0 | 1.70 | — | 4.5 | in |
| dreamers_rock_approach | [-268.25, -213.20, -64.10] | 250.0 | 0.80 | — | 4.5 | in |
| dreamers_rock_approach | [-276.25, -238.20, -61.70] | 245.0 | 2.70 | — | 3.0 | in |
| dreamers_rock_approach | [-234.25, -269.20, -65.70] | 45.0 | 1.20 | — | 4.5 | in |
| dreamers_rock_approach | [-206.75, -248.20, -65.40] | 0.0 | 1.70 | — | 4.5 | in |
| dreamers_rock_approach | [-189.25, -230.20, -71.10] | 45.0 | 2.40 | — | 4.5 | in |
| dreamers_rock_approach | [-142.75, -186.20, -68.30] | 65.0 | 0.80 | — | 4.5 | in |
| dreamers_rock_approach | [-137.75, -181.20, -68.20] | 45.0 | 1.30 | — | 4.5 | in |
| dreamers_rock_approach | [-114.75, -137.70, -67.50] | 110.0 | 0.40 | — | 4.5 | in |
| dreamers_rock_approach | [-136.75, -101.70, -69.90] | 180.0 | 2.60 | — | 4.5 | in |
| dreamers_rock_approach | [-160.75, -88.20, -66.70] | 110.0 | 2.30 | — | 3.0 | in |
| dreamers_rock_approach | [-162.25, -29.20, -79.90] | 45.0 | 0.90 | — | 4.5 | in |
| dreamers_rock_approach | [-158.25, -21.20, -79.40] | 160.0 | 2.00 | — | 4.5 | in |
| dreamers_rock_approach | [-149.25, 54.80, -75.70] | 135.0 | 0.80 | — | 4.5 | in |
| dreamers_rock_approach | [-159.25, 71.80, -75.90] | 135.0 | 0.30 | — | 4.5 | in |
| dreamers_rock_approach | [-186.25, 84.30, -79.50] | 200.0 | 1.40 | — | 4.5 | in |
| dreamers_rock_approach | [-224.25, 53.80, -82.30] | 205.0 | 1.00 | — | 4.5 | in |
| dreamers_rock_approach | [-259.25, 39.80, -86.90] | 225.0 | 1.60 | — | 4.5 | in |
| dreamers_rock_approach | [-295.25, 43.80, -91.60] | 135.0 | 2.10 | — | 4.5 | in |
| dreamers_rock_approach | [-297.25, 13.30, -105.90] | 340.0 | 1.10 | — | 4.5 | in |
| dreamers_rock_approach | [-262.25, 9.80, -106.70] | 0.0 | 0.00 | — | 4.5 | in |
| dreamers_rock_approach | [-250.25, 9.80, -106.70] | 340.0 | 0.00 | — | 4.5 | in |
| dreamers_rock_passage | [-205.75, 24.30, -105.50] | 45.0 | 0.40 | — | 4.5 | in |
| dreamers_rock_passage | [-162.25, 55.30, -105.50] | 45.0 | 1.20 | — | 4.5 | in |
| dreamers_rock_passage | [-147.25, 66.30, -106.30] | 20.0 | 1.00 | — | 4.5 | in |
| dreamers_rock_passage | [-105.75, 68.30, -106.30] | 335.0 | 0.70 | — | 4.5 | in |
| dreamers_rock_passage | [-47.75, 106.30, -106.10] | 65.0 | 0.80 | — | 4.5 | in |
| dreamers_rock_passage | [-38.75, 115.30, -106.10] | 45.0 | 0.00 | — | 4.5 | in |
| dreamers_rock_passage | [-21.75, 142.30, -106.10] | 70.0 | 1.00 | — | 4.5 | in |
| dreamers_rock_passage | [-32.75, 174.80, -96.30] | 270.0 | 0.50 | — | 3.0 | in |
| dreamers_rock_passage | [-32.75, 171.80, -96.30] | 270.0 | 0.80 | — | 3.0 | in |
| dreamers_rock_passage | [-39.25, 111.80, -87.60] | 335.0 | 0.50 | — | 3.0 | in |
| dreamers_rock_passage | [-14.25, 121.30, -89.90] | 65.0 | 0.90 | — | 4.5 | in |
| dreamers_rock_passage | [8.75, 144.30, -89.10] | 25.0 | 0.90 | — | 4.5 | in |
| dreamers_rock_passage | [46.25, 184.30, -89.00] | 65.0 | 1.60 | — | 4.5 | in |
| dreamers_rock | [109.25, 238.30, -96.00] | 14.0 | 1.10 | 3.3 | 4.5 | in |
