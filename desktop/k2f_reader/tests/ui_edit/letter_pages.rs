//! Letter sheets from `tests/fixtures/cases/1_page_letter`. Not `tight_page`.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use k2f_core::{Manifest, NodeContent, RunningBlockNode, RunningBlockPosition, SemanticNode};
use k2f_edit::EditSession;
use k2f_package::Package;

pub const FIRST_PARA: &str = "n0_0";

/// About `target` letter pages, packed with the lock `publish` writes.
pub fn packed_letter(target: usize, lo: usize, hi: usize, header: bool) -> Vec<u8> {
    let mut session = fit(target, lo, hi, header);
    session
        .publish()
        .unwrap_or_else(|err| panic!("publish: {err}"))
}

fn fit(target: usize, lo: usize, hi: usize, header: bool) -> EditSession {
    let mut repeats = target.max(1);
    let mut session = open_repeats(repeats, header);
    assert_letter(&session);
    let mut got = session.geometry().pages.len();
    for _ in 0..8 {
        if (lo..=hi).contains(&got) {
            return session;
        }
        let next = ((repeats as f64) * (target as f64) / (got.max(1) as f64))
            .round()
            .max(1.0) as usize;
        repeats = if next == repeats { repeats + 1 } else { next };
        session = open_repeats(repeats, header);
        got = session.geometry().pages.len();
        assert_letter(&session);
    }
    panic!("letter repeats landed on {got} pages, want {lo}..={hi}");
}

fn assert_letter(session: &EditSession) {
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
    fonts.insert("assets/fonts/Roboto-Regular.ttf".into(), roboto());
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
