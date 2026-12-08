use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TITLE: &str = "独立顾问协议";

fn k2f() -> Command {
    Command::new(env!("CARGO_BIN_EXE_k2f"))
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("k2f-author-sync-{}-{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let pkg = dir.join("doc.K2F");
    fs::copy(repo_root().join("examples/published/contract.K2F"), &pkg).unwrap();
    dir
}

fn run(args: &[&str]) -> Output {
    let output = k2f().args(args).output().unwrap();
    output
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn unpack(pkg: &Path, source: &Path) {
    let output = run(&[
        "unpack",
        pkg.to_str().unwrap(),
        "-o",
        source.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "unpack: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn sync(source: &Path, pkg: &Path, extra: &[&str]) -> Output {
    let mut args = vec![
        "sync",
        "--source",
        source.to_str().unwrap(),
        "--package",
        pkg.to_str().unwrap(),
    ];
    args.extend_from_slice(extra);
    run(&args)
}

fn content_blob(source: &Path) -> String {
    let mut files = Vec::new();
    collect_json(&source.join("content"), &mut files);
    files.sort();
    files
        .into_iter()
        .map(|path| fs::read_to_string(path).unwrap())
        .collect()
}

fn collect_json(dir: &Path, out: &mut Vec<PathBuf>) {
    if !dir.is_dir() {
        return;
    }
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_json(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("json") {
            out.push(path);
        }
    }
}

fn replace_title(source: &Path, to: &str) {
    let mut files = Vec::new();
    collect_json(&source.join("content"), &mut files);
    let mut hits = 0;
    for path in files {
        let text = fs::read_to_string(&path).unwrap();
        if text.contains(TITLE) {
            fs::write(&path, text.replace(TITLE, to)).unwrap();
            hits += 1;
        }
    }
    assert!(hits > 0, "title {TITLE} not in unpacked content");
}

fn write_notes(source: &Path) {
    fs::write(source.join("content_and_design.md"), "notes stay\n").unwrap();
}

fn notes_stay(source: &Path) {
    assert_eq!(
        fs::read_to_string(source.join("content_and_design.md")).unwrap(),
        "notes stay\n"
    );
}

/// Edit a side checkout and return the packed bytes. Does not touch `doc.K2F`'s baseline.
fn package_with_title(workspace: &Path, title: &str) -> Vec<u8> {
    let side = workspace.join("side");
    fs::create_dir_all(&side).unwrap();
    let source = side.join("source");
    let pkg = side.join("side.K2F");
    unpack(&workspace.join("doc.K2F"), &source);
    replace_title(&source, title);
    let output = run(&[
        "pack",
        source.to_str().unwrap(),
        "-o",
        pkg.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "side pack: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    fs::read(pkg).unwrap()
}

#[test]
fn unpack_writes_baseline_and_sync_is_clean() {
    let dir = workspace("baseline");
    let pkg = dir.join("doc.K2F");
    let source = dir.join("source");
    unpack(&pkg, &source);
    let base = fs::read_to_string(dir.join("tmp/author-base.json")).unwrap();
    assert!(base.contains("\"package\":\"doc.K2F\""), "{base}");
    assert!(base.contains("\"author_hash\":\""), "{base}");
    write_notes(&source);
    let output = sync(&source, &pkg, &[]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(stdout(&output), "SYNC_IN_SYNC");
    notes_stay(&source);
}

#[test]
fn source_only_edit_packs() {
    let dir = workspace("source-dirty");
    let pkg = dir.join("doc.K2F");
    let source = dir.join("source");
    unpack(&pkg, &source);
    write_notes(&source);
    replace_title(&source, "独立顾问协议SOURCE");
    let output = sync(&source, &pkg, &[]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(stdout(&output), "SYNC_SOURCE_DIRTY");
    let packed = run(&[
        "pack",
        source.to_str().unwrap(),
        "-o",
        pkg.to_str().unwrap(),
    ]);
    assert!(
        packed.status.success(),
        "{}",
        String::from_utf8_lossy(&packed.stderr)
    );
    let again = sync(&source, &pkg, &[]);
    assert!(
        again.status.success(),
        "{}",
        String::from_utf8_lossy(&again.stderr)
    );
    assert_eq!(stdout(&again), "SYNC_IN_SYNC");
    notes_stay(&source);
    assert!(content_blob(&source).contains("独立顾问协议SOURCE"));
}

#[test]
fn package_only_edit_refreshes_and_pack_refuses_first() {
    let dir = workspace("package-dirty");
    let pkg = dir.join("doc.K2F");
    let source = dir.join("source");
    unpack(&pkg, &source);
    write_notes(&source);
    let before = content_blob(&source);
    let edited = package_with_title(&dir, "独立顾问协议PACKAGE");
    fs::write(&pkg, &edited).unwrap();
    let refused = run(&[
        "pack",
        source.to_str().unwrap(),
        "-o",
        pkg.to_str().unwrap(),
    ]);
    assert!(!refused.status.success());
    assert_eq!(stdout(&refused), "SYNC_CONFLICT");
    assert_eq!(fs::read(&pkg).unwrap(), edited);
    assert_eq!(content_blob(&source), before);
    let output = sync(&source, &pkg, &[]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(stdout(&output), "SYNC_REFRESHED");
    assert!(content_blob(&source).contains("独立顾问协议PACKAGE"));
    notes_stay(&source);
}

#[test]
fn both_dirty_leaves_both_sides() {
    let dir = workspace("conflict");
    let pkg = dir.join("doc.K2F");
    let source = dir.join("source");
    unpack(&pkg, &source);
    write_notes(&source);
    replace_title(&source, "独立顾问协议SOURCE");
    let source_before = content_blob(&source);
    let edited = package_with_title(&dir, "独立顾问协议PACKAGE");
    fs::write(&pkg, &edited).unwrap();
    let refused_sync = sync(&source, &pkg, &[]);
    assert!(!refused_sync.status.success());
    assert_eq!(stdout(&refused_sync), "SYNC_CONFLICT");
    assert_eq!(content_blob(&source), source_before);
    assert_eq!(fs::read(&pkg).unwrap(), edited);
    let refused_pack = run(&[
        "pack",
        source.to_str().unwrap(),
        "-o",
        pkg.to_str().unwrap(),
    ]);
    assert!(!refused_pack.status.success());
    assert_eq!(stdout(&refused_pack), "SYNC_CONFLICT");
    assert_eq!(content_blob(&source), source_before);
    assert_eq!(fs::read(&pkg).unwrap(), edited);
    notes_stay(&source);
}

#[test]
fn keep_package_and_pack_force_each_resolve_one_side() {
    let dir = workspace("resolve");
    let pkg = dir.join("doc.K2F");
    let source = dir.join("source");
    unpack(&pkg, &source);
    write_notes(&source);
    replace_title(&source, "独立顾问协议SOURCE");
    let edited = package_with_title(&dir, "独立顾问协议PACKAGE");
    fs::write(&pkg, &edited).unwrap();

    let kept = sync(&source, &pkg, &["--keep", "package"]);
    assert!(
        kept.status.success(),
        "{}",
        String::from_utf8_lossy(&kept.stderr)
    );
    assert_eq!(stdout(&kept), "SYNC_REFRESHED");
    assert!(content_blob(&source).contains("独立顾问协议PACKAGE"));
    assert!(!content_blob(&source).contains("独立顾问协议SOURCE"));
    notes_stay(&source);

    let force_dir = workspace("force");
    let force_pkg = force_dir.join("doc.K2F");
    let force_source = force_dir.join("source");
    unpack(&force_pkg, &force_source);
    replace_title(&force_source, "独立顾问协议SOURCE");
    let other = package_with_title(&force_dir, "独立顾问协议PACKAGE");
    fs::write(&force_pkg, &other).unwrap();
    let forced = run(&[
        "pack",
        "--force",
        force_source.to_str().unwrap(),
        "-o",
        force_pkg.to_str().unwrap(),
    ]);
    assert!(
        forced.status.success(),
        "{}",
        String::from_utf8_lossy(&forced.stderr)
    );
    let check = force_dir.join("check");
    unpack(&force_pkg, &check);
    assert!(content_blob(&check).contains("独立顾问协议SOURCE"));
    assert!(!content_blob(&check).contains("独立顾问协议PACKAGE"));
    let again = sync(&force_source, &force_pkg, &[]);
    assert_eq!(stdout(&again), "SYNC_IN_SYNC");
}
