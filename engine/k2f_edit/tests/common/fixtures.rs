use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use k2f_core::{
    AssetsMap, CanvasMode, FormFieldKind, FormFieldSpec, GridTrack, LayoutHint, ListMarkerType,
    Manifest, Modifier, NodeContent, PageConfig, Pt, RunningBlockNode, RunningBlockPosition,
    SemanticNode, TableDataSource, TableSpec,
};
use k2f_edit::EditSession;
use k2f_layout::compile_outcome;
use k2f_layout::CompileOutcome;
use k2f_package::Package;

pub const THEME: &str = r##"{
  "palette": { "black": "#000000" },
  "roles": {
    "default": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black" },
    "document": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black" },
    "body": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black" },
    "text": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black" },
    "section": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black" },
    "table": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black" },
    "list_item": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black" },
    "form_field": { "font_family": "default", "font_size": 12000, "line_height_mult": 1200, "color": "black" }
  },
  "modifiers": { "styles": { "emphasis": { "strong": { "bold": true } } } }
}"##;

pub fn roboto() -> Vec<u8> {
    read_font("Roboto-Regular.ttf")
}

pub fn noto_sc() -> Vec<u8> {
    read_font("NotoSansSC-Regular.otf")
}

fn read_font(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/fonts")
        .join(name);
    fs::read(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()))
}

pub fn package_with(manifest: Manifest, theme: &str, font: Vec<u8>) -> Package {
    let title = manifest.title.clone();
    let mut fonts = BTreeMap::new();
    fonts.insert("default".into(), font);
    Package::from_engine_parts(
        title,
        None,
        None,
        manifest,
        theme.to_string(),
        fonts,
        BTreeMap::new(),
    )
    .expect("package")
}

pub fn letter_package() -> Package {
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/cases/1_page_letter");
    let manifest: Manifest =
        serde_json::from_str(&fs::read_to_string(dir.join("content.json")).unwrap()).unwrap();
    let theme = fs::read_to_string(dir.join("theme.json")).unwrap();
    package_with(manifest, &theme, roboto())
}

pub fn letter_golden_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/cases/1_page_letter/golden.geometry.K2F.lock")
}

pub fn page(width: i128, height: i128) -> PageConfig {
    PageConfig {
        width: Pt(width),
        height: Pt(height),
        margin: [Pt(36_000); 4],
    }
}

fn tight_page() -> PageConfig {
    // Content box is about one 12pt line, so each short paragraph is its own page.
    PageConfig {
        width: Pt(420_000),
        height: Pt(48_000),
        margin: [Pt(10_000); 4],
    }
}

pub fn manifest(title: &str, page: PageConfig, root: SemanticNode) -> Manifest {
    Manifest {
        title: title.into(),
        canvas_mode: CanvasMode::Paged,
        page_config: page,
        root,
        running_blocks: vec![],
    }
}

pub fn doc(children: Vec<SemanticNode>) -> SemanticNode {
    SemanticNode {
        id: "root".into(),
        role: "document".into(),
        content: NodeContent::Container { children },
        ..Default::default()
    }
}

pub fn para(id: &str, text: &str) -> SemanticNode {
    SemanticNode {
        id: id.into(),
        role: "body".into(),
        content: NodeContent::Text(text.into()),
        ..Default::default()
    }
}

pub fn chinese_package() -> Package {
    package_with(
        manifest(
            "chinese",
            page(595_000, 842_000),
            doc(vec![para("body", "正文第一句，用来核对字形。")]),
        ),
        THEME,
        noto_sc(),
    )
}

pub fn emphasis_sentence() -> &'static str {
    "Pack my box with five dozen liquor jugs."
}

pub fn emphasis_package() -> Package {
    let sentence = emphasis_sentence();
    let start = sentence.find("five").unwrap();
    let end = start + "five dozen".len();
    let mut node = para("body", sentence);
    node.modifiers.push(Modifier {
        range: [start, end],
        mod_type: "emphasis".into(),
        intent: "strong".into(),
    });
    package_with(
        manifest("emphasis", page(595_000, 842_000), doc(vec![node])),
        THEME,
        roboto(),
    )
}

