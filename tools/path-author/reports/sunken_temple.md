# The Temple of Atal'Hakkar: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 29080 WMO faces, 373 doodads (45 with no collision hull), 7298 hull faces, 0 terrain faces over 0 tile(s), 1214 water faces swum 1.0 yards under the surface; 617257 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | east_landing | lower_ring | shared | 0–4 | 71.0 | 0.0 | 89 | 8.0 | 89 | 0 |
| 1 | lower_ring | lower_ring | shared | 4–16 | 297.1 | 0.0 | 373 | 8.0 | 371 | 5 |
| 2 | atalalarion_pit | lower_ring | boss Atal'alarion | 16–19 | 60.5 | 0.0 | 74 | 8.2 | 76 | 1 |
| 3 | balcony_stairs | upper_ring | shared | 19–47 | 629.0 | 0.0 | 782 | 8.0 | 786 | 11 |
| 4 | hukku_balcony | upper_ring | boss Hukku | 47–56 | 94.4 | 0.0 | 122 | 7.7 | 118 | 1 |
| 5 | loro_balcony_passage | upper_ring | shared | 56–68 | 243.2 | 0.0 | 303 | 8.0 | 304 | 5 |
| 6 | loro_balcony | upper_ring | boss Loro | 68–75 | 68.6 | 0.0 | 87 | 7.9 | 86 | 1 |
| 7 | gasher_balcony_passage | upper_ring | shared | 75–87 | 189.7 | 0.0 | 237 | 8.0 | 237 | 4 |
| 8 | gasher_balcony | upper_ring | boss Gasher | 87–93 | 69.2 | 0.0 | 87 | 8.0 | 87 | 1 |
| 9 | west_balconies | upper_ring | shared | 93–108 | 271.9 | 0.0 | 338 | 8.0 | 340 | 5 |
| 10 | zolo_balcony | upper_ring | boss Zolo | 108–115 | 75.8 | 0.0 | 96 | 7.9 | 95 | 1 |
| 11 | zullor_balcony_passage | upper_ring | shared | 115–126 | 246.0 | 0.0 | 306 | 8.0 | 307 | 6 |
| 12 | zullor_balcony | upper_ring | boss Zul'Lor | 126–131 | 66.1 | 0.0 | 84 | 7.9 | 83 | 1 |
| 13 | mijan_balcony_passage | upper_ring | shared | 131–141 | 190.2 | 0.0 | 237 | 8.0 | 238 | 5 |
| 14 | mijan_balcony | upper_ring | boss Mijan | 141–147 | 70.5 | 0.0 | 89 | 7.9 | 88 | 1 |
| 15 | chosen_descent | lair_of_the_chosen | shared | 147–184 | 893.8 | 0.0 | 1121 | 8.0 | 1117 | 19 |
| 16 | lair_of_the_chosen_passage | lair_of_the_chosen | shared | 184–187 | 66.6 | 0.0 | 83 | 8.0 | 83 | 2 |
| 17 | lair_of_the_chosen | lair_of_the_chosen | boss Jammal'an the Prophet and Ogom the Wretched | 187–191 | 77.7 | 0.0 | 95 | 8.2 | 97 | 1 |
| 18 | nightmare_halls | nightmare_halls | shared | 191–199 | 292.9 | 0.0 | 367 | 8.0 | 366 | 7 |
| 19 | dragon_walk | nightmare_halls | boss Dreamscythe and Weaver | 199–201 | 48.6 | 0.0 | 60 | 8.1 | 61 | 1 |
| 20 | sanctum_approach | nightmare_halls | shared | 201–205 | 174.9 | 0.0 | 219 | 8.0 | 219 | 4 |
| 21 | eternal_flames | nightmare_halls | config | 205–207 | 40.1 | 0.0 | 50 | 8.0 | 50 | 0 |
| 22 | avatar_altar | nightmare_halls | boss Avatar of Hakkar | 207–208 | 11.0 | 0.0 | 14 | 7.9 | 14 | 1 |
| 23 | west_lair_passage | nightmare_halls | shared | 208–215 | 310.6 | 0.0 | 386 | 8.0 | 388 | 8 |
| 24 | west_lair | nightmare_halls | boss Morphaz and Hazzas | 215–216 | 66.5 | 0.0 | 85 | 7.8 | 83 | 1 |
| 25 | eranikus_lair | nightmare_halls | boss Shade of Eranikus | 216–218 | 107.7 | 0.0 | 135 | 8.0 | 135 | 1 |
| 26 | exit | nightmare_halls | exit leg | 218–219 | 12.2 | 0.0 | 15 | 8.1 | 15 | 0 |
| | **total** | | | 220 | 4745.9 | 0.0 | 5934 | 8.0 | 5933 | 93 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| lower_ring | [-330.39, 147.55, -160.00] | 70.0 | 3.00 | — | 3.0 | in |
| lower_ring | [-294.89, 116.55, -173.00] | 225.0 | 0.10 | — | 4.5 | outside |
| lower_ring | [-296.89, 112.55, -173.00] | 270.0 | 0.00 | — | 4.5 | in |
| lower_ring | [-368.89, 97.55, -172.90] | 160.0 | 0.00 | — | 4.5 | in |
| lower_ring | [-374.89, 97.55, -172.90] | 180.0 | 0.00 | — | 4.5 | in |
| atalalarion_pit | [-463.39, 95.05, -189.70] | 180.0 | 0.00 | 0.0 | 4.5 | in |
| balcony_stairs | [-465.89, 95.05, -189.70] | 0.0 | 0.00 | — | 4.5 | in |
| balcony_stairs | [-385.89, 97.55, -172.90] | 0.0 | 0.00 | — | 4.5 | in |
| balcony_stairs | [-381.89, 97.55, -172.90] | 0.0 | 0.00 | — | 4.5 | in |
| balcony_stairs | [-299.89, 97.55, -173.00] | 20.0 | 0.10 | — | 3.0 | in |
| balcony_stairs | [-296.89, 112.55, -173.00] | 90.0 | 0.00 | — | 4.5 | in |
| balcony_stairs | [-330.39, 147.55, -160.00] | 250.0 | 3.00 | — | 3.0 | in |
| balcony_stairs | [-331.39, 148.05, -132.50] | 245.0 | 2.20 | — | 3.0 | in |
| balcony_stairs | [-345.39, 116.05, -131.80] | 225.0 | 0.00 | — | 4.5 | in |
| balcony_stairs | [-358.89, 89.05, -131.80] | 180.0 | 0.00 | — | 4.5 | in |
| balcony_stairs | [-355.39, 21.55, -108.90] | 180.0 | 0.00 | — | 3.0 | outside |
| balcony_stairs | [-364.39, 62.55, -89.10] | 25.0 | 0.00 | — | 3.0 | outside |
| hukku_balcony | [-405.39, 59.05, -67.00] | 110.0 | 1.00 | 1.7 | 4.5 | in |
| loro_balcony_passage | [-405.39, 60.05, -67.00] | 250.0 | 0.70 | — | 4.5 | in |
| loro_balcony_passage | [-377.89, 28.05, -69.30] | 25.0 | 0.00 | — | 3.0 | in |
| loro_balcony_passage | [-413.39, 13.55, -53.90] | 225.0 | 0.00 | — | 4.5 | in |
| loro_balcony_passage | [-456.39, 1.55, -53.90] | 180.0 | 0.00 | — | 3.0 | in |
| loro_balcony_passage | [-503.39, 7.05, -53.90] | 180.0 | 0.00 | — | 4.5 | in |
| loro_balcony | [-468.89, 25.55, -66.70] | 348.7 | 1.20 | 2.1 | 4.5 | in |
| gasher_balcony_passage | [-469.89, 24.55, -66.70] | 270.0 | 1.00 | — | 4.5 | in |
| gasher_balcony_passage | [-558.89, 69.55, -53.90] | 90.0 | 0.60 | — | 4.5 | in |
| gasher_balcony_passage | [-560.89, 71.55, -53.90] | 115.0 | 0.60 | — | 3.0 | in |
| gasher_balcony_passage | [-587.89, 44.55, -69.30] | 0.0 | 0.00 | — | 3.0 | in |
| gasher_balcony | [-529.39, 61.05, -66.70] | 270.0 | 1.10 | 2.1 | 4.5 | in |
| west_balconies | [-528.39, 60.05, -66.70] | 135.0 | 0.60 | — | 4.5 | in |
| west_balconies | [-586.39, 44.55, -69.30] | 180.0 | 0.00 | — | 3.0 | in |
| west_balconies | [-564.39, 85.05, -53.90] | 90.0 | 0.00 | — | 4.5 | in |
| west_balconies | [-542.39, 154.05, -54.00] | 70.0 | 0.10 | — | 4.5 | in |
| west_balconies | [-533.39, 167.05, -54.00] | 65.0 | 0.00 | — | 3.0 | in |
| zolo_balcony | [-528.89, 131.55, -66.70] | 270.0 | 0.80 | 1.5 | 4.5 | in |
| zullor_balcony_passage | [-528.89, 130.55, -66.70] | 70.0 | 0.50 | — | 4.5 | in |
| zullor_balcony_passage | [-558.39, 162.55, -69.40] | 160.0 | 0.00 | — | 3.0 | in |
| zullor_balcony_passage | [-529.39, 176.05, -54.00] | 340.0 | 0.10 | — | 3.0 | in |
| zullor_balcony_passage | [-523.39, 176.05, -54.00] | 45.0 | 0.00 | — | 4.5 | in |
| zullor_balcony_passage | [-445.39, 185.55, -53.90] | 0.0 | 0.00 | — | 3.0 | in |
| zullor_balcony_passage | [-434.39, 185.55, -53.90] | 0.0 | 0.00 | — | 4.5 | in |
| zullor_balcony | [-465.89, 166.55, -66.60] | 218.4 | 1.00 | 1.6 | 4.5 | in |
| mijan_balcony_passage | [-466.89, 166.55, -66.70] | 65.0 | 0.40 | — | 4.5 | in |
| mijan_balcony_passage | [-395.89, 155.55, -53.90] | 295.0 | 0.00 | — | 3.0 | in |
| mijan_balcony_passage | [-375.39, 121.55, -53.90] | 295.0 | 0.00 | — | 4.5 | in |
| mijan_balcony_passage | [-373.39, 119.55, -53.90] | 295.0 | 0.00 | — | 3.0 | in |
| mijan_balcony_passage | [-346.39, 145.55, -69.40] | 180.0 | 0.00 | — | 3.0 | in |
| mijan_balcony | [-404.89, 130.05, -66.90] | 146.3 | 0.80 | 1.2 | 4.5 | in |
| chosen_descent | [-405.89, 130.55, -66.90] | 315.0 | 0.50 | — | 4.5 | in |
| chosen_descent | [-345.39, 157.05, -69.40] | 110.0 | 0.00 | — | 3.0 | in |
| chosen_descent | [-348.39, 160.05, -69.40] | 135.0 | 0.20 | — | 3.0 | in |
| chosen_descent | [-386.39, 169.05, -89.20] | 245.0 | 0.20 | — | 3.0 | outside |
| chosen_descent | [-346.89, 154.05, -109.00] | 90.0 | 0.00 | — | 3.0 | outside |
| chosen_descent | [-387.39, 166.55, -128.80] | 270.0 | 0.10 | — | 3.0 | outside |
| chosen_descent | [-378.89, 135.55, -131.80] | 0.0 | 0.00 | — | 4.5 | in |
| chosen_descent | [-368.89, 129.05, -131.80] | 315.0 | 0.00 | — | 3.0 | in |
| chosen_descent | [-348.39, 90.55, -131.80] | 250.0 | 0.00 | — | 4.5 | in |
| chosen_descent | [-331.39, 44.55, -130.40] | 270.0 | 2.10 | — | 3.0 | in |
| chosen_descent | [-296.39, 77.05, -91.40] | 160.0 | 0.00 | — | 4.5 | in |
| chosen_descent | [-296.39, 79.05, -91.40] | 110.0 | 0.00 | — | 4.5 | in |
| chosen_descent | [-364.89, 91.05, -90.80] | 200.0 | 0.00 | — | 3.0 | in |
| chosen_descent | [-388.89, 88.05, -90.80] | 200.0 | 0.00 | — | 3.0 | in |
| chosen_descent | [-441.89, 50.05, -91.30] | 225.0 | 0.40 | — | 4.5 | in |
| chosen_descent | [-449.89, 42.05, -91.20] | 225.0 | 0.30 | — | 4.5 | in |
| chosen_descent | [-497.39, 18.55, -90.80] | 270.0 | 0.00 | — | 3.0 | in |
| chosen_descent | [-518.89, -18.45, -90.80] | 270.0 | 0.00 | — | 3.0 | in |
| chosen_descent | [-529.39, -40.45, -90.80] | 245.0 | 0.00 | — | 3.0 | in |
| lair_of_the_chosen_passage | [-536.39, -47.45, -90.80] | 225.0 | 0.00 | — | 3.0 | in |
| lair_of_the_chosen_passage | [-499.39, -73.45, -90.80] | 20.0 | 0.00 | — | 4.5 | in |
| lair_of_the_chosen | [-445.39, -85.95, -90.80] | 0.0 | 0.10 | 16.2 | 4.5 | in |
| nightmare_halls | [-445.89, -73.45, -90.80] | 180.0 | 0.00 | — | 4.5 | in |
| nightmare_halls | [-460.89, -73.45, -90.80] | 180.0 | 0.00 | — | 4.5 | in |
| nightmare_halls | [-505.89, -73.45, -90.80] | 180.0 | 0.00 | — | 3.0 | in |
| nightmare_halls | [-533.89, -41.45, -90.80] | 90.0 | 0.00 | — | 4.5 | in |
| nightmare_halls | [-524.39, -20.45, -90.80] | 90.0 | 0.00 | — | 4.5 | in |
| nightmare_halls | [-507.39, 17.55, -90.80] | 90.0 | 0.00 | — | 4.5 | in |
| nightmare_halls | [-498.39, 69.55, -90.90] | 110.0 | 0.70 | — | 4.5 | in |
| dragon_walk | [-455.89, 130.55, -91.20] | 346.3 | 0.90 | 2.9 | 4.5 | in |
| sanctum_approach | [-444.89, 155.05, -91.00] | 110.0 | 0.40 | — | 4.5 | in |
| sanctum_approach | [-436.89, 170.05, -90.80] | 90.0 | 0.00 | — | 3.0 | in |
| sanctum_approach | [-415.39, 208.05, -90.80] | 90.0 | 0.00 | — | 3.0 | in |
| sanctum_approach | [-393.39, 247.05, -90.80] | 90.0 | 0.00 | — | 3.0 | in |
| avatar_altar | [-466.89, 270.55, -90.40] | 90.0 | 0.10 | 0.5 | 4.5 | in |
| west_lair_passage | [-469.39, 272.55, -90.40] | 180.0 | 0.10 | — | 4.5 | in |
| west_lair_passage | [-539.89, 257.05, -90.80] | 270.0 | 0.00 | — | 4.5 | in |
| west_lair_passage | [-540.89, 235.55, -90.80] | 270.0 | 0.00 | — | 4.5 | in |
| west_lair_passage | [-533.89, 187.55, -90.90] | 270.0 | 0.00 | — | 3.0 | in |
| west_lair_passage | [-515.89, 157.55, -90.80] | 315.0 | 0.00 | — | 3.0 | in |
| west_lair_passage | [-551.89, 106.05, -90.80] | 160.0 | 0.00 | — | 4.5 | in |
| west_lair_passage | [-554.89, 106.05, -90.80] | 180.0 | 0.00 | — | 4.5 | in |
| west_lair_passage | [-598.89, 106.05, -90.80] | 180.0 | 0.00 | — | 4.5 | in |
| west_lair | [-669.39, 74.05, -90.80] | 201.8 | 0.00 | 0.3 | 4.5 | in |
| eranikus_lair | [-660.89, -31.45, -90.80] | 291.8 | 0.00 | 0.3 | 4.5 | in |
