use orchestrator_tool::{
    config::{Config, VisaBackend},
    discovery::{ExecutablePathSource, ExecutableStatus, current_application_dir},
    live_resources::LiveResourceCandidate,
    run::ExecutionMode,
    status::{ManifestStatus, inspect_built_in_tool_statuses},
    tool_instance::ToolInstanceId,
};
use serde::Serialize;
use tauri::AppHandle;

use super::ActiveRun;
use crate::desktop_config::{load_desktop_config, resolve_built_in_tool_id};

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(super) async fn read_and_drain_errors(
    app: AppHandle,
    state: tauri::State<'_, ActiveRun>,
    tool_id: String,
    instance_id: String,
    execution_mode: ExecutionMode,
    simulation_model_id: Option<String>,
    confirmed_resource: Option<String>,
    confirmed_model_id: Option<String>,
    confirmed_backend: Option<VisaBackend>,
    confirmed_serial: Option<String>,
) -> Result<orchestrator_tool::error_queue::ErrorQueueResult, String> {
    state.register_manual()?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _guard = super::live_guard(&app, execution_mode)?;
        let tool = resolve_built_in_tool_id(&tool_id)?;
        let instance = ToolInstanceId::new(instance_id).map_err(|error| error.to_string())?;
        let application_dir = current_application_dir().map_err(|error| error.to_string())?;
        let config = load_desktop_config(&app)?;
        if tool == orchestrator_tool::tool::ToolId::wavegen()
            && execution_mode == ExecutionMode::Live
        {
            validate_wavegen_manual_target(
                &config,
                &instance,
                confirmed_resource.as_deref(),
                confirmed_backend,
                confirmed_model_id.as_deref(),
                confirmed_serial.as_deref(),
            )?;
        }
        if tool == orchestrator_tool::tool::ToolId::electronicload()
            && execution_mode == ExecutionMode::Live
        {
            validate_electronicload_manual_target(
                &config,
                &instance,
                confirmed_resource.as_deref(),
                confirmed_model_id.as_deref(),
            )?;
        }
        orchestrator_tool::error_queue::read_and_drain_errors_for_model(
            &application_dir,
            &config,
            &tool,
            &instance,
            execution_mode,
            simulation_model_id.as_deref(),
        )
    })
    .await
    .map_err(|error| error.to_string());
    state.clear();
    result?
}

#[tauri::command]
pub(super) async fn check_meters_error_queue_support(
    app: AppHandle,
    instance_id: String,
    execution_mode: ExecutionMode,
    simulation_model_id: Option<String>,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let instance = ToolInstanceId::new(instance_id).map_err(|error| error.to_string())?;
        let application_dir = current_application_dir().map_err(|error| error.to_string())?;
        let config = load_desktop_config(&app)?;
        orchestrator_tool::error_queue::check_meters_error_queue_support_for_model(
            &application_dir,
            &config,
            &instance,
            execution_mode,
            simulation_model_id.as_deref(),
        )
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(super) async fn list_live_resources(
    app: AppHandle,
    tool_id: String,
    backend: VisaBackend,
) -> Result<Vec<LiveResourceCandidate>, String> {
    let tool = resolve_built_in_tool_id(&tool_id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = super::live_guard(&app, orchestrator_tool::run::ExecutionMode::Live)?;
        let application_dir = current_application_dir().map_err(|error| error.to_string())?;
        let config = load_desktop_config(&app)?;
        orchestrator_tool::live_resources::list_live_resources(
            &application_dir,
            &config,
            &tool,
            backend,
        )
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(super) async fn get_meters_capabilities(
    app: AppHandle,
    model: Option<String>,
    execution_mode: ExecutionMode,
) -> Result<orchestrator_tool::adapters::meters::MetersCapabilities, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let application_dir = current_application_dir().map_err(|error| error.to_string())?;
        let config = load_desktop_config(&app)?;
        let selected = if execution_mode == ExecutionMode::Live {
            model.as_deref()
        } else {
            orchestrator_tool::simulation_model::resolve("meters", model.as_deref())?.map(|m| m.id)
        };
        let caps = orchestrator_tool::adapters::meters::get_capabilities(
            &application_dir,
            &config,
            selected,
        )?;
        if execution_mode == ExecutionMode::Simulate && selected != Some(caps.model_id.as_str()) {
            return Err("Meters capabilities returned a different simulation model".into());
        }
        Ok(caps)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(super) async fn get_powers_capabilities(
    app: AppHandle,
    model_id: Option<String>,
    execution_mode: ExecutionMode,
) -> Result<orchestrator_tool::adapters::powers::PowersCapabilities, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let application_dir = current_application_dir().map_err(|error| error.to_string())?;
        let config = load_desktop_config(&app)?;
        orchestrator_tool::adapters::powers::get_capabilities_for_mode(
            &application_dir,
            &config,
            execution_mode,
            model_id.as_deref(),
        )
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(super) async fn get_scopes_capabilities(
    app: AppHandle,
    model_id: Option<String>,
    execution_mode: ExecutionMode,
) -> Result<orchestrator_tool::adapters::scopes::ScopesCapabilities, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let application_dir = current_application_dir().map_err(|error| error.to_string())?;
        let config = load_desktop_config(&app)?;
        orchestrator_tool::adapters::scopes::get_capabilities_for_mode(
            &application_dir,
            &config,
            execution_mode,
            model_id.as_deref(),
        )
    })
    .await
    .map_err(|error| error.to_string())?
}

