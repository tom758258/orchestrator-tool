use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use orchestrator_tool::example::{Example, Manifest, Mode, library};
use serde::{Deserialize, Serialize};
use tauri::State;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub(super) enum Source {
    File { path: PathBuf },
    BuiltIn { id: String, language: String },
}

impl Source {
    pub(super) fn open(&self) -> Result<Example, String> {
        match self {
            Self::File { path } => Example::open(path, Mode::Normal),
            Self::BuiltIn { id, language } => {
                let edition = CATALOGUE
                    .iter()
                    .find(|item| item.id == id)
                    .and_then(|item| item.editions.iter().find(|e| e.language == language))
                    .ok_or("Unknown built-in Example")?;
                Example::open_archive(edition.bytes, Mode::Strict)
            }
        }
        .map_err(|error| error.to_string())
    }
}

struct Edition {
    language: &'static str,
    manifest: &'static str,
    bytes: &'static [u8],
}

struct BuiltIn {
    id: &'static str,
    editions: &'static [Edition],
}

const CATALOGUE: &[BuiltIn] = include!(concat!(env!("OUT_DIR"), "/built_in_examples.rs"));

#[tauri::command]
pub(super) fn example_built_ins() -> Result<Vec<Manifest>, String> {
    CATALOGUE
        .iter()
        .flat_map(|item| item.editions)
        .map(|edition| serde_json::from_str(edition.manifest).map_err(|error| error.to_string()))
        .collect()
}

#[derive(Default)]
pub(super) struct LibraryScan(Mutex<Option<RunningScan>>);

struct RunningScan {
    request: String,
    cancel: Arc<AtomicBool>,
}

#[tauri::command]
pub(super) async fn example_library_scan(
    state: State<'_, LibraryScan>,
    path: PathBuf,
    request: String,
) -> Result<library::Scan, String> {
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut running = state.0.lock().map_err(|error| error.to_string())?;
        if let Some(previous) = running.as_ref() {
            previous.cancel.store(true, Ordering::Relaxed);
        }
        *running = Some(RunningScan {
            request: request.clone(),
            cancel: cancel.clone(),
        });
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        library::scan(&path, || cancel.load(Ordering::Relaxed))
    })
    .await;
    let mut running = state.0.lock().map_err(|error| error.to_string())?;
    if running.as_ref().is_some_and(|scan| scan.request == request) {
        *running = None;
    }
    result.map_err(|error| error.to_string())
}

#[tauri::command]
pub(super) fn example_library_cancel(
    state: State<'_, LibraryScan>,
    request: String,
) -> Result<(), String> {
    let running = state.0.lock().map_err(|error| error.to_string())?;
    if let Some(scan) = running.as_ref().filter(|scan| scan.request == request) {
        scan.cancel.store(true, Ordering::Relaxed);
    }
    Ok(())
}

#[tauri::command]
pub(super) fn example_library_open_folder(path: PathBuf) -> Result<(), String> {
    let path = orchestrator_tool::example::library::source_path(&path)
        .map_err(|error| error.to_string())?;
    #[cfg(windows)]
    let program = "explorer.exe";
    #[cfg(target_os = "linux")]
    let program = "xdg-open";
    #[cfg(not(any(target_os = "linux", windows)))]
    let program = "open";
    let mut child = std::process::Command::new(program)
        .arg(path)
        .spawn()
        .map_err(|error| error.to_string())?;
    // The file manager is independent of the app. Reap its launcher.
    tauri::async_runtime::spawn_blocking(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[tauri::command]
pub(super) fn example_library_folder(path: PathBuf) -> Result<PathBuf, String> {
    library::source_path(&path).map_err(|error| error.to_string())
}

#[derive(Serialize)]
pub(super) struct TemplateInfo {
    needs_destination: bool,
    id: String,
}

#[tauri::command]
pub(super) async fn example_library_template(source: Source) -> Result<TemplateInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let example = source.open()?;
        let needs_destination = example
            .has_execution_resources()
            .map_err(|error| error.to_string())?;
        Ok(TemplateInfo {
            needs_destination,
            id: example.manifest.id,
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_editions_share_their_template_and_execution_resource_contract() {
        for item in CATALOGUE {
            let editions = item
                .editions
                .iter()
                .map(|edition| {
                    let example = Source::BuiltIn {
                        id: item.id.into(),
                        language: edition.language.into(),
                    }
                    .open()
                    .unwrap();
                    assert!(example.report.valid());
                    assert_eq!(example.manifest.id, item.id);
                    assert_eq!(example.manifest.language, edition.language);
                    assert_eq!(
                        example.has_execution_resources().unwrap(),
                        item.id == "serial-03-send-file"
                    );
                    if item.id == "serial-03-send-file" {
                        assert_eq!(
                            std::fs::read(example.lease().path().join("resources/command.bin"))
                                .unwrap(),
                            b"AB\r\n"
                        );
                    }
                    std::fs::read(example.lease().path().join("template.json")).unwrap()
                })
                .collect::<Vec<_>>();
            assert_eq!(editions.len(), 2);
            assert_eq!(editions[0], editions[1]);
        }
    }
}
