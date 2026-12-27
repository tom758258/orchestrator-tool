use orchestrator_tool::example::{Mode, validate};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn cli(dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_orchestrator-tool"));
    cmd.current_dir(dir)
        .args(["--config", "missing.toml", "docs", "export"]);
    cmd
}

fn inventory(dir: &Path, files: &mut BTreeSet<PathBuf>) {
    for item in fs::read_dir(dir).unwrap() {
        let path = item.unwrap().path();
        if path.is_dir() {
            inventory(&path, files)
        } else {
            files.insert(path);
        }
    }
}

#[test]
fn standalone_export_matches_official_sources() {
    let parent = tempfile::tempdir().unwrap();
    let out = cli(parent.path()).arg("離線 kit").output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let root = parent.path().join("離線 kit");
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = BTreeSet::new();
    inventory(&root, &mut files);
    let index = fs::read_to_string(root.join("README.md")).unwrap();
    assert!(index.contains(env!("CARGO_PKG_VERSION")));
    let examples = fs::read_to_string(root.join("examples/README.md")).unwrap();
    for name in ["README.md", "examples/README.md"] {
        assert!(files.remove(&root.join(name)));
    }
    let mut check = |dest: &str, source: &str| {
        let path = root.join(dest);
        assert!(files.remove(&path), "{dest}");
        assert_eq!(
            fs::read(path).unwrap(),
            fs::read(repo.join(source)).unwrap(),
            "{dest}"
        );
    };
    for source in [
        "docs/agent-guide.md",
        "docs/example-authoring-guidelines.md",
        "docs/cli/README.md",
        "docs/cli/README.zh-TW.md",
        "docs/cli/USER_GUIDE.md",
        "docs/cli/USER_GUIDE.zh-TW.md",
        "docs/contracts/schemas/example-manifest.schema.json",
        "docs/contracts/schemas/example-document.schema.json",
    ] {
        assert!(index.contains(source));
        check(source, source);
    }
    for item in fs::read_dir(repo.join("docs/contracts")).unwrap() {
        let name = item.unwrap().file_name().into_string().unwrap();
        if name.ends_with(".md") {
            let source = format!("docs/contracts/{name}");
            assert!(index.contains(&source));
            check(&source, &source);
        }
    }
    // Independently follow the maintained human catalogue, not the build script.
    let catalog = fs::read_to_string(repo.join("examples/README.md")).unwrap();
    let mut ids = BTreeSet::new();
    for line in catalog.lines().filter_map(|l| l.strip_prefix("| [")) {
        let (id, _) = line.split_once("](").unwrap();
        assert!(ids.insert(id));
        let template = format!("examples/{id}/template.json");
        assert!(examples.contains(&format!("(templates/{id}/template.json)")));
        check(&format!("examples/templates/{id}/template.json"), &template);
        for lang in ["en", "zh-TW"] {
            let edition = format!("packages/{id}/{lang}");
            assert!(examples.contains(&format!("({edition}/)")));
            let dest = format!("examples/{edition}");
            check(&format!("{dest}/template.json"), &template);
            for file in ["manifest.json", "document.json"] {
                check(
                    &format!("{dest}/{file}"),
                    &format!("examples/{id}/{lang}/{file}"),
                );
            }
            if id == "serial-03-send-file" {
                check(
                    &format!("{dest}/resources/command.bin"),
                    &format!("examples/{id}/resources/command.bin"),
                );
            }
            let report = validate(&root.join(&dest), Mode::Strict);
            assert!(report.valid(), "{dest}: {:?}", report.diagnostics);
        }
    }
    assert_eq!(ids.len(), 43);
    assert!(files.is_empty(), "{files:?}");
}

#[test]
fn rejects_existing_destinations_and_invalid_parents() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("original");
    fs::write(&file, "keep").unwrap();
    fs::create_dir(dir.path().join("empty")).unwrap();
    for name in [".", "original", "empty", "original/sub", "missing/sub"] {
        let out = cli(dir.path()).arg(name).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(out.stdout.is_empty() && !out.stderr.is_empty());
    }
    assert_eq!(cli(dir.path()).output().unwrap().status.code(), Some(2));
    assert_eq!(fs::read_to_string(file).unwrap(), "keep");
    assert_eq!(fs::read_dir(dir.path().join("empty")).unwrap().count(), 0);
}
