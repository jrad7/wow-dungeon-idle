# Deadmines: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 12 WMO placement(s), 28872 WMO faces, 784 doodads (168 with no collision hull), 18460 hull faces, 58254 terrain faces over 4 tile(s), 4482 water faces swum 1.0 yards under the surface; 887491 nav nodes.

`length_ticks` at 8.0 yards a second is what task 4.7.2 writes into `dungeon.json` (ADR-0047 D6).

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | mine_entrance | entry | shared | 0–10 | 149.4 | 0.0 | 150 | 10.0 | 187 | 0 |
| 1 | rhahkzor_hall | mine | boss Rhahk'Zor | 10–15 | 77.8 | 0.0 | 80 | 9.7 | 97 | 1 |
| 2 | mast_room | mine | shared | 15–20 | 118.1 | 0.0 | 200 | 5.9 | 148 | 3 |
| 3 | sneeds_workshop | mine | boss Sneed's Shredder | 20–24 | 52.5 | 0.0 | 90 | 5.8 | 66 | 1 |
| 4 | goblin_foundry | foundry | shared | 24–37 | 255.3 | 0.0 | 200 | 12.8 | 319 | 4 |
| 5 | gilnid_approach | foundry | boss Gilnid | 37–44 | 87.5 | 0.0 | 70 | 12.5 | 109 | 1 |
| 6 | cove_path | cove | shared | 44–59 | 253.9 | 0.0 | 200 | 12.7 | 317 | 6 |
| 7 | smite_approach | cove | boss Mr. Smite | 59–63 | 89.1 | 0.0 | 70 | 12.7 | 111 | 0 |
| 8 | ship_deck | cove | shared | 63–77 | 187.1 | 0.0 | 200 | 9.4 | 234 | 4 |
| 9 | greenskin_approach | cove | boss Captain Greenskin | 77–82 | 55.3 | 0.0 | 60 | 9.2 | 69 | 1 |
| 10 | vancleef_approach | cove | boss Edwin VanCleef | 82–84 | 25.4 | 0.0 | 60 | 4.2 | 32 | 1 |
| 11 | cookies_galley | cove | boss Cookie | 84–107 | 397.5 | 0.0 | 60 | 66.2 | 497 | 1 |
| 12 | exit | cove | exit leg | 107–108 | 11.7 | 0.0 | 30 | 3.9 | 15 | 0 |
| | **total** | | | 109 | 1760.5 | 0.0 | 1470 | 12.0 | 2201 | 23 |

**Segments with fights and no clear arena** (they stage where the party is): smite_approach.

The walk drops off no ledge and takes no link.

## Arenas

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) |
|---|---|---|---|---|
| rhahkzor_hall | [-192.37, -446.91, 54.40] | 274.4 | 1.10 | 3.5 |
| mast_room | [-188.37, -482.41, 54.10] | 270.0 | 0.00 | — |
| mast_room | [-188.37, -499.41, 53.20] | 225.0 | 1.10 | — |
| mast_room | [-252.37, -482.41, 49.50] | 180.0 | 0.00 | — |
| sneeds_workshop | [-289.37, -508.91, 49.90] | 250.0 | 1.10 | 1.6 |
| goblin_foundry | [-290.37, -550.91, 49.50] | 270.0 | 0.00 | — |
| goblin_foundry | [-292.87, -564.91, 49.10] | 270.0 | 0.90 | — |
| goblin_foundry | [-273.37, -584.41, 50.50] | 45.0 | 1.20 | — |
| goblin_foundry | [-253.37, -579.91, 51.20] | 0.0 | 0.00 | — |
| gilnid_approach | [-179.37, -575.41, 19.40] | 71.6 | 0.70 | 2.1 |
| cove_path | [-155.87, -579.91, 19.40] | 0.0 | 0.00 | — |
| cove_path | [-127.87, -624.41, 13.10] | 270.0 | 0.80 | — |
| cove_path | [-106.87, -657.41, 7.50] | 315.0 | 0.40 | — |
| cove_path | [-103.87, -660.41, 7.50] | 315.0 | 0.00 | — |
| cove_path | [-93.87, -702.41, 8.90] | 270.0 | 0.40 | — |
| cove_path | [-50.87, -729.41, 9.30] | 0.0 | 0.50 | — |
| ship_deck | [-97.37, -787.91, 17.10] | 200.0 | 0.20 | — |
| ship_deck | [-86.37, -781.41, 26.70] | 250.0 | 0.90 | — |
| ship_deck | [-87.87, -783.41, 26.70] | 225.0 | 0.90 | — |
| ship_deck | [-66.87, -791.91, 39.70] | 0.0 | 0.70 | — |
| greenskin_approach | [-66.37, -808.91, 41.10] | 158.2 | 1.20 | 0.4 |
| vancleef_approach | [-76.87, -819.91, 40.10] | 180.0 | 1.00 | 7.5 |
| cookies_galley | [-104.37, -847.91, 17.10] | 151.4 | 0.30 | 3.3 |
