//! Tatami fill stitch engine with rotation, A/B stagger, hole support, overlap, and hidden travel runs.

use kurbo::{BezPath, PathEl, Point};
use serde::{Deserialize, Serialize};

use crate::stitch::{ABS_MIN_STITCH_LENGTH_MM, StitchCommand};

/// Default Tatami row spacing in millimeters.
pub const DEFAULT_TATAMI_ROW_SPACING_MM: f64 = 0.40;

/// Default Tatami stitch length in millimeters.
pub const DEFAULT_TATAMI_STITCH_LENGTH_MM: f64 = 4.00;

/// Default A/B stagger fraction.
pub const DEFAULT_TATAMI_STAGGER: f64 = 0.25;

/// Default row overlap between adjacent sub-segment regions.
pub const DEFAULT_TATAMI_OVERLAP_ROWS: usize = 2;

/// Default interior margin in millimeters for hidden travel runs.
pub const DEFAULT_TATAMI_TRAVEL_MARGIN_MM: f64 = 1.50;

/// A closed region with an outer boundary and zero or more internal holes.
#[derive(Debug, Clone)]
pub struct TatamiRegion {
    pub exterior: BezPath,
    pub holes: Vec<BezPath>,
}

/// Parameters controlling Tatami fill generation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TatamiParams {
    /// Fill stitch angle in degrees (`0°` = horizontal).
    pub stitch_angle_deg: f64,
    /// Distance between consecutive scanline rows in millimeters.
    pub row_spacing_mm: f64,
    /// Nominal stitch length along each scanline in millimeters.
    pub stitch_length_mm: f64,
    /// Minimum stitch length in millimeters (clamped at [`ABS_MIN_STITCH_LENGTH_MM`]).
    pub min_stitch_length_mm: f64,
    /// Even-row stagger fraction (`0.0..1.0`).
    pub stagger_a: f64,
    /// Odd-row additional stagger fraction (`0.0..1.0`).
    pub stagger_b: f64,
    /// Number of overlap rows at sub-segment boundaries.
    pub overlap_rows: usize,
    /// Interior inset margin in millimeters for hidden travel runs.
    pub travel_margin_mm: f64,
    /// Curve flattening tolerance in millimeters.
    pub chord_gap_mm: f64,
}

