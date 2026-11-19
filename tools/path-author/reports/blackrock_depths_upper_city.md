# Blackrock Depths: Upper City: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 79163 WMO faces, 2268 doodads (723 with no collision hull), 45248 hull faces, 0 terrain faces over 0 tile(s), 0 water faces swum 1.0 yards under the surface; 2043515 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | portal_to_lock | the_manufactory | config | 0–21 | 411.0 | 0.0 | 514 | 8.0 | 514 | 0 |
| 1 | west_garrison | the_manufactory | shared | 21–27 | 144.8 | 0.0 | 181 | 8.0 | 181 | 3 |
| 2 | angerforge_garrison | the_manufactory | boss General Angerforge | 27–32 | 63.8 | 0.0 | 80 | 8.0 | 80 | 1 |
| 3 | manufactory | the_manufactory | shared | 32–40 | 169.5 | 0.0 | 212 | 8.0 | 212 | 4 |
| 4 | argelmach_workshop | the_manufactory | boss Golem Lord Argelmach | 40–41 | 57.2 | 0.0 | 72 | 7.9 | 72 | 1 |
| 5 | guzzler_approach | grim_guzzler | shared | 41–46 | 198.2 | 0.0 | 248 | 8.0 | 248 | 5 |
| 6 | ribbly_bar | grim_guzzler | boss Ribbly Screwspigot | 46–48 | 49.0 | 0.0 | 61 | 8.0 | 61 | 1 |
| 7 | hurley_keg | grim_guzzler | boss Hurley Blackbreath | 48–49 | 28.8 | 0.0 | 36 | 8.0 | 36 | 1 |
| 8 | plugger_bar_passage | grim_guzzler | shared | 49–54 | 86.1 | 0.0 | 108 | 8.0 | 108 | 3 |
| 9 | plugger_bar | grim_guzzler | boss Plugger Spazzring | 54–76 | 76.7 | 0.0 | 95 | 8.1 | 96 | 1 |
| 10 | chamber_passage | imperial_seat | shared | 76–88 | 169.0 | 0.0 | 212 | 8.0 | 211 | 4 |
| 11 | flamelash_chamber | imperial_seat | boss Ambassador Flamelash | 88–90 | 57.2 | 0.0 | 71 | 8.1 | 72 | 1 |
| 12 | tomb_passage | imperial_seat | shared | 90–97 | 243.1 | 0.0 | 303 | 8.0 | 304 | 6 |
| 13 | tomb_of_the_seven | imperial_seat | boss Anger'rel and Seeth'rel | 97–101 | 64.2 | 0.0 | 81 | 7.9 | 80 | 1 |
| 14 | doomrel_tomb | imperial_seat | boss Doom'rel | 101–104 | 92.0 | 0.0 | 115 | 8.0 | 115 | 1 |
| 15 | lyceum | imperial_seat | shared | 104–116 | 364.5 | 0.0 | 453 | 8.0 | 456 | 9 |
| 16 | iron_hall | imperial_seat | boss Magmus | 116–117 | 67.1 | 0.0 | 86 | 7.8 | 84 | 1 |
| 17 | throne_hall | imperial_seat | shared | 117–120 | 133.8 | 0.0 | 165 | 8.1 | 167 | 3 |
| 18 | throne_room | imperial_seat | boss Emperor Dagran Thaurissan | 120–126 | 57.1 | 0.0 | 74 | 7.7 | 71 | 1 |
| 19 | exit | imperial_seat | config | 126–132 | 36.4 | 0.0 | 46 | 7.9 | 46 | 0 |
| | **total** | | | 133 | 2569.5 | 0.0 | 3213 | 8.0 | 3214 | 47 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

