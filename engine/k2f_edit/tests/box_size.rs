//! Declared sizes: image, form box, and a `pt` or `fr` column.
//!
//! A drag delta is converted once, then one session call writes the field.
//! Preview does not push undo. Nodes still have no coordinates.

mod common;

use std::collections::BTreeMap;

use common::{compile_like, doc, manifest, package_with, page, para, roboto, THEME};
use k2f_core::{
    find_node, Align, FixedSizeHint, FormFieldKind, FormFieldSpec, GeometryNode, GridTrack,
    JustifyContent, LayoutHint, NodeContent, Pt, SemanticNode, StackDirection, TableDataSource,
    TableSpec,
};
use k2f_edit::{
    box_size_after_drag, dirty_range, track_after_drag, BoxEdge, BoxSize, DirtyRange, EditError,
    EditSession, EditTxn, FR_DRAG_STEP,
};
use k2f_package::Package;

const FONT: &str = "assets/fonts/Roboto-Regular.ttf";

fn assert_matches(session: &EditSession) {
    let compiled = compile_like(session);
    assert_eq!(session.geometry(), &compiled.lock.geometry);
    assert_eq!(session.render_plan(), &compiled.lock.render_plan);
}

/// Start alignment, so a declared image width is the box width.
/// The default flow stretches, which hides a width still inside the column.
fn hug(children: Vec<SemanticNode>) -> SemanticNode {
    SemanticNode {
        id: "root".into(),
        role: "document".into(),
        layout: Some(LayoutHint::Stack {
            direction: StackDirection::Vertical,
            gap: 0,
            align_items: Align::Start,
            justify_content: JustifyContent::Start,
            size: FixedSizeHint::default(),
        }),
        content: NodeContent::Container { children },
        ..Default::default()
    }
}

fn open(children: Vec<SemanticNode>) -> EditSession {
    EditSession::open(package_with(
        manifest("size", page(595_000, 842_000), doc(children)),
        THEME,
        roboto(),
    ))
    .expect("open")
}

fn open_hug(children: Vec<SemanticNode>) -> EditSession {
    EditSession::open(package_with(
        manifest("size", page(595_000, 842_000), hug(children)),
        THEME,
        roboto(),
    ))
    .expect("open")
}

fn open_packed(children: Vec<SemanticNode>) -> EditSession {
    let mut fonts = BTreeMap::new();
    fonts.insert(FONT.into(), roboto());
    let pkg = Package::from_engine_parts(
        "size".into(),
        None,
        None,
        manifest("size", page(595_000, 842_000), doc(children)),
        THEME.into(),
        fonts,
        BTreeMap::new(),
    )
    .expect("package");
    EditSession::open(pkg).expect("open")
}

fn image(id: &str, width: i128, height: i128) -> SemanticNode {
    SemanticNode {
        id: id.into(),
        role: "body".into(),
        content: NodeContent::Image {
            src: "assets/images/mark.png".into(),
            width: Pt(width),
            height: Pt(height),
        },
        ..Default::default()
    }
}

fn field(width: i128, height: i128) -> SemanticNode {
    SemanticNode {
        id: "name".into(),
        role: "form_field".into(),
        content: NodeContent::FormField(FormFieldSpec {
            kind: FormFieldKind::Text,
            value: "Ada".into(),
            placeholder: None,
            width: Some(Pt(width)),
            height: Some(Pt(height)),
            lines: None,
            max_length: Some(40),
            required: false,
        }),
        ..Default::default()
    }
}

fn table(tracks: Vec<GridTrack>) -> SemanticNode {
    SemanticNode {
        id: "sheet".into(),
        role: "table".into(),
        content: NodeContent::Table(TableSpec {
            column_widths: tracks,
            header_rows: 0,
            gap: 4_000,
            row_gap: None,
            column_gap: None,
            data: TableDataSource::Inline {
                rows: vec![vec![para("a", "Alpha"), para("b", "Value")]],
            },
        }),
        ..Default::default()
    }
}

fn geo(session: &EditSession, id: &str) -> GeometryNode {
    fn walk<'a>(node: &'a GeometryNode, id: &str) -> Option<&'a GeometryNode> {
        if node.id == id {
            return Some(node);
        }
        node.children.iter().find_map(|child| walk(child, id))
    }
    session
        .geometry()
        .pages
        .iter()
        .find_map(|page| walk(&page.root, id))
        .unwrap_or_else(|| panic!("{id} box"))
        .clone()
}

