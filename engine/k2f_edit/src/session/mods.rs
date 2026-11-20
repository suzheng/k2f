//! Cut, shift, and toggle modifier ranges. Offsets stay on char boundaries.

use k2f_core::Modifier;

pub(crate) const ALLOWED: &[&str] = &[
    "emphasis",
    "link",
    "underline",
    "strikethrough",
    "subscript",
    "superscript",
    "math",
    "syntax_highlight",
];

pub(crate) fn allowed(kind: &str) -> bool {
    ALLOWED.contains(&kind)
}

/// Left keeps `[start, at)`. Right starts at byte 0.
pub(crate) fn split_at(mods: &[Modifier], at: usize) -> (Vec<Modifier>, Vec<Modifier>) {
    let mut left = Vec::new();
    let mut right = Vec::new();
    for modifier in mods {
        let [start, end] = modifier.range;
        if end <= at {
            left.push(modifier.clone());
        } else if start >= at {
            right.push(shift(modifier, at));
        } else {
            if start < at {
                left.push(Modifier {
                    range: [start, at],
                    ..modifier.clone()
                });
            }
            if at < end {
                right.push(Modifier {
                    range: [0, end - at],
                    ..modifier.clone()
                });
            }
        }
    }
    (left, right)
}

pub(crate) fn shift_by(mods: &[Modifier], delta: usize) -> Vec<Modifier> {
    mods.iter()
        .map(|modifier| Modifier {
            range: [modifier.range[0] + delta, modifier.range[1] + delta],
            ..modifier.clone()
        })
        .collect()
}

fn shift(modifier: &Modifier, at: usize) -> Modifier {
    Modifier {
        range: [modifier.range[0] - at, modifier.range[1] - at],
        ..modifier.clone()
    }
}

/// Clip to `[start, end)` and rebase at 0. Unknown types are dropped.
pub(crate) fn clip(mods: &[Modifier], start: usize, end: usize) -> Vec<Modifier> {
    mods.iter()
        .filter(|modifier| allowed(&modifier.mod_type))
        .filter_map(|modifier| {
            let s = modifier.range[0].max(start);
            let e = modifier.range[1].min(end);
            (s < e).then(|| Modifier {
                range: [s - start, e - start],
                mod_type: modifier.mod_type.clone(),
                intent: modifier.intent.clone(),
            })
        })
        .collect()
}

/// Cover `[start, end)` with `kind`, or remove that cover if it is already there.
pub(crate) fn toggle(mods: &mut Vec<Modifier>, start: usize, end: usize, kind: &str, intent: &str) {
    if start >= end {
        return;
    }
    let covered = mods.iter().any(|modifier| {
        modifier.mod_type == kind && modifier.range[0] <= start && modifier.range[1] >= end
    });
    if covered {
        carve(mods, start, end, kind);
    } else {
        mods.retain(|modifier| {
            !(modifier.mod_type == kind
                && modifier.intent == intent
                && overlaps(modifier, start, end))
        });
        mods.push(Modifier {
            range: [start, end],
            mod_type: kind.into(),
            intent: intent.into(),
        });
    }
}

fn overlaps(modifier: &Modifier, start: usize, end: usize) -> bool {
    modifier.range[0] < end && modifier.range[1] > start
}

fn carve(mods: &mut Vec<Modifier>, start: usize, end: usize, kind: &str) {
    let mut next = Vec::new();
    for modifier in mods.drain(..) {
        if modifier.mod_type != kind || !overlaps(&modifier, start, end) {
            next.push(modifier);
            continue;
        }
        let [s, e] = modifier.range;
        if s < start {
            next.push(Modifier {
                range: [s, start],
                ..modifier.clone()
            });
        }
        if e > end {
            next.push(Modifier {
                range: [end, e],
                ..modifier.clone()
            });
        }
    }
    *mods = next;
}
