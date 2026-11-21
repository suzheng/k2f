//! In-memory edit session.
//!
//! State A lives on the [`k2f_package::Package`]. Visible geometry comes from
//! `layout_with_memory` (the same layout and render plan as `compile_outcome`,
//! with text measurement and pagination reused across keys). The caret is
//! window data and is not written into the package.

mod caret;
mod error;
mod invalidate;
mod session;
mod size_drag;
mod source_line;
mod txn;

pub use caret::{caret_from_point, caret_in_boxes, Caret};
pub use error::EditError;
pub use invalidate::{dirty_range, DirtyRange, EditTxn};
pub use k2f_core::{byte_at_char, BytePos, CharPos};
pub use k2f_layout::SessionLayout;
pub use session::{CaretMark, EditSession, GlyphBox, SiblingStep, Span, NO_NODE_POSITION};
pub use size_drag::{
    box_size_after_drag, column_of_cell, track_after_drag, BoxEdge, BoxSize, ColumnHit,
    FR_DRAG_STEP,
};
