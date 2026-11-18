# Maraudon: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 40492 WMO faces, 4306 doodads (2847 with no collision hull), 70061 hull faces, 0 terrain faces over 0 tile(s), 31646 water faces swum 1.0 yards under the surface; 2040294 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | purple_entrance | wicked_grotto | shared | 0–11 | 220.1 | 0.0 | 274 | 8.0 | 275 | 0 |
| 1 | wicked_grotto | wicked_grotto | shared | 11–32 | 575.2 | 0.0 | 718 | 8.0 | 719 | 14 |
| 2 | vyletongue_hall_passage | wicked_grotto | shared | 32–40 | 125.8 | 0.0 | 160 | 7.9 | 157 | 3 |
| 3 | vyletongue_hall | wicked_grotto | boss Lord Vyletongue | 40–43 | 71.8 | 0.0 | 90 | 8.0 | 90 | 1 |
| 4 | grotto_crossing | foulspore_cavern | shared | 43–74 | 748.6 | 0.0 | 932 | 8.0 | 936 | 18 |
| 5 | foulspore_pits_passage | foulspore_cavern | shared | 74–84 | 272.2 | 0.0 | 343 | 7.9 | 340 | 7 |
| 6 | foulspore_pits | foulspore_cavern | boss Noxxion | 84–87 | 69.3 | 0.0 | 87 | 8.0 | 87 | 1 |
| 7 | foulspore_north | foulspore_cavern | shared | 87–97 | 256.3 | 0.0 | 320 | 8.0 | 320 | 7 |
| 8 | razorlash_vines_passage | foulspore_cavern | shared | 97–99 | 55.9 | 0.0 | 70 | 8.0 | 70 | 2 |
| 9 | razorlash_vines | foulspore_cavern | boss Razorlash | 99–100 | 71.8 | 0.0 | 90 | 8.0 | 90 | 1 |
| 10 | central_caverns | central_caverns | shared | 100–129 | 539.5 | 0.0 | 676 | 8.0 | 674 | 13 |
| 11 | celebras_grove_passage | central_caverns | shared | 129–136 | 210.0 | 0.0 | 261 | 8.0 | 262 | 4 |
| 12 | celebras_grove | central_caverns | boss Celebras the Cursed | 136–139 | 71.8 | 0.0 | 90 | 8.0 | 90 | 1 |
| 13 | falls_descent | earth_song_falls | shared | 139–164 | 555.6 | 9.5 | 693 | 8.0 | 694 | 8 |
| 14 | landslide_ledge_passage | earth_song_falls | shared | 164–170 | 198.2 | 0.0 | 249 | 8.0 | 248 | 5 |
| 15 | landslide_ledge | earth_song_falls | boss Landslide | 170–173 | 66.6 | 0.0 | 84 | 7.9 | 83 | 1 |
| 16 | falls_west | earth_song_falls | shared | 173–178 | 232.3 | 0.0 | 288 | 8.1 | 290 | 4 |
| 17 | gizlock_camp | earth_song_falls | boss Tinkerer Gizlock | 178–184 | 97.6 | 0.0 | 124 | 7.9 | 122 | 1 |
| 18 | lake_shore | earth_song_falls | shared | 184–194 | 354.3 | 3.8 | 443 | 8.0 | 443 | 5 |
| 19 | rotgrip_lake | earth_song_falls | boss Rotgrip | 194–195 | 6.8 | 7.3 | 9 | 7.6 | 9 | 0 |
| 20 | theradras_falls | earth_song_falls | boss Princess Theradras | 195–197 | 119.8 | 122.8 | 150 | 8.0 | 150 | 0 |
| 21 | exit | earth_song_falls | exit leg | 197–198 | 12.2 | 12.9 | 15 | 8.1 | 15 | 0 |
| | **total** | | | 199 | 4931.6 | 156.4 | 6166 | 8.0 | 6164 | 96 |

**Segments with fights and no clear arena** (they stage where the party is): rotgrip_lake, theradras_falls.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

