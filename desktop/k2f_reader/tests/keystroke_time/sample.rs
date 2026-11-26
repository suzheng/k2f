//! Letter-sheet pages from `tests/fixtures/cases/1_page_letter`.
//! Not `tight_page`.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use k2f_core::{Manifest, NodeContent, RunningBlockNode, RunningBlockPosition, SemanticNode};
use k2f_edit::EditSession;
use k2f_package::Package;

pub const FIRST_PARA: &str = "n0_0";

/// Two or three letter sheets. The first line is short, so one ASCII at its
/// start does not wrap or change the page count.
pub fn open_header_sample() -> EditSession {
    let mut repeats = 2usize;
    let mut session = open_repeats(repeats, true);
    assert_letter_sheet(&session);
    let mut got = session.geometry().pages.len();
    for _ in 0..8 {
        if (2..=3).contains(&got) {
            return session;
        }
        let next = ((repeats as f64) * 2.0 / (got.max(1) as f64))
            .round()
            .max(1.0) as usize;
        repeats = if next == repeats { repeats + 1 } else { next };
        session = open_repeats(repeats, true);
        got = session.geometry().pages.len();
        assert_letter_sheet(&session);
    }
    panic!("repeated 1_page_letter with a header did not land on 2 or 3 pages (got {got} from {repeats})");
}

/// Repeat the real letter until the laid-out page count is within 90–110% of 90.
pub fn open_about_90() -> EditSession {
    let target = 90usize;
    let lo = target * 9 / 10;
    let hi = target * 11 / 10;
    let mut repeats = 4usize;
    let mut session = open_repeats(repeats, false);
    let mut got = session.geometry().pages.len();
    while got < 2 && repeats < 128 {
        repeats *= 2;
        session = open_repeats(repeats, false);
        got = session.geometry().pages.len();
    }
    assert!(got >= 2, "probe never left page 1 (repeats={repeats})");
    for _ in 0..4 {
        if (lo..=hi).contains(&got) {
            break;
        }
        repeats = ((repeats as f64) * (target as f64) / (got.max(1) as f64))
            .round()
            .max(1.0) as usize;
        session = open_repeats(repeats, false);
        got = session.geometry().pages.len();
    }
    assert!(
        (lo..=hi).contains(&got),
        "wanted ~{target} pages ({lo}..={hi}), got {got} from {repeats} letter repeats"
    );
    assert_letter_sheet(&session);
    session
}

fn assert_letter_sheet(session: &EditSession) {
    let page = &session.geometry().pages[0];
    assert_eq!(
        (page.width.0, page.height.0),
        (595_000, 842_000),
        "fixture is not the letter sheet"
    );
}

fn open_repeats(repeats: usize, header: bool) -> EditSession {
    let (mut manifest, theme) = repeated_letter(repeats);
    if header {
        manifest.running_blocks.push(header_block());
    }
    EditSession::open(package(manifest, &theme))
        .unwrap_or_else(|err| panic!("open {repeats}: {err}"))
}

fn header_block() -> RunningBlockNode {
    RunningBlockNode {
        position: RunningBlockPosition::Header,
        node: SemanticNode {
            id: "hdr".into(),
            role: "text".into(),
            content: NodeContent::Text("Page {{page_current}} of {{page_total}}".into()),
            ..SemanticNode::default()
        },
    }
}

fn repeated_letter(repeats: usize) -> (Manifest, String) {
    let (theme, mut doc) = letter_fixture();
    let source = match &doc.root.content {
        NodeContent::Container { children } => children.clone(),
        _ => panic!("letter root is a container"),
    };
    let mut out = Vec::new();
    for r in 0..repeats {
        for (i, child) in source.iter().enumerate() {
            let mut node = child.clone();
            node.id = format!("n{r}_{i}");
            out.push(node);
        }
    }
    doc.title = format!("letter-{repeats}");
    doc.root.content = NodeContent::Container { children: out };
    (doc, theme)
}

fn letter_fixture() -> (String, Manifest) {
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/cases/1_page_letter");
    let theme = fs::read_to_string(dir.join("theme.json")).unwrap();
    let manifest: Manifest =
        serde_json::from_str(&fs::read_to_string(dir.join("content.json")).unwrap()).unwrap();
    (theme, manifest)
}

fn package(manifest: Manifest, theme: &str) -> Package {
    let mut fonts = BTreeMap::new();
    fonts.insert("default".into(), roboto());
    Package::from_engine_parts(
        manifest.title.clone(),
        None,
        None,
        manifest,
        theme.to_string(),
        fonts,
        BTreeMap::new(),
    )
    .unwrap_or_else(|err| panic!("package: {err}"))
}

fn roboto() -> Vec<u8> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts/Roboto-Regular.ttf");
    fs::read(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()))
}
