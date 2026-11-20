//! Documents for the invalidation rules. Sizes use a 14.4pt line so a page
//! of N lines is exact with the 36pt margins from [`super::page`].

use k2f_core::{
    BreakInside, FixedSizeHint, GridTrack, LayoutHint, ListMarkerType, NodeContent, Pt,
    RunningBlockNode, RunningBlockPosition, SemanticNode, TableDataSource, TableSpec,
};

use super::{doc, manifest, package_with, page, para, roboto, THEME};
use k2f_package::Package;

const LINE: i128 = 14_400;

fn lines_page(lines: i128) -> k2f_core::PageConfig {
    page(420_000, LINE * lines + 72_000)
}

pub fn heading_theme() -> String {
    THEME.replacen(
        "\"body\":",
        "\"h1\": { \"font_family\": \"default\", \"font_size\": 12000, \"line_height_mult\": 1200, \"color\": \"black\" }, \"body\":",
        1,
    )
}

pub fn list_item(id: &str, text: &str) -> SemanticNode {
    SemanticNode {
        id: id.into(),
        role: "list_item".into(),
        list_id: Some("list_a".into()),
        marker_type: Some(ListMarkerType::Number),
        content: NodeContent::Text(text.into()),
        ..Default::default()
    }
}

fn grid(
    id: &str,
    columns: Vec<GridTrack>,
    rows: Vec<GridTrack>,
    width: i128,
    height: Option<i128>,
    children: Vec<SemanticNode>,
) -> SemanticNode {
    SemanticNode {
        id: id.into(),
        role: "section".into(),
        content: NodeContent::Container { children },
        layout: Some(LayoutHint::Grid {
            columns,
            rows,
            gap: 0,
            row_gap: None,
            column_gap: None,
            cell_align: None,
            size: FixedSizeHint {
                width: Some(Pt(width)),
                height: height.map(Pt),
            },
        }),
        ..Default::default()
    }
}

/// Auto column plus `fr`. Widening the label shrinks the other cell.
pub fn auto_grid_package() -> Package {
    let sheet = grid(
        "sheet",
        vec![GridTrack::Auto { auto: true }, GridTrack::Fr { fr: 1 }],
        vec![GridTrack::Auto { auto: true }],
        280_000,
        None,
        vec![
            para("label", "Hi"),
            para("value", "The quick brown fox jumps over the lazy dog."),
        ],
    );
    package_with(
        manifest("auto-grid", page(595_000, 842_000), doc(vec![sheet])),
        THEME,
        roboto(),
    )
}

/// Auto row above an `fr` row inside a fixed height. A taller top row
/// leaves less space on the `fr` track.
pub fn fr_grid_package() -> Package {
    let sheet = grid(
        "sheet",
        vec![GridTrack::Fr { fr: 1 }],
        vec![GridTrack::Auto { auto: true }, GridTrack::Fr { fr: 1 }],
        280_000,
        Some(80_000),
        vec![para("top", "Top"), para("bot", "Bottom")],
    );
    package_with(
        manifest("fr-grid", page(595_000, 842_000), doc(vec![sheet])),
        THEME,
        roboto(),
    )
}

pub fn numbered_list_package() -> Package {
    package_with(
        manifest(
            "numbers",
            page(595_000, 842_000),
            doc(vec![
                list_item("li0", "Alpha"),
                list_item("li1", "Beta"),
                list_item("li2", "Gamma"),
            ]),
        ),
        THEME,
        roboto(),
    )
}

pub fn paged_header_package(count: usize) -> Package {
    let children = (0..count)
        .map(|i| para(&format!("p{i}"), &format!("Line {i} stays alone.")))
        .collect();
    let mut manifest = manifest("pages", lines_page(1), doc(children));
    manifest.running_blocks = vec![RunningBlockNode {
        position: RunningBlockPosition::Header,
        node: para("hdr", "Page {{page_current}} of {{page_total}}"),
    }];
    package_with(manifest, THEME, roboto())
}

pub fn header_table_package() -> Package {
    let cell = |id: &str, text: &str| para(id, text);
    let table = SemanticNode {
        id: "sheet".into(),
        role: "table".into(),
        content: NodeContent::Table(TableSpec {
            column_widths: vec![GridTrack::Fr { fr: 1 }],
            header_rows: 1,
            gap: 0,
            row_gap: None,
            column_gap: None,
            data: TableDataSource::Inline {
                rows: vec![
                    vec![cell("h", "Head")],
                    vec![cell("b1", "Row one")],
                    vec![cell("b2", "Row two")],
                    vec![cell("b3", "Row three")],
                ],
            },
        }),
        ..Default::default()
    };
    package_with(
        manifest("header-table", lines_page(2), doc(vec![table])),
        THEME,
        roboto(),
    )
}

/// `lead` plus a two-line `avoid` block fill a three-line page.
pub fn break_inside_package() -> Package {
    let lead = para("lead", "Lead");
    let mut tall = para("tall", "One\nTwo");
    tall.break_inside = BreakInside::Avoid;
    package_with(
        manifest("avoid", lines_page(3), doc(vec![lead, tall])),
        THEME,
        roboto(),
    )
}

/// Two-line pages. Promoting `head` to `h1` sets `keep_with_next` and
/// pushes `tail` onto a new page without changing `head`'s text height.
pub fn keep_role_package() -> Package {
    let mut manifest = manifest(
        "role",
        lines_page(2),
        doc(vec![
            para("pad", "Pad"),
            para("head", "Head"),
            para("mate", "Mate"),
            para("tail", "Tail"),
        ]),
    );
    manifest.running_blocks = vec![RunningBlockNode {
        position: RunningBlockPosition::Header,
        node: para("hdr", "{{page_current}}/{{page_total}}"),
    }];
    package_with(manifest, &heading_theme(), roboto())
}
