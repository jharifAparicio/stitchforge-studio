//! Object connectivity: Closest Join optimization and Auto-Branching for same-color groups.

use kurbo::Point;
use serde::{Deserialize, Serialize};

use crate::stitch::{ABS_MIN_STITCH_LENGTH_MM, StitchCommand};
use crate::tie::{TieParams, generate_tie_in, generate_tie_off};

/// An embroidery object with anchor endpoints and pre-generated stitch commands.
#[derive(Debug, Clone)]
pub struct RoutableObject {
    pub id: usize,
    pub color_index: usize,
    pub entry: Point,
    pub exit: Point,
    /// Whether the object's stitch order can be reversed to swap `entry` and `exit`.
    pub reversible: bool,
    pub stitches: Vec<StitchCommand>,
}

/// Configuration for [`branch_same_color_group`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BranchParams {
    /// Maximum step length in millimeters for hidden travel runs between branched objects.
    pub travel_step_mm: f64,
    /// Tie-in / Tie-off configuration applied once at the group's global entry and exit.
    pub ties: TieParams,
}

impl Default for BranchParams {
    fn default() -> Self {
        Self {
            travel_step_mm: 2.50,
            ties: TieParams::default(),
        }
    }
}

/// Optimizes entry/exit orientation across consecutive objects via Closest Join.
#[must_use]
pub fn optimize_closest_join(objects: &[RoutableObject]) -> Vec<RoutableObject> {
    let mut out = Vec::with_capacity(objects.len());
    let mut prev_exit: Option<Point> = None;

    for obj in objects {
        let mut chosen = obj.clone();
        if let Some(pe) = prev_exit
            && obj.reversible
            && pe.distance(obj.exit) < pe.distance(obj.entry)
        {
            chosen = reverse_object(obj);
        }
        prev_exit = Some(chosen.exit);
        out.push(chosen);
    }

    out
}

/// Branches a group of same-color objects using an MST-guided tour and hidden travel runs,
/// producing a single global entry/exit with zero intermediate trims or jumps.
#[must_use]
pub fn branch_same_color_group(
    objects: &[RoutableObject],
    params: BranchParams,
) -> Vec<StitchCommand> {
    if objects.is_empty() {
        return Vec::new();
    }

    let order = mst_guided_order(objects);
    let step_len = params.travel_step_mm.max(ABS_MIN_STITCH_LENGTH_MM * 2.0);
    let mut commands = Vec::new();

    // Orient first object and emit global entry Jump + Tie-in.
    let first = &objects[order[0]];
    if first.entry.x != 0.0 || first.entry.y != 0.0 {
        commands.push(StitchCommand::Jump(first.entry.x, first.entry.y));
    } else {
        commands.push(StitchCommand::Stitch(first.entry.x, first.entry.y));
    }

    let first_tangent = first_stitch_tangent(&first.stitches, first.entry);
    commands.extend(generate_tie_in(first.entry, first_tangent, params.ties));
    push_object_stitches(&mut commands, &first.stitches);
    let mut cur_exit = first.exit;

    for &idx in &order[1..] {
        let raw_obj = &objects[idx];
        let oriented = if raw_obj.reversible
            && cur_exit.distance(raw_obj.exit) < cur_exit.distance(raw_obj.entry)
        {
            reverse_object(raw_obj)
        } else {
            raw_obj.clone()
        };

        emit_travel_run(&mut commands, cur_exit, oriented.entry, step_len);
        push_object_stitches(&mut commands, &oriented.stitches);
        cur_exit = oriented.exit;
    }

    let exit_tangent = last_stitch_tangent(&commands, cur_exit);
    commands.extend(generate_tie_off(cur_exit, exit_tangent, params.ties));
    commands
}

fn mst_guided_order(objects: &[RoutableObject]) -> Vec<usize> {
    let n = objects.len();
    if n <= 1 {
        return (0..n).collect();
    }

    // Build Prim's Minimum Spanning Tree over object endpoint distances.
    let mut in_tree = vec![false; n];
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    in_tree[0] = true;

    for _ in 1..n {
        let mut best_u = 0_usize;
        let mut best_v = 0_usize;
        let mut best_d = f64::INFINITY;

        for (u, &u_in) in in_tree.iter().enumerate() {
            if !u_in {
                continue;
            }
            for (v, &v_in) in in_tree.iter().enumerate() {
                if v_in {
                    continue;
                }
                let d = min_endpoint_distance(&objects[u], &objects[v]);
                if d < best_d {
                    best_d = d;
                    best_u = u;
                    best_v = v;
                }
            }
        }

        in_tree[best_v] = true;
        adj[best_u].push(best_v);
        adj[best_v].push(best_u);
    }

    // Preorder DFS traversal over the MST produces a 2-approximate TSP tour.
    let mut order = Vec::with_capacity(n);
    let mut visited = vec![false; n];
    dfs_preorder(0, &adj, &mut visited, &mut order);
    order
}

