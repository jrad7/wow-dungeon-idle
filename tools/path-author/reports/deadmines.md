# Deadmines: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 12 WMO placement(s), 28872 WMO faces, 784 doodads (168 with no collision hull), 18460 hull faces, 58254 terrain faces over 4 tile(s), 4482 water faces swum 1.0 yards under the surface; 887491 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | mine_entrance | entry | shared | 0–10 | 160.4 | 0.0 | 199 | 8.1 | 201 | 0 |
| 1 | rhahkzor_hall | mine | boss Rhahk'Zor | 10–14 | 66.7 | 0.0 | 85 | 7.9 | 83 | 1 |
| 2 | mast_room | mine | shared | 14–19 | 119.6 | 0.0 | 149 | 8.0 | 149 | 3 |
| 3 | sneeds_workshop | mine | boss Sneed's Shredder | 19–23 | 50.9 | 0.0 | 64 | 8.0 | 64 | 1 |
| 4 | goblin_foundry | foundry | shared | 23–37 | 266.3 | 0.0 | 331 | 8.0 | 333 | 4 |
| 5 | gilnid_approach | foundry | boss Gilnid | 37–44 | 76.4 | 0.0 | 97 | 7.9 | 96 | 1 |
| 6 | cove_path | cove | shared | 44–59 | 253.9 | 0.0 | 317 | 8.0 | 317 | 6 |
| 7 | smite_approach | cove | boss Mr. Smite | 59–63 | 89.1 | 0.0 | 111 | 8.0 | 111 | 1 |
| 8 | ship_deck | cove | shared | 63–78 | 191.0 | 0.0 | 239 | 8.0 | 239 | 4 |
| 9 | greenskin_approach | cove | boss Captain Greenskin | 78–83 | 51.6 | 0.0 | 65 | 7.9 | 65 | 1 |
| 10 | vancleef_approach | cove | boss Edwin VanCleef | 83–85 | 25.4 | 0.0 | 32 | 8.0 | 32 | 1 |
| 11 | cookies_galley_passage | cove | shared | 85–106 | 325.6 | 0.0 | 407 | 8.0 | 407 | 4 |
| 12 | cookies_galley | cove | boss Cookie | 106–109 | 71.9 | 0.0 | 90 | 8.0 | 90 | 1 |
| 13 | exit | cove | exit leg | 109–110 | 11.7 | 0.0 | 15 | 7.8 | 15 | 0 |
| | **total** | | | 111 | 1760.7 | 0.0 | 2201 | 8.0 | 2202 | 28 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by nine across, 3 yards either side of the middle; a narrow arena has only the middle 1.5 either side clear, all a row of three needs, and its outer places take the nearest clear height. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| rhahkzor_hall | [-192.37, -446.91, 54.40] | 274.4 | 1.10 | 3.5 | all | in |
| mast_room | [-188.37, -482.41, 54.10] | 270.0 | 0.00 | — | all | in |
| mast_room | [-188.37, -499.41, 53.20] | 225.0 | 1.10 | — | all | in |
| mast_room | [-252.37, -482.41, 49.50] | 180.0 | 0.00 | — | all | in |
| sneeds_workshop | [-289.37, -508.91, 49.90] | 250.0 | 1.10 | 1.6 | all | in |
| goblin_foundry | [-290.37, -549.91, 49.50] | 270.0 | 0.00 | — | all | in |
| goblin_foundry | [-292.87, -564.91, 49.10] | 270.0 | 0.90 | — | all | in |
| goblin_foundry | [-273.37, -584.41, 50.50] | 45.0 | 1.20 | — | all | in |
| goblin_foundry | [-253.37, -579.91, 51.20] | 0.0 | 0.00 | — | all | in |
| gilnid_approach | [-178.87, -574.91, 19.40] | 308.4 | 0.40 | 2.9 | all | in |
| cove_path | [-155.87, -579.91, 19.40] | 0.0 | 0.00 | — | all | in |
| cove_path | [-127.87, -624.41, 13.10] | 270.0 | 0.80 | — | all | in |
| cove_path | [-106.87, -657.41, 7.50] | 315.0 | 0.40 | — | all | in |
| cove_path | [-103.87, -660.41, 7.50] | 315.0 | 0.00 | — | all | in |
| cove_path | [-93.87, -702.41, 8.90] | 270.0 | 0.40 | — | all | in |
| cove_path | [-50.87, -729.41, 9.30] | 0.0 | 0.50 | — | all | in |
| smite_approach | [-23.87, -803.41, 19.50] | 125.5 | 0.60 | 4.6 | narrow | in |
| ship_deck | [-97.37, -787.91, 17.10] | 200.0 | 0.20 | — | all | in |
| ship_deck | [-86.37, -781.41, 26.70] | 250.0 | 0.90 | — | all | in |
| ship_deck | [-87.87, -783.41, 26.70] | 225.0 | 0.90 | — | all | in |
| ship_deck | [-66.87, -791.91, 39.70] | 0.0 | 0.70 | — | all | in |
| greenskin_approach | [-66.37, -808.91, 41.10] | 158.2 | 1.20 | 0.4 | all | in |
| vancleef_approach | [-76.87, -819.91, 40.10] | 180.0 | 1.00 | 7.5 | all | in |
| cookies_galley_passage | [-67.87, -817.41, 40.90] | 90.0 | 0.60 | — | all | in |
| cookies_galley_passage | [-59.37, -790.91, 39.20] | 200.0 | 1.10 | — | all | in |
| cookies_galley_passage | [-87.37, -782.91, 26.70] | 45.0 | 0.90 | — | all | in |
| cookies_galley_passage | [-108.87, -789.41, 17.30] | 315.0 | 1.80 | — | all | in |
| cookies_galley | [-104.37, -847.91, 17.10] | 151.4 | 0.30 | 3.3 | all | in |
