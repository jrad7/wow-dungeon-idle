//! Segment ends and their nodes: spec 06 §3.2, §3.4. Tags: RUN-007,
//! RUN-018.

use idle_content::run::{BossNode, Node};

use crate::Ctx;
use crate::events::{EventKind, LootSource};
use crate::run::{encounter, rewards};
use crate::state::{RunOutcome, RunPhase};

/// The party reached the end of the current segment: `NodeReached`, then
/// the node. A `Boss` node always fights its pack (`[RUN-007]`), a sequence
/// its first pack with the rest queued; the segment is left once the fight
/// is won (`run::rewards`). `Exit` clears the run (spec 06 §3.9; task
/// 1.5.4 settles it and emits `RunFinished`). `Chest` rolls its table into
/// the loot bag and moves on. `Event` and `Shrine` arrive with task 1.5.3
/// and pass for now, like a segment without a node.
pub(crate) fn arrive(ctx: &mut Ctx<'_>) {
    let content = ctx.content;
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    let index = run.segment_index;
    let node = content
        .by_id(&run.dungeon)
        .and_then(|d| d.segments.get(usize::from(index)))
        .and_then(|s| s.node.clone());
    let Some(node) = node else {
        leave(ctx);
        return;
    };
    ctx.events.emit(
        ctx.state.tick,
        EventKind::NodeReached {
            index,
            node: node.clone(),
        },
    );
    match node {
        Node::Boss(boss) => {
            let mut packs = match boss {
                BossNode::Single(p) => vec![p],
                BossNode::Sequence(ps) => ps,
            };
            if packs.is_empty() {
                leave(ctx);
                return;
            }
            let first = packs.remove(0);
            run.sequence_left = packs;
            run.at_node = true;
            let pack = content.key(&first).expect("validated: boss pack");
            encounter::fight(ctx, pack, encounter::Kind::Boss);
        }
        Node::Exit => run.phase = RunPhase::Finished(RunOutcome::Cleared),
        Node::Chest(table) => {
            // [PROG-050] Spec 06 §3.4: the table rolls into the bag, no
            // choice; no pack, so no pack loot multiplier.
            let reward = rewards::reward_mult_bp(content, run);
            if let Some(key) = content.key(&table) {
                let from = LootSource::Chest {
                    table: table.as_str().to_owned(),
                };
                let coin = rewards::drop_table(ctx, key, rewards::BP, reward, &from);
                rewards::gold(ctx, coin);
            }
            leave(ctx);
        }
        Node::Event(_) | Node::Shrine(_) => leave(ctx),
    }
}

/// Moves on to the next segment, walking from its start.
pub(crate) fn leave(ctx: &mut Ctx<'_>) {
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    run.segment_index = run.segment_index.saturating_add(1);
    run.progress_ticks = 0;
    run.phase = RunPhase::Walking;
    let next = run.segment_index;
    enter_segment(ctx, next);
}

/// `SegmentEntered` for segment `index` (nothing past the last segment,
/// which content ends with `Exit`).
pub(crate) fn enter_segment(ctx: &mut Ctx<'_>, index: u16) {
    let Some(run) = ctx.state.run.as_ref() else {
        return;
    };
    let zone = ctx
        .content
        .by_id(&run.dungeon)
        .and_then(|d| d.segments.get(usize::from(index)))
        .map(|s| s.zone.clone());
    if let Some(zone) = zone {
        ctx.events
            .emit(ctx.state.tick, EventKind::SegmentEntered { index, zone });
    }
}