#[derive(Serialize)]
pub(super) struct ToolStatusDto {
    tool_id: String,
    path: Option<String>,
    source: Option<String>,
    executable_status: String,
    compatibility: String,
    tool_version: Option<String>,
    worker_schema_versions: Vec<u32>,
    reason: Option<String>,
}

#[tauri::command]
pub(super) async fn get_tool_status(app: AppHandle) -> Result<Vec<ToolStatusDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let application_dir = current_application_dir().map_err(|error| error.to_string())?;
        let config = load_desktop_config(&app)?;
        let statuses = inspect_built_in_tool_statuses(application_dir, &config);

        let dtos = statuses
            .iter()
            .map(|status| {
                let (path, source, executable_status, reason) = match status.executable() {
                    Ok(inspection) => (
                        inspection
                            .resolved()
                            .path()
                            .map(|path| path.display().to_string()),
                        Some(match inspection.resolved().source() {
                            ExecutablePathSource::Configured => "configured".to_owned(),
                            ExecutablePathSource::NotConfigured => "not-configured".to_owned(),
                        }),
                        match inspection.status() {
                            ExecutableStatus::NotConfigured => "not-configured".to_owned(),
                            ExecutableStatus::Available => "available".to_owned(),
                            ExecutableStatus::Missing => "missing".to_owned(),
                            ExecutableStatus::NotFile => "not-file".to_owned(),
                        },
                        None,
                    ),
                    Err(error) => (None, None, "error".to_owned(), Some(error.to_string())),
                };

                let (compatibility, tool_version, worker_schema_versions, manifest_reason) =
                    match status.manifest() {
                        ManifestStatus::NotProbed => {
                            ("not-probed".to_owned(), None, Vec::new(), None)
                        }
                        ManifestStatus::Probed(probe) => {
                            let compat = match probe.manifest().worker_compatibility() {
                                orchestrator_tool::manifest::WorkerCompatibility::Compatible => {
                                    if status.integration_issue().is_some() {
                                        "incompatible".to_owned()
                                    } else {
                                        "compatible".to_owned()
                                    }
                                }
                                orchestrator_tool::manifest::WorkerCompatibility::Incompatible => {
                                    "incompatible".to_owned()
                                }
                            };
                            (
                                compat,
                                Some(probe.manifest().tool_version().to_owned()),
                                probe
                                    .manifest()
                                    .worker_protocol()
                                    .schema_versions()
                                    .to_vec(),
                                status.integration_issue().map(str::to_owned),
                            )
                        }
                        ManifestStatus::Error(error) => (
                            "error".to_owned(),
                            None,
                            Vec::new(),
                            Some(error.to_string()),
                        ),
                    };

                let final_reason = reason.or(manifest_reason);

                ToolStatusDto {
                    tool_id: status.tool_id().as_str().to_owned(),
                    path,
                    source,
                    executable_status,
                    compatibility,
                    tool_version,
                    worker_schema_versions,
                    reason: final_reason,
                }
            })
            .collect();

        Ok::<Vec<ToolStatusDto>, String>(dtos)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(super) async fn get_wavegen_capabilities(
    app: AppHandle,
    model_id: Option<String>,
    execution_mode: ExecutionMode,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use orchestrator_tool::adapters::wavegen::capabilities;
        let config = load_desktop_config(&app)?;
        let exe = config
            .executable_path(&orchestrator_tool::tool::ToolId::wavegen())
            .ok_or("Configure Wavegen first")?;
        let model = if execution_mode == ExecutionMode::Live {
            model_id
                .as_deref()
                .ok_or("Identify the Wavegen resource first")?
        } else {
            orchestrator_tool::simulation_model::resolve("wavegen", model_id.as_deref())?
                .expect("Wavegen model")
                .id
        };
        capabilities(exe, model)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(super) async fn get_electronicload_capabilities(
    app: AppHandle,
    model_id: Option<String>,
    execution_mode: ExecutionMode,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use orchestrator_tool::adapters::electronicload::{SIMULATION_MODEL, capabilities};
        let config = load_desktop_config(&app)?;
        let model = if execution_mode == ExecutionMode::Live {
            model_id
                .as_deref()
                .ok_or("Select and identify a Live Electronic Load resource")?
        } else {
            SIMULATION_MODEL
        };
        capabilities(&config, model)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(super) async fn discover_electronicload_resources(
    app: AppHandle,
    state: tauri::State<'_, ActiveRun>,
) -> Result<orchestrator_tool::adapters::electronicload::Discovery, String> {
    state.register_manual()?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _guard = super::live_guard(&app, orchestrator_tool::run::ExecutionMode::Live)?;
        orchestrator_tool::adapters::electronicload::discover(&load_desktop_config(&app)?)
    })
    .await
    .map_err(|error| error.to_string());
    state.clear();
    result?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(super) async fn electronicload_settings_operation(
    app: AppHandle,
    state: tauri::State<'_, ActiveRun>,
    instance_id: String,
    execution_mode: ExecutionMode,
    command: String,
    confirm: bool,
    confirmed_resource: Option<String>,
    confirmed_model_id: Option<String>,
) -> Result<serde_json::Value, String> {
    state.register_manual()?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _guard = super::live_guard(&app, execution_mode)?;
        let id = ToolInstanceId::new(instance_id).map_err(|error| error.to_string())?;
        let config = load_desktop_config(&app)?;
        if execution_mode == ExecutionMode::Live {
            validate_electronicload_manual_target(
                &config,
                &id,
                confirmed_resource.as_deref(),
                confirmed_model_id.as_deref(),
            )?;
        }
        orchestrator_tool::adapters::electronicload::settings_operation(
            &config,
            &id,
            execution_mode,
            &command,
            confirm,
            super::RUN_ACTION_TIMEOUT,
        )
    })
    .await
    .map_err(|error| error.to_string());
    state.clear();
    result?
}