**Where the walk leaves the floor** (the party slides between the two points; drops are the only way the grid found, links are the config's):

- grotto_crossing: link from [777.56, -229.45, -64.40] to [788.06, -239.95, -66.00], 1.6 yards down
- central_caverns: link from [788.06, -239.95, -66.00] to [777.56, -229.45, -64.40], 1.6 yards up
- falls_descent: link from [657.56, 107.55, -86.80] to [656.56, 107.55, -86.80], 0.0 yards up
- falls_descent: link from [577.06, 33.55, -96.30] to [568.56, -3.45, -96.30], 0.0 yards up
- falls_descent: link from [428.56, -50.45, -104.80] to [425.56, -49.95, -131.60], 26.8 yards down
- falls_west: link from [208.56, -110.45, -129.50] to [168.56, -172.45, -171.80], 42.3 yards down
- lake_shore: link from [108.06, -155.45, -167.00] to [45.56, -36.45, -131.40], 35.6 yards up

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| wicked_grotto | [794.56, -492.95, -39.80] | 335.0 | 0.50 | — | 3.0 | in |
| wicked_grotto | [804.06, -514.95, -41.50] | 250.0 | 2.00 | — | 3.0 | in |
| wicked_grotto | [789.06, -505.45, -53.00] | 45.0 | 0.20 | — | 4.5 | in |
| wicked_grotto | [829.06, -457.45, -56.30] | 45.0 | 0.30 | — | 4.5 | in |
| wicked_grotto | [843.06, -443.45, -56.20] | 45.0 | 0.20 | — | 4.5 | in |
| wicked_grotto | [875.56, -394.45, -52.00] | 90.0 | 0.30 | — | 3.0 | in |
| wicked_grotto | [852.06, -350.95, -52.00] | 180.0 | 0.20 | — | 4.5 | in |
| wicked_grotto | [850.06, -350.95, -52.00] | 180.0 | 0.00 | — | 4.5 | in |
| wicked_grotto | [802.06, -342.95, -51.60] | 135.0 | 0.50 | — | 4.5 | in |
| wicked_grotto | [730.06, -330.95, -50.80] | 160.0 | 0.80 | — | 4.5 | in |
| wicked_grotto | [696.06, -325.95, -52.00] | 180.0 | 0.20 | — | 4.5 | in |
| wicked_grotto | [686.06, -325.95, -52.00] | 200.0 | 1.10 | — | 4.5 | in |
| wicked_grotto | [643.06, -274.45, -53.10] | 90.0 | 0.60 | — | 4.5 | in |
| wicked_grotto | [643.06, -264.45, -52.80] | 90.0 | 0.50 | — | 4.5 | in |
| vyletongue_hall_passage | [648.56, -211.45, -64.30] | 315.0 | 0.10 | — | 4.5 | in |
| vyletongue_hall_passage | [652.56, -209.95, -64.30] | 65.0 | 0.00 | — | 4.5 | in |
| vyletongue_hall_passage | [691.06, -255.95, -53.00] | 20.0 | 1.40 | — | 4.5 | in |
| vyletongue_hall | [746.06, -219.45, -47.70] | 0.0 | 0.10 | 0.0 | 4.5 | in |
| grotto_crossing | [738.56, -218.45, -47.80] | 115.0 | 0.10 | — | 4.5 | in |
| grotto_crossing | [704.56, -195.95, -47.20] | 135.0 | 0.00 | — | 4.5 | in |
| grotto_crossing | [682.56, -174.95, -48.50] | 115.0 | 0.40 | — | 4.5 | in |
| grotto_crossing | [621.06, -132.45, -54.70] | 45.0 | 1.00 | — | 4.5 | in |
| grotto_crossing | [621.06, -131.45, -54.80] | 45.0 | 1.00 | — | 4.5 | in |
| grotto_crossing | [690.56, -106.45, -56.20] | 20.0 | 0.50 | — | 4.5 | in |
| grotto_crossing | [731.56, -106.45, -56.30] | 315.0 | 0.40 | — | 4.5 | in |
| grotto_crossing | [752.56, -127.45, -56.40] | 315.0 | 0.20 | — | 4.5 | in |
| grotto_crossing | [776.56, -151.45, -56.20] | 295.0 | 0.40 | — | 4.5 | in |
| grotto_crossing | [775.56, -215.45, -64.70] | 335.0 | 1.80 | — | 4.5 | in |
| grotto_crossing | [803.06, -246.95, -61.50] | 315.0 | 2.60 | — | 3.0 | in |
| grotto_crossing | [820.06, -248.45, -60.30] | 0.0 | 0.70 | — | 4.5 | in |
| grotto_crossing | [856.06, -234.45, -54.40] | 45.0 | 0.90 | — | 4.5 | in |
| grotto_crossing | [899.06, -203.45, -52.30] | 90.0 | 0.60 | — | 4.5 | in |
| grotto_crossing | [906.06, -165.45, -60.50] | 110.0 | 1.10 | — | 4.5 | in |
| grotto_crossing | [910.56, -122.45, -61.70] | 70.0 | 0.90 | — | 4.5 | in |
| grotto_crossing | [910.56, -106.45, -61.50] | 110.0 | 0.90 | — | 4.5 | in |
| grotto_crossing | [926.06, -59.95, -60.00] | 340.0 | 1.70 | — | 4.5 | in |
| foulspore_pits_passage | [954.56, -76.45, -61.80] | 290.0 | 0.70 | — | 3.0 | in |
| foulspore_pits_passage | [951.06, -132.45, -61.70] | 250.0 | 1.40 | — | 4.5 | in |
| foulspore_pits_passage | [944.06, -149.45, -60.30] | 270.0 | 0.60 | — | 4.5 | in |
| foulspore_pits_passage | [981.56, -188.95, -67.60] | 315.0 | 1.50 | — | 4.5 | in |
| foulspore_pits_passage | [1007.56, -198.45, -67.60] | 315.0 | 0.30 | — | 4.5 | in |
| foulspore_pits_passage | [1051.56, -220.45, -72.10] | 20.0 | 0.70 | — | 4.5 | in |
| foulspore_pits_passage | [1059.56, -220.45, -72.20] | 0.0 | 0.60 | — | 4.5 | in |
| foulspore_pits | [1129.56, -193.95, -80.00] | 68.2 | 0.00 | 0.3 | 4.5 | in |
| foulspore_north | [1129.06, -192.95, -80.00] | 225.0 | 0.00 | — | 4.5 | in |
| foulspore_north | [1067.06, -219.45, -72.70] | 135.0 | 0.80 | — | 4.5 | in |
| foulspore_north | [1057.06, -219.45, -72.20] | 180.0 | 0.70 | — | 4.5 | in |
| foulspore_north | [1008.06, -198.95, -67.60] | 135.0 | 0.20 | — | 4.5 | in |
| foulspore_north | [985.06, -191.95, -67.60] | 135.0 | 0.50 | — | 4.5 | in |
| foulspore_north | [943.56, -148.95, -60.30] | 45.0 | 0.90 | — | 4.5 | in |
| foulspore_north | [949.56, -134.45, -61.40] | 25.0 | 1.40 | — | 4.5 | in |
| razorlash_vines_passage | [955.06, -123.45, -62.50] | 110.0 | 1.10 | — | 4.5 | in |
| razorlash_vines_passage | [963.06, -81.45, -62.20] | 90.0 | 0.90 | — | 4.5 | in |
| razorlash_vines | [978.06, -12.45, -62.50] | 68.2 | 0.00 | 0.3 | 4.5 | in |
| central_caverns | [978.56, -10.45, -62.50] | 225.0 | 0.00 | — | 4.5 | in |
| central_caverns | [929.56, -59.95, -60.50] | 135.0 | 1.90 | — | 4.5 | in |
| central_caverns | [904.56, -86.95, -59.50] | 315.0 | 1.20 | — | 4.5 | in |
| central_caverns | [909.56, -124.95, -61.60] | 250.0 | 1.10 | — | 4.5 | in |
| central_caverns | [904.56, -161.95, -60.40] | 290.0 | 0.50 | — | 4.5 | in |
| central_caverns | [899.56, -202.95, -52.30] | 270.0 | 0.70 | — | 4.5 | in |
| central_caverns | [861.56, -230.95, -54.50] | 205.0 | 1.30 | — | 4.5 | in |
| central_caverns | [855.56, -233.45, -54.50] | 200.0 | 0.90 | — | 4.5 | in |
| central_caverns | [810.56, -248.45, -60.80] | 200.0 | 1.10 | — | 3.0 | in |
| central_caverns | [777.56, -214.45, -64.90] | 135.0 | 1.60 | — | 4.5 | in |
| central_caverns | [802.06, -189.45, -77.10] | 45.0 | 0.40 | — | 4.5 | in |
| central_caverns | [826.06, -197.45, -74.80] | 340.0 | 0.00 | — | 4.5 | in |
| central_caverns | [855.06, -164.95, -88.30] | 90.0 | 1.50 | — | 4.5 | in |
| celebras_grove_passage | [854.56, -156.95, -88.30] | 70.0 | 0.10 | — | 4.5 | in |
| celebras_grove_passage | [852.56, -119.95, -88.50] | 70.0 | 0.10 | — | 4.5 | in |
| celebras_grove_passage | [816.06, -47.95, -88.20] | 135.0 | 0.00 | — | 4.5 | in |
| celebras_grove_passage | [815.06, -46.95, -88.20] | 135.0 | 0.00 | — | 4.5 | in |
| celebras_grove | [745.06, 63.05, -88.10] | 178.6 | 1.50 | 9.6 | 3.0 | in |
| falls_descent | [698.56, 78.55, -88.30] | 135.0 | 0.20 | — | 4.5 | in |
| falls_descent | [698.56, 80.55, -88.30] | 90.0 | 0.20 | — | 4.5 | in |
| falls_descent | [569.56, 100.55, -96.30] | 225.0 | 1.00 | — | 4.5 | in |
| falls_descent | [560.06, 74.55, -96.30] | 270.0 | 0.00 | — | 4.5 | in |
| falls_descent | [571.06, 42.05, -96.30] | 335.0 | 0.00 | — | 4.5 | in |
| falls_descent | [487.06, -50.95, -96.30] | 180.0 | 0.00 | — | 4.5 | in |
| falls_descent | [450.06, -52.95, -96.30] | 180.0 | 0.10 | — | 3.0 | in |
| falls_descent | [401.56, -51.45, -130.90] | 225.0 | 0.00 | — | 4.5 | in |
| landslide_ledge_passage | [394.06, -58.95, -130.90] | 225.0 | 0.00 | — | 4.5 | in |
| landslide_ledge_passage | [330.06, -73.95, -131.00] | 135.0 | 0.00 | — | 4.5 | in |
| landslide_ledge_passage | [327.06, -70.95, -131.00] | 135.0 | 0.00 | — | 4.5 | in |
| landslide_ledge_passage | [287.56, -58.95, -131.00] | 180.0 | 0.00 | — | 4.5 | in |
| landslide_ledge_passage | [245.56, -52.95, -131.00] | 180.0 | 0.00 | — | 4.5 | in |
| landslide_ledge | [259.56, -102.45, -129.60] | 337.4 | 0.10 | 3.5 | 4.5 | in |
| falls_west | [253.06, -97.95, -129.60] | 135.0 | 0.10 | — | 4.5 | in |
| falls_west | [167.56, -187.45, -171.80] | 270.0 | 0.00 | — | 4.5 | in |
| falls_west | [153.56, -238.45, -169.60] | 340.0 | 1.20 | — | 4.5 | in |
| falls_west | [153.06, -240.45, -169.40] | 340.0 | 1.20 | — | 4.5 | in |
| gizlock_camp | [148.06, -312.95, -174.50] | 184.4 | 0.40 | 10.1 | 4.5 | in |
| lake_shore | [167.56, -307.95, -172.70] | 20.0 | 1.50 | — | 3.0 | in |
| lake_shore | [160.56, -282.45, -169.30] | 205.0 | 1.30 | — | 4.5 | in |
| lake_shore | [146.56, -236.95, -169.40] | 110.0 | 1.30 | — | 4.5 | in |
| lake_shore | [139.56, -198.95, -170.50] | 115.0 | 2.50 | — | 4.5 | in |
| lake_shore | [118.56, -171.95, -167.40] | 90.0 | 0.00 | — | 3.0 | in |