pub fn cross_page_package() -> Package {
    let sentence = "The quick brown fox jumps over the lazy dog. ";
    let text = sentence.repeat(30);
    package_with(
        manifest("cross", tight_page(), doc(vec![para("body", &text)])),
        THEME,
        roboto(),
    )
}

pub fn repeated_pages(count: usize) -> Package {
    let children = (0..count)
        .map(|i| {
            para(
                &format!("p{i}"),
                &format!("Paragraph {i} stays on its own page."),
            )
        })
        .collect();
    package_with(
        manifest(&format!("pages{count}"), tight_page(), doc(children)),
        THEME,
        roboto(),
    )
}

pub fn keep_with_next_package() -> Package {
    let mut head = para("head", "Keep this heading with the next paragraph.");
    head.keep_with_next = true;
    let tail = para(
        "tail",
        "Following paragraph that must share the keep group.",
    );
    package_with(
        manifest("keep", page(595_000, 842_000), doc(vec![head, tail])),
        THEME,
        roboto(),
    )
}

pub fn columns_package() -> Package {
    let columns = SemanticNode {
        id: "cols".into(),
        role: "section".into(),
        layout: Some(LayoutHint::Columns {
            count: 2,
            gap: 8_000,
        }),
        content: NodeContent::Container {
            children: vec![
                para("c0", "Left column starts with a short sentence about type."),
                para(
                    "c1",
                    "Right column continues the same story without a font size.",
                ),
            ],
        },
        ..Default::default()
    };
    package_with(
        manifest("columns", page(595_000, 842_000), doc(vec![columns])),
        THEME,
        roboto(),
    )
}

pub fn fr_table_package() -> Package {
    let table = SemanticNode {
        id: "sheet".into(),
        role: "table".into(),
        content: NodeContent::Table(TableSpec {
            column_widths: vec![GridTrack::Fr { fr: 1 }, GridTrack::Fr { fr: 2 }],
            header_rows: 0,
            gap: 4_000,
            row_gap: None,
            column_gap: None,
            data: TableDataSource::Inline {
                rows: vec![vec![para("a", "Name"), para("b", "Value")]],
            },
        }),
        ..Default::default()
    };
    package_with(
        manifest("fr", page(595_000, 842_000), doc(vec![table])),
        THEME,
        roboto(),
    )
}

pub fn auto_table_package() -> Package {
    let table = SemanticNode {
        id: "sheet".into(),
        role: "table".into(),
        content: NodeContent::Table(TableSpec {
            column_widths: vec![GridTrack::Auto { auto: true }, GridTrack::Fr { fr: 1 }],
            header_rows: 0,
            gap: 0,
            row_gap: None,
            column_gap: None,
            data: TableDataSource::Inline {
                rows: vec![vec![para("a", "Name"), para("b", "Value")]],
            },
        }),
        ..Default::default()
    };
    package_with(
        manifest("auto", page(595_000, 842_000), doc(vec![table])),
        THEME,
        roboto(),
    )
}

pub fn list_package() -> Package {
    let item = |id: &str, text: &str, marker: ListMarkerType| SemanticNode {
        id: id.into(),
        role: "list_item".into(),
        list_id: Some("list_a".into()),
        marker_type: Some(marker),
        content: NodeContent::Text(text.into()),
        ..Default::default()
    };
    package_with(
        manifest(
            "list",
            page(595_000, 842_000),
            doc(vec![
                item("li0", "First item", ListMarkerType::Number),
                item("li1", "Second item", ListMarkerType::Number),
            ]),
        ),
        THEME,
        roboto(),
    )
}

pub fn running_blocks_package() -> Package {
    let mut manifest = manifest(
        "running",
        page(595_000, 842_000),
        doc(vec![para("body", "Body under a header and a footer.")]),
    );
    manifest.running_blocks = vec![
        RunningBlockNode {
            position: RunningBlockPosition::Header,
            node: para("hdr", "Page {{page_current}} of {{page_total}}"),
        },
        RunningBlockNode {
            position: RunningBlockPosition::Footer,
            node: para("ftr", "Footer"),
        },
    ];
    package_with(manifest, THEME, roboto())
}

