# Dire Maul: East: path report

Written by `just path-author` from the client's geometry (ADR-0047 D4). Do not edit: change the tool or
`tools/path-author/dungeons.json` and run it again. A nudge to `path.json` by hand is fine, but the next run
replaces it.

Scene: 1 WMO placement(s), 19317 WMO faces, 3541 doodads (971 with no collision hull), 46425 hull faces, 0 terrain faces over 0 tile(s), 288 water faces swum 1.0 yards under the surface; 1038447 nav nodes.

`length_ticks` at 8.0 yards a second is what `dungeon.json` holds (ADR-0047 D6), so `yd/s now` reads about that; moving a shared stretch's cut moves its chords, so it drifts by a few ticks.

| # | segment | zone | ends at | waypoints | yards | swum | length_ticks now | yd/s now | length_ticks at speed | arenas |
|---|---|---|---|---|---|---|---|---|---|---|
| 0 | entrance_hall | warpwood_court | shared | 0–2 | 40.4 | 0.0 | 50 | 8.1 | 50 | 0 |
| 1 | pusillin_hall | warpwood_court | boss Pusillin | 2–4 | 20.0 | 0.0 | 26 | 7.7 | 25 | 1 |
| 2 | warpwood_court | warpwood_court | shared | 4–15 | 614.3 | 0.0 | 767 | 8.0 | 768 | 15 |
| 3 | wildspawn_halls | shrine_of_eldretharr | shared | 15–27 | 335.2 | 0.0 | 420 | 8.0 | 419 | 7 |
| 4 | lethtendris_terrace | shrine_of_eldretharr | boss Lethtendris and Pimgib | 27–29 | 61.1 | 0.0 | 76 | 8.0 | 76 | 1 |
| 5 | shrine_stairs | shrine_of_eldretharr | shared | 29–40 | 274.4 | 0.0 | 347 | 7.9 | 343 | 3 |
| 6 | hydrospawn_pool | shrine_of_eldretharr | boss Hydrospawn | 40–43 | 96.7 | 0.0 | 117 | 8.3 | 121 | 1 |
| 7 | zevrim_altar_passage | shrine_of_eldretharr | shared | 43–52 | 255.7 | 0.0 | 318 | 8.0 | 320 | 3 |
| 8 | zevrim_altar | shrine_of_eldretharr | boss Zevrim Thornhoof | 52–58 | 68.3 | 0.0 | 87 | 7.8 | 85 | 1 |
| 9 | conservatory | the_conservatory | shared | 58–100 | 1258.4 | 0.0 | 1575 | 8.0 | 1573 | 26 |
| 10 | alzzin_grove | the_conservatory | boss Alzzin the Wildshaper | 100–102 | 85.5 | 0.0 | 104 | 8.2 | 107 | 1 |
| 11 | exit | the_conservatory | exit leg | 102–103 | 12.2 | 0.0 | 15 | 8.1 | 15 | 0 |
| | **total** | | | 104 | 3122.3 | 0.0 | 3902 | 8.0 | 3902 | 59 |

Every segment with fights has an arena.

No encounter-free segment but the entrance is over 150 ticks at speed (`[V1-011]`).

The walk drops off no ledge and takes no link.

## Arenas

