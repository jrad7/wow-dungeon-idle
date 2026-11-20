# Lower Blackrock Spire: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 54347 WMO faces, 2784 doodads (1111 with no collision hull), 58659 hull faces, 0 terrain faces over 0 tile(s), 0 water faces swum 1.0 yards under the surface; 670967 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | portal_to_halls | scarshield_halls | shared | 0–15 | 281.4 | 0.0 | 351 | 8.0 | 352 | 0 |
| 1 | scarshield_halls | scarshield_halls | shared | 15–37 | 401.8 | 0.0 | 503 | 8.0 | 502 | 9 |
| 2 | omokk_room | scarshield_halls | boss Highlord Omokk | 37–41 | 107.2 | 0.0 | 134 | 8.0 | 134 | 1 |
| 3 | troll_caves | hordemar_city | shared | 41–54 | 301.4 | 0.0 | 377 | 8.0 | 377 | 6 |
| 4 | voshgajin_cave | hordemar_city | boss Shadow Hunter Vosh'gajin | 54–60 | 97.0 | 0.0 | 121 | 8.0 | 121 | 1 |
| 5 | hordemar_city | hordemar_city | shared | 60–73 | 204.3 | 0.0 | 254 | 8.0 | 255 | 4 |
| 6 | voone_hall | hordemar_city | boss War Master Voone | 73–75 | 41.8 | 0.0 | 54 | 7.7 | 52 | 1 |
| 7 | spider_tunnel | hordemar_city | shared | 75–118 | 571.0 | 0.0 | 715 | 8.0 | 714 | 10 |
| 8 | smolderweb_nest_passage | hordemar_city | shared | 118–126 | 247.8 | 0.0 | 309 | 8.0 | 310 | 6 |
| 9 | smolderweb_nest | hordemar_city | boss Mother Smolderweb | 126–130 | 73.1 | 0.0 | 91 | 8.0 | 91 | 1 |
| 10 | bloodaxe_stairs | bloodaxe_quarters | shared | 130–150 | 371.5 | 0.0 | 464 | 8.0 | 464 | 7 |
| 11 | zigris_quarters | bloodaxe_quarters | boss Quartermaster Zigris | 150–156 | 116.2 | 0.0 | 145 | 8.0 | 145 | 1 |
| 12 | scorpid_pass | bloodaxe_quarters | shared | 156–162 | 143.2 | 0.0 | 177 | 8.1 | 179 | 3 |
| 13 | halycon_den | bloodaxe_quarters | boss Halycon | 162–165 | 39.2 | 0.0 | 51 | 7.7 | 49 | 1 |
| 14 | wyrmthalak_stairs | bloodaxe_quarters | shared | 165–181 | 326.8 | 0.0 | 408 | 8.0 | 408 | 8 |
| 15 | wyrmthalak_balcony_passage | bloodaxe_quarters | shared | 181–184 | 49.0 | 0.0 | 62 | 7.9 | 61 | 2 |
| 16 | wyrmthalak_balcony | bloodaxe_quarters | boss Overlord Wyrmthalak | 184–189 | 67.8 | 0.0 | 85 | 8.0 | 85 | 1 |
| 17 | exit | bloodaxe_quarters | exit leg | 189–190 | 12.2 | 0.0 | 15 | 8.1 | 15 | 0 |
| | **total** | | | 191 | 3452.8 | 0.0 | 4316 | 8.0 | 4314 | 62 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

