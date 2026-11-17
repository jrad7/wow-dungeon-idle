# Scarlet Monastery: Armory: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 26589 WMO faces, 919 doodads (343 with no collision hull), 18890 hull faces, 20938 terrain faces over 2 tile(s), 0 water faces swum 1.0 yards under the surface; 427983 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | armory_gate | training_grounds | shared | 0–4 | 52.5 | 0.0 | 66 | 8.0 | 66 | 0 |
| 1 | training_grounds | training_grounds | shared | 4–7 | 81.1 | 0.0 | 99 | 8.2 | 101 | 0 |
| 2 | drill_yard | training_grounds | shared | 7–11 | 63.1 | 0.0 | 78 | 8.1 | 79 | 2 |
| 3 | stair_to_the_armoury | footmans_armory | shared | 11–13 | 43.2 | 0.0 | 53 | 8.1 | 54 | 1 |
| 4 | footmans_armory | footmans_armory | shared | 13–17 | 79.0 | 0.0 | 98 | 8.1 | 99 | 2 |
| 5 | stair_up | crusaders_armory | shared | 17–20 | 41.3 | 0.0 | 52 | 7.9 | 52 | 1 |
| 6 | crusaders_armory | crusaders_armory | shared | 20–25 | 82.1 | 0.0 | 104 | 7.9 | 103 | 2 |
| 7 | crusaders_far_hall | crusaders_armory | shared | 25–29 | 73.0 | 0.0 | 89 | 8.2 | 91 | 2 |
| 8 | hall_of_champions | hall_of_champions | shared | 29–33 | 52.6 | 0.0 | 68 | 7.7 | 66 | 0 |
| 9 | herod_approach | hall_of_champions | boss Herod | 33–36 | 28.0 | 0.0 | 37 | 7.6 | 35 | 1 |
| 10 | exit | hall_of_champions | exit leg | 36–37 | 9.2 | 0.0 | 12 | 7.7 | 12 | 0 |
| | **total** | | | 38 | 605.1 | 0.0 | 756 | 8.0 | 758 | 11 |

**Segments with fights and no clear arena** (they stage where the party is): training_grounds, hall_of_champions.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| drill_yard | [1751.35, -371.08, 8.10] | 270.0 | 0.00 | — | 4.5 | in |
| drill_yard | [1765.85, -384.58, 8.10] | 0.0 | 0.00 | — | 4.5 | in |
| stair_to_the_armoury | [1776.85, -395.58, 8.10] | 270.0 | 0.00 | — | 4.5 | in |
| footmans_armory | [1802.85, -418.58, 8.10] | 270.0 | 0.00 | — | 4.5 | in |
| footmans_armory | [1850.35, -420.58, 18.70] | 90.0 | 0.00 | — | 4.5 | in |
| stair_up | [1875.85, -394.58, 18.70] | 270.0 | 0.00 | — | 4.5 | in |
| crusaders_armory | [1903.35, -382.58, 18.70] | 90.0 | 0.00 | — | 3.0 | in |
| crusaders_armory | [1925.85, -368.58, 18.10] | 270.0 | 0.00 | — | 4.5 | in |
| crusaders_far_hall | [1927.35, -400.58, 18.10] | 270.0 | 0.00 | — | 3.0 | in |
| crusaders_far_hall | [1928.35, -422.58, 18.10] | 270.0 | 0.00 | — | 3.0 | in |
| herod_approach | [1964.35, -430.08, 6.20] | 288.4 | 0.00 | 1.4 | 4.5 | in |