fn shown_width(session: &EditSession, id: &str) -> i128 {
    fn walk<'a>(node: &'a GeometryNode, id: &str) -> Option<&'a GeometryNode> {
        if node.id == id {
            return Some(node);
        }
        node.children.iter().find_map(|child| walk(child, id))
    }
    session
        .shown_layout()
        .geometry
        .pages
        .iter()
        .find_map(|page| walk(&page.root, id))
        .unwrap_or_else(|| panic!("{id} preview"))
        .width
        .0
}

fn image_box(root: &SemanticNode, id: &str) -> (i128, i128, String) {
    match &find_node(root, id).unwrap().content {
        NodeContent::Image { width, height, src } => (width.0, height.0, src.clone()),
        other => panic!("{id} is {other:?}"),
    }
}

fn tracks_of(root: &SemanticNode) -> Vec<GridTrack> {
    match &find_node(root, "sheet").unwrap().content {
        NodeContent::Table(spec) => spec.column_widths.clone(),
        other => panic!("sheet is {other:?}"),
    }
}

fn form_box(root: &SemanticNode) -> (String, i128, i128) {
    match &find_node(root, "name").unwrap().content {
        NodeContent::FormField(spec) => (
            spec.value.clone(),
            spec.width.unwrap().0,
            spec.height.unwrap().0,
        ),
        other => panic!("name is {other:?}"),
    }
}

fn dirty(root: &SemanticNode, txn: &EditTxn) -> Vec<String> {
    match dirty_range(root, txn) {
        DirtyRange::Nodes(ids) => ids,
        DirtyRange::Skip => panic!("size change must reflow"),
    }
}

fn assert_no_undo(session: &mut EditSession) {
    let err = session.undo().unwrap_err();
    assert!(matches!(err, EditError::EmptyHistory), "{err}");
}

fn has_coord_key(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(map) => {
            map.keys().any(|key| key == "x" || key == "y") || map.values().any(has_coord_key)
        }
        serde_json::Value::Array(items) => items.iter().any(has_coord_key),
        _ => false,
    }
}

#[test]
fn drag_rule_keeps_pt_and_fr() {
    let pt = track_after_drag(GridTrack::Pt { pt: 100_000 }, 20_000).unwrap();
    assert_eq!(pt, GridTrack::Pt { pt: 120_000 });
    let fr = track_after_drag(GridTrack::Fr { fr: 1 }, FR_DRAG_STEP).unwrap();
    assert_eq!(fr, GridTrack::Fr { fr: 2 });
    let held = track_after_drag(GridTrack::Fr { fr: 1 }, FR_DRAG_STEP - 1).unwrap();
    assert_eq!(held, GridTrack::Fr { fr: 1 });
    assert!(track_after_drag(GridTrack::Auto { auto: true }, 1_000).is_err());
    assert!(track_after_drag(GridTrack::Pt { pt: 1_000 }, -1_000).is_err());
    assert!(track_after_drag(GridTrack::Fr { fr: 1 }, -FR_DRAG_STEP).is_err());

    let start = BoxSize {
        width: Pt(80_000),
        height: Pt(40_000),
    };
    let wider = box_size_after_drag(start, BoxEdge::Right, 80_000, 99_000);
    assert_eq!(wider.width, Pt(160_000));
    assert_eq!(wider.height, Pt(40_000));
    let grown = box_size_after_drag(start, BoxEdge::Corner, 60_000, 32_000);
    assert_eq!((grown.width, grown.height), (Pt(140_000), Pt(72_000)));
}

#[test]
fn image_widen_matches_compile() {
    let mut session = open_hug(vec![
        para("before", "Before"),
        image("fig", 80_000, 40_000),
        para("after", "After the image."),
    ]);
    let before_y = geo(&session, "before").y.0;
    let ids = dirty(
        &session.package().root,
        &EditTxn::Flow {
            node_id: "fig".into(),
        },
    );
    assert!(ids.iter().any(|id| id == "fig"));
    assert!(ids.iter().any(|id| id == "after"));
    assert!(!ids.iter().any(|id| id == "before"));

    let next = box_size_after_drag(
        BoxSize {
            width: Pt(80_000),
            height: Pt(40_000),
        },
        BoxEdge::Right,
        80_000,
        0,
    );
    session
        .set_image_size("fig", next.width, next.height)
        .unwrap();
    let (width, height, src) = image_box(&session.package().root, "fig");
    assert_eq!(
        (width, height, src.as_str()),
        (160_000, 40_000, "assets/images/mark.png")
    );
    assert_eq!(geo(&session, "fig").width.0, 160_000);
    assert_eq!(geo(&session, "fig").height.0, 40_000);
    assert_eq!(geo(&session, "before").y.0, before_y);
    assert_matches(&session);

    session.undo().unwrap();
    assert_eq!(image_box(&session.package().root, "fig").0, 80_000);
    assert_matches(&session);
}