pub fn include_package() -> Package {
    let mut package = package_with(
        manifest(
            "include",
            page(595_000, 842_000),
            doc(vec![para(
                "ch01",
                "Chapter one lives in its own include file.",
            )]),
        ),
        THEME,
        roboto(),
    );
    package
        .include_map
        .insert("ch01".into(), "content/ch01.json".into());
    package
}

pub fn form_package() -> Package {
    let field = SemanticNode {
        id: "name".into(),
        role: "form_field".into(),
        content: NodeContent::FormField(FormFieldSpec {
            kind: FormFieldKind::Text,
            value: "Ada".into(),
            placeholder: None,
            width: Some(Pt(180_000)),
            height: Some(Pt(24_000)),
            lines: None,
            max_length: Some(40),
            required: false,
        }),
        ..Default::default()
    };
    package_with(
        manifest(
            "form",
            page(595_000, 842_000),
            doc(vec![para("label", "Name"), field]),
        ),
        THEME,
        roboto(),
    )
}

pub fn missing_glyph_package() -> Package {
    package_with(
        manifest(
            "missing",
            page(595_000, 842_000),
            doc(vec![para("body", "Hello 字")]),
        ),
        THEME,
        roboto(),
    )
}

pub fn load_example(name: &str) -> Package {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name);
    k2f_package::load_dir(&path).unwrap_or_else(|err| panic!("load {name}: {err}"))
}

/// Compile the session the way a save would: same manifest, theme, fonts, and assets.
pub fn compile_like(session: &EditSession) -> CompileOutcome {
    let assets: AssetsMap = session
        .package()
        .assets
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let assets_ref = (!assets.is_empty()).then_some(&assets);
    compile_outcome(
        session.engine_manifest(),
        session.theme_json(),
        session.fonts(),
        assets_ref,
    )
    .unwrap_or_else(|err| panic!("compile: {err}"))
}

pub fn nfd_asset_package() -> Package {
    let rows = serde_json::json!([[{
        "id": "cell",
        "role": "body",
        "content": { "type": "text", "value": "cafe\u{0301}" }
    }]]);
    let bytes = serde_json::to_vec(&rows).expect("asset json");
    let table = SemanticNode {
        id: "sheet".into(),
        role: "table".into(),
        content: NodeContent::Table(TableSpec {
            column_widths: vec![GridTrack::Fr { fr: 1 }],
            header_rows: 0,
            gap: 0,
            row_gap: None,
            column_gap: None,
            data: TableDataSource::Asset {
                source: "assets/data/rows.json".into(),
            },
        }),
        ..Default::default()
    };
    let mut package = package_with(
        manifest("nfd", page(595_000, 842_000), doc(vec![table])),
        THEME,
        roboto(),
    );
    package.assets.insert("assets/data/rows.json".into(), bytes);
    package
}

/// Inline text left decomposed after the package was built, so open must NFC it.
pub fn decomposed_body_package() -> Package {
    let mut package = package_with(
        manifest(
            "body",
            page(595_000, 842_000),
            doc(vec![para("body", "cafe")]),
        ),
        THEME,
        roboto(),
    );
    set_body_text(&mut package.root, "cafe\u{0301}");
    package
}

fn set_body_text(node: &mut SemanticNode, text: &str) {
    if node.id == "body" {
        node.content = NodeContent::Text(text.into());
        node.modifiers.clear();
        return;
    }
    if let NodeContent::Container { children } = &mut node.content {
        for child in children {
            set_body_text(child, text);
        }
    }
}

pub fn cafe_package() -> Package {
    let mut node = para("body", "cafe");
    node.modifiers.push(Modifier {
        range: [3, 4],
        mod_type: "emphasis".into(),
        intent: "strong".into(),
    });
    package_with(
        manifest("cafe", page(595_000, 842_000), doc(vec![node])),
        THEME,
        roboto(),
    )
}
