use std::{
    fs,
    path::{Path, PathBuf},
};

use orchestrator_tool::example::{Example, Mode};

fn pack_built_ins() -> Result<(), Box<dyn std::error::Error>> {
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples");
    let output = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    println!("cargo:rerun-if-changed={}", sources.display());
    let mut catalogue = String::from("&[\n");
    for id in [
        "serial-03-send-file",
        "wavegen-01-sine",
        "wavegen-02-pulse",
        "wavegen-03-output",
        "wavegen-04-readback",
        "wavegen-05-modulation",
        "wavegen-06-burst",
        "wavegen-07-sweep",
        "wavegen-08-list",
        "wavegen-09-dual",
        "wavegen-10-sync",
        "integration-01-dc-voltage",
        "integration-02-wavegen-scopes",
        "integration-03-wavegen-meters",
    ] {
        let source = sources.join(id);
        catalogue.push_str(&format!("BuiltIn {{ id: {id:?}, editions: &[\n"));
        for language in ["en", "zh-TW"] {
            let staging = tempfile::tempdir_in(&output)?;
            let edition = source.join(language);
            for name in ["manifest.json", "document.json"] {
                fs::copy(edition.join(name), staging.path().join(name))?;
            }
            fs::copy(
                source.join("template.json"),
                staging.path().join("template.json"),
            )?;
            if id == "serial-03-send-file" {
                let resource = "resources/command.bin";
                fs::create_dir(staging.path().join("resources"))?;
                fs::copy(source.join(resource), staging.path().join(resource))?;
            }
            let name = format!("{id}-{language}.example");
            Example::open(staging.path(), Mode::Strict)?.pack(&output.join(&name), true)?;
            let manifest = fs::read_to_string(edition.join("manifest.json"))?;
            catalogue.push_str(&format!(
                "Edition {{ language: {language:?}, manifest: {manifest:?}, bytes: include_bytes!({name:?}) }},\n"
            ));
        }
        catalogue.push_str("] },\n");
    }
    catalogue.push_str("]\n");
    fs::write(output.join("built_in_examples.rs"), catalogue)?;
    Ok(())
}

fn main() {
    pack_built_ins().expect("official Examples must pass strict package validation");
    tauri_build::build();
}
