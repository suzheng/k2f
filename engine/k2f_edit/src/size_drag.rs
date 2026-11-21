//! Turn a pointer delta into a declared size.
//!
//! The session stores millipoints or an `fr` integer. It does not store the
//! pointer's raw pixels, and it does not add `x` or `y`.
//!
//! A `pt` column adds the horizontal millipoints and stays `pt`. An `fr`
//! column adds one `fr` per [`FR_DRAG_STEP`] and stays `fr`. `auto` is rejected.
//! One drag never changes the unit.

use k2f_core::{
    table_row_slots, GridTrack, NodeContent, Pt, RunningBlockNode, SemanticNode, TableDataSource,
};

/// Millipoints of horizontal drag that add one `fr`. Truncation is toward zero.
pub const FR_DRAG_STEP: i64 = 12_000;

/// Declared box. Callers pass both axes; the session does not read image bytes
/// and does not keep an aspect ratio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoxSize {
    pub width: Pt,
    pub height: Pt,
}

/// Which edge of a declared box the pointer is dragging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxEdge {
    Right,
    Bottom,
    /// Right and bottom together. Still two `Pt` values, not a coordinate.
    Corner,
}

/// The column whose right edge was hit. `index` is the last track the cell occupies.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnHit {
    pub table_id: String,
    pub index: usize,
    pub track: GridTrack,
}

pub fn box_size_after_drag(size: BoxSize, edge: BoxEdge, dx_milli: i64, dy_milli: i64) -> BoxSize {
    let width = if matches!(edge, BoxEdge::Right | BoxEdge::Corner) {
        Pt(size.width.0.saturating_add(i128::from(dx_milli)))
    } else {
        size.width
    };
    let height = if matches!(edge, BoxEdge::Bottom | BoxEdge::Corner) {
        Pt(size.height.0.saturating_add(i128::from(dy_milli)))
    } else {
        size.height
    };
    BoxSize { width, height }
}

pub fn track_after_drag(track: GridTrack, dx_milli: i64) -> Result<GridTrack, &'static str> {
    match track {
        GridTrack::Pt { pt } => {
            let next = pt.saturating_add(dx_milli);
            if next <= 0 {
                Err("column width must stay a positive pt")
            } else {
                Ok(GridTrack::Pt { pt: next })
            }
        }
        GridTrack::Fr { fr } => {
            let next = fr.saturating_add(dx_milli / FR_DRAG_STEP);
            if next <= 0 {
                Err("column fraction must stay a positive fr")
            } else {
                Ok(GridTrack::Fr { fr: next })
            }
        }
        GridTrack::Auto { .. } => Err("table columns do not accept auto"),
    }
}

pub fn column_of_cell(
    root: &SemanticNode,
    running: &[RunningBlockNode],
    cell_id: &str,
) -> Option<ColumnHit> {
    search(root, cell_id).or_else(|| {
        running
            .iter()
            .find_map(|block| search(&block.node, cell_id))
    })
}

fn search(node: &SemanticNode, cell_id: &str) -> Option<ColumnHit> {
    if let NodeContent::Table(spec) = &node.content {
        if let TableDataSource::Inline { rows } = &spec.data {
            for row in rows {
                for (cell, slot) in row.iter().zip(table_row_slots(row)) {
                    if cell.id == cell_id {
                        let index = slot.start_col + slot.span - 1;
                        let track = *spec.column_widths.get(index)?;
                        return Some(ColumnHit {
                            table_id: node.id.clone(),
                            index,
                            track,
                        });
                    }
                    if let Some(found) = search(cell, cell_id) {
                        return Some(found);
                    }
                }
            }
        }
    }
    if let NodeContent::Container { children } = &node.content {
        for child in children {
            if let Some(found) = search(child, cell_id) {
                return Some(found);
            }
        }
    }
    None
}
