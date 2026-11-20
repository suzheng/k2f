//! Pagination checkpoints for a session. Not part of the lock.
//!
//! A checkpoint is the cursor before a top-level flow item. It has no item
//! height: equal height is not a reason to stop.

use std::rc::Rc;

use k2f_core::{Align, CanvasMode, GeometryNode, PageConfig, Pt};

use crate::pagination::ColumnBand;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ColumnSnap {
    content_x: Pt,
    widths: Vec<Pt>,
    gap: Pt,
    col: usize,
    band_top: Pt,
    band_bottom: Pt,
    used_max_y: Pt,
}

impl ColumnSnap {
    pub(crate) fn from_band(band: &ColumnBand) -> Self {
        Self {
            content_x: band.content_x,
            widths: band.column_widths.clone(),
            gap: band.gap,
            col: band.col,
            band_top: band.band_top,
            band_bottom: band.band_bottom,
            used_max_y: band.used_max_y,
        }
    }

    pub(crate) fn to_band(&self) -> ColumnBand {
        ColumnBand {
            content_x: self.content_x,
            column_widths: self.widths.clone(),
            gap: self.gap,
            col: self.col,
            band_top: self.band_top,
            band_bottom: self.band_bottom,
            used_max_y: self.used_max_y,
        }
    }
}

/// Cursor before placing one top-level flow item.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct FlowCheckpoint {
    pub page_index: usize,
    pub current_y: Pt,
    pub remaining: Pt,
    pub column: Option<ColumnSnap>,
    /// Upcoming keep group, including this item.
    pub keep_ids: Vec<String>,
}

#[derive(Clone)]
pub(crate) struct ItemRecord {
    pub checkpoint: FlowCheckpoint,
    pub fragments: Vec<(usize, Rc<GeometryNode>)>,
}

#[derive(Clone)]
pub(crate) struct FlowLog {
    pub page: PageConfig,
    pub content_width: Pt,
    pub gap: Pt,
    pub align: Align,
    pub mode: CanvasMode,
    pub ids: Vec<String>,
    pub items: Vec<ItemRecord>,
}
