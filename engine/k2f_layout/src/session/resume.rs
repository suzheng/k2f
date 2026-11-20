//! Resume `paginate_flow_items` at the dirty keep-group and stop on a checkpoint.
//!
//! Stop only after the caller's dirty range, on a keep-group boundary, when
//! the cursor and the following node ids match the previous run. A dirty id
//! that is not in this flow (a running block) leaves the flow reusable.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use k2f_core::{for_each_node, Align, CanvasMode, Pt, SemanticNode};

use super::cache::MemoryInner;
use super::flow_log::{ColumnSnap, FlowCheckpoint, FlowLog, ItemRecord};
use crate::flow::{apply_gap, ensure_group_starts_together, keep_group_end, place_item};
use crate::pagination::Paginator;
use crate::LayoutContext;

pub(crate) fn paginate_recorded(
    items: &[SemanticNode],
    paginator: &mut Paginator,
    content_width: Pt,
    gap: Pt,
    align_items: Align,
    canvas_mode: CanvasMode,
    ctx: &LayoutContext,
) -> Result<(), String> {
    let memory = ctx
        .memory
        .clone()
        .ok_or_else(|| "recorded pagination without session memory".to_string())?;
    memory.borrow_mut().depth += 1;
    let result = drive(
        &memory,
        items,
        paginator,
        content_width,
        gap,
        align_items,
        canvas_mode,
        ctx,
    );
    memory.borrow_mut().depth -= 1;
    result
}

fn drive(
    memory: &Rc<RefCell<MemoryInner>>,
    items: &[SemanticNode],
    paginator: &mut Paginator,
    content_width: Pt,
    gap: Pt,
    align_items: Align,
    canvas_mode: CanvasMode,
    ctx: &LayoutContext,
) -> Result<(), String> {
    let page = paginator.page_config.clone();
    let (dirty, previous) = {
        let guard = memory.borrow();
        let pass = guard
            .pass
            .as_ref()
            .ok_or("layout memory has no active pass")?;
        (pass.dirty.clone(), pass.previous.clone())
    };
    let previous = previous.filter(|log| {
        log.page == page
            && log.content_width == content_width
            && log.gap == gap
            && log.align == align_items
            && log.mode == canvas_mode
    });

    let (start, stop) = resume_range(items, dirty.as_ref(), previous.as_ref());
    let mut records = Vec::new();
    if start > 0 {
        if let Some(log) = &previous {
            records.extend(log.items[..start].iter().cloned());
            restore_prefix(paginator, log, start);
        }
    }

    let n = items.len();
    let mut i = start;
    let mut recomputed = 0;
    while i < n {
        let previous_keeps = i > 0 && items[i - 1].keep_with_next;
        let now = snapshot(paginator, items, i);
        if let Some(log) = &previous {
            if i < log.items.len()
                && may_stop(
                    i,
                    stop,
                    previous_keeps,
                    &now,
                    &log.items[i].checkpoint,
                    suffix_ids_match(log, items, i),
                )
            {
                append_fragments(paginator, &log.items[i..]);
                records.extend(log.items[i..].iter().cloned());
                store_log(
                    memory,
                    page,
                    content_width,
                    gap,
                    align_items,
                    canvas_mode,
                    items,
                    records,
                    recomputed,
                );
                return Ok(());
            }
        }

        let before = child_lens(paginator);
        let group_end = keep_group_end(items, i);
        if canvas_mode == CanvasMode::Paged && !previous_keeps {
            ensure_group_starts_together(items, i, group_end, paginator, content_width, gap, ctx)?;
        }
        place_item(
            &items[i],
            paginator,
            content_width,
            align_items,
            canvas_mode,
            ctx,
        )?;
        if gap != Pt::ZERO && i + 1 < n {
            apply_gap(paginator, gap, canvas_mode);
        }
        records.push(ItemRecord {
            checkpoint: now,
            fragments: take_new(paginator, &before),
        });
        recomputed += 1;
        i += 1;
    }

    store_log(
        memory,
        page,
        content_width,
        gap,
        align_items,
        canvas_mode,
        items,
        records,
        recomputed,
    );
    Ok(())
}

/// Where a resumed flow is allowed to reuse the previous log.
#[derive(Clone, Copy)]
enum ResumeStop {
    /// Caller asked for a full pass (`dirty == None`), or the log cannot resume.
    Never,
    /// Recompute through this index, then stop on a later matching checkpoint.
    After(usize),
    /// No item in this flow is dirty. The first matching checkpoint may stop.
    Entire,
}

impl ResumeStop {
    fn past(self, index: usize) -> bool {
        match self {
            Self::Never => false,
            Self::After(last) => index > last,
            Self::Entire => true,
        }
    }
}

fn resume_range(
    items: &[SemanticNode],
    dirty: Option<&HashSet<String>>,
    previous: Option<&FlowLog>,
) -> (usize, ResumeStop) {
    let Some(dirty) = dirty else {
        return (0, ResumeStop::Never);
    };
    let Some(log) = previous else {
        return (0, ResumeStop::Never);
    };
    let Some((first, last)) = dirty_bounds(items, dirty) else {
        return (0, ResumeStop::Entire);
    };
    let start = group_start(items, first);
    if start < items.len() && prefix_ok(log, items, start) {
        (start, ResumeStop::After(last))
    } else {
        (0, ResumeStop::Never)
    }
}

