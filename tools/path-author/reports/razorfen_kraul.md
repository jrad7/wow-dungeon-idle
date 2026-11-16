# Razorfen Kraul: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 4 WMO placement(s), 37661 WMO faces, 1252 doodads (613 with no collision hull), 24394 hull faces, 55466 terrain faces over 4 tile(s), 0 water faces swum 1.0 yards under the surface; 1174386 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | entrance_tunnels | thornweave | shared | 0–7 | 111.5 | 0.0 | 140 | 8.0 | 139 | 0 |
| 1 | thornweave_passage | thornweave | shared | 7–18 | 168.2 | 0.0 | 209 | 8.0 | 210 | 3 |
| 2 | roogug_approach | thornweave | boss Roogug | 18–23 | 68.3 | 0.0 | 85 | 8.0 | 85 | 1 |
| 3 | west_warren | deaths_head | shared | 23–43 | 417.2 | 0.0 | 519 | 8.0 | 521 | 8 |
| 4 | aggem_passage | deaths_head | shared | 43–49 | 76.0 | 0.0 | 97 | 7.8 | 95 | 2 |
| 5 | aggem_approach | deaths_head | boss Aggem Thorncurse | 49–53 | 70.2 | 0.0 | 89 | 7.9 | 88 | 1 |
| 6 | deaths_head_hollow | deaths_head | shared | 53–65 | 166.2 | 0.0 | 209 | 8.0 | 208 | 4 |
| 7 | jargba_approach | deaths_head | boss Death Speaker Jargba | 65–68 | 80.3 | 0.0 | 99 | 8.1 | 100 | 1 |
| 8 | agamar_pens | agamar_pens | shared | 68–72 | 123.3 | 0.0 | 154 | 8.0 | 154 | 3 |
| 9 | ramtusk_ridge | agamar_pens | shared | 72–76 | 88.9 | 0.0 | 113 | 7.9 | 111 | 3 |
| 10 | ramtusk_approach | agamar_pens | boss Overlord Ramtusk | 76–79 | 45.7 | 0.0 | 56 | 8.2 | 57 | 1 |
| 11 | bat_caves | kraul_depths | shared | 79–112 | 433.9 | 0.0 | 542 | 8.0 | 542 | 10 |
| 12 | agathelos_passage | kraul_depths | shared | 112–117 | 74.8 | 0.0 | 94 | 8.0 | 94 | 2 |
| 13 | agathelos_approach | kraul_depths | boss Agathelos the Raging | 117–120 | 71.8 | 0.0 | 90 | 8.0 | 90 | 1 |
| 14 | kraul_depths | kraul_depths | shared | 120–134 | 215.7 | 0.0 | 268 | 8.0 | 270 | 6 |
| 15 | charlga_terrace | kraul_depths | boss Charlga Razorflank | 134–141 | 101.1 | 0.0 | 128 | 7.9 | 126 | 0 |
| 16 | exit | kraul_depths | config | 141–142 | 9.6 | 0.0 | 12 | 8.0 | 12 | 0 |
| | **total** | | | 143 | 2322.5 | 0.0 | 2904 | 8.0 | 2902 | 46 |

**Segments with fights and no clear arena** (they stage where the party is): charlga_terrace.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