fn validate_wavegen_manual_target(
    config: &Config,
    id: &ToolInstanceId,
    resource: Option<&str>,
    backend: Option<VisaBackend>,
    model: Option<&str>,
    serial: Option<&str>,
) -> Result<(), String> {
    let saved = config.live_resource_identities().get(id.as_str());
    if resource.is_none()
        || resource != config.live_resource(id)
        || backend != Some(config.live_backend(id))
        || model.is_none()
        || model != saved.and_then(|v| v.model_id.as_deref())
        || serial != saved.and_then(|v| v.serial.as_deref())
    {
        return Err("Wavegen target changed. Identify and confirm again.".into());
    }
    Ok(())
}

fn validate_electronicload_manual_target(
    config: &Config,
    id: &ToolInstanceId,
    resource: Option<&str>,
    model: Option<&str>,
) -> Result<(), String> {
    let saved_model = config
        .live_resource_identities()
        .get(id.as_str())
        .and_then(|identity| identity.model_id.as_deref());
    if resource.is_none_or(|value| value.trim().is_empty())
        || model.is_none_or(|value| value.trim().is_empty())
        || config.live_resource(id) != resource
        || saved_model != model
        || config.live_backend(id) != VisaBackend::System
    {
        return Err(
            "Electronic Load resource, model or backend changed; identify and confirm again".into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use orchestrator_tool::config::ResourceIdentity;

    #[test]
    fn wavegen_drain_rejects_replaced_serial_at_the_same_address() {
        let id = ToolInstanceId::new("fg").unwrap();
        let mut config = Config::default();
        let address = "TCPIP0::fake::INSTR";
        let model = "keysight-33512b";
        config.set_live_resource_with_identity(
            &id,
            address,
            Some(ResourceIdentity {
                model_id: Some(model.into()),
                serial: Some("new".into()),
                ..Default::default()
            }),
        );
        let check = |serial| {
            validate_wavegen_manual_target(
                &config,
                &id,
                Some(address),
                Some(VisaBackend::System),
                Some(model),
                serial,
            )
        };
        assert!(check(Some("new")).is_ok());
        assert!(check(None).is_err());
        assert!(check(Some("old")).is_err());
    }

    #[test]
    fn electronicload_manual_target_must_match_saved_resource_and_model() {
        let id = ToolInstanceId::new("load-1").unwrap();
        let mut config = Config::default();
        config.set_live_resource_with_identity(
            &id,
            "ASRL4::INSTR",
            Some(ResourceIdentity {
                model_id: Some("itech-it8812c".into()),
                ..Default::default()
            }),
        );
        assert!(
            validate_electronicload_manual_target(
                &config,
                &id,
                Some("ASRL4::INSTR"),
                Some("itech-it8812c")
            )
            .is_ok()
        );
        for (resource, model) in [
            (None, Some("itech-it8812c")),
            (Some("ASRL5::INSTR"), Some("itech-it8812c")),
            (Some("ASRL4::INSTR"), None),
            (Some("ASRL4::INSTR"), Some("other-model")),
        ] {
            assert!(validate_electronicload_manual_target(&config, &id, resource, model).is_err());
        }
    }
}

#[tauri::command]
pub(super) fn simulation_models() -> &'static [orchestrator_tool::simulation_model::SimulationModel]
{
    orchestrator_tool::simulation_model::MODELS
}
