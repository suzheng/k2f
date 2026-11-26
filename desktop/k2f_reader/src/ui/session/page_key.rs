//! Whether a page can keep the bitmap already on screen.
//! Compared in memory. The lock file has no per-page hash.

use k2f_core::{LayoutResult, PageRenderPlan, PaintOp, RenderPlan};
use k2f_paint::{lookup_image, OpenedDocument};

pub fn page_unchanged(old: &OpenedDocument, new: &OpenedDocument, index: usize) -> bool {
    let (Some(old_lock), Some(new_lock)) = (old.lock(), new.lock()) else {
        return false;
    };
    let (Some(old_page), Some(new_page)) = (
        old_lock.geometry.pages.get(index),
        new_lock.geometry.pages.get(index),
    ) else {
        return false;
    };
    if old_page != new_page {
        return false;
    }
    let Some(old_plan) = plan_for(&old_lock.render_plan, old_page.index) else {
        return false;
    };
    let Some(new_plan) = plan_for(&new_lock.render_plan, new_page.index) else {
        return false;
    };
    if old_plan != new_plan {
        return false;
    }
    images_match(old, new, new_plan)
}

/// Same page slot, same `Page`, and the `PageRenderPlan` with that page's index.
/// A missing page or plan does not match. Vector position is not the plan key.
pub(super) fn layout_page_unchanged(
    old_geometry: &LayoutResult,
    old_plan: &RenderPlan,
    new_geometry: &LayoutResult,
    new_plan: &RenderPlan,
    index: usize,
) -> bool {
    let (Some(old_page), Some(new_page)) =
        (old_geometry.pages.get(index), new_geometry.pages.get(index))
    else {
        return false;
    };
    if old_page != new_page {
        return false;
    }
    match (
        plan_for(old_plan, old_page.index),
        plan_for(new_plan, new_page.index),
    ) {
        (Some(old), Some(new)) => old == new,
        _ => false,
    }
}

fn plan_for(plan: &RenderPlan, page_index: usize) -> Option<&PageRenderPlan> {
    plan.pages.iter().find(|page| page.index == page_index)
}

fn images_match(old: &OpenedDocument, new: &OpenedDocument, plan: &PageRenderPlan) -> bool {
    plan.ops.iter().all(|op| {
        let PaintOp::DrawImage { src, .. } = op else {
            return true;
        };
        lookup_image(old.assets(), src) == lookup_image(new.assets(), src)
    })
}