**Where the walk leaves the floor** (the party slides between the two points; drops are the only way the grid found, links are the config's):

- west_warren: drop from [2074.52, 1591.99, 77.50] to [2076.02, 1593.49, 69.80], 7.7 yards down
- bat_caves: drop from [2193.02, 1621.99, 83.30] to [2192.52, 1621.49, 81.90], 1.4 yards down

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| thornweave_passage | [1999.52, 1632.49, 81.00] | 70.0 | 1.20 | — | 3.0 | in |
| thornweave_passage | [2041.02, 1651.49, 81.50] | 335.0 | 2.30 | — | 3.0 | in |
| thornweave_passage | [2089.52, 1559.49, 81.50] | 335.0 | 1.70 | — | 3.0 | in |
| roogug_approach | [2141.52, 1580.99, 80.50] | 63.4 | 2.60 | 2.2 | 3.0 | in |
| west_warren | [2120.02, 1565.99, 80.40] | 245.0 | 1.00 | — | 4.5 | in |
| west_warren | [2106.02, 1551.99, 81.70] | 225.0 | 0.30 | — | 3.0 | in |
| west_warren | [2032.02, 1533.99, 80.90] | 270.0 | 1.60 | — | 4.5 | in |
| west_warren | [2026.02, 1517.99, 79.20] | 340.0 | 1.80 | — | 3.0 | in |
| west_warren | [2056.52, 1464.99, 67.50] | 315.0 | 0.70 | — | 4.5 | in |
| west_warren | [2085.52, 1438.49, 66.30] | 335.0 | 2.70 | — | 3.0 | in |
| west_warren | [2127.52, 1453.99, 66.30] | 65.0 | 1.50 | — | 4.5 | in |
| west_warren | [2156.02, 1490.99, 68.00] | 90.0 | 1.60 | — | 3.0 | in |
| aggem_passage | [2157.02, 1502.49, 67.50] | 70.0 | 1.10 | — | 3.0 | in |
| aggem_passage | [2129.02, 1495.99, 73.10] | 225.0 | 0.30 | — | 4.5 | in |
| aggem_approach | [2091.02, 1454.99, 74.30] | 155.0 | 1.20 | 9.3 | 4.5 | in |
| deaths_head_hollow | [2110.02, 1464.49, 73.30] | 45.0 | 0.70 | — | 4.5 | in |
| deaths_head_hollow | [2128.52, 1493.49, 73.10] | 45.0 | 0.30 | — | 4.5 | in |
| deaths_head_hollow | [2141.02, 1511.49, 72.60] | 45.0 | 0.60 | — | 3.0 | in |
| deaths_head_hollow | [2172.02, 1484.49, 73.00] | 225.0 | 0.40 | — | 4.5 | in |
| jargba_approach | [2146.52, 1416.49, 74.10] | 290.0 | 0.70 | 2.9 | 4.5 | in |
| agamar_pens | [2146.52, 1417.99, 74.10] | 90.0 | 0.80 | — | 4.5 | in |
| agamar_pens | [2166.02, 1476.99, 73.00] | 70.0 | 1.30 | — | 4.5 | in |
| agamar_pens | [2182.02, 1497.99, 73.40] | 335.0 | 1.10 | — | 4.5 | in |
| ramtusk_ridge | [2182.02, 1543.99, 71.50] | 115.0 | 1.10 | — | 4.5 | in |
| ramtusk_ridge | [2185.52, 1594.99, 79.70] | 45.0 | 1.60 | — | 4.5 | in |
| ramtusk_ridge | [2188.02, 1599.99, 80.10] | 70.0 | 0.90 | — | 4.5 | in |
| ramtusk_approach | [2203.02, 1637.99, 86.00] | 90.0 | 0.70 | 1.0 | 4.5 | in |
| bat_caves | [2202.52, 1638.49, 86.00] | 205.0 | 0.80 | — | 4.5 | in |
| bat_caves | [2159.52, 1631.99, 81.90] | 200.0 | 0.30 | — | 3.0 | in |
| bat_caves | [2119.02, 1694.99, 80.40] | 135.0 | 1.80 | — | 4.5 | in |
| bat_caves | [2090.52, 1748.99, 77.70] | 110.0 | 1.70 | — | 3.0 | in |
| bat_caves | [2089.52, 1756.99, 78.30] | 90.0 | 1.70 | — | 3.0 | in |
| bat_caves | [2109.52, 1822.99, 80.00] | 70.0 | 2.30 | — | 3.0 | in |
| bat_caves | [2113.02, 1874.99, 73.30] | 90.0 | 2.30 | — | 4.5 | in |
| bat_caves | [2103.52, 1906.99, 70.30] | 155.0 | 1.20 | — | 3.0 | in |
| bat_caves | [2085.52, 1928.99, 65.50] | 70.0 | 1.00 | — | 4.5 | in |
| bat_caves | [2084.52, 1943.99, 64.50] | 135.0 | 2.70 | — | 4.5 | in |
| agathelos_passage | [2069.52, 1982.49, 63.30] | 90.0 | 1.40 | — | 4.5 | in |
| agathelos_passage | [2069.02, 1998.49, 64.70] | 110.0 | 2.70 | — | 4.5 | in |
| agathelos_approach | [1994.02, 1976.49, 63.40] | 225.0 | 1.50 | 0.9 | 3.0 | in |
| kraul_depths | [2016.02, 1997.49, 61.90] | 45.0 | 1.50 | — | 3.0 | in |
| kraul_depths | [2035.02, 2011.49, 60.40] | 25.0 | 1.80 | — | 3.0 | in |
| kraul_depths | [2088.02, 1997.49, 63.70] | 70.0 | 1.00 | — | 4.5 | in |
| kraul_depths | [2100.02, 1990.49, 65.30] | 270.0 | 1.00 | — | 4.5 | in |
| kraul_depths | [2154.02, 1977.49, 61.90] | 20.0 | 1.80 | — | 4.5 | in |
| kraul_depths | [2164.52, 1956.99, 58.30] | 315.0 | 1.40 | — | 3.0 | in |
