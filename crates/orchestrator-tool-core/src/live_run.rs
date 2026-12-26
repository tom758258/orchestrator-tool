//! Local Live review, concurrent access and per-run Worker permissions.
use crate::{
    adapters::{electronicload, wavegen},
    config::{Config, ResourceIdentity, VisaBackend},
    run::ExecutionMode,
    run_preparation::{
        prepare_worker_launch_specs, validate_confirmed_live_resources, validate_live_model,
        validate_live_resources,
    },
    template::Template,
    tool::ToolId,
    tool_instance::ToolInstanceId,
    worker::WorkerLaunchSpec,
    workflow::StepKind,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::File,
    path::{Path, PathBuf},
};

pub enum LiveAccess {
    Shared,
    Exclusive,
}

/// Hold the returned handle until all device operations and shutdown finish.
pub fn try_live_lock(app_local_dir: &Path, access: LiveAccess) -> Result<File, String> {
    std::fs::create_dir_all(app_local_dir).map_err(|e| e.to_string())?;
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(app_local_dir.join("live.lock"))
        .map_err(|e| format!("Cannot open Live lock: {e}"))?;
    match access {
        LiveAccess::Shared => file.try_lock_shared(),
        LiveAccess::Exclusive => file.try_lock(),
    }
    .map_err(|e| match e {
        std::fs::TryLockError::WouldBlock => {
            "Live devices are busy in another Orchestrator process. Retry after it finishes."
                .to_owned()
        }
        std::fs::TryLockError::Error(e) => format!("Cannot acquire Live lock: {e}"),
    })?;
    Ok(file)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveTarget {
    pub id: String,
    pub tool: String,
    pub executable: PathBuf,
    pub resource: String,
    pub backend: VisaBackend,
    pub identity: Option<ResourceIdentity>,
    pub warnings: Vec<LiveWarning>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveWarning {
    PowersOutput,
    WavegenOn,
    LoadInputOn,
    Meters10A,
}

/// Local checks only. Do not probe a Manifest, query capabilities or start a Worker.
pub fn live_targets(template: &Template, config: &Config) -> Result<Vec<LiveTarget>, String> {
    validate_live_resources(template, config)?;
    let mut targets = Vec::new();
    for instance in template.referenced_tool_instances() {
        validate_live_model(instance, config)?;
        let tool = &instance.tool;
        let id = &instance.id;
        let executable = config
            .executable_path(tool)
            .ok_or_else(|| format!("{id} ({tool}) executable is not configured"))?;
        if !executable.is_file() {
            return Err(format!(
                "{id} ({tool}) executable is not a file: {}",
                executable.display()
            ));
        }
        let mut warnings = Vec::new();
        if tool == &ToolId::powers() {
            warnings.push(LiveWarning::PowersOutput);
        }
        if instance
            .meters_setup()
            .is_some_and(|setup| setup.current_terminal == Some(10))
        {
            warnings.push(LiveWarning::Meters10A);
        }
        targets.push(LiveTarget {
            id: id.to_string(),
            tool: tool.to_string(),
            executable: executable.to_owned(),
            resource: config
                .live_resource(id)
                .expect("validated resource")
                .to_owned(),
            backend: config.live_backend(id),
            identity: config.live_resource_identities().get(id.as_str()).cloned(),
            warnings,
        });
    }
    crate::template::visit_steps(template.workflow().steps(), &mut |step| {
        if let StepKind::ToolAction { target, action, .. } = step.kind()
            && let Some(item) = targets.iter_mut().find(|t| t.id == target.as_str())
        {
            let warning = match (item.tool.as_str(), action.as_str()) {
                ("wavegen", "output-on" | "sync-on") => LiveWarning::WavegenOn,
                ("electronicload", "input-on") => LiveWarning::LoadInputOn,
                _ => return Ok(()),
            };
            if !item.warnings.contains(&warning) {
                item.warnings.push(warning);
            }
        }
        Ok::<_, String>(())
    })?;
    Ok(targets)
}

pub fn prepare_confirmed_live(
    template: &Template,
    application_dir: &Path,
    config: &Config,
    confirmed: &[LiveTarget],
) -> Result<HashMap<ToolInstanceId, WorkerLaunchSpec>, String> {
    validate_confirmed_live_resources(
        template,
        config,
        &confirmed
            .iter()
            .map(|t| (t.id.clone(), t.resource.clone()))
            .collect(),
        &confirmed
            .iter()
            .map(|t| (t.id.clone(), t.backend))
            .collect(),
    )?;
    if live_targets(template, config)? != confirmed {
        return Err("Live targets changed after confirmation. Review the run again.".into());
    }
    let errors = crate::live_preflight::validate_live_preflight(template, application_dir, config);
    if !errors.is_empty() {
        return Err(format!("Live Preflight failed:\n{}", errors.join("\n")));
    }
    prepare_worker_launch_specs(template, ExecutionMode::Live, application_dir, config)
}

pub fn authorize_live(
    template: &Template,
    config: &Config,
    specs: &mut HashMap<ToolInstanceId, WorkerLaunchSpec>,
    cache_dir: impl Fn() -> Result<PathBuf, String>,
) -> Result<Vec<PowersWorkerConfig>, String> {
    let mut authorizations = Vec::new();
    for instance in template.referenced_tool_instances() {
        let spec = specs
            .get_mut(&instance.id)
            .ok_or_else(|| format!("Missing Worker for {}", instance.id))?;
        match instance.tool.as_str() {
            "wavegen" => {
                wavegen::authorize_live_writes(spec, instance, template.workflow().steps())
            }
            "electronicload" => electronicload::authorize_live_input_on(
                spec,
                template.workflow().steps(),
                &instance.id,
            ),
            "powers" => authorizations.push(PowersWorkerConfig::prepare(
                &cache_dir()?,
                spec,
                config.live_backend(&instance.id),
                true,
            )?),
            _ => {}
        }
    }
    Ok(authorizations)
}

#[must_use = "keep the authorization through Worker shutdown"]
pub struct PowersWorkerConfig(tempfile::TempPath);

impl PowersWorkerConfig {
    pub fn prepare(
        dir: &Path,
        spec: &mut WorkerLaunchSpec,
        backend: VisaBackend,
        allow_output_writes: bool,
    ) -> Result<Self, String> {
        use std::io::Write;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let mut file = tempfile::Builder::new()
            .prefix("powers-write-")
            .suffix(".json")
            .tempfile_in(dir)
            .map_err(|e| format!("could not create Powers write authorization: {e}"))?;
        let mut settings = serde_json::json!({"allow_output_writes": allow_output_writes});
        if backend == VisaBackend::Py {
            settings["backend"] = serde_json::json!("@py");
        }
        let contents = serde_json::json!({"settings": settings}).to_string();
        file.write_all(contents.as_bytes())
            .map_err(|error| format!("could not write Powers authorization: {error}"))?;
        let path = file.into_temp_path();
        spec.add_argument("--config");
        spec.add_argument(path.as_os_str());
        Ok(Self(path))
    }

    pub fn close(self) -> Result<(), String> {
        self.0
            .close()
            .map_err(|e| format!("Could not remove temporary Powers authorization: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn powers_live_launch_authorization_is_scoped_to_run() {
        use std::ffi::OsString;
        let dir = tempfile::tempdir().unwrap();
        let resource = " USB0::Power Serial::INSTR ";
        for (backend, allow_writes) in [
            (VisaBackend::System, true),
            (VisaBackend::Py, true),
            (VisaBackend::Py, false),
        ] {
            let mut spec =
                crate::adapters::powers::live_worker_launch_spec("powers-tool.exe", resource);
            let authorization =
                super::PowersWorkerConfig::prepare(dir.path(), &mut spec, backend, allow_writes)
                    .unwrap();
            let path = authorization.0.to_path_buf();
            let settings =
                serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap())
                    .unwrap();
            assert_eq!(settings["settings"]["allow_output_writes"], allow_writes);
            assert_eq!(
                settings["settings"]["backend"],
                if backend == VisaBackend::Py {
                    json!("@py")
                } else {
                    serde_json::Value::Null
                }
            );
            assert_eq!(
                spec.arguments(),
                [
                    OsString::from("worker"),
                    OsString::from("--mode"),
                    OsString::from("live"),
                    OsString::from("--resource"),
                    OsString::from(resource),
                    OsString::from("--control-port"),
                    OsString::from("0"),
                    OsString::from("--artifact-mode"),
                    OsString::from("memory"),
                    OsString::from("--config"),
                    path.as_os_str().to_owned(),
                ]
            );
            drop(authorization);
            assert!(!path.exists());
        }
    }
}