#[test]
fn fr_column_redistributes_and_matches_compile() {
    let mut session = open(vec![
        table(vec![GridTrack::Fr { fr: 1 }, GridTrack::Fr { fr: 1 }]),
        para("tail", "After the table."),
    ]);
    let ids = dirty(
        &session.package().root,
        &EditTxn::Tracks {
            node_id: "sheet".into(),
        },
    );
    assert!(ids.iter().any(|id| id == "sheet"));
    assert!(ids.iter().any(|id| id == "a") && ids.iter().any(|id| id == "b"));
    assert!(!ids.iter().any(|id| id == "tail"), "{ids:?}");

    let next = track_after_drag(GridTrack::Fr { fr: 1 }, FR_DRAG_STEP).unwrap();
    session.set_column_track("sheet", 0, next).unwrap();
    assert_eq!(
        tracks_of(&session.package().root),
        vec![GridTrack::Fr { fr: 2 }, GridTrack::Fr { fr: 1 }]
    );
    let a = geo(&session, "a");
    let b = geo(&session, "b");
    assert!(a.width.0 > b.width.0, "fr 2 must take more than fr 1");
    assert_matches(&session);

    session.undo().unwrap();
    assert_eq!(
        tracks_of(&session.package().root),
        vec![GridTrack::Fr { fr: 1 }, GridTrack::Fr { fr: 1 }]
    );
    assert_matches(&session);
}

#[test]
fn pt_column_drag_stays_pt_and_matches_compile() {
    let mut session = open(vec![table(vec![
        GridTrack::Pt { pt: 100_000 },
        GridTrack::Pt { pt: 80_000 },
    ])]);
    let next = track_after_drag(GridTrack::Pt { pt: 100_000 }, 20_000).unwrap();
    session.set_column_track("sheet", 0, next).unwrap();
    assert_eq!(
        tracks_of(&session.package().root),
        vec![GridTrack::Pt { pt: 120_000 }, GridTrack::Pt { pt: 80_000 }]
    );
    assert_eq!(geo(&session, "a").width.0, 120_000);
    assert_eq!(geo(&session, "b").width.0, 80_000);
    assert_matches(&session);
}

#[test]
fn form_box_moves_the_next_paragraph() {
    let mut session = open(vec![
        para("label", "Name"),
        field(180_000, 24_000),
        para("after", "After the field."),
    ]);
    assert!(matches!(
        dirty_range(&session.package().root, &EditTxn::Form),
        DirtyRange::Skip
    ));
    let ids = dirty(
        &session.package().root,
        &EditTxn::Flow {
            node_id: "name".into(),
        },
    );
    assert!(ids.iter().any(|id| id == "name"));
    assert!(ids.iter().any(|id| id == "after"));
    assert!(!ids.iter().any(|id| id == "label"));
    let label_y = geo(&session, "label").y.0;
    let after_y = geo(&session, "after").y.0;

    let next = box_size_after_drag(
        BoxSize {
            width: Pt(180_000),
            height: Pt(24_000),
        },
        BoxEdge::Corner,
        60_000,
        48_000,
    );
    session
        .set_form_size("name", next.width, next.height)
        .unwrap();
    assert_eq!(
        form_box(&session.package().root),
        ("Ada".into(), 240_000, 72_000)
    );
    assert_eq!(geo(&session, "label").y.0, label_y);
    assert!(geo(&session, "after").y.0 > after_y);
    assert_eq!(geo(&session, "name").width.0, 240_000);
    assert_eq!(geo(&session, "name").height.0, 72_000);
    assert_matches(&session);

    let layouts = session.relayout_count();
    let y = geo(&session, "after").y.0;
    session.write_node_text("name", "Grace").unwrap();
    assert_eq!(session.node_text("name"), Some("Grace"));
    assert_eq!(session.relayout_count(), layouts);
    assert_eq!(geo(&session, "after").y.0, y);
}

