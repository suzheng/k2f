//! Whether a lock page can keep the bitmap already on screen.
//! Compared in memory. The lock file has no per-page hash.

use k2f_core::{LockFile, PageRenderPlan, PaintOp};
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
    let Some(old_plan) = plan_for(old_lock, old_page.index) else {
        return false;
    };
    let Some(new_plan) = plan_for(new_lock, new_page.index) else {
        return false;
    };
    if old_plan != new_plan {
        return false;
    }
    images_match(old, new, new_plan)
}

fn plan_for(lock: &LockFile, page_index: usize) -> Option<&PageRenderPlan> {
    lock.render_plan
        .pages
        .iter()
        .find(|page| page.index == page_index)
}

fn images_match(old: &OpenedDocument, new: &OpenedDocument, plan: &PageRenderPlan) -> bool {
    plan.ops.iter().all(|op| {
        let PaintOp::DrawImage { src, .. } = op else {
            return true;
        };
        lookup_image(old.assets(), src) == lookup_image(new.assets(), src)
    })
}