impl Default for TatamiParams {
    fn default() -> Self {
        Self {
            stitch_angle_deg: 0.0,
            row_spacing_mm: DEFAULT_TATAMI_ROW_SPACING_MM,
            stitch_length_mm: DEFAULT_TATAMI_STITCH_LENGTH_MM,
            min_stitch_length_mm: 0.40,
            stagger_a: DEFAULT_TATAMI_STAGGER,
            stagger_b: DEFAULT_TATAMI_STAGGER,
            overlap_rows: DEFAULT_TATAMI_OVERLAP_ROWS,
            travel_margin_mm: DEFAULT_TATAMI_TRAVEL_MARGIN_MM,
            chord_gap_mm: 0.05,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ScanInterval {
    row: usize,
    y: f64,
    x_start: f64,
    x_end: f64,
}

#[derive(Debug, Clone)]
struct TatamiBlock {
    intervals: Vec<ScanInterval>,
}

/// Generates [`StitchCommand`]s for a [`TatamiRegion`] using [`TatamiParams`].
#[must_use]
pub fn generate_tatami(region: &TatamiRegion, params: TatamiParams) -> Vec<StitchCommand> {
    let tol = params.chord_gap_mm.max(0.01);
    let row_spacing = params.row_spacing_mm.max(0.20);
    let min_len = params.min_stitch_length_mm.max(ABS_MIN_STITCH_LENGTH_MM);
    let stitch_len = params.stitch_length_mm.max(min_len * 2.0);

    let ext_raw = flatten_closed_ring(&region.exterior, tol);
    if ext_raw.len() < 3 {
        return Vec::new();
    }
    let holes_raw: Vec<Vec<Point>> = region
        .holes
        .iter()
        .map(|h| flatten_closed_ring(h, tol))
        .filter(|h| h.len() >= 3)
        .collect();

    let rad = params.stitch_angle_deg.to_radians();
    let ext_rot = rotate_ring(&ext_raw, -rad);
    let holes_rot: Vec<Vec<Point>> = holes_raw.iter().map(|h| rotate_ring(h, -rad)).collect();

    let scanlines = build_scanlines(&ext_rot, &holes_rot, row_spacing, min_len);
    if scanlines.is_empty() {
        return Vec::new();
    }

    let mut blocks = group_into_blocks(&scanlines);
    if blocks.is_empty() {
        return Vec::new();
    }

    apply_overlap(&mut blocks, &scanlines, params.overlap_rows);

    let mut commands = Vec::new();
    let mut remaining: Vec<TatamiBlock> = blocks;

    let first_block = remaining.remove(0);
    let first_pt_rot = Point::new(first_block.intervals[0].x_start, first_block.intervals[0].y);
    let first_pt = rotate_point(first_pt_rot, rad);
    if first_pt.x != 0.0 || first_pt.y != 0.0 {
        commands.push(StitchCommand::Jump(first_pt.x, first_pt.y));
    }

    let mut cur_rot = emit_block(
        &mut commands,
        &first_block,
        first_pt_rot,
        rad,
        stitch_len,
        min_len,
        params.stagger_a,
        params.stagger_b,
    );

    while !remaining.is_empty() {
        let mut best_idx = 0_usize;
        let mut best_dist = f64::INFINITY;
        for (i, blk) in remaining.iter().enumerate() {
            let p0 = Point::new(blk.intervals[0].x_start, blk.intervals[0].y);
            let p1 = Point::new(blk.intervals[0].x_end, blk.intervals[0].y);
            let d = cur_rot.distance(p0).min(cur_rot.distance(p1));
            if d < best_dist {
                best_dist = d;
                best_idx = i;
            }
        }

        let next_block = remaining.remove(best_idx);
        let p_start = Point::new(next_block.intervals[0].x_start, next_block.intervals[0].y);
        let p_end = Point::new(next_block.intervals[0].x_end, next_block.intervals[0].y);
        let entry_rot = if cur_rot.distance(p_start) <= cur_rot.distance(p_end) {
            p_start
        } else {
            p_end
        };

        emit_hidden_travel_run(
            &mut commands,
            cur_rot,
            entry_rot,
            &ext_rot,
            &holes_rot,
            rad,
            stitch_len,
            min_len,
            params.travel_margin_mm,
        );

        cur_rot = emit_block(
            &mut commands,
            &next_block,
            entry_rot,
            rad,
            stitch_len,
            min_len,
            params.stagger_a,
            params.stagger_b,
        );
    }

    commands
}

#[allow(clippy::too_many_arguments)]
fn emit_block(
    commands: &mut Vec<StitchCommand>,
    block: &TatamiBlock,
    entry_rot: Point,
    rad: f64,
    stitch_len: f64,
    min_len: f64,
    stagger_a: f64,
    stagger_b: f64,
) -> Point {
    let mut cur = entry_rot;
    let start_left = (entry_rot.x - block.intervals[0].x_start).abs()
        <= (entry_rot.x - block.intervals[0].x_end).abs();

    for (idx, iv) in block.intervals.iter().enumerate() {
        let left_to_right = if idx.is_multiple_of(2) {
            start_left
        } else {
            !start_left
        };

        let phase = if iv.row.is_multiple_of(2) {
            stagger_a.rem_euclid(1.0)
        } else {
            (stagger_a + stagger_b).rem_euclid(1.0)
        };

        let row_pts = sample_scanline_row(iv.x_start, iv.x_end, iv.y, stitch_len, min_len, phase);
        let iter: Box<dyn Iterator<Item = Point>> = if left_to_right {
            Box::new(row_pts.into_iter())
        } else {
            Box::new(row_pts.into_iter().rev())
        };

        for p_rot in iter {
            if cur.distance(p_rot) >= min_len || commands.is_empty() {
                let p_world = rotate_point(p_rot, rad);
                commands.push(StitchCommand::Stitch(p_world.x, p_world.y));
                cur = p_rot;
            }
        }
    }

    cur
}

fn sample_scanline_row(
    x_start: f64,
    x_end: f64,
    y: f64,
    stitch_len: f64,
    min_len: f64,
    phase: f64,
) -> Vec<Point> {
    let width = x_end - x_start;
    if width < min_len {
        return Vec::new();
    }

    let mut xs = vec![x_start];
    let offset = phase * stitch_len;
    let first_k = ((x_start - offset) / stitch_len).floor() as i64 + 1;
    let mut k = first_k;

    loop {
        let x = k as f64 * stitch_len + offset;
        if x >= x_end {
            break;
        }
        if let Some(&prev) = xs.last()
            && x - prev >= min_len
            && x_end - x >= min_len
        {
            xs.push(x);
        }
        k += 1;
    }

    xs.push(x_end);
    xs.into_iter().map(|x| Point::new(x, y)).collect()
}

fn build_scanlines(
    ext: &[Point],
    holes: &[Vec<Point>],
    row_spacing: f64,
    min_len: f64,
) -> Vec<Vec<ScanInterval>> {
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &p in ext {
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }
    if !min_y.is_finite() || !max_y.is_finite() || max_y - min_y < row_spacing {
        return Vec::new();
    }

    let mut rows = Vec::new();
    let mut y = min_y + 0.5 * row_spacing;
    let mut row_idx = 0_usize;

    while y < max_y {
        let mut xs = Vec::new();
        collect_ring_intersections(ext, y, &mut xs);
        for hole in holes {
            collect_ring_intersections(hole, y, &mut xs);
        }
        xs.sort_by(f64::total_cmp);

        let mut intervals = Vec::new();
        for &[x_start, x_end] in xs.as_chunks::<2>().0 {
            if x_end - x_start >= min_len {
                intervals.push(ScanInterval {
                    row: row_idx,
                    y,
                    x_start,
                    x_end,
                });
            }
        }

        if !intervals.is_empty() {
            rows.push(intervals);
        }
        y += row_spacing;
        row_idx += 1;
    }

    rows
}

fn collect_ring_intersections(ring: &[Point], y: f64, out: &mut Vec<f64>) {
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        let crosses = (a.y <= y && b.y > y) || (b.y <= y && a.y > y);
        if crosses {
            let t = (y - a.y) / (b.y - a.y);
            out.push(a.x + t * (b.x - a.x));
        }
    }
}

fn group_into_blocks(scanlines: &[Vec<ScanInterval>]) -> Vec<TatamiBlock> {
    let mut active: Vec<TatamiBlock> = Vec::new();
    let mut finished: Vec<TatamiBlock> = Vec::new();

    for row in scanlines {
        let mut used_active = vec![false; active.len()];
        let mut next_active = Vec::new();

        for &iv in row {
            let mut matched = None;
            for (idx, blk) in active.iter().enumerate() {
                if used_active[idx] {
                    continue;
                }
                if let Some(last) = blk.intervals.last()
                    && iv.row == last.row + 1
                    && iv.x_start <= last.x_end
                    && iv.x_end >= last.x_start
                {
                    matched = Some(idx);
                    break;
                }
            }

            if let Some(idx) = matched {
                used_active[idx] = true;
                let mut blk = active[idx].clone();
                blk.intervals.push(iv);
                next_active.push(blk);
            } else {
                next_active.push(TatamiBlock {
                    intervals: vec![iv],
                });
            }
        }

        for (idx, blk) in active.into_iter().enumerate() {
            if !used_active[idx] {
                finished.push(blk);
            }
        }
        active = next_active;
    }

    finished.extend(active);
    finished
}

fn apply_overlap(blocks: &mut [TatamiBlock], scanlines: &[Vec<ScanInterval>], overlap_rows: usize) {
    if overlap_rows == 0 || blocks.len() < 2 {
        return;
    }

    let flat_rows: Vec<(usize, &[ScanInterval])> = scanlines
        .iter()
        .filter_map(|r| r.first().map(|iv| (iv.row, r.as_slice())))
        .collect();

    for blk in blocks.iter_mut() {
        if let Some(first_iv) = blk.intervals.first().copied() {
            let mut extra = Vec::new();
            for step in 1..=overlap_rows {
                let target_row = first_iv.row.saturating_sub(step);
                if target_row == first_iv.row {
                    break;
                }
                if let Some((_, row_ivs)) = flat_rows.iter().find(|&&(r, _)| r == target_row)
                    && let Some(&adj) = row_ivs
                        .iter()
                        .find(|iv| iv.x_start <= first_iv.x_end && iv.x_end >= first_iv.x_start)
                {
                    extra.push(adj);
                }
            }
            extra.reverse();
            if !extra.is_empty() {
                extra.extend(blk.intervals.iter().copied());
                blk.intervals = extra;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_hidden_travel_run(
    commands: &mut Vec<StitchCommand>,
    from: Point,
    to: Point,
    ext: &[Point],
    holes: &[Vec<Point>],
    rad: f64,
    stitch_len: f64,
    min_len: f64,
    margin_mm: f64,
) {
    if from.distance(to) < min_len {
        return;
    }

    if segment_inside_polygon(from, to, ext, holes) {
        emit_travel_segment(commands, from, to, rad, stitch_len, min_len);
        return;
    }

    // Build interior waypoints inset from exterior and outset from holes.
    let mut nodes = vec![from, to];
    let centroid = polygon_centroid(ext);
    for &p in ext {
        let dir = centroid - p;
        let len = dir.hypot();
        if len > margin_mm {
            let cand = p + dir * (margin_mm / len);
            if point_in_polygon(cand, ext, holes) {
                nodes.push(cand);
            }
        }
    }
    for hole in holes {
        let h_center = polygon_centroid(hole);
        for &p in hole {
            let dir = p - h_center;
            let len = dir.hypot();
            if len > 1e-6 {
                let cand = p + dir * (margin_mm.max(0.6) / len);
                if point_in_polygon(cand, ext, holes) {
                    nodes.push(cand);
                }
            }
        }
    }

    let path = shortest_interior_path(&nodes, 0, 1, ext, holes);
    for pair in path.windows(2) {
        emit_travel_segment(commands, pair[0], pair[1], rad, stitch_len, min_len);
    }
}

fn emit_travel_segment(
    commands: &mut Vec<StitchCommand>,
    a: Point,
    b: Point,
    rad: f64,
    stitch_len: f64,
    min_len: f64,
) {
    let dist = a.distance(b);
    if dist < min_len {
        return;
    }
    let steps = (dist / stitch_len).ceil().max(1.0) as usize;
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let p_world = rotate_point(a.lerp(b, t), rad);
        commands.push(StitchCommand::Stitch(p_world.x, p_world.y));
    }
}

fn shortest_interior_path(
    nodes: &[Point],
    start: usize,
    goal: usize,
    ext: &[Point],
    holes: &[Vec<Point>],
) -> Vec<Point> {
    let n = nodes.len();
    let mut dist = vec![f64::INFINITY; n];
    let mut prev: Vec<Option<usize>> = vec![None; n];
    let mut visited = vec![false; n];
    dist[start] = 0.0;

    for _ in 0..n {
        let mut u = None;
        let mut best = f64::INFINITY;
        for i in 0..n {
            if !visited[i] && dist[i] < best {
                best = dist[i];
                u = Some(i);
            }
        }
        let Some(u) = u else {
            break;
        };
        if u == goal {
            break;
        }
        visited[u] = true;

        for v in 0..n {
            if visited[v] {
                continue;
            }
            if segment_inside_polygon(nodes[u], nodes[v], ext, holes) {
                let alt = dist[u] + nodes[u].distance(nodes[v]);
                if alt < dist[v] {
                    dist[v] = alt;
                    prev[v] = Some(u);
                }
            }
        }
    }

    if prev[goal].is_none() {
        return vec![nodes[start], nodes[goal]];
    }

    let mut path = Vec::new();
    let mut cur = Some(goal);
    while let Some(idx) = cur {
        path.push(nodes[idx]);
        cur = prev[idx];
    }
    path.reverse();
    path
}

fn segment_inside_polygon(a: Point, b: Point, ext: &[Point], holes: &[Vec<Point>]) -> bool {
    let samples = 12_usize;
    for i in 1..samples {
        let t = i as f64 / samples as f64;
        let p = a.lerp(b, t);
        if !point_in_polygon(p, ext, holes) {
            return false;
        }
    }
    true
}

fn point_in_polygon(p: Point, ext: &[Point], holes: &[Vec<Point>]) -> bool {
    if !point_in_ring(p, ext) {
        return false;
    }
    for hole in holes {
        if point_in_ring(p, hole) {
            return false;
        }
    }
    true
}

fn point_in_ring(p: Point, ring: &[Point]) -> bool {
    let mut inside = false;
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        let crosses = (a.y > p.y) != (b.y > p.y);
        if crosses {
            let x_int = a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y);
            if p.x < x_int {
                inside = !inside;
            }
        }
    }
    inside
}

fn polygon_centroid(ring: &[Point]) -> Point {
    if ring.is_empty() {
        return Point::ZERO;
    }
    let mut sx = 0.0_f64;
    let mut sy = 0.0_f64;
    for &p in ring {
        sx += p.x;
        sy += p.y;
    }
    let n = ring.len() as f64;
    Point::new(sx / n, sy / n)
}

fn flatten_closed_ring(path: &BezPath, tolerance: f64) -> Vec<Point> {
    let mut pts = Vec::new();
    kurbo::flatten(path.elements().iter().copied(), tolerance, |el| match el {
        PathEl::MoveTo(p) => {
            if pts.is_empty() {
                pts.push(p);
            }
        }
        PathEl::LineTo(p) => {
            if pts.last().is_none_or(|&last| last.distance(p) > 1e-9) {
                pts.push(p);
            }
        }
        PathEl::ClosePath | PathEl::QuadTo(_, _) | PathEl::CurveTo(_, _, _) => {}
    });
    if pts.len() >= 2
        && let (Some(&first), Some(&last)) = (pts.first(), pts.last())
        && first.distance(last) <= 1e-9
    {
        pts.pop();
    }
    pts
}

fn rotate_point(p: Point, rad: f64) -> Point {
    let (s, c) = rad.sin_cos();
    Point::new(p.x * c - p.y * s, p.x * s + p.y * c)
}

fn rotate_ring(ring: &[Point], rad: f64) -> Vec<Point> {
    ring.iter().map(|&p| rotate_point(p, rad)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Rect;
    use kurbo::Shape;

    #[test]
    fn tatami_fills_polygon_with_central_hole_without_visible_jumps() {
        // Outer square 20x20 mm with central 8x8 mm hole (like an 'O').
        let exterior = Rect::new(0.0, 0.0, 20.0, 20.0).to_path(0.01);
        let hole = Rect::new(6.0, 6.0, 14.0, 14.0).to_path(0.01);

        let region = TatamiRegion {
            exterior,
            holes: vec![hole],
        };

        let cmds = generate_tatami(&region, TatamiParams::default());
        assert!(cmds.len() > 50);

        let mut jump_count = 0_usize;
        let mut cur: Option<(f64, f64)> = None;

        for &cmd in &cmds {
            match cmd {
                StitchCommand::Jump(x, y) => {
                    jump_count += 1;
                    cur = Some((x, y));
                }
                StitchCommand::Stitch(x, y) => {
                    if let Some((px, py)) = cur {
                        let dist = (x - px).hypot(y - py);
                        assert!(
                            dist >= ABS_MIN_STITCH_LENGTH_MM - 1e-6,
                            "stitch {dist} < minimum 0.30 mm"
                        );
                    }
                    // Verify no stitch penetration lands inside the central hole [6.5..13.5].
                    let inside_hole = x > 6.5 && x < 13.5 && y > 6.5 && y < 13.5;
                    assert!(!inside_hole, "stitch landed inside hole at ({x}, {y})");
                    cur = Some((x, y));
                }
                _ => {}
            }
        }

        // Only the initial positioning jump is allowed; zero jumps over the fabric.
        assert_eq!(jump_count, 1);
    }

    #[test]
    fn tatami_supports_rotated_concave_polygon() {
        // L-shaped concave polygon filled at 45 degrees.
        let mut exterior = BezPath::new();
        exterior.move_to((0.0, 0.0));
        exterior.line_to((16.0, 0.0));
        exterior.line_to((16.0, 6.0));
        exterior.line_to((6.0, 6.0));
        exterior.line_to((6.0, 16.0));
        exterior.line_to((0.0, 16.0));
        exterior.close_path();

        let region = TatamiRegion {
            exterior,
            holes: Vec::new(),
        };

        let params = TatamiParams {
            stitch_angle_deg: 45.0,
            ..TatamiParams::default()
        };

        let cmds = generate_tatami(&region, params);
        assert!(cmds.len() > 40);
        // No stitch should land in the concave cutout (x > 6.5 && y > 6.5).
        for &cmd in &cmds {
            if let StitchCommand::Stitch(x, y) = cmd {
                assert!(
                    !(x > 6.5 && y > 6.5),
                    "stitch landed in concave cutout at ({x}, {y})"
                );
            }
        }
    }
}