#[test]
fn preview_moves_do_not_record_undo() {
    let mut session = open_hug(vec![image("fig", 80_000, 40_000)]);
    let layouts = session.relayout_count();
    for dx in [10_000_i64, 30_000, 50_000] {
        let next = box_size_after_drag(
            BoxSize {
                width: Pt(80_000),
                height: Pt(40_000),
            },
            BoxEdge::Right,
            dx,
            0,
        );
        session
            .preview_image_size("fig", next.width, next.height)
            .unwrap();
        assert_eq!(image_box(&session.package().root, "fig").0, 80_000);
        assert_eq!(session.relayout_count(), layouts);
        assert_eq!(shown_width(&session, "fig"), 80_000 + i128::from(dx));
        assert_no_undo(&mut session);
    }
    let err = session
        .preview_image_size("fig", Pt(0), Pt(40_000))
        .unwrap_err();
    assert!(err.to_string().contains("positive"), "{err}");
    assert_eq!(
        shown_width(&session, "fig"),
        80_000,
        "a rejected preview must not keep the previous sample"
    );
    assert_eq!(image_box(&session.package().root, "fig").0, 80_000);
    assert_eq!(session.relayout_count(), layouts);
    assert_no_undo(&mut session);
    let err = session
        .preview_column_track("fig", 0, GridTrack::Auto { auto: true })
        .unwrap_err();
    assert!(err.to_string().contains("not a table"), "{err}");
    assert_no_undo(&mut session);
    session
        .set_image_size("fig", Pt(130_000), Pt(40_000))
        .unwrap();
    assert_eq!(session.relayout_count(), layouts + 1);
    assert_eq!(image_box(&session.package().root, "fig").0, 130_000);
    assert_matches(&session);
    session.undo().unwrap();
    assert_eq!(image_box(&session.package().root, "fig").0, 80_000);
    assert_no_undo(&mut session);
}

#[test]
fn three_sizes_have_no_coordinates_and_reopen() {
    let mut session = open_packed(vec![
        image("fig", 80_000, 40_000),
        table(vec![GridTrack::Fr { fr: 1 }, GridTrack::Fr { fr: 1 }]),
        field(180_000, 24_000),
        para("after", "After the boxes."),
    ]);
    let wider = box_size_after_drag(
        BoxSize {
            width: Pt(80_000),
            height: Pt(40_000),
        },
        BoxEdge::Right,
        40_000,
        0,
    );
    session
        .set_image_size("fig", wider.width, wider.height)
        .unwrap();
    let column = track_after_drag(GridTrack::Fr { fr: 1 }, FR_DRAG_STEP).unwrap();
    session.set_column_track("sheet", 0, column).unwrap();
    let form = box_size_after_drag(
        BoxSize {
            width: Pt(180_000),
            height: Pt(24_000),
        },
        BoxEdge::Corner,
        20_000,
        12_000,
    );
    session
        .set_form_size("name", form.width, form.height)
        .unwrap();
    assert_matches(&session);

    let json = serde_json::to_value(&session.package().root).unwrap();
    assert!(!has_coord_key(&json), "{json}");
    let kept = tracks_of(&session.package().root);
    let err = session
        .set_column_track("sheet", 0, GridTrack::Auto { auto: true })
        .unwrap_err();
    assert!(err.to_string().contains("auto"), "{err}");
    assert_eq!(tracks_of(&session.package().root), kept);
    let err = session
        .set_column_track("sheet", 0, GridTrack::Pt { pt: 40_000 })
        .unwrap_err();
    assert!(err.to_string().contains("fr"), "{err}");
    assert_eq!(tracks_of(&session.package().root), kept);
    let err = session
        .set_image_size("fig", Pt(0), Pt(40_000))
        .unwrap_err();
    assert!(err.to_string().contains("positive"), "{err}");
    assert_eq!(image_box(&session.package().root, "fig").0, 120_000);
    let err = session
        .set_image_size("after", Pt(10_000), Pt(10_000))
        .unwrap_err();
    assert!(err.to_string().contains("no declared"), "{err}");
    assert_eq!(session.node_text("after"), Some("After the boxes."));

    session.undo().unwrap();
    session.undo().unwrap();
    session.undo().unwrap();
    assert_no_undo(&mut session);

    session
        .set_image_size("fig", Pt(120_000), Pt(40_000))
        .unwrap();
    session
        .set_column_track("sheet", 0, GridTrack::Fr { fr: 2 })
        .unwrap();
    session
        .set_form_size("name", Pt(200_000), Pt(36_000))
        .unwrap();
    let packed = session.publish().unwrap();
    let opened = EditSession::open(k2f_package::unpack_bytes(&packed).unwrap()).unwrap();
    assert_eq!(image_box(&opened.package().root, "fig").0, 120_000);
    assert_eq!(image_box(&opened.package().root, "fig").1, 40_000);
    assert_eq!(
        tracks_of(&opened.package().root),
        vec![GridTrack::Fr { fr: 2 }, GridTrack::Fr { fr: 1 }]
    );
    assert_eq!(
        form_box(&opened.package().root),
        ("Ada".into(), 200_000, 36_000)
    );
    assert_matches(&opened);
}