fn dirty_bounds(items: &[SemanticNode], dirty: &HashSet<String>) -> Option<(usize, usize)> {
    let mut first = None;
    let mut last = None;
    for (index, item) in items.iter().enumerate() {
        if subtree_dirty(item, dirty) {
            if first.is_none() {
                first = Some(index);
            }
            last = Some(index);
        }
    }
    Some((first?, last?))
}

fn subtree_dirty(node: &SemanticNode, dirty: &HashSet<String>) -> bool {
    let mut hit = false;
    for_each_node(node, &mut |n| {
        if dirty.contains(&n.id) {
            hit = true;
        }
    });
    hit
}

fn group_start(items: &[SemanticNode], index: usize) -> usize {
    let mut start = index;
    while start > 0 && items[start - 1].keep_with_next {
        start -= 1;
    }
    start
}

fn prefix_ok(log: &FlowLog, items: &[SemanticNode], start: usize) -> bool {
    start < items.len()
        && start < log.items.len()
        && (0..start).all(|i| log.ids.get(i).is_some_and(|id| id == &items[i].id))
}

fn suffix_ids_match(log: &FlowLog, items: &[SemanticNode], index: usize) -> bool {
    log.ids.len() == items.len()
        && log.ids[index..]
            .iter()
            .zip(items[index..].iter())
            .all(|(id, node)| id == &node.id)
}

fn may_stop(
    index: usize,
    stop: ResumeStop,
    previous_keeps: bool,
    now: &FlowCheckpoint,
    prev: &FlowCheckpoint,
    ids_match: bool,
) -> bool {
    stop.past(index) && !previous_keeps && ids_match && now == prev
}

fn snapshot(paginator: &Paginator, items: &[SemanticNode], index: usize) -> FlowCheckpoint {
    let end = keep_group_end(items, index);
    FlowCheckpoint {
        page_index: paginator.current_page_index,
        current_y: paginator.current_y,
        remaining: paginator.remaining_height(),
        column: paginator.column_band.as_ref().map(ColumnSnap::from_band),
        keep_ids: items[index..=end]
            .iter()
            .map(|node| node.id.clone())
            .collect(),
    }
}

fn child_lens(paginator: &Paginator) -> Vec<usize> {
    paginator
        .pages
        .iter()
        .map(|page| page.root.children.len())
        .collect()
}

fn take_new(paginator: &Paginator, before: &[usize]) -> Vec<(usize, Rc<k2f_core::GeometryNode>)> {
    let mut out = Vec::new();
    for (idx, page) in paginator.pages.iter().enumerate() {
        let start = before.get(idx).copied().unwrap_or(0);
        for child in page.root.children.iter().skip(start) {
            out.push((idx, Rc::new(child.clone())));
        }
    }
    out
}

fn restore_prefix(paginator: &mut Paginator, log: &FlowLog, start: usize) {
    append_fragments(paginator, &log.items[..start]);
    let checkpoint = &log.items[start].checkpoint;
    paginator.ensure_page_slot(checkpoint.page_index);
    paginator.pages.truncate(checkpoint.page_index + 1);
    paginator.current_page_index = checkpoint.page_index;
    paginator.current_y = checkpoint.current_y;
    paginator.column_band = checkpoint.column.as_ref().map(ColumnSnap::to_band);
}

fn append_fragments(paginator: &mut Paginator, records: &[ItemRecord]) {
    for record in records {
        for (page_idx, geo) in &record.fragments {
            paginator.ensure_page_slot(*page_idx);
            paginator.pages[*page_idx]
                .root
                .children
                .push((**geo).clone());
        }
    }
}

fn store_log(
    memory: &Rc<RefCell<MemoryInner>>,
    page: k2f_core::PageConfig,
    content_width: Pt,
    gap: Pt,
    align: Align,
    mode: CanvasMode,
    items: &[SemanticNode],
    records: Vec<ItemRecord>,
    recomputed: usize,
) {
    let log = FlowLog {
        page,
        content_width,
        gap,
        align,
        mode,
        ids: items.iter().map(|node| node.id.clone()).collect(),
        items: records,
    };
    let mut guard = memory.borrow_mut();
    if let Some(pass) = guard.pass.as_mut() {
        pass.new_log = Some(log);
        pass.recomputed = recomputed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checkpoint(page: usize) -> FlowCheckpoint {
        FlowCheckpoint {
            page_index: page,
            current_y: Pt(10_000),
            remaining: Pt(20_000),
            column: None,
            keep_ids: vec!["a".into(), "b".into()],
        }
    }

    #[test]
    fn stop_requires_a_matching_checkpoint_after_the_dirty_range() {
        let now = checkpoint(1);
        let same = checkpoint(1);
        let after = ResumeStop::After(1);
        assert!(!may_stop(1, after, false, &now, &same, true));
        assert!(!may_stop(2, after, true, &now, &same, true));
        assert!(!may_stop(2, after, false, &now, &same, false));
        assert!(may_stop(2, after, false, &now, &same, true));
        let later = checkpoint(2);
        assert!(!may_stop(2, after, false, &now, &later, true));
        assert!(may_stop(0, ResumeStop::Entire, false, &now, &same, true));
        assert!(!may_stop(0, ResumeStop::Never, false, &now, &same, true));
    }
}