**Where the walk leaves the floor** (the party slides between the two points; drops are the only way the grid found, links are the config's):

- spider_tunnel: drop from [51.60, -550.23, 31.00] to [54.60, -547.23, 23.50], 7.5 yards down
- spider_tunnel: drop from [62.10, -534.73, 11.40] to [64.60, -537.23, 3.50], 7.9 yards down

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| scarshield_halls | [71.10, -445.23, 40.20] | 335.0 | 2.60 | — | 4.5 | in |
| scarshield_halls | [60.60, -504.73, 29.20] | 225.0 | 0.10 | — | 4.5 | in |
| scarshield_halls | [53.60, -511.73, 29.60] | 205.0 | 0.90 | — | 3.0 | in |
| scarshield_halls | [48.60, -574.73, 30.60] | 205.0 | 0.10 | — | 4.5 | in |
| scarshield_halls | [-1.40, -573.73, 29.20] | 225.0 | 0.70 | — | 4.5 | in |
| scarshield_halls | [-30.40, -568.73, 29.20] | 115.0 | 0.00 | — | 3.0 | in |
| scarshield_halls | [-42.40, -535.73, 29.20] | 90.0 | 0.00 | — | 4.5 | in |
| scarshield_halls | [-42.40, -505.73, 29.20] | 45.0 | 0.60 | — | 4.5 | in |
| scarshield_halls | [-36.90, -432.73, 31.90] | 110.0 | 0.30 | — | 4.5 | in |
| omokk_room | [-21.90, -302.23, 31.70] | 91.8 | 0.00 | 1.0 | 4.5 | in |
| troll_caves | [-21.90, -314.23, 31.70] | 315.0 | 0.10 | — | 3.0 | in |
| troll_caves | [-37.40, -361.23, 31.70] | 270.0 | 0.00 | — | 4.5 | in |
| troll_caves | [-37.40, -382.23, 31.70] | 270.0 | 0.00 | — | 4.5 | in |
| troll_caves | [-36.90, -433.23, 31.90] | 270.0 | 0.60 | — | 4.5 | in |
| troll_caves | [-36.90, -493.23, 29.30] | 270.0 | 0.70 | — | 3.0 | in |
| troll_caves | [-30.40, -462.23, 16.50] | 180.0 | 0.10 | — | 4.5 | in |
| voshgajin_cave | [-108.40, -480.73, 24.30] | 186.6 | 0.00 | 10.1 | 4.5 | in |
| hordemar_city | [-108.90, -481.73, 24.30] | 0.0 | 0.00 | — | 4.5 | in |
| hordemar_city | [-51.40, -482.23, 16.30] | 295.0 | 0.10 | — | 4.5 | in |
| hordemar_city | [-72.40, -489.73, -18.70] | 45.0 | 1.50 | — | 4.5 | outside |
| hordemar_city | [-65.40, -482.73, -18.70] | 45.0 | 0.00 | — | 4.5 | in |
| voone_hall | [-19.40, -457.73, -18.60] | 349.0 | 0.00 | 1.0 | 4.5 | in |
| spider_tunnel | [-21.40, -456.73, -18.60] | 115.0 | 0.00 | — | 4.5 | in |
| spider_tunnel | [-73.40, -484.73, -18.70] | 225.0 | 0.40 | — | 4.5 | in |
| spider_tunnel | [-36.90, -487.23, 16.30] | 45.0 | 0.30 | — | 4.5 | in |
| spider_tunnel | [-34.90, -485.23, 16.30] | 45.0 | 0.90 | — | 4.5 | in |
| spider_tunnel | [0.60, -501.73, 29.10] | 270.0 | 0.10 | — | 3.0 | in |
| spider_tunnel | [-21.40, -524.73, 29.20] | 180.0 | 0.00 | — | 4.5 | in |
| spider_tunnel | [-23.40, -524.73, 29.20] | 180.0 | 0.00 | — | 4.5 | in |
| spider_tunnel | [-36.40, -562.73, 29.20] | 315.0 | 0.00 | — | 4.5 | in |
| spider_tunnel | [0.60, -573.73, 29.20] | 70.0 | 0.70 | — | 4.5 | in |
| spider_tunnel | [52.10, -560.73, 30.60] | 160.0 | 0.40 | — | 4.5 | in |
| smolderweb_nest_passage | [15.10, -494.73, -18.30] | 90.0 | 0.20 | — | 3.0 | in |
| smolderweb_nest_passage | [4.10, -447.23, -18.90] | 180.0 | 0.00 | — | 4.5 | in |
| smolderweb_nest_passage | [-26.40, -419.23, -18.90] | 180.0 | 0.00 | — | 4.5 | in |
| smolderweb_nest_passage | [-79.40, -439.73, -18.90] | 225.0 | 0.00 | — | 4.5 | in |
| smolderweb_nest_passage | [-83.40, -443.73, -18.90] | 225.0 | 0.00 | — | 4.5 | in |
| smolderweb_nest_passage | [-108.90, -487.73, -18.40] | 270.0 | 0.00 | — | 4.5 | in |
| smolderweb_nest | [-125.40, -564.23, 11.50] | 143.5 | 2.80 | 8.4 | 4.5 | in |
| bloodaxe_stairs | [-132.90, -563.23, 11.00] | 25.0 | 2.50 | — | 3.0 | in |
| bloodaxe_stairs | [-137.40, -483.73, 11.50] | 110.0 | 1.60 | — | 3.0 | in |
| bloodaxe_stairs | [-139.40, -469.73, 14.40] | 70.0 | 2.80 | — | 3.0 | outside |
| bloodaxe_stairs | [-103.40, -406.23, 34.00] | 115.0 | 3.00 | — | 4.5 | in |
| bloodaxe_stairs | [-46.90, -382.23, 49.70] | 70.0 | 2.60 | — | 4.5 | in |
| bloodaxe_stairs | [-84.90, -369.23, 55.50] | 180.0 | 1.70 | — | 4.5 | in |
| bloodaxe_stairs | [-123.90, -369.23, 57.40] | 200.0 | 0.70 | — | 4.5 | in |
| zigris_quarters | [-197.40, -458.23, 87.40] | 198.4 | 0.00 | 1.4 | 3.0 | in |
| scorpid_pass | [-197.40, -458.23, 87.40] | 0.0 | 0.00 | — | 3.0 | in |
| scorpid_pass | [-170.40, -372.23, 64.50] | 90.0 | 0.50 | — | 4.5 | in |
| scorpid_pass | [-170.40, -346.23, 64.50] | 90.0 | 0.60 | — | 4.5 | in |
| halycon_den | [-188.40, -334.23, 64.50] | 261.0 | 0.30 | 5.1 | 4.5 | in |
| wyrmthalak_stairs | [-187.40, -333.23, 64.50] | 65.0 | 0.00 | — | 4.5 | in |
| wyrmthalak_stairs | [-126.90, -337.23, 71.00] | 65.0 | 0.00 | — | 4.5 | in |
| wyrmthalak_stairs | [-123.90, -334.23, 71.00] | 65.0 | 0.00 | — | 4.5 | in |
| wyrmthalak_stairs | [-98.90, -320.23, 71.00] | 0.0 | 0.00 | — | 4.5 | in |
| wyrmthalak_stairs | [-54.40, -334.23, 71.00] | 270.0 | 0.00 | — | 4.5 | in |
| wyrmthalak_stairs | [-52.90, -396.23, 77.80] | 270.0 | 0.00 | — | 4.5 | in |
| wyrmthalak_stairs | [-52.90, -403.23, 77.80] | 270.0 | 0.00 | — | 4.5 | in |
| wyrmthalak_stairs | [-53.90, -459.23, 77.90] | 270.0 | 0.00 | — | 4.5 | in |
| wyrmthalak_balcony_passage | [-68.40, -481.23, 78.00] | 225.0 | 0.00 | — | 4.5 | in |
| wyrmthalak_balcony_passage | [-76.90, -516.73, 81.40] | 290.0 | 2.60 | — | 3.0 | in |
| wyrmthalak_balcony | [-25.40, -487.73, 90.70] | 26.6 | 0.20 | 0.4 | 4.5 | in |
