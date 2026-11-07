//! Which order visits the bosses in the fewest yards (spec 13 Q3): the walked length of every pair
//! among the entrance and the bosses' spawns, then every order with the plan's last boss kept last
//! (Mutanus, summoned once the rest are dead; Cookie, who follows VanCleef). The plan's own order is
//! scored the same way, each boss at its best spawn for that order.

use std::fmt::Write as _;

use anyhow::{Result, bail};

use crate::author::{End, Plan};
use crate::math::{len, sub};
use crate::nav::{Grid, NodeId};

/// One boss: its segment and the grid nodes its spawns snap to.
struct Stop {
    segment: String,
    name: String,
    nodes: Vec<NodeId>,
}

/// The walked yards of a route, along its nodes.
fn yards(grid: &Grid, route: &[NodeId]) -> f32 {
    route
        .windows(2)
        .map(|w| len(sub(grid.pos(w[1]), grid.pos(w[0]))))
        .sum()
}

/// The survey as text: the plan's order, the shortest, and the next few.
pub fn survey(grid: &Grid, plan: &Plan) -> Result<String> {
    let Some(start) = grid.snap(plan.entrance, 8.0, 5.0, None) else {
        bail!("{}: the entrance is on no open floor", plan.id);
    };
    let reach = grid.reachable(start);
    let mut stops = Vec::new();
    for seg in &plan.segments {
        if let End::Boss { name, spawns } = &seg.end {
            let mut nodes: Vec<NodeId> = spawns
                .iter()
                .filter_map(|p| grid.snap(*p, 8.0, 5.0, Some(&reach)))
                .collect();
            nodes.sort_unstable();
            nodes.dedup();
            if nodes.is_empty() {
                bail!("{}: {name} has no reachable spawn", plan.id);
            }
            stops.push(Stop {
                segment: seg.id.clone(),
                name: name.clone(),
                nodes,
            });
        }
    }
    if stops.len() < 2 {
        bail!("{}: fewer than two bosses, nothing to order", plan.id);
    }
    // Every node: the entrance, then each stop's spawns.
    let mut all = vec![start];
    let mut index = Vec::new();
    for s in &stops {
        index.push((all.len()..all.len() + s.nodes.len()).collect::<Vec<_>>());
        all.extend(&s.nodes);
    }
    let n = all.len();
    let mut d = vec![vec![f32::INFINITY; n]; n];
    for a in 0..n {
        d[a][a] = 0.0;
        for b in a + 1..n {
            let ab = grid.route(all[a], all[b]).map(|r| yards(grid, &r));
            let ba = grid.route(all[b], all[a]).map(|r| yards(grid, &r));
            d[a][b] = ab.unwrap_or(f32::INFINITY);
            d[b][a] = ba.unwrap_or(f32::INFINITY);
        }
    }
    // The best yards of a fixed order, each stop at whichever spawn suits it.
    let score = |order: &[usize]| -> f32 {
        let mut best = vec![(0usize, 0.0f32)];
        for &s in order {
            best = index[s]
                .iter()
                .map(|&to| {
                    let y = best
                        .iter()
                        .map(|&(from, y)| y + d[from][to])
                        .fold(f32::INFINITY, f32::min);
                    (to, y)
                })
                .collect();
        }
        best.iter().map(|b| b.1).fold(f32::INFINITY, f32::min)
    };
    let last = stops.len() - 1;
    let free: Vec<usize> = (0..last).collect();
    let mut orders = Vec::new();
    permute(
        &free,
        &mut Vec::new(),
        &mut vec![false; free.len()],
        &mut |p| {
            let mut order = p.to_vec();
            order.push(last);
            let y = score(&order);
            orders.push((y, order));
        },
    );
    orders.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let planned: Vec<usize> = (0..stops.len()).collect();
    let planned_yards = score(&planned);
    let rank = orders.iter().position(|o| o.1 == planned).unwrap_or(0) + 1;
    let names = |order: &[usize]| {
        order
            .iter()
            .map(|&s| stops[s].name.as_str())
            .collect::<Vec<_>>()
            .join(" → ")
    };
    let mut out = String::new();
    writeln!(
        out,
        "{}: {} bosses, {} spawn nodes, {} orders with {} last",
        plan.id,
        stops.len(),
        n - 1,
        orders.len(),
        stops[last].name
    )?;
    writeln!(
        out,
        "  planned  {planned_yards:7.1} yd, rank {rank}: {}",
        names(&planned)
    )?;
    for (k, (y, order)) in orders.iter().take(8).enumerate() {
        writeln!(out, "  #{:<2}     {y:7.1} yd: {}", k + 1, names(order))?;
    }
    writeln!(
        out,
        "  segments: {}",
        stops
            .iter()
            .map(|s| s.segment.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    )?;
    Ok(out)
}

fn permute(items: &[usize], cur: &mut Vec<usize>, used: &mut [bool], f: &mut dyn FnMut(&[usize])) {
    if cur.len() == items.len() {
        f(cur);
        return;
    }
    for i in 0..items.len() {
        if !used[i] {
            used[i] = true;
            cur.push(items[i]);
            permute(items, cur, used, f);
            cur.pop();
            used[i] = false;
        }
    }
}