fn dfs_preorder(u: usize, adj: &[Vec<usize>], visited: &mut [bool], order: &mut Vec<usize>) {
    visited[u] = true;
    order.push(u);
    for &v in &adj[u] {
        if !visited[v] {
            dfs_preorder(v, adj, visited, order);
        }
    }
}

fn min_endpoint_distance(a: &RoutableObject, b: &RoutableObject) -> f64 {
    let d1 = a.entry.distance(b.entry);
    let d2 = a.entry.distance(b.exit);
    let d3 = a.exit.distance(b.entry);
    let d4 = a.exit.distance(b.exit);
    d1.min(d2).min(d3).min(d4)
}

fn reverse_object(obj: &RoutableObject) -> RoutableObject {
    let mut pts: Vec<StitchCommand> = obj
        .stitches
        .iter()
        .copied()
        .filter(|c| matches!(c, StitchCommand::Stitch(_, _)))
        .collect();
    pts.reverse();
    RoutableObject {
        id: obj.id,
        color_index: obj.color_index,
        entry: obj.exit,
        exit: obj.entry,
        reversible: obj.reversible,
        stitches: pts,
    }
}

fn push_object_stitches(out: &mut Vec<StitchCommand>, stitches: &[StitchCommand]) {
    for &cmd in stitches {
        if let StitchCommand::Stitch(_, _) = cmd {
            out.push(cmd);
        }
    }
}

fn emit_travel_run(out: &mut Vec<StitchCommand>, from: Point, to: Point, step_len: f64) {
    let dist = from.distance(to);
    if dist < ABS_MIN_STITCH_LENGTH_MM {
        return;
    }
    let steps = (dist / step_len).ceil().max(1.0) as usize;
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let p = from.lerp(to, t);
        out.push(StitchCommand::Stitch(p.x, p.y));
    }
}

fn first_stitch_tangent(stitches: &[StitchCommand], entry: Point) -> kurbo::Vec2 {
    for &cmd in stitches {
        if let StitchCommand::Stitch(x, y) = cmd {
            let p = Point::new(x, y);
            if p.distance(entry) > 1e-6 {
                return p - entry;
            }
        }
    }
    kurbo::Vec2::new(1.0, 0.0)
}

fn last_stitch_tangent(commands: &[StitchCommand], exit: Point) -> kurbo::Vec2 {
    for &cmd in commands.iter().rev() {
        if let StitchCommand::Stitch(x, y) = cmd {
            let p = Point::new(x, y);
            if p.distance(exit) > 1e-6 {
                return exit - p;
            }
        }
    }
    kurbo::Vec2::new(1.0, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_column(id: usize, x: f64) -> RoutableObject {
        RoutableObject {
            id,
            color_index: 0,
            entry: Point::new(x, 0.0),
            exit: Point::new(x, 6.0),
            reversible: true,
            stitches: vec![
                StitchCommand::Stitch(x, 0.0),
                StitchCommand::Stitch(x, 2.0),
                StitchCommand::Stitch(x, 4.0),
                StitchCommand::Stitch(x, 6.0),
            ],
        }
    }

    #[test]
    fn closest_join_flips_alternate_parallel_columns() {
        let cols = vec![
            make_column(0, 0.0),
            make_column(1, 3.0),
            make_column(2, 6.0),
        ];
        let joined = optimize_closest_join(&cols);

        // Col 0 exits at (0,6) -> Col 1 reverses to enter at (3,6) and exit at (3,0).
        assert_eq!(joined[1].entry, Point::new(3.0, 6.0));
        assert_eq!(joined[1].exit, Point::new(3.0, 0.0));
        // Col 2 enters at (6,0) and exits at (6,6).
        assert_eq!(joined[2].entry, Point::new(6.0, 0.0));
        assert_eq!(joined[2].exit, Point::new(6.0, 6.0));
    }

    #[test]
    fn auto_branching_five_parallel_columns_single_entry_exit_and_zero_trims() {
        // Out-of-order 5 parallel columns of same color.
        let cols = vec![
            make_column(0, 2.0),
            make_column(1, 10.0),
            make_column(2, 4.0),
            make_column(3, 8.0),
            make_column(4, 6.0),
        ];

        let cmds = branch_same_color_group(&cols, BranchParams::default());
        assert!(cmds.len() > 20);

        let trims = cmds
            .iter()
            .filter(|c| matches!(c, StitchCommand::Trim))
            .count();
        let jumps = cmds
            .iter()
            .filter(|c| matches!(c, StitchCommand::Jump(_, _)))
            .count();

        // Single global entry jump (since x=2.0 != 0.0), zero intermediate jumps or trims.
        assert_eq!(trims, 0);
        assert_eq!(jumps, 1);

        // Verify all 5 columns were visited (x=2, 4, 6, 8, 10 present).
        for x in [2.0, 4.0, 6.0, 8.0, 10.0] {
            assert!(
                cmds.iter()
                    .any(|c| matches!(*c, StitchCommand::Stitch(sx, _) if (sx - x).abs() < 1e-6)),
                "column x={x} missing from branched output"
            );
        }
    }
}