**Where the walk leaves the floor** (the party slides between the two points; drops are the only way the grid found, links are the config's):

- plugger_bar: drop from [873.68, -175.40, -41.80] to [878.18, -179.90, -42.90], 1.1 yards down
- chamber_passage: drop from [888.18, -177.90, -42.90] to [888.18, -180.40, -43.90], 1.0 yards down

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| west_garrison | [761.18, -61.90, -46.20] | 90.0 | 0.00 | — | 3.0 | in |
| west_garrison | [734.18, -12.90, -46.10] | 155.0 | 0.20 | — | 3.0 | in |
| west_garrison | [703.68, 18.10, -45.40] | 110.0 | 0.20 | — | 4.5 | in |
| angerforge_garrison | [658.18, 29.10, -60.00] | 251.3 | 0.00 | 6.9 | 4.5 | in |
| manufactory | [662.68, 32.10, -60.00] | 45.0 | 0.00 | — | 4.5 | in |
| manufactory | [707.68, 21.10, -45.40] | 0.0 | 0.00 | — | 4.5 | in |
| manufactory | [708.68, 21.10, -45.40] | 0.0 | 0.00 | — | 4.5 | in |
| manufactory | [761.18, 21.10, -53.60] | 20.0 | 0.00 | — | 4.5 | in |
| argelmach_workshop | [843.18, 17.60, -53.70] | 336.8 | 0.10 | 0.8 | 4.5 | in |
| guzzler_approach | [843.18, 16.10, -53.70] | 180.0 | 0.10 | — | 4.5 | in |
| guzzler_approach | [805.18, -5.90, -53.60] | 270.0 | 0.20 | — | 3.0 | in |
| guzzler_approach | [824.68, -65.90, -54.00] | 315.0 | 0.50 | — | 3.0 | in |
| guzzler_approach | [827.18, -71.90, -54.20] | 200.0 | 0.20 | — | 3.0 | in |
| guzzler_approach | [838.68, -109.90, -53.90] | 250.0 | 0.40 | — | 4.5 | in |
| ribbly_bar | [871.68, -162.40, -49.70] | 301.8 | 0.90 | 6.2 | 4.5 | in |
| hurley_keg | [860.18, -151.90, -49.70] | 153.4 | 0.00 | 1.5 | 4.5 | in |
| plugger_bar_passage | [852.68, -153.40, -49.70] | 225.0 | 0.00 | — | 4.5 | in |
| plugger_bar_passage | [856.68, -212.40, -43.70] | 65.0 | 0.10 | — | 3.0 | in |
| plugger_bar_passage | [857.18, -211.40, -43.70] | 90.0 | 0.90 | — | 3.0 | in |
| plugger_bar | [886.18, -186.90, -43.70] | 77.5 | 1.10 | 6.3 | 4.5 | in |
| chamber_passage | [886.18, -190.40, -43.70] | 225.0 | 0.00 | — | 4.5 | in |
| chamber_passage | [891.68, -225.90, -49.90] | 315.0 | 1.70 | — | 3.0 | in |
| chamber_passage | [913.68, -228.90, -50.10] | 0.0 | 0.50 | — | 3.0 | in |
| chamber_passage | [935.68, -233.90, -50.00] | 45.0 | 0.30 | — | 3.0 | in |
| flamelash_chamber | [1002.68, -232.40, -61.90] | 317.1 | 0.40 | 6.6 | 4.5 | in |
| tomb_passage | [1030.18, -220.90, -61.70] | 0.0 | 0.20 | — | 4.5 | in |
| tomb_passage | [1054.18, -197.90, -62.70] | 115.0 | 0.80 | — | 4.5 | in |
| tomb_passage | [1088.18, -163.90, -65.30] | 45.0 | 0.00 | — | 4.5 | in |
| tomb_passage | [1127.18, -147.40, -74.30] | 315.0 | 0.00 | — | 4.5 | in |
| tomb_passage | [1174.18, -164.90, -74.30] | 0.0 | 0.60 | — | 4.5 | in |
| tomb_passage | [1184.18, -166.90, -74.30] | 0.0 | 0.00 | — | 3.0 | in |
| tomb_of_the_seven | [1221.68, -217.90, -85.60] | 204.8 | 0.00 | 4.2 | 4.5 | in |
| doomrel_tomb | [1276.68, -278.40, -78.20] | 318.4 | 0.00 | 3.0 | 4.5 | in |
| lyceum | [1273.18, -303.90, -78.10] | 315.0 | 0.00 | — | 4.5 | in |
| lyceum | [1276.18, -306.90, -78.10] | 315.0 | 0.00 | — | 3.0 | in |
| lyceum | [1315.68, -351.90, -92.00] | 315.0 | 0.00 | — | 4.5 | in |
| lyceum | [1329.18, -376.90, -92.00] | 315.0 | 0.10 | — | 4.5 | in |
| lyceum | [1331.18, -441.90, -92.00] | 290.0 | 0.00 | — | 4.5 | in |
| lyceum | [1331.18, -458.90, -92.00] | 290.0 | 0.00 | — | 4.5 | in |
| lyceum | [1350.18, -521.90, -92.00] | 315.0 | 0.00 | — | 3.0 | in |
| lyceum | [1368.18, -564.90, -92.00] | 270.0 | 0.00 | — | 4.5 | in |
| lyceum | [1368.68, -583.90, -92.00] | 270.0 | 0.00 | — | 4.5 | in |
| iron_hall | [1379.68, -656.90, -92.00] | 291.8 | 0.00 | 0.3 | 4.5 | in |
| throne_hall | [1380.68, -659.90, -92.00] | 270.0 | 0.00 | — | 4.5 | in |
| throne_hall | [1378.68, -725.40, -92.70] | 270.0 | 0.00 | — | 4.5 | in |
| throne_hall | [1378.68, -748.40, -92.70] | 270.0 | 0.00 | — | 4.5 | in |
| throne_room | [1381.18, -841.90, -87.70] | 180.0 | 0.60 | 11.0 | 3.0 | outside |
