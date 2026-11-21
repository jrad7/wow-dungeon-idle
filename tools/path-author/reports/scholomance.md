# Scholomance: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 25461 WMO faces, 3362 doodads (1511 with no collision hull), 37059 hull faces, 37480 terrain faces over 4 tile(s), 1750 water faces swum 1.0 yards under the surface; 776965 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | entrance | upper_halls | config | 0–3 | 25.3 | 0.0 | 32 | 7.9 | 32 | 0 |
| 1 | upper_halls | upper_halls | config | 3–11 | 201.8 | 0.0 | 252 | 8.0 | 252 | 4 |
| 2 | the_reliquary | the_reliquary | config | 11–19 | 174.5 | 0.0 | 218 | 8.0 | 218 | 4 |
| 3 | jandice_vault | the_reliquary | boss Jandice Barov | 19–23 | 107.0 | 0.0 | 134 | 8.0 | 134 | 1 |
| 4 | kirtonos_brazier_passage | the_reliquary | config | 23–35 | 286.4 | 0.0 | 358 | 8.0 | 358 | 6 |
| 5 | kirtonos_brazier | the_reliquary | boss Kirtonos the Herald | 35–41 | 72.4 | 0.0 | 90 | 8.0 | 90 | 1 |
| 6 | chamber_of_summoning | chamber_of_summoning | config | 41–50 | 263.1 | 0.0 | 329 | 8.0 | 329 | 6 |
| 7 | rattlegore_chamber_passage | chamber_of_summoning | config | 50–55 | 55.6 | 0.0 | 69 | 8.1 | 69 | 2 |
| 8 | rattlegore_chamber | chamber_of_summoning | boss Rattlegore | 55–60 | 71.4 | 0.0 | 89 | 8.0 | 89 | 1 |
| 9 | viewing_hall | upper_halls | config | 60–72 | 261.7 | 0.0 | 327 | 8.0 | 327 | 6 |
| 10 | viewing_room_passage | upper_halls | config | 72–76 | 60.6 | 0.0 | 76 | 8.0 | 76 | 1 |
| 11 | viewing_room | upper_halls | boss Marduk Blackpool | 76–80 | 66.9 | 0.0 | 84 | 8.0 | 84 | 1 |
| 12 | west_halls | upper_halls | config | 80–89 | 125.7 | 0.0 | 157 | 8.0 | 157 | 2 |
| 13 | ras_laboratory | upper_halls | boss Ras Frostwhisper | 89–91 | 85.0 | 0.0 | 106 | 8.0 | 106 | 1 |
| 14 | ossuary_west | great_ossuary | config | 91–108 | 322.7 | 0.0 | 403 | 8.0 | 403 | 6 |
| 15 | malicia_room | great_ossuary | boss Instructor Malicia | 108–113 | 67.4 | 0.0 | 84 | 8.0 | 84 | 1 |
| 16 | ossuary_south | great_ossuary | config | 113–121 | 127.6 | 0.0 | 159 | 8.0 | 159 | 1 |
| 17 | krastinov_room | great_ossuary | boss Doctor Theolen Krastinov | 121–126 | 67.5 | 0.0 | 84 | 8.0 | 84 | 1 |
| 18 | ossuary_east | great_ossuary | config | 126–135 | 129.0 | 0.0 | 161 | 8.0 | 161 | 1 |
| 19 | polkelt_room | great_ossuary | boss Lorekeeper Polkelt | 135–139 | 65.4 | 0.0 | 82 | 8.0 | 82 | 1 |
| 20 | illucia_room_passage | great_ossuary | config | 139–149 | 150.8 | 0.0 | 189 | 8.0 | 189 | 3 |
| 21 | illucia_room | great_ossuary | boss Lady Illucia Barov | 149–154 | 78.7 | 0.0 | 98 | 8.0 | 98 | 1 |
| 22 | lower_ossuary_south | great_ossuary | config | 154–161 | 121.3 | 0.0 | 152 | 8.0 | 152 | 3 |
| 23 | alexei_room | great_ossuary | boss Lord Alexei Barov | 161–164 | 49.9 | 0.0 | 62 | 8.0 | 62 | 1 |
| 24 | lower_ossuary_west | great_ossuary | config | 164–169 | 99.7 | 0.0 | 125 | 8.0 | 125 | 3 |
| 25 | ravenian_room | great_ossuary | boss The Ravenian | 169–171 | 61.7 | 0.0 | 77 | 8.0 | 77 | 1 |
| 26 | gandling_centre | great_ossuary | boss Darkmaster Gandling | 171–173 | 78.3 | 0.0 | 98 | 8.0 | 98 | 1 |
| 27 | exit | great_ossuary | exit leg | 173–174 | 12.2 | 0.0 | 15 | 8.1 | 15 | 0 |
| | **total** | | | 175 | 3289.6 | 0.0 | 4110 | 8.0 | 4110 | 60 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| upper_halls | [201.14, 99.31, 128.50] | 270.0 | 0.00 | — | 4.5 | in |
| upper_halls | [239.64, 41.31, 115.80] | 315.0 | 0.00 | — | 3.0 | in |
| upper_halls | [262.14, 75.31, 110.00] | 90.0 | 0.00 | — | 4.5 | in |
| upper_halls | [262.14, 97.31, 110.00] | 90.0 | 0.00 | — | 4.5 | in |
| the_reliquary | [262.14, 126.31, 110.00] | 90.0 | 0.00 | — | 4.5 | in |
| the_reliquary | [235.14, 153.81, 109.70] | 135.0 | 0.00 | — | 4.5 | in |
| the_reliquary | [252.64, 167.81, 95.90] | 315.0 | 0.00 | — | 4.5 | in |
| the_reliquary | [255.64, 164.81, 95.90] | 0.0 | 0.00 | — | 4.5 | in |
| jandice_vault | [268.14, 92.81, 95.90] | 270.0 | 0.00 | 16.0 | 4.5 | in |
| kirtonos_brazier_passage | [271.64, 93.81, 95.90] | 90.0 | 0.00 | — | 4.5 | in |
| kirtonos_brazier_passage | [279.14, 118.81, 95.90] | 90.0 | 0.00 | — | 3.0 | in |
| kirtonos_brazier_passage | [253.14, 167.31, 95.90] | 135.0 | 0.00 | — | 4.5 | in |
| kirtonos_brazier_passage | [202.64, 175.31, 109.80] | 340.0 | 0.10 | — | 3.0 | outside |
| kirtonos_brazier_passage | [226.64, 161.31, 109.70] | 315.0 | 0.00 | — | 4.5 | in |
| kirtonos_brazier_passage | [268.14, 126.81, 110.00] | 270.0 | 0.00 | — | 4.5 | in |
| kirtonos_brazier | [318.14, 93.81, 101.70] | 0.0 | 0.00 | 4.0 | 4.5 | in |
| chamber_of_summoning | [316.64, 93.81, 101.70] | 180.0 | 0.00 | — | 4.5 | in |
| chamber_of_summoning | [265.64, 120.31, 110.00] | 135.0 | 0.00 | — | 4.5 | in |
| chamber_of_summoning | [229.64, 143.81, 109.70] | 200.0 | 0.00 | — | 4.5 | in |
| chamber_of_summoning | [225.64, 143.81, 109.70] | 180.0 | 0.00 | — | 4.5 | in |
| chamber_of_summoning | [153.64, 153.31, 109.60] | 180.0 | 0.10 | — | 4.5 | in |
| chamber_of_summoning | [128.64, 153.31, 109.60] | 180.0 | 0.00 | — | 4.5 | in |
| rattlegore_chamber_passage | [93.64, 152.31, 109.40] | 180.0 | 0.00 | — | 3.0 | in |
| rattlegore_chamber_passage | [68.64, 177.31, 102.10] | 25.0 | 1.20 | — | 3.0 | in |
| rattlegore_chamber | [136.14, 174.81, 95.60] | 288.4 | 1.40 | 0.3 | 4.5 | in |
| viewing_hall | [101.64, 181.31, 93.10] | 225.0 | 0.40 | — | 4.5 | in |
| viewing_hall | [93.64, 181.31, 93.10] | 180.0 | 0.20 | — | 3.0 | in |
| viewing_hall | [93.64, 152.31, 109.40] | 0.0 | 0.00 | — | 3.0 | outside |
| viewing_hall | [118.64, 152.81, 109.60] | 0.0 | 0.00 | — | 4.5 | in |
| viewing_hall | [153.64, 153.31, 109.60] | 0.0 | 0.10 | — | 4.5 | in |
| viewing_hall | [185.64, 135.81, 109.70] | 315.0 | 0.20 | — | 4.5 | in |
| viewing_room_passage | [182.14, 86.31, 104.80] | 270.0 | 0.10 | — | 4.5 | in |
| viewing_room | [147.14, 110.31, 104.60] | 83.4 | 0.00 | 4.0 | 4.5 | in |
| west_halls | [109.64, 112.81, 99.10] | 180.0 | 2.80 | — | 4.5 | in |
| west_halls | [100.64, 104.81, 97.80] | 225.0 | 1.00 | — | 4.5 | in |
| ras_laboratory | [-18.36, 141.81, 84.00] | 184.4 | 0.00 | 3.5 | 4.5 | in |
| ossuary_west | [-13.86, 141.81, 84.00] | 0.0 | 0.00 | — | 4.5 | in |
| ossuary_west | [28.14, 142.81, 83.60] | 0.0 | 0.00 | — | 4.5 | in |
| ossuary_west | [71.14, 138.31, 83.50] | 295.0 | 1.30 | — | 3.0 | outside |
| ossuary_west | [98.64, 96.31, 97.80] | 290.0 | 1.00 | — | 4.5 | in |
| ossuary_west | [124.64, 71.81, 101.70] | 295.0 | 1.60 | — | 4.5 | in |
| ossuary_west | [141.14, 48.31, 102.80] | 335.0 | 0.50 | — | 3.0 | outside |
| malicia_room | [97.64, -7.19, 85.30] | 175.6 | 0.10 | 9.3 | 3.0 | in |
| ossuary_south | [108.64, -6.19, 85.30] | 0.0 | 0.10 | — | 4.5 | in |
| krastinov_room | [185.64, -87.19, 85.30] | 202.6 | 0.40 | 7.4 | 3.0 | in |
| ossuary_east | [187.64, -65.19, 85.30] | 90.0 | 0.40 | — | 4.5 | in |
| polkelt_room | [267.64, 4.31, 85.30] | 291.8 | 0.40 | 5.9 | 4.5 | outside |
| illucia_room_passage | [252.64, 7.31, 85.10] | 180.0 | 0.40 | — | 3.0 | in |
| illucia_room_passage | [231.64, 7.31, 85.30] | 160.0 | 0.70 | — | 3.0 | in |
| illucia_room_passage | [188.64, -0.19, 75.60] | 45.0 | 0.10 | — | 4.5 | in |
| illucia_room | [263.64, 0.81, 75.30] | 0.0 | 0.80 | 0.5 | 4.5 | in |
| lower_ossuary_south | [223.64, -0.19, 72.70] | 250.0 | 0.00 | — | 3.0 | in |
| lower_ossuary_south | [188.64, -10.69, 75.60] | 225.0 | 0.00 | — | 4.5 | in |
| lower_ossuary_south | [181.14, -42.69, 75.40] | 270.0 | 0.00 | — | 4.5 | in |
| alexei_room | [176.64, -86.69, 70.80] | 274.0 | 0.00 | 2.3 | 3.0 | in |
| lower_ossuary_west | [177.14, -84.69, 70.80] | 115.0 | 0.00 | — | 3.0 | in |
| lower_ossuary_west | [175.64, -13.69, 75.60] | 180.0 | 0.00 | — | 4.5 | in |
| lower_ossuary_west | [170.64, -8.69, 75.60] | 135.0 | 0.00 | — | 4.5 | in |
| ravenian_room | [111.64, -1.19, 75.40] | 163.4 | 0.00 | 5.8 | 4.5 | in |
| gandling_centre | [178.14, -4.19, 75.50] | 338.2 | 0.10 | 0.3 | 4.5 | in |