Each arena's places are §3.6's four rows by thirteen across, 4.5 yards either side of the middle (issue #2). `clear` is how far either side every place is clear: 4.5 is the whole lattice; 3.0 or 1.5 means only the middle that wide is, the file says so (`clear_left`), its outer places take the nearest clear height, and the app squeezes the party's formation into it. The wide shot is §3.6's camera, 16 yards behind and 7 up; `outside` means no clear lattice near had it in the room's open air, so the fight is framed from inside a wall or outside the building.

| segment | origin | facing° | floor spread (yd) | front row to boss spawn (yd) | clear | wide shot |
|---|---|---|---|---|---|---|
| pusillin_hall | [83.52, -196.87, -4.10] | 358.2 | 0.00 | 1.0 | 3.0 | in |
| warpwood_court | [65.52, -198.87, -4.10] | 180.0 | 0.10 | — | 4.5 | in |
| warpwood_court | [27.52, -198.87, -4.10] | 180.0 | 0.10 | — | 4.5 | in |
| warpwood_court | [-3.48, -199.37, -4.10] | 180.0 | 0.10 | — | 4.5 | in |
| warpwood_court | [-47.98, -199.37, -4.10] | 180.0 | 0.10 | — | 4.5 | in |
| warpwood_court | [-125.98, -199.37, -4.10] | 180.0 | 0.10 | — | 4.5 | in |
| warpwood_court | [-137.98, -200.87, -4.10] | 225.0 | 0.10 | — | 3.0 | in |
| warpwood_court | [-138.98, -261.37, -4.00] | 250.0 | 0.10 | — | 4.5 | in |
| warpwood_court | [-138.98, -275.37, -4.00] | 270.0 | 0.10 | — | 4.5 | in |
| warpwood_court | [-124.48, -350.87, -4.00] | 0.0 | 0.10 | — | 4.5 | in |
| warpwood_court | [-120.48, -350.87, -4.00] | 0.0 | 0.10 | — | 4.5 | in |
| warpwood_court | [-67.48, -352.87, -4.00] | 0.0 | 0.10 | — | 4.5 | in |
| warpwood_court | [-11.98, -352.87, -4.00] | 0.0 | 0.10 | — | 4.5 | in |
| warpwood_court | [48.02, -352.87, -4.00] | 0.0 | 0.10 | — | 4.5 | in |
| warpwood_court | [68.02, -360.37, -4.10] | 295.0 | 0.40 | — | 4.5 | in |
| warpwood_court | [100.02, -364.87, -4.10] | 295.0 | 0.10 | — | 3.0 | in |
| wildspawn_halls | [110.02, -405.37, -3.20] | 270.0 | 0.50 | — | 4.5 | in |
| wildspawn_halls | [110.02, -408.37, -3.20] | 270.0 | 0.00 | — | 4.5 | in |
| wildspawn_halls | [71.52, -446.37, -4.10] | 180.0 | 0.10 | — | 4.5 | in |
| wildspawn_halls | [50.52, -446.37, -4.20] | 180.0 | 0.00 | — | 4.5 | in |
| wildspawn_halls | [17.52, -446.37, -4.20] | 180.0 | 0.00 | — | 4.5 | in |
| wildspawn_halls | [-27.48, -446.37, -4.20] | 180.0 | 0.00 | — | 4.5 | in |
| wildspawn_halls | [-72.98, -446.37, -4.20] | 180.0 | 0.00 | — | 4.5 | in |
| lethtendris_terrace | [-14.48, -444.37, 16.50] | 0.0 | 0.00 | 0.5 | 4.5 | in |
| shrine_stairs | [-14.48, -444.37, 16.50] | 180.0 | 0.00 | — | 4.5 | in |
| shrine_stairs | [-104.48, -457.37, -4.20] | 290.0 | 0.20 | — | 4.5 | in |
| shrine_stairs | [-108.98, -450.37, -58.60] | 0.0 | 0.00 | — | 4.5 | in |
| hydrospawn_pool | [-24.98, -450.37, -58.60] | 336.4 | 0.00 | 10.4 | 4.5 | in |
| zevrim_altar_passage | [2.52, -449.37, -58.60] | 0.0 | 0.00 | — | 4.5 | in |
| zevrim_altar_passage | [30.52, -449.87, -58.60] | 0.0 | 0.00 | — | 4.5 | in |
| zevrim_altar_passage | [75.52, -450.37, -58.50] | 290.0 | 0.50 | — | 4.5 | in |
| zevrim_altar | [-38.98, -444.87, -37.90] | 303.1 | 1.00 | 2.4 | 4.5 | in |
| conservatory | [-10.48, -461.87, -37.90] | 335.0 | 0.00 | — | 4.5 | in |
| conservatory | [71.52, -444.87, -58.50] | 135.0 | 0.00 | — | 4.5 | in |
| conservatory | [44.52, -430.87, -58.60] | 135.0 | 0.00 | — | 4.5 | in |
| conservatory | [-7.48, -404.37, -58.60] | 180.0 | 1.40 | — | 4.5 | in |
| conservatory | [-41.48, -398.37, -58.60] | 180.0 | 0.00 | — | 4.5 | in |
| conservatory | [-62.48, -398.37, -58.60] | 180.0 | 0.00 | — | 4.5 | in |
| conservatory | [-106.48, -398.37, -58.50] | 180.0 | 0.10 | — | 4.5 | in |
| conservatory | [-122.48, -362.87, -56.20] | 340.0 | 0.10 | — | 4.5 | in |
| conservatory | [-106.48, -362.37, -56.90] | 0.0 | 0.00 | — | 4.5 | in |
| conservatory | [-50.48, -324.37, -51.80] | 45.0 | 1.90 | — | 4.5 | in |
| conservatory | [-9.48, -310.37, -51.80] | 45.0 | 1.70 | — | 4.5 | in |
| conservatory | [26.52, -303.37, -52.30] | 0.0 | 0.60 | — | 4.5 | in |
| conservatory | [69.52, -298.37, -54.80] | 90.0 | 0.70 | — | 4.5 | in |
| conservatory | [112.52, -281.37, -55.90] | 0.0 | 0.20 | — | 4.5 | in |
| conservatory | [121.52, -280.87, -55.80] | 0.0 | 0.20 | — | 4.5 | in |
| conservatory | [181.52, -279.87, -56.50] | 0.0 | 0.00 | — | 3.0 | in |
| conservatory | [217.52, -279.87, -56.50] | 0.0 | 0.00 | — | 3.0 | in |
| conservatory | [261.52, -314.37, -56.50] | 270.0 | 0.00 | — | 3.0 | in |
| conservatory | [261.52, -326.37, -56.50] | 270.0 | 0.60 | — | 3.0 | in |
| conservatory | [279.02, -367.37, -67.50] | 315.0 | 0.00 | — | 4.5 | in |
| conservatory | [303.02, -392.37, -68.20] | 245.0 | 2.10 | — | 4.5 | in |
| conservatory | [331.02, -439.37, -85.60] | 200.0 | 3.00 | — | 3.0 | in |
| conservatory | [330.02, -498.37, -105.20] | 340.0 | 2.60 | — | 3.0 | in |
| conservatory | [301.02, -538.37, -111.90] | 245.0 | 0.30 | — | 4.5 | in |
| conservatory | [273.02, -541.37, -111.90] | 115.0 | 0.00 | — | 4.5 | in |
| conservatory | [268.52, -519.37, -115.50] | 180.0 | 2.90 | — | 3.0 | in |
| alzzin_grove | [261.02, -439.87, -119.90] | 90.0 | 0.00 | 0.0 | 4.5 | in |
