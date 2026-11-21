//! Hard newlines in one node. Code blocks keep `\n` in the source, and a blank
//! line has no glyphs, so the caret and the click use these bands.

use k2f_core::{GeometryNode, GlyphPosition, Pt};

#[derive(Debug, Clone, Copy)]
struct SrcLine {
    start: usize,
    end: usize,
}

/// One source line. `start` and `end` are scalar indexes. `end` is the newline
/// or the text length. A blank line has `start == end`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LineBand {
    pub start: usize,
    pub end: usize,
    pub top: Pt,
    pub height: Pt,
}

pub(crate) fn edges_at(text: &str, index: usize) -> Option<(usize, usize)> {
    let lines = source_lines(text);
    let line = lines
        .iter()
        .find(|line| index >= line.start && index <= line.end)
        .or_else(|| lines.last())?;
    Some((line.start, line.end))
}

pub(crate) fn line_bands(node: &GeometryNode, text: &str) -> Vec<LineBand> {
    let lines = source_lines(text);
    if lines.is_empty() {
        return Vec::new();
    }
    let rows = glyph_tops(node);
    let nonempty: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.start < line.end)
        .map(|(index, _)| index)
        .collect();
    if rows.len() != nonempty.len() || rows.is_empty() {
        return even_bands(node, &lines);
    }
    let known: Vec<(usize, i128)> = nonempty
        .iter()
        .zip(rows.iter())
        .map(|(&i, &t)| (i, t))
        .collect();
    let (lead, trail) = steps(node, &lines, &known);
    let tops = fill_tops(lines.len(), &known, lead, trail);
    bands_from(&lines, &tops, trail)
}

pub(crate) fn band_at_y<'a>(
    node: &GeometryNode,
    bands: &'a [LineBand],
    y: Pt,
) -> Option<&'a LineBand> {
    let first = bands.first()?;
    if y < first.top {
        return Some(first);
    }
    for (index, band) in bands.iter().enumerate() {
        let bottom = bands
            .get(index + 1)
            .map(|next| next.top)
            .unwrap_or(Pt(node.y.0 + node.height.0));
        if y < bottom {
            return Some(band);
        }
    }
    bands.last()
}

/// Left edge of the first source glyph. A blank line draws the caret here.
pub(crate) fn content_left(node: &GeometryNode) -> Pt {
    let left = node
        .glyphs
        .iter()
        .filter(|glyph| source_glyph(glyph))
        .map(|glyph| glyph.x_offset.0)
        .min();
    match left {
        Some(x) => Pt(node.x.0 + x),
        None => node.x,
    }
}

fn source_lines(text: &str) -> Vec<SrcLine> {
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut index = 0usize;
    for ch in text.chars() {
        if ch == '\n' {
            lines.push(SrcLine { start, end: index });
            start = index + 1;
        }
        index += 1;
    }
    lines.push(SrcLine { start, end: index });
    lines
}

fn source_glyph(glyph: &GlyphPosition) -> bool {
    glyph.cluster != GlyphPosition::CLUSTER_NOT_SOURCE && glyph.x_advance.0 > 0
}

fn glyph_tops(node: &GeometryNode) -> Vec<i128> {
    let mut tops = Vec::new();
    for glyph in &node.glyphs {
        if !source_glyph(glyph) {
            continue;
        }
        let top = node.y.0 + glyph.y_offset.0;
        if !tops.contains(&top) {
            tops.push(top);
        }
    }
    tops.sort_unstable();
    tops
}

fn even_bands(node: &GeometryNode, lines: &[SrcLine]) -> Vec<LineBand> {
    let count = lines.len().max(1) as i128;
    let height = (node.height.0 / count).max(1);
    lines
        .iter()
        .enumerate()
        .map(|(index, line)| LineBand {
            start: line.start,
            end: line.end,
            top: Pt(node.y.0 + index as i128 * height),
            height: Pt(height),
        })
        .collect()
}

/// Step above the first glyph row, and step below the last.
/// One glyph row uses the box: uniform padding cancels, so a trailing blank
/// lands on the next line even when the glyph sits below the line top.
fn steps(node: &GeometryNode, lines: &[SrcLine], known: &[(usize, i128)]) -> (i128, i128) {
    if known.len() >= 2 {
        let lead = gap_step(known[0].1, known[1].1, known[1].0 - known[0].0);
        let last = known.len() - 1;
        let trail = gap_step(
            known[last - 1].1,
            known[last].1,
            known[last].0 - known[last - 1].0,
        );
        return (lead, trail);
    }
    let Some(&(index, top)) = known.first() else {
        let height = (node.height.0 / lines.len().max(1) as i128).max(1);
        return (height, height);
    };
    let leading = index;
    let trailing = lines.len() - index - 1;
    let g = top - node.y.0;
    let denom = 1 + trailing as i128 - leading as i128;
    if denom != 0 {
        let height = (node.height.0 - 2 * g) / denom;
        if height > 0 {
            return (height, height);
        }
    }
    let height = if leading > 0 && g > 0 {
        (g / leading as i128).max(1)
    } else {
        let below = node.height.0 - g;
        (below / (1 + trailing).max(1) as i128).max(1)
    };
    (height, height)
}

fn gap_step(from: i128, to: i128, lines: usize) -> i128 {
    let span = lines as i128;
    if span <= 0 {
        return 1;
    }
    let height = (to - from) / span;
    if height > 0 {
        height
    } else {
        1
    }
}

fn fill_tops(len: usize, known: &[(usize, i128)], lead: i128, trail: i128) -> Vec<i128> {
    let mut tops = vec![0i128; len];
    if known.is_empty() {
        return tops;
    }
    for &(index, top) in known {
        if index < len {
            tops[index] = top;
        }
    }
    let (first, first_top) = known[0];
    for index in 0..first {
        tops[index] = first_top - (first - index) as i128 * lead;
    }
    for pair in known.windows(2) {
        let (left, left_top) = pair[0];
        let (right, right_top) = pair[1];
        let span = (right - left) as i128;
        if span <= 0 {
            continue;
        }
        for index in (left + 1)..right {
            tops[index] = left_top + (right_top - left_top) * (index - left) as i128 / span;
        }
    }
    let (last, last_top) = known[known.len() - 1];
    for index in (last + 1)..len {
        tops[index] = last_top + (index - last) as i128 * trail;
    }
    tops
}

fn bands_from(lines: &[SrcLine], tops: &[i128], trail: i128) -> Vec<LineBand> {
    lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let top = tops.get(index).copied().unwrap_or(0);
            let height = tops
                .get(index + 1)
                .map(|next| (*next - top).max(1))
                .unwrap_or_else(|| trail.max(1));
            LineBand {
                start: line.start,
                end: line.end,
                top: Pt(top),
                height: Pt(height),
            }
        })
        .collect()
}
