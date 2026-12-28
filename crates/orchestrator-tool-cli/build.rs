//! Enumerate only published material. Never walk the checkout for files to embed.
#[path = "../../examples/catalogue.rs"]
mod official;

use std::{collections::BTreeSet, env, fmt::Write, fs, path::PathBuf};

const REFERENCES: &[&str] = &[
    "agent-guide.md",
    "example-authoring-guidelines.md",
    "cli/README.md",
    "cli/README.zh-TW.md",
    "cli/USER_GUIDE.md",
    "cli/USER_GUIDE.zh-TW.md",
    "contracts/common-worker-v3-integration.md",
    "contracts/electronicload-integration.md",
    "contracts/example-components.md",
    "contracts/example-document.md",
    "contracts/example-package.md",
    "contracts/example-resources.md",
    "contracts/scopes-integration.md",
    "contracts/template-schema.md",
    "contracts/wavegen-integration.md",
    "contracts/schemas/example-document.schema.json",
    "contracts/schemas/example-manifest.schema.json",
];

fn check_path(path: &str) {
    assert!(
        path.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && !part.ends_with('.')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
        }),
        "invalid offline path: {path}"
    );
}

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut files = String::from("&[\n");
    let mut destinations =
        BTreeSet::from(["readme.md".to_owned(), "examples/readme.md".to_owned()]);
    let mut embed = |src: &str, dest: &str| {
        check_path(src);
        check_path(dest);
        assert!(
            destinations.insert(dest.to_ascii_lowercase()),
            "duplicate offline path: {dest}"
        );
        println!("cargo:rerun-if-changed=../../{src}");
        writeln!(
            files,
            "({dest:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../{src}\"))),"
        )
        .unwrap();
    };
    for path in REFERENCES {
        let src = format!("docs/{path}");
        embed(&src, &src);
    }
    println!("cargo:rerun-if-changed=../../examples");
    println!("cargo:rerun-if-changed=../../docs/contracts");
    println!("cargo:rerun-if-changed=../../docs/cli");
    let mut index = String::from(
        "# Official Examples / 官方範例

Each language link opens a complete source directory for example validate and pack. Copy one edition before editing.

For **serial-03-send-file**, the Template alone is for reference only. Use the package with its resources/command.bin, for example from the export root:

    orchestrator-tool example extract-template examples/packages/serial-03-send-file/en serial.json

Keep the extracted resources beside the standalone Template. Transfer the .example archive between machines.

| Tool / topic | Template | English | 繁體中文 |
|---|---|---|---|
",
    );
    for &id in official::IDS {
        assert!(
            !id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        );
        let template = format!("examples/{id}/template.json");
        embed(&template, &format!("examples/templates/{id}/template.json"));
        write!(
            index,
            "| {} | [{id}](templates/{id}/template.json) |",
            id.split('-').next().unwrap()
        )
        .unwrap();
        for lang in official::LANGUAGES {
            let source = format!("examples/{id}/{lang}");
            let target = format!("examples/packages/{id}/{lang}");
            let manifest: serde_json::Value =
                serde_json::from_slice(&fs::read(format!("../../{source}/manifest.json")).unwrap())
                    .unwrap();
            assert_eq!(manifest["id"], id);
            assert_eq!(manifest["language"], lang);
            let title = manifest["title"].as_str().unwrap().replace('|', "\\|");
            write!(index, " [{title}](packages/{id}/{lang}/) |").unwrap();
            embed(&template, &format!("{target}/template.json"));
            for name in ["manifest.json", "document.json"] {
                embed(&format!("{source}/{name}"), &format!("{target}/{name}"));
            }
            for resource in official::resources(id) {
                embed(
                    &format!("examples/{id}/{resource}"),
                    &format!("{target}/{resource}"),
                );
            }
        }
        index.push('\n');
    }
    files.push(']');
    fs::write(out.join("offline_files.rs"), files).unwrap();
    fs::write(out.join("examples.md"), index).unwrap();

    #[cfg(windows)]
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        const ICON: &str = "../../apps/desktop/src-tauri/icons/orchestrator-icon.ico";
        println!("cargo:rerun-if-changed={ICON}");

        // winresource derives both file and product versions from Cargo.
        winresource::WindowsResource::new()
            .set_icon(ICON)
            .set("ProductName", "Orchestrator Tool")
            .set("FileDescription", "Orchestrator Tool CLI")
            .set("OriginalFilename", "orchestrator-tool.exe")
            .compile()
            .expect("failed to embed Orchestrator Tool CLI resources");
    }
}
