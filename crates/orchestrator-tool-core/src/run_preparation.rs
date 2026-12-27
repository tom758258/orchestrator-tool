//! Pre-run validation and per-instance Worker launch preparation.
use crate::{
    adapters::{electronicload, meters, powers, scopes, serial, wavegen},
    config::{Config, VisaBackend},
    discovery::{ExecutableStatus, built_in_tool_definitions},
    inspection::inspect_tool,
    manifest::WorkerCompatibility,
    manifest_probe::probe_manifest,
    run::ExecutionMode,
    template::Template,
    tool::ToolId,
    tool_instance::ToolInstanceId,
    worker::WorkerLaunchSpec,
    workflow::{Step, StepKind},
};
use std::{collections::HashMap, path::Path};

fn measure_count(steps: &[Step], target: &ToolInstanceId) -> Result<Option<usize>, String> {
    steps.iter().try_fold(Some(0usize), |total, step| {
        let count = match step.kind() {
            StepKind::ToolAction {
                target: step_target,
                action,
                ..
            } if step_target == target && action.as_str() == "measure" => Some(1),
            StepKind::For { range, body, .. } => measure_count(body, target)?
                .map(|count| {
                    range
                        .iteration_count()
                        .checked_mul(count)
                        .ok_or_else(|| "Meter trigger count overflow".to_owned())
                })
                .transpose()?,
            StepKind::If {
                then_steps,
                else_steps,
                ..
            } => {
                match (
                    measure_count(then_steps, target)?,
                    measure_count(else_steps, target)?,
                ) {
                    (Some(then_count), Some(else_count)) => Some(then_count.max(else_count)),
                    _ => None,
                }
            }
            StepKind::While {
                max_iterations,
                body,
                ..
            } => match (max_iterations, measure_count(body, target)?) {
                (_, Some(0)) => Some(0),
                (Some(limit), Some(count)) => Some(
                    limit
                        .checked_mul(count)
                        .ok_or_else(|| "Meter trigger count overflow".to_owned())?,
                ),
                _ => None,
            },
            _ => Some(0),
        };
        match (total, count) {
            (Some(total), Some(count)) => total
                .checked_add(count)
                .map(Some)
                .ok_or_else(|| "Meter trigger count overflow".to_owned()),
            _ => Ok(None),
        }
    })
}

pub(crate) fn supported_tool(tool: &ToolId) -> bool {
    matches!(
        tool.as_str(),
        "powers" | "meters" | "scopes" | "serial" | "electronicload" | "wavegen"
    )
}

fn validate_supported_tool(instance: &crate::tool_instance::ToolInstance) -> Result<(), String> {
    if !supported_tool(&instance.tool) {
        return Err(format!(
            "unsupported tool {} for instance {}",
            instance.tool, instance.id
        ));
    }
    Ok(())
}

/// Checks that every selected resource still matches the operator confirmation.
pub fn validate_confirmed_live_resources(
    template: &Template,
    config: &Config,
    confirmed_resources: &HashMap<String, String>,
    confirmed_backends: &HashMap<String, VisaBackend>,
) -> Result<(), String> {
    let instances = template.referenced_tool_instances();
    for instance in &instances {
        validate_supported_tool(instance)?;
        let current = config.live_resource(&instance.id);
        let confirmed = confirmed_resources
            .get(instance.id.as_str())
            .map(String::as_str);
        if confirmed.is_none_or(|resource| resource.trim().is_empty())
            || current.is_none_or(|resource| resource.trim().is_empty())
            || confirmed != current
            || confirmed_backends.get(instance.id.as_str())
                != Some(&config.live_backend(&instance.id))
        {
            return Err(format!(
                "{} ({}) live resource or backend changed after confirmation; confirm the live run again",
                instance.id, instance.tool
            ));
        }
    }
    validate_unique_live_resources(&instances, config)
}

// Normalize only explicit USB INSTR addresses for ownership checks. Keep the
// serial number and the actual configured resource unchanged.
pub(crate) fn canonical_usb_resource(resource: &str) -> Option<String> {
    let resource = resource.trim();
    fn index(value: &str) -> Option<&str> {
        if !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let digits = value.trim_start_matches('0');
        Some(if digits.is_empty() { "0" } else { digits })
    }

    fn usb_id(value: &str) -> Option<u16> {
        let hex = value
            .strip_prefix("0x")
            .or_else(|| value.strip_prefix("0X"));
        if let Some(digits) = hex {
            if !(1..=4).contains(&digits.len())
                || !digits.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return None;
            }
            u16::from_str_radix(digits, 16).ok()
        } else if value.len() <= 5 && value.bytes().all(|byte| byte.is_ascii_digit()) {
            value.parse().ok()
        } else {
            None
        }
    }

    let mut fields = resource.split("::");
    let bus = fields.next()?;
    if !bus.get(..3)?.eq_ignore_ascii_case("USB") {
        return None;
    }
    let board = index(bus.get(3..)?)?;
    let vendor = usb_id(fields.next()?)?;
    let product = usb_id(fields.next()?)?;
    let serial = fields.next()?;
    if serial.is_empty()
        || !serial
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
    {
        return None;
    }
    let next = fields.next()?;
    let (interface, kind) = if next.eq_ignore_ascii_case("INSTR") {
        ("0", next)
    } else if !next.is_empty() {
        (index(next)?, fields.next()?)
    } else {
        return None;
    };
    if !kind.eq_ignore_ascii_case("INSTR") || fields.next().is_some() {
        return None;
    }
    Some(format!(
        "USB{board}::{vendor}::{product}::{serial}::{interface}::INSTR"
    ))
}

// VISA TCPIP INSTR defaults to board 0 and LAN device inst0. Do not
// resolve hostnames or treat other devices or SOCKET ports as aliases.
pub(crate) fn canonical_tcpip_resource(resource: &str) -> Option<String> {
    let resource = resource.trim();
    let mut fields = resource.split("::");
    let interface = fields.next()?.to_ascii_uppercase();
    let board = match interface.strip_prefix("TCPIP")? {
        "" => 0,
        board => board.parse::<u32>().ok()?,
    };
    let host = fields.next()?.to_ascii_lowercase();
    let next = fields.next()?;
    let (device, class) = match fields.next() {
        Some(class) => (next, class),
        None => ("inst0", next),
    };
    if !host.is_empty() && class.eq_ignore_ascii_case("INSTR") && fields.next().is_none() {
        Some(format!("TCPIP{board}::{host}::{device}::INSTR"))
    } else {
        None
    }
}

fn validate_unique_live_resources(
    instances: &[&crate::tool_instance::ToolInstance],
    config: &Config,
) -> Result<(), String> {
    let mut assigned_resources = HashMap::new();
    for instance in instances {
        let Some(resource) = config.live_resource(&instance.id) else {
            continue;
        };
        let resource_key = resource.trim();
        if resource_key.is_empty() {
            continue;
        }
        // Windows COM ports are case-insensitive. TCP uses host and numeric device port.
        let identity = if instance.tool == ToolId::serial() {
            let setup = instance
                .serial_setup()
                .ok_or("Serial instance has no Serial setup")?;
            crate::serial_setup::resource_identity(setup.transport, resource_key)
                .map_err(|error| format!("{} Serial Live Resource: {error}", instance.id))?
        } else if let Some(board) = resource_key
            .to_ascii_uppercase()
            .strip_prefix("ASRL")
            .and_then(|suffix| suffix.strip_suffix("::INSTR"))
            .and_then(|board| board.parse::<u32>().ok())
        {
            // On Windows, also conservatively reserve the corresponding COM
            // number. This prevents common VISA/UART aliases from racing;
            // it is not proof of the provider's physical port mapping.
            if cfg!(windows) {
                format!("COM{board}")
            } else {
                format!("ASRL{board}::INSTR")
            }
        } else {
            canonical_usb_resource(resource_key)
                .or_else(|| canonical_tcpip_resource(resource_key))
                .unwrap_or_else(|| resource_key.to_owned())
        };
        if let Some(previous_instance) = assigned_resources.get(&identity) {
            return Err(format!(
                "live resource {resource_key:?} is assigned to both {previous_instance} and {}",
                instance.id
            ));
        }
        assigned_resources.insert(identity, instance.id.as_str().to_owned());
    }
    Ok(())
}

pub(crate) fn validate_live_resources(template: &Template, config: &Config) -> Result<(), String> {
    validate_live_resource_instances(&template.referenced_tool_instances(), config)
}

pub(crate) fn validate_live_resource_instances(
    instances: &[&crate::tool_instance::ToolInstance],
    config: &Config,
) -> Result<(), String> {
    for instance in instances {
        if instance.tool == ToolId::wavegen() {
            wavegen::saved_target(config, &instance.id)?;
        }
        if instance.tool == ToolId::electronicload() {
            let transport = config
                .live_resource(&instance.id)
                .and_then(electronicload::live_transport);
            let saved_identity = config.live_resource_identities().get(instance.id.as_str());
            if transport.is_none()
                || config.live_backend(&instance.id) != VisaBackend::System
                || saved_identity
                    .and_then(|identity| identity.model_id.as_deref())
                    .is_none_or(str::is_empty)
            {
                return Err(format!(
                    "{} requires an identified USB or ASRL INSTR resource with System VISA",
                    instance.id
                ));
            }
        }
        if config
            .live_resource(&instance.id)
            .is_none_or(|resource| resource.trim().is_empty())
        {
            return Err(format!(
                "{} ({}) live resource is not configured",
                instance.id, instance.tool
            ));
        }
    }
    validate_unique_live_resources(instances, config)
}

pub(crate) fn validate_live_model(
    instance: &crate::tool_instance::ToolInstance,
    config: &Config,
) -> Result<(), String> {
    let name = match instance.tool.as_str() {
        "powers" => "Powers",
        "scopes" => "Scopes",
        _ => return Ok(()),
    };
    if config
        .live_resource_identities()
        .get(instance.id.as_str())
        .and_then(|identity| identity.model_id.as_deref())
        .is_none_or(|id| id.trim().is_empty())
    {
        return Err(format!(
            "{} {name} canonical model ID is missing; select or refresh the Live Resource",
            instance.id
        ));
    }
    Ok(())
}

pub fn validate_run_inputs(template: &Template, mode: ExecutionMode) -> Result<(), String> {
    if mode == ExecutionMode::Simulate
        && let Some(conflict) = template.wavegen_simulation_channel_conflict()
    {
        return Err(conflict.to_string());
    }
    let invalid = serial::send_file_path_errors(template);
    if invalid.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Serial Send File preflight failed:\n{}",
            invalid.join("\n")
        ))
    }
}

pub fn prepare_worker_launch_specs(
    template: &Template,
    execution_mode: ExecutionMode,
    application_dir: &Path,
    config: &Config,
) -> Result<HashMap<ToolInstanceId, WorkerLaunchSpec>, String> {
    let definitions = built_in_tool_definitions();
    let mut launch_specs = HashMap::new();
    let instances = template.referenced_tool_instances();
    for instance in &instances {
        validate_supported_tool(instance)?;
    }
    if execution_mode == ExecutionMode::Live {
        validate_live_resources(template, config)?;
        for instance in &instances {
            if instance.tool == ToolId::scopes() {
                validate_live_model(instance, config)?;
            }
        }
    }

    for instance in instances {
        let tool = &instance.tool;
        let background = template
            .backgrounds()
            .iter()
            .find(|b| b.tool_instance_id == instance.id);
        let meters_limit = if let Some(background) = background {
            background.limit_count
        } else if tool.as_str() == "meters" {
            measure_count(template.workflow().steps(), &instance.id)?
                .map(|count| {
                    count
                        .checked_add(1)
                        .ok_or_else(|| "meter sample reserve count overflow".to_owned())
                })
                .transpose()?
        } else {
            None
        };
        let definition = definitions
            .iter()
            .find(|definition| definition.id() == tool)
            .expect("supported workflow tool must be built in");
        let inspection = inspect_tool(application_dir, config, definition)
            .map_err(|error| format!("{tool} executable inspection failed: {error}"))?;

        match inspection.status() {
            ExecutableStatus::NotConfigured => {
                return Err(format!("{tool} executable is not configured"));
            }
            ExecutableStatus::Available => {}
            ExecutableStatus::Missing => {
                return Err(format!(
                    "{tool} executable is missing: {}",
                    inspection
                        .resolved()
                        .path()
                        .map(|path| path.display().to_string())
                        .unwrap_or_else(|| "not configured".to_owned())
                ));
            }
            ExecutableStatus::NotFile => {
                return Err(format!(
                    "{tool} executable is not a file: {}",
                    inspection
                        .resolved()
                        .path()
                        .map(|path| path.display().to_string())
                        .unwrap_or_else(|| "not configured".to_owned())
                ));
            }
        }

        let executable = inspection
            .resolved()
            .path()
            .expect("available executable has a path");
        let probe = probe_manifest(executable, tool)
            .map_err(|error| format!("{tool} manifest probe failed: {error}"))?;
        if probe.manifest().worker_compatibility() != WorkerCompatibility::Compatible {
            return Err(format!("{tool} Worker protocol is incompatible"));
        }
        crate::adapters::validate_existing_worker_integration(tool, probe.manifest())?;

        let spec = if let Some(background) = background {
            if probe.manifest().feature("common.streaming").is_none() {
                return Err(format!(
                    "{}: Background Unsupported; Manifest has no common.streaming",
                    instance.id
                ));
            }
            if tool.as_str() == "meters" {
                meters::background_worker_launch_spec(
                    executable,
                    execution_mode,
                    if execution_mode == ExecutionMode::Simulate {
                        instance.simulation_model().and_then(|m| m.resource)
                    } else {
                        config.live_resource(&instance.id)
                    },
                    background.limit_count,
                    instance.meters_setup().expect("validated Meters"),
                    config.live_backend(&instance.id),
                )
            } else if tool.as_str() == "scopes" {
                let ordinary = match execution_mode {
                    ExecutionMode::Simulate => scopes::simulate_worker_launch_spec_for_model(
                        executable,
                        instance.simulation_model().expect("Scopes model").id,
                    ),
                    ExecutionMode::Live => scopes::live_worker_launch_spec(
                        executable,
                        config
                            .live_resource(&instance.id)
                            .expect("validated resource"),
                        config.live_resource_identities()[instance.id.as_str()]
                            .model_id
                            .as_deref()
                            .expect("validated model"),
                        config.live_backend(&instance.id),
                    ),
                };
                scopes::background_worker_launch_spec(&ordinary)
            } else if tool == &ToolId::serial() {
                serial::background_worker_launch_spec(
                    executable,
                    execution_mode,
                    config.live_resource(&instance.id),
                    instance.serial_setup().expect("validated Serial Setup"),
                )?
            } else {
                return Err(format!("{}: unsupported Background Tool", instance.id));
            }
        } else {
            match (execution_mode, tool.as_str()) {
                (ExecutionMode::Simulate, "powers") => {
                    powers::simulate_worker_launch_spec_for_model(
                        executable,
                        application_dir,
                        config,
                        instance.simulation_model_id.as_deref(),
                    )?
                }
                (ExecutionMode::Simulate, "meters") => {
                    meters::simulate_worker_launch_spec_for_model(
                        executable,
                        meters_limit,
                        instance.meters_setup().expect("Meters setup was validated"),
                        instance
                            .simulation_model()
                            .and_then(|m| m.resource)
                            .expect("Meters simulation resource"),
                    )
                }
                (ExecutionMode::Live, "powers") => powers::live_worker_launch_spec(
                    executable,
                    config
                        .live_resource(&instance.id)
                        .expect("live resources were validated"),
                ),
                (ExecutionMode::Live, "meters") => meters::live_worker_launch_spec(
                    executable,
                    config
                        .live_resource(&instance.id)
                        .expect("live resources were validated"),
                    meters_limit,
                    instance.meters_setup().expect("Meters setup was validated"),
                    config.live_backend(&instance.id),
                ),
                (ExecutionMode::Simulate, "scopes") => {
                    scopes::simulate_worker_launch_spec_for_model(
                        executable,
                        instance.simulation_model().expect("Scopes model").id,
                    )
                }
                (ExecutionMode::Live, "scopes") => scopes::live_worker_launch_spec(
                    executable,
                    config
                        .live_resource(&instance.id)
                        .expect("validated resource"),
                    config.live_resource_identities()[instance.id.as_str()]
                        .model_id
                        .as_deref()
                        .expect("validated model"),
                    config.live_backend(&instance.id),
                ),
                (ExecutionMode::Live, "wavegen") => {
                    let mut spec = wavegen::launch_spec(
                        executable,
                        Some(wavegen::saved_target(config, &instance.id)?),
                    );
                    spec.expected_serial = config.live_resource_identities()[instance.id.as_str()]
                        .serial
                        .clone();
                    spec
                }
                (_, "wavegen") => wavegen::launch_spec_for_model(
                    executable,
                    None,
                    instance.simulation_model().expect("Wavegen model").id,
                ),
                (_, "electronicload") => {
                    let (resource, model) = if execution_mode == ExecutionMode::Live {
                        (
                            Some((
                                config
                                    .live_resource(&instance.id)
                                    .expect("validated resource"),
                                config.live_backend(&instance.id),
                            )),
                            config.live_resource_identities()[instance.id.as_str()]
                                .model_id
                                .as_deref()
                                .expect("validated model"),
                        )
                    } else {
                        (None, electronicload::SIMULATION_MODEL)
                    };
                    electronicload::launch_spec(executable, execution_mode, resource, model)?
                }
                (_, "serial") => serial::foreground_worker_launch_spec(
                    executable,
                    execution_mode,
                    config.live_resource(&instance.id),
                    instance.serial_setup().expect("validated Serial Setup"),
                )?,
                _ => unreachable!("referenced workflow tools are filtered"),
            }
        };
        // Carry the exact executable's validated Manifest into startup
        // so that runtime adoption can be checked against preflight.
        launch_specs.insert(
            instance.id.clone(),
            spec.with_manifest(probe.manifest().clone()),
        );
    }

    Ok(launch_specs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{template::Template, tool::ToolId, tool_instance::ToolSetup};
    use serde_json::json;

    #[test]
    fn if_meter_measure_planning_uses_largest_branch_not_sum() {
        use crate::workflow::{
            ActionId, Expression, ExpressionOperand, ExpressionOperator, NumericRange, StepId,
            VariableId,
        };
        let meter = ToolInstanceId::new("meters-1").unwrap();
        let measure = |id: &str| {
            Step::new(
                StepId::new(id).unwrap(),
                StepKind::ToolAction {
                    target: meter.clone(),
                    action: ActionId::new("measure").unwrap(),
                    arguments: json!({}),
                    bindings: Default::default(),
                },
            )
        };
        let condition = Expression::new(
            ExpressionOperand::Literal(json!(1)),
            ExpressionOperator::Equal,
            ExpressionOperand::Literal(json!(1)),
        );
        let long_branch = Step::new(
            StepId::new("loop").unwrap(),
            StepKind::For {
                variable: VariableId::new("i").unwrap(),
                range: NumericRange::new(1.into(), 100.into(), 1.into()).unwrap(),
                body: vec![measure("repeat")],
            },
        );
        let conditional = Step::new(
            StepId::new("if").unwrap(),
            StepKind::If {
                condition: condition.clone(),
                then_steps: vec![measure("single")],
                else_steps: vec![long_branch],
            },
        );
        assert_eq!(measure_count(&[conditional], &meter).unwrap(), Some(100));
        let empty_else = Step::new(
            StepId::new("empty").unwrap(),
            StepKind::If {
                condition: condition.clone(),
                then_steps: vec![measure("only")],
                else_steps: vec![],
            },
        );
        assert_eq!(measure_count(&[empty_else], &meter).unwrap(), Some(1));
        let infinite = Step::new(
            StepId::new("unlimited").unwrap(),
            StepKind::While {
                condition,
                max_iterations: None,
                body: vec![measure("infinite-measure")],
            },
        );
        let if_unlimited = Step::new(
            StepId::new("unknown").unwrap(),
            StepKind::If {
                condition: Expression::new(
                    ExpressionOperand::Literal(json!(true)),
                    ExpressionOperator::Equal,
                    ExpressionOperand::Literal(json!(true)),
                ),
                then_steps: vec![],
                else_steps: vec![infinite],
            },
        );
        assert_eq!(measure_count(&[if_unlimited], &meter).unwrap(), None);
    }

    #[test]
    fn software_custom_trigger_planning_counts_paths_and_rejects_invalid_bounds() {
        use crate::workflow::{ActionId, NumericRange, Step, StepId, StepKind, VariableId};
        let target = ToolInstanceId::new("meters-1").unwrap();
        let measure = |id: &str| {
            Step::new(
                StepId::new(id).unwrap(),
                StepKind::ToolAction {
                    target: target.clone(),
                    action: ActionId::new("measure").unwrap(),
                    arguments: json!({}),
                    bindings: Default::default(),
                },
            )
        };
        let finite_while = |id: &str, limit, body| {
            Step::new(
                StepId::new(id).unwrap(),
                StepKind::While {
                    condition: crate::workflow::Expression::new(
                        crate::workflow::ExpressionOperand::Literal(json!(0)),
                        crate::workflow::ExpressionOperator::LessThan,
                        crate::workflow::ExpressionOperand::Literal(json!(1)),
                    ),
                    max_iterations: limit,
                    body,
                },
            )
        };
        let nested = Step::new(
            StepId::new("for").unwrap(),
            StepKind::For {
                variable: VariableId::new("i").unwrap(),
                range: NumericRange::new(1.into(), 10.into(), 1.into()).unwrap(),
                body: vec![finite_while(
                    "while",
                    Some(20),
                    vec![measure("nested-measure")],
                )],
            },
        );
        assert_eq!(measure_count(&[measure("root")], &target).unwrap(), Some(1));
        assert_eq!(
            measure_count(std::slice::from_ref(&nested), &target).unwrap(),
            Some(200)
        );
        assert_eq!(
            measure_count(&[measure("other-root"), nested], &target).unwrap(),
            Some(201)
        );
        assert_eq!(
            measure_count(
                &[finite_while(
                    "unlimited",
                    None,
                    vec![measure("unlimited-measure")]
                )],
                &target,
            )
            .unwrap(),
            None
        );
        assert!(
            measure_count(
                &[finite_while(
                    "overflow-while",
                    Some(usize::MAX),
                    vec![measure("overflow-a"), measure("overflow-b")],
                )],
                &target,
            )
            .unwrap_err()
            .contains("overflow")
        );
    }
    #[test]
    fn confirmed_live_resources_require_exact_current_values() {
        let template = instance_template();
        let mut config = Config::default();
        let confirmed_backends = template
            .referenced_tool_instances()
            .into_iter()
            .map(|instance| (instance.id.as_str().to_owned(), VisaBackend::System))
            .collect();
        let mut confirmed = std::collections::HashMap::new();
        for instance in template.referenced_tool_instances() {
            let resource = format!(" USB0::{}::INSTR ", instance.id);
            config.set_live_resource(&instance.id, resource.clone());
            confirmed.insert(instance.id.as_str().to_owned(), resource);
        }
        validate_confirmed_live_resources(&template, &config, &confirmed, &confirmed_backends)
            .unwrap();
        for instance in template.referenced_tool_instances() {
            for value in [None, Some(""), Some(" "), Some("USB0::Other::INSTR")] {
                let mut changed = confirmed.clone();
                match value {
                    Some(value) => {
                        changed.insert(instance.id.as_str().to_owned(), value.to_owned());
                    }
                    None => {
                        changed.remove(instance.id.as_str());
                    }
                }
                assert!(
                    validate_confirmed_live_resources(
                        &template,
                        &config,
                        &changed,
                        &confirmed_backends
                    )
                    .unwrap_err()
                    .contains(instance.id.as_str())
                );
            }
            let mut changed = config.clone();
            changed.set_live_backend(&instance.id, VisaBackend::Py);
            changed.set_live_resource(&instance.id, config.live_resource(&instance.id).unwrap());
            assert!(
                validate_confirmed_live_resources(
                    &template,
                    &changed,
                    &confirmed,
                    &confirmed_backends
                )
                .is_err()
            );
            let mut missing_backend = confirmed_backends.clone();
            missing_backend.remove(instance.id.as_str());
            assert!(
                validate_confirmed_live_resources(&template, &config, &confirmed, &missing_backend)
                    .is_err()
            );
            let mut changed = config.clone();
            changed.remove_live_resource(&instance.id);
            assert!(
                validate_confirmed_live_resources(
                    &template,
                    &changed,
                    &confirmed,
                    &confirmed_backends
                )
                .is_err()
            );
        }

        let mut duplicate_config = Config::default();
        let mut duplicate_confirmed = std::collections::HashMap::new();
        for instance in template.referenced_tool_instances() {
            let resource = match instance.id.as_str() {
                "meters-1" | "meters-2" => "USB0::SAME::INSTR".to_owned(),
                _ => format!("USB0::{}::INSTR", instance.id),
            };
            duplicate_config.set_live_resource(&instance.id, resource.clone());
            duplicate_confirmed.insert(instance.id.as_str().to_owned(), resource);
        }
        let error = validate_confirmed_live_resources(
            &template,
            &duplicate_config,
            &duplicate_confirmed,
            &confirmed_backends,
        )
        .unwrap_err();
        assert!(error.contains("USB0::SAME::INSTR"), "{error}");
        assert!(error.contains("meters-1"), "{error}");
        assert!(error.contains("meters-2"), "{error}");
    }

    #[test]
    fn serial_live_com_ports_are_case_insensitive_without_changing_visa_matching() {
        use crate::tool_instance::ToolInstance;
        let serial = |id: &str| ToolInstance {
            simulation_model_id: None,
            id: ToolInstanceId::new(id).unwrap(),
            display_name: None,
            tool: ToolId::serial(),
            setup: ToolSetup::Serial(Default::default()),
        };
        let first = serial("serial-1");
        let second = serial("serial-2");
        let mut config = Config::default();
        config.set_live_resource(&first.id, "COM4");
        config.set_live_resource(&second.id, "com4");
        let error = validate_unique_live_resources(&[&first, &second], &config).unwrap_err();
        assert!(
            error.contains("serial-1") && error.contains("serial-2"),
            "{error}"
        );
        config.set_live_resource(&second.id, "COM5");
        validate_unique_live_resources(&[&first, &second], &config).unwrap();
    }

    #[test]
    fn electronicload_asrl_resources_reserve_the_same_port() {
        use crate::tool_instance::ToolInstance;
        let load = |id: &str| ToolInstance {
            simulation_model_id: None,
            id: ToolInstanceId::new(id).unwrap(),
            display_name: None,
            tool: ToolId::electronicload(),
            setup: ToolSetup::ElectronicLoad(Default::default()),
        };
        let first = load("load-1");
        let second = load("load-2");
        let serial = ToolInstance {
            simulation_model_id: None,
            id: ToolInstanceId::new("serial-1").unwrap(),
            display_name: None,
            tool: ToolId::serial(),
            setup: ToolSetup::Serial(Default::default()),
        };
        let mut config = Config::default();
        config.set_live_resource(&first.id, "ASRL4::INSTR");
        config.set_live_resource(&second.id, "asrl04::instr");
        assert!(validate_unique_live_resources(&[&first, &second], &config).is_err());
        config.set_live_resource(&second.id, "ASRL5::INSTR");
        assert!(validate_unique_live_resources(&[&first, &second], &config).is_ok());
        config.set_live_resource(&serial.id, "com4");
        assert_eq!(
            validate_unique_live_resources(&[&first, &serial], &config).is_err(),
            cfg!(windows)
        );
        config.set_live_resource(&serial.id, "COM5");
        assert!(validate_unique_live_resources(&[&first, &serial], &config).is_ok());
    }

    #[test]
    fn usb_resources_reserve_equivalent_addresses_across_tool_types() {
        use crate::tool_instance::ToolInstance;
        let load = |id: &str| ToolInstance {
            simulation_model_id: None,
            id: ToolInstanceId::new(id).unwrap(),
            display_name: None,
            tool: ToolId::electronicload(),
            setup: ToolSetup::ElectronicLoad(Default::default()),
        };
        let first = load("load-1");
        let second = load("load-2");
        let powers = ToolInstance {
            simulation_model_id: None,
            id: ToolInstanceId::new("powers-1").unwrap(),
            display_name: None,
            tool: ToolId::powers(),
            setup: ToolSetup::Powers(Default::default()),
        };
        let mut config = Config::default();
        let original = "USB0::0x1234::0x5678::SN123::INSTR";
        config.set_live_resource(&first.id, original);
        for alias in [
            "usb00::4660::22136::SN123::0::instr",
            "USB::0X1234::0X5678::SN123::00::INSTR",
        ] {
            config.set_live_resource(&second.id, alias);
            config.set_live_resource(&powers.id, alias);
            assert!(validate_unique_live_resources(&[&first, &second], &config).is_err());
            assert!(validate_unique_live_resources(&[&first, &powers], &config).is_err());
        }
        for distinct in [
            "USB0::4660::22136::SN124::0::INSTR",
            "USB0::4660::22136::sn123::0::INSTR",
            "USB0::4660::22136::SN123::1::INSTR",
            "USB1::4660::22136::SN123::0::INSTR",
            "USB0::4661::22136::SN123::0::INSTR",
        ] {
            config.set_live_resource(&second.id, distinct);
            assert!(validate_unique_live_resources(&[&first, &second], &config).is_ok());
        }
        assert_eq!(config.live_resource(&first.id), Some(original));
    }

    #[test]
    fn serial_tcp_resources_are_valid_and_unique() {
        use crate::{serial_setup::SerialTransport, tool_instance::ToolInstance};
        let serial = |id: &str| {
            let setup = crate::serial_setup::SerialSetup {
                transport: SerialTransport::Tcp,
                ..Default::default()
            };
            ToolInstance {
                simulation_model_id: None,
                id: ToolInstanceId::new(id).unwrap(),
                display_name: None,
                tool: ToolId::serial(),
                setup: ToolSetup::Serial(setup),
            }
        };
        let first = serial("serial-1");
        let second = serial("serial-2");
        let mut config = Config::default();
        config.set_live_resource(&first.id, "Device.Local:5025");
        config.set_live_resource(&second.id, "device.local:05025");
        assert!(validate_unique_live_resources(&[&first, &second], &config).is_err());
        config.set_live_resource(&second.id, "device.local:5026");
        validate_unique_live_resources(&[&first, &second], &config).unwrap();
        config.set_live_resource(&second.id, "COM4");
        assert!(validate_unique_live_resources(&[&first, &second], &config).is_err());
        config.set_live_resource(&first.id, "[::1]:5025");
        config.set_live_resource(&second.id, "[0:0:0:0:0:0:0:1]:5025");
        assert!(validate_unique_live_resources(&[&first, &second], &config).is_err());
        config.set_live_resource(&second.id, "[::1]:5026");
        validate_unique_live_resources(&[&first, &second], &config).unwrap();
    }

    #[test]
    #[ignore = "requires matching serial-tool Worker; ordinary loopback SIM, no physical device"]
    fn serial_real_worker_foreground_simulation() {
        run_serial_real_worker_foreground_simulation("serial");
    }

    // Requires ORCHESTRATOR_TEST_SERIAL_EXECUTABLE, not run by the default CI suite.
    #[test]
    #[ignore = "requires external serial-tool; TCP loopback SIM, no physical device"]
    fn serial_real_worker_tcp_foreground_simulation() {
        run_serial_real_worker_foreground_simulation("tcp");
    }

    fn run_serial_real_worker_foreground_simulation(transport: &str) {
        use crate::{run::run_workflow, workflow::StepOutcome};
        use std::time::Duration;
        let executable = std::fs::canonicalize(
            crate::test_paths::from_env("ORCHESTRATOR_TEST_SERIAL_EXECUTABLE")
                .expect("Set ORCHESTRATOR_TEST_SERIAL_EXECUTABLE to real serial-tool binary"),
        )
        .unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let file = scratch.path().join("serial-foreground.bin");
        std::fs::write(&file, [0x01, 0x02, 0x03]).unwrap();
        let template = Template::from_json_str(
            &serde_json::json!({
                "name": "Serial foreground SIM",
                "tool_instances": [{ "id": "serial-1", "tool": "serial",
                    "setup": {"baud": 115200, "transport": transport}}],
                "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps": [
                    {"type": "set-variable", "id": "declare-message",
                        "variable": "message", "value": {"source": "literal", "value": "HELLO"}},
                    {"type": "tool-action", "id": "send", "target": "serial-1",
                        "action": "send", "arguments": {"tx_format": "text",
                            "tx_value": ""},
                        "bindings": {"tx_value": {"source": "variable", "variable": "message"}}},
                    {"type": "tool-action", "id": "receive", "target": "serial-1",
                        "action": "receive", "arguments": {"max_bytes": 5}},
                    {"type": "tool-action", "id": "send-byte", "target": "serial-1",
                        "action": "send", "arguments": {"tx_format": "hex-byte", "tx_value": 0},
                        "bindings": {"tx_value": {"source": "step-output", "step_id": "receive", "pointer": "/rx_bytes"}}},
                    {"type": "tool-action", "id": "receive-byte", "target": "serial-1",
                        "action": "receive", "arguments": {"max_bytes": 1}},
                    {"type": "tool-action", "id": "query", "target": "serial-1",
                        "action": "query", "arguments": {"tx_format": "text",
                            "tx_value": "END\r\n", "delimiter_format": "hex",
                            "delimiter_value": "0D 0A", "max_bytes": 128}},
                    {"type": "tool-action", "id": "send-for-delimited", "target": "serial-1",
                        "action": "send", "arguments": {"tx_format": "text", "tx_value": "OK\r\n"}},
                    {"type": "tool-action", "id": "receive-delimited", "target": "serial-1",
                        "action": "receive", "arguments": {"receive_mode": "delimiter",
                            "delimiter_format": "hex", "delimiter_value": "0D 0A",
                            "max_bytes": 32, "enable_rx_text": true}},
                    {"type": "tool-action", "id": "query-fixed", "target": "serial-1",
                        "action": "query", "arguments": {"tx_format": "text", "tx_value": "FG",
                            "receive_mode": "fixed", "expected_bytes": 2, "enable_rx_text": true}},
                    {"type": "tool-action", "id": "query-idle", "target": "serial-1",
                        "action": "query", "arguments": {"tx_format": "text", "tx_value": "HI",
                            "receive_mode": "idle", "idle_gap_ms": 20,
                            "max_bytes": 32, "enable_rx_text": true}},
                    {"type": "tool-action", "id": "send-for-fixed", "target": "serial-1",
                        "action": "send", "arguments": {"tx_format": "text", "tx_value": "JK"}},
                    {"type": "tool-action", "id": "receive-fixed", "target": "serial-1",
                        "action": "receive", "arguments": {"receive_mode": "fixed",
                            "expected_bytes": 2, "enable_rx_text": true}},
                    {"type": "tool-action", "id": "send-for-idle", "target": "serial-1",
                        "action": "send", "arguments": {"tx_format": "text", "tx_value": "LM"}},
                    {"type": "tool-action", "id": "receive-idle", "target": "serial-1",
                        "action": "receive", "arguments": {"receive_mode": "idle",
                            "idle_gap_ms": 20, "max_bytes": 32, "enable_rx_text": true}},
                    {"type": "tool-action", "id": "send-file", "target": "serial-1",
                        "action": "send-file",
                        "arguments": {"path": file.to_string_lossy()}}
                ]}
            })
            .to_string(),
        )
        .unwrap();
        let mut config = Config::default();
        config.set_executable_path(&ToolId::serial(), &executable);
        let specs = prepare_worker_launch_specs(
            &template,
            ExecutionMode::Simulate,
            executable.parent().unwrap(),
            &config,
        )
        .unwrap();
        let result = run_workflow(
            &template,
            ExecutionMode::Simulate,
            &specs,
            Duration::from_secs(8),
            Duration::from_secs(8),
            Duration::from_secs(8),
        )
        .unwrap();
        assert_eq!(result.step_executions().len(), 15);
        assert!(
            result
                .step_executions()
                .iter()
                .all(|step| matches!(step.outcome(), StepOutcome::Succeeded { .. }))
        );
        assert!(matches!(result.step_executions()[2].outcome(),
            StepOutcome::Succeeded { output } if output["rx_hex"] == "48454c4c4f" && output["rx_bytes"] == 5));
        assert!(matches!(result.step_executions()[3].outcome(),
            StepOutcome::Succeeded { output } if output["tx_hex"] == "05" && output["tx_bytes"] == 1));
        assert!(matches!(result.step_executions()[4].outcome(),
            StepOutcome::Succeeded { output } if output["rx_hex"] == "05" && output["rx_bytes"] == 1));
        assert!(matches!(result.step_executions()[5].outcome(),
            StepOutcome::Succeeded { output } if output["rx_hex"] == "454e440d0a" && output["delimiter_hex"] == "0d0a"));
        assert!(matches!(result.step_executions()[7].outcome(),
            StepOutcome::Succeeded { output } if output["rx_hex"] == "4f4b0d0a"
                && output["rx_bytes"] == 4 && output["rx_text"] == "OK\r\n"));
        assert!(matches!(result.step_executions()[8].outcome(),
            StepOutcome::Succeeded { output } if output["tx_hex"] == "4647"
                && output["rx_bytes"] == 2 && output["rx_text"] == "FG"));
        assert!(matches!(result.step_executions()[9].outcome(),
            StepOutcome::Succeeded { output } if output["tx_hex"] == "4849"
                && output["rx_bytes"] == 2 && output["rx_text"] == "HI"));
        assert!(matches!(result.step_executions()[11].outcome(),
            StepOutcome::Succeeded { output } if output["rx_hex"] == "4a4b"
                && output["rx_bytes"] == 2 && output["rx_text"] == "JK"));
        assert!(matches!(result.step_executions()[13].outcome(),
            StepOutcome::Succeeded { output } if output["rx_hex"] == "4c4d"
                && output["rx_bytes"] == 2 && output["rx_text"] == "LM"));
        assert!(matches!(result.step_executions()[14].outcome(),
            StepOutcome::Succeeded { output } if output["file_bytes"] == 3 && output["bytes_written"] == 3));
        std::fs::remove_file(&file).expect("failed to remove Serial test input");
        scratch
            .close()
            .expect("failed to clean up Serial foreground test files");
    }

    // Opt-in cross-repository contract check. Use the serial-tool Worker from PR #29:
    // ORCHESTRATOR_TEST_SERIAL_EXECUTABLE=/path/to/serial-tool
    // cargo test --locked --lib serial_real_worker_timeout_workflow_simulation -- --ignored
    #[test]
    #[ignore = "requires matching external serial-tool; loopback SIM, no physical hardware"]
    fn serial_real_worker_timeout_workflow_simulation() {
        use crate::{run::run_workflow, workflow::StepOutcome};
        use std::time::Duration;

        let executable = std::fs::canonicalize(
            crate::test_paths::from_env("ORCHESTRATOR_TEST_SERIAL_EXECUTABLE")
                .expect("Set ORCHESTRATOR_TEST_SERIAL_EXECUTABLE to serial-tool PR #29 binary"),
        )
        .unwrap();
        let template = Template::from_json_str(
            &serde_json::json!({
                "name": "Serial timeout workflow SIM",
                "tool_instances": [{"id":"serial-1","tool":"serial",
                    "setup":{"transport":"serial","baud":115200,"timeout_ms":100}}],
                "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},
                    "steps": [
                        {"type":"tool-action","id":"partial-query","target":"serial-1",
                            "action":"query","arguments":{"tx_format":"text","tx_value":"REA",
                                "delimiter_format":"hex","delimiter_value":"0D0A",
                                "max_bytes":32}},
                        {"type":"set-variable","id":"save-partial","variable":"partial",
                            "value":{"source":"step-output","step_id":"partial-query",
                                "pointer":"/partial_rx_hex"}},
                        {"type":"if","id":"timeout-branch",
                            "left":{"source":"step-output","step_id":"partial-query",
                                "pointer":"/timed_out"},
                            "operator":"equal","right":{"source":"literal","value":true},
                            "then_steps":[{"type":"assert","id":"assert-partial",
                                "left":{"source":"variable","variable":"partial"},
                                "operator":"equal",
                                "right":{"source":"literal","value":"524541"},
                                "message":"Partial RX mismatch"}],
                            "else_steps":[{"type":"assert","id":"unexpected-completion",
                                "left":{"source":"literal","value":0},
                                "operator":"equal","right":{"source":"literal","value":1},
                                "message":"Expected Read Timeout"}]},
                        {"type":"tool-action","id":"next-receive","target":"serial-1",
                            "action":"receive","arguments":{"max_bytes":32}},
                        {"type":"assert","id":"no-replayed-bytes",
                            "left":{"source":"step-output","step_id":"next-receive",
                                "pointer":"/partial_rx_bytes"},
                            "operator":"equal","right":{"source":"literal","value":0},
                            "message":"Timed-out Query bytes were read twice"}
                    ]}
            })
            .to_string(),
        )
        .unwrap();
        let mut config = Config::default();
        config.set_executable_path(&ToolId::serial(), &executable);
        let specs = prepare_worker_launch_specs(
            &template,
            ExecutionMode::Simulate,
            executable.parent().unwrap(),
            &config,
        )
        .unwrap();
        let result = run_workflow(
            &template,
            ExecutionMode::Simulate,
            &specs,
            Duration::from_secs(8),
            Duration::from_secs(8),
            Duration::from_secs(8),
        )
        .unwrap();
        let steps = result.step_executions();
        assert!(
            steps
                .iter()
                .all(|step| matches!(step.outcome(), StepOutcome::Succeeded { .. }))
        );
        let outcome = |id: &str| {
            steps
                .iter()
                .find(|step| step.step_id().as_str() == id)
                .expect("expected step must execute")
                .outcome()
        };
        assert!(matches!(
            outcome("partial-query"),
            StepOutcome::Succeeded { output }
                if output["outcome"] == "timeout" && output["timed_out"] == true
                    && output["partial_rx_hex"] == "524541" && output["partial_rx_bytes"] == 3
        ));
        assert!(matches!(
            outcome("next-receive"),
            StepOutcome::Succeeded { output }
                if output["outcome"] == "timeout" && output["timed_out"] == true
                    && output["partial_rx_hex"] == "" && output["partial_rx_bytes"] == 0
        ));
        assert!(matches!(
            outcome("assert-partial"),
            StepOutcome::Succeeded { .. }
        ));
        assert!(matches!(
            outcome("no-replayed-bytes"),
            StepOutcome::Succeeded { .. }
        ));
        assert!(
            !steps
                .iter()
                .any(|step| step.step_id().as_str() == "unexpected-completion")
        );
    }

    // Optional real serial-tool binary; excluded from default cargo test.
    // ORCHESTRATOR_TEST_SERIAL_EXECUTABLE=/path/to/serial-tool
    // cargo test --locked --lib serial_real_worker_rx_only_simulation -- --ignored
    #[test]
    #[ignore = "requires external serial-tool; autonomous RX SIM, no physical device"]
    fn serial_real_worker_rx_only_simulation() {
        run_serial_real_worker_rx_only_simulation("serial");
    }

    // Requires ORCHESTRATOR_TEST_SERIAL_EXECUTABLE, not run by the default CI suite.
    #[test]
    #[ignore = "requires external serial-tool; TCP periodic RX SIM, no physical device"]
    fn serial_real_worker_tcp_rx_only_simulation() {
        run_serial_real_worker_rx_only_simulation("tcp");
    }

    fn run_serial_real_worker_rx_only_simulation(transport: &str) {
        use crate::{
            background::BackgroundStore,
            run::{RunOptions, run_workflow_streaming_controlled},
        };
        use std::sync::{Arc, Mutex};
        use std::time::Duration;

        let executable = std::fs::canonicalize(
            crate::test_paths::from_env("ORCHESTRATOR_TEST_SERIAL_EXECUTABLE")
                .expect("Set ORCHESTRATOR_TEST_SERIAL_EXECUTABLE to real serial-tool binary"),
        )
        .unwrap();
        let template = Template::from_json_str(
            &json!({
                "name": "Serial real RX-only SIM",
                "tool_instances": [{"id":"serial-bg","tool":"serial","setup":{"baud":115200,"transport":transport}}],
                "backgrounds": [{"id":"background-1","tool_instance_id":"serial-bg",
                    "live_monitor":true,"limit_count":null}],
                "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps": [
                    {"type":"background","id":"on","background_id":"background-1",
                        "action":"worker-on","capture":true},
                    {"type":"wait","id":"capture-first","duration_ms":450},
                    {"type":"background","id":"capture-off","background_id":"background-1",
                        "action":"capture-off"},
                    {"type":"wait","id":"monitor-only","duration_ms":350},
                    {"type":"background","id":"capture-again","background_id":"background-1",
                        "action":"capture-on"},
                    {"type":"wait","id":"capture-second","duration_ms":450},
                    {"type":"background","id":"off","background_id":"background-1",
                        "action":"worker-off","capture":true}
                ]}
            })
            .to_string(),
        )
        .unwrap();
        let mut config = Config::default();
        config.set_executable_path(&ToolId::serial(), &executable);
        let specs = prepare_worker_launch_specs(
            &template,
            ExecutionMode::Simulate,
            executable.parent().unwrap(),
            &config,
        )
        .unwrap();

        let store = Arc::new(Mutex::new(BackgroundStore::default()));
        let result = run_workflow_streaming_controlled(
            &template,
            ExecutionMode::Simulate,
            &specs,
            Duration::from_secs(8),
            Duration::from_secs(8),
            Duration::from_secs(8),
            None,
            RunOptions {
                backgrounds: store.clone(),
                ..Default::default()
            },
            |_| {},
            |_| false,
        );
        assert!(
            result.as_ref().is_ok_and(|run| run.succeeded()),
            "{result:?}"
        );
        let data = store.lock().unwrap();
        let metadata = data.metadata();
        assert_eq!(metadata.len(), 2);
        assert!(metadata.iter().all(|m| m.tool_kind == "serial"
            && m.status == "completed"
            && m.quality == "unknown"
            && m.row_count > 0));
        let recorded = metadata.iter().map(|m| m.row_count).sum::<usize>();
        assert!(
            data.monitor("background-1").len() > recorded,
            "Continuous RX monitor must advance during Capture OFF"
        );
        for item in metadata {
            let rows = data.rows(&item.id, 0, 1_000).unwrap();
            assert_eq!(rows.len(), item.row_count);
            assert_eq!(item.rx_bytes, rows.len() * 4);
            assert!(rows.iter().all(|row| row["rx_bytes"] == 4
                && row["rx_hex"].as_str().is_some_and(|hex| hex.len() == 8)));
            let counters: Vec<u32> = rows
                .iter()
                .map(|row| u32::from_str_radix(row["rx_hex"].as_str().unwrap(), 16).unwrap())
                .collect();
            assert!(counters.windows(2).all(|pair| pair[0] < pair[1]));
        }
    }

    #[test]
    fn meters_workflow_launch_uses_setup_and_reserves_capacity_after_three_measurements() {
        use super::{Config, ExecutionMode, prepare_worker_launch_specs};
        use crate::meters_setup::MetersTriggerMode;
        use std::{ffi::OsString, fs};
        let dir = unique_test_dir("orchestrator-meters-launch-test");
        let manifest = json!({
            "event": "tool_manifest", "schema_version": 2, "tool_id": "meters",
            "tool_version": "test", "worker_protocol": {
                "compatibility_policy": "v3-only", "schema_versions": [3]
            },
            "execution":{"model":"run_bound","context_binding":"startup"},
            "features":{"common.streaming":{"contract_version":1,"lifecycles":["run_bound"]}},
            "commands":{"software_trigger":{"kind":"control"}}
        });
        #[cfg(windows)]
        let executable = {
            let path = dir.join("meters-tool.cmd");
            fs::write(&path, format!("@echo off\r\necho {manifest}\r\n")).unwrap();
            path
        };
        #[cfg(unix)]
        let executable = {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.join("meters-tool");
            fs::write(&path, format!("#!/bin/sh\nprintf '%s\\n' '{manifest}'\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
            path
        };
        let template = Template::from_json_str(&json!({
            "tool_instances": [{"id": "meters-1", "tool": "meters", "setup": {
                "measurement": "voltage-dc", "range_mode": "manual", "manual_range": 10.0,
                "nplc": 1.0, "auto_zero": "once", "dcv_input_impedance": "ten-megohm",
                "current_terminal": null
            }}, {"id": "powers-1", "tool": "powers", "setup": {}}], "name": "Three measurements", "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}, "steps": [
                {"type": "tool-action", "id": "read-1", "target": "meters-1", "action": "measure", "arguments": {}},
                {"type": "wait", "id": "wait-1", "duration_ms": 0},
                {"type": "tool-action", "id": "read-2", "target": "meters-1", "action": "measure", "arguments": {}},
                {"type": "tool-action", "id": "other-1", "target": "meters-1", "action": "unsupported", "arguments": {}},
                {"type": "tool-action", "id": "read-3", "target": "meters-1", "action": "measure", "arguments": {}}
            ]}
        }).to_string()).unwrap();
        let resource = " USB0::Meter Serial::INSTR ";
        let mut config = Config::default();
        config.set_executable_path(&ToolId::meters(), &executable);
        config.set_live_resource(&ToolInstanceId::new("meters-1").unwrap(), resource);
        for mode in [ExecutionMode::Simulate, ExecutionMode::Live] {
            let mut setup = template.tool_instances().to_vec();
            if mode == ExecutionMode::Live {
                let meters = match &mut setup[0].setup {
                    ToolSetup::Meters(setup) => setup,
                    _ => unreachable!(),
                };
                meters.measurement = crate::meters_setup::MetersMeasurement::CurrentDc;
                meters.dcv_input_impedance = None;
                meters.current_terminal = Some(3);
            }
            let template = Template::new(
                template.name().to_owned(),
                setup,
                template.workflow().clone(),
            )
            .unwrap();
            let specs = prepare_worker_launch_specs(&template, mode, &dir, &config).unwrap();
            assert_eq!(specs.len(), 1);
            let args = specs[&ToolInstanceId::new("meters-1").unwrap()].arguments();
            let setup_args = super::meters::setup_arguments(
                template.tool_instances()[0].meters_setup().unwrap(),
            );
            assert!(args.ends_with(&setup_args));
            assert_eq!(args.iter().filter(|arg| *arg == "--measurement").count(), 1);
            assert!(
                args.windows(2)
                    .any(|pair| pair == ["--trigger-mode", "software"])
            );
            assert!(
                args.windows(2)
                    .any(|pair| pair == [OsString::from("--max-samples"), OsString::from("4")])
            );
            let expected_resource = if mode == ExecutionMode::Live {
                resource
            } else {
                "SIM::34461A"
            };
            assert!(args.windows(2).any(|pair| pair
                == [
                    OsString::from("--resource"),
                    OsString::from(expected_resource)
                ]));
            assert_eq!(
                args.contains(&OsString::from("--simulate")),
                mode == ExecutionMode::Simulate
            );
        }

        let measure = |id: &str| {
            crate::workflow::Step::new(
                crate::workflow::StepId::new(id).unwrap(),
                crate::workflow::StepKind::ToolAction {
                    target: ToolInstanceId::new("meters-1").unwrap(),
                    action: crate::workflow::ActionId::new("measure").unwrap(),
                    arguments: json!({}),
                    bindings: Default::default(),
                },
            )
        };
        let for_template = Template::new(
            "For measurements".to_owned(),
            template.tool_instances().to_vec(),
            crate::workflow::Workflow::new(vec![
                measure("root-measure"),
                crate::workflow::Step::new(
                    crate::workflow::StepId::new("sweep").unwrap(),
                    crate::workflow::StepKind::For {
                        variable: crate::workflow::VariableId::new("voltage").unwrap(),
                        range: crate::workflow::NumericRange::new(1.into(), 5.into(), 1.into())
                            .unwrap(),
                        body: vec![measure("body-measure-a"), measure("body-measure-b")],
                    },
                ),
            ])
            .unwrap(),
        )
        .unwrap();
        for mode in [ExecutionMode::Simulate, ExecutionMode::Live] {
            let specs = prepare_worker_launch_specs(&for_template, mode, &dir, &config).unwrap();
            let args = specs[&ToolInstanceId::new("meters-1").unwrap()].arguments();
            assert!(
                args.windows(2).any(|pair| {
                    pair == [OsString::from("--max-samples"), OsString::from("12")]
                })
            );
        }

        for trigger_mode in [
            MetersTriggerMode::SoftwareCustom,
            MetersTriggerMode::ImmediateCustom,
            MetersTriggerMode::ExternalCustom,
            MetersTriggerMode::Immediate,
            MetersTriggerMode::External,
        ] {
            let mut instances = for_template.tool_instances().to_vec();
            let ToolSetup::Meters(setup) = &mut instances[0].setup else {
                unreachable!()
            };
            setup.trigger_mode = trigger_mode;
            assert!(
                Template::new(
                    "Foreground".into(),
                    instances,
                    for_template.workflow().clone()
                )
                .unwrap_err()
                .to_string()
                .contains("requires Single")
            );
        }

        let mut while_wire: serde_json::Value =
            serde_json::from_str(&for_template.to_json_string().unwrap()).unwrap();
        let body = while_wire["workflow"]["steps"][1]["steps"].clone();
        while_wire["workflow"]["steps"] = json!([{
            "type": "while", "id": "repeat", "max_iterations": 5,
            "left": { "source": "literal", "value": 0 }, "operator": "less-than",
            "right": { "source": "literal", "value": 1 }, "steps": body
        }]);
        let while_template = Template::from_json_str(&while_wire.to_string()).unwrap();
        assert_eq!(while_template.referenced_tool_instances().len(), 1);
        assert!(
            super::validate_confirmed_live_resources(
                &while_template,
                &config,
                &Default::default(),
                &Default::default()
            )
            .is_err()
        );
        for mode in [ExecutionMode::Simulate, ExecutionMode::Live] {
            let specs = prepare_worker_launch_specs(&while_template, mode, &dir, &config).unwrap();
            let args = specs[&ToolInstanceId::new("meters-1").unwrap()].arguments();
            assert!(args.windows(2).any(|pair| pair == ["--max-samples", "11"]));
        }

        let multi = instance_template();
        let workflow =
            crate::workflow::Workflow::new(multi.workflow().steps()[..2].to_vec()).unwrap();
        let multi = Template::new(
            "Two Meters".to_owned(),
            multi.tool_instances().to_vec(),
            workflow,
        )
        .unwrap();
        config.set_live_backend(&ToolInstanceId::new("meters-2").unwrap(), VisaBackend::Py);
        config.set_live_resource(
            &ToolInstanceId::new("meters-2").unwrap(),
            "USB0::Second::INSTR",
        );
        for mode in [ExecutionMode::Simulate, ExecutionMode::Live] {
            let specs = prepare_worker_launch_specs(&multi, mode, &dir, &config).unwrap();
            assert_eq!(specs.len(), 2);
            for instance in multi.referenced_tool_instances() {
                let args = specs[&instance.id].arguments();
                let py = mode == ExecutionMode::Live && instance.id.as_str() == "meters-2";
                assert_eq!(
                    args.windows(2)
                        .any(|pair| pair == ["--visa-library", "@py"]),
                    py
                );
                let setup_end = args.len() - if py { 2 } else { 0 };
                assert!(args[..setup_end].ends_with(&super::meters::setup_arguments(
                    instance.meters_setup().unwrap()
                )));
                assert!(args.windows(2).any(|pair| pair == ["--max-samples", "2"]));
                if mode == ExecutionMode::Live {
                    let resource = config.live_resource(&instance.id).unwrap();
                    assert!(args.windows(2).any(|pair| pair == ["--resource", resource]));
                }
            }
            assert_ne!(
                specs[&ToolInstanceId::new("meters-1").unwrap()].arguments(),
                specs[&ToolInstanceId::new("meters-2").unwrap()].arguments()
            );
        }
        let mut unlimited_wire: serde_json::Value =
            serde_json::from_str(&multi.to_json_string().unwrap()).unwrap();
        let mut unlimited_loop = while_wire["workflow"]["steps"][0].clone();
        unlimited_loop["max_iterations"] = json!(null);
        unlimited_wire["workflow"]["steps"][0] = unlimited_loop;
        let unlimited = Template::from_json_str(&unlimited_wire.to_string()).unwrap();
        let before = unlimited.to_json_string().unwrap();
        for mode in [ExecutionMode::Simulate, ExecutionMode::Live] {
            let specs = prepare_worker_launch_specs(&unlimited, mode, &dir, &config).unwrap();
            let unbounded = specs[&ToolInstanceId::new("meters-1").unwrap()].arguments();
            assert!(!unbounded.iter().any(|arg| arg == "--max-samples"));
            let bounded = specs[&ToolInstanceId::new("meters-2").unwrap()].arguments();
            assert!(
                bounded
                    .windows(2)
                    .any(|pair| pair == ["--max-samples", "2"])
            );
        }
        assert_eq!(unlimited.to_json_string().unwrap(), before);
        fs::remove_dir_all(dir).unwrap();
    }

    // Set ORCHESTRATOR_TEST_METERS_EXECUTABLE to a real meters-tool executable, then run:
    // cargo test --locked vertical_slice -- --ignored
    #[test]
    #[ignore = "requires external meters-tool; runs simulation without hardware"]
    fn dcv_simulation_vertical_slice() {
        meters_simulation_vertical_slice(
            json!({
                "measurement": "voltage-dc", "range_mode": "manual", "manual_range": 10.0,
                "nplc": 0.2, "auto_zero": "once", "dcv_input_impedance": "ten-megohm",
                "current_terminal": null
            }),
            &[
                ["--measurement", "voltage-dc"],
                ["--range", "10"],
                ["--dcv-input-impedance", "10m"],
            ],
            "V",
        );
    }

    #[test]
    #[ignore = "requires external meters-tool; runs simulation without hardware"]
    fn dci_simulation_vertical_slice() {
        meters_simulation_vertical_slice(
            json!({
                "measurement": "current-dc", "range_mode": "manual", "manual_range": 0.1,
                "nplc": 0.2, "auto_zero": "once", "dcv_input_impedance": null,
                "current_terminal": 3
            }),
            &[
                ["--measurement", "current-dc"],
                ["--range", "0.1"],
                ["--current-terminal", "3"],
            ],
            "A",
        );
    }

    fn meters_simulation_vertical_slice(
        setup: serde_json::Value,
        expected_arguments: &[[&str; 2]],
        expected_unit: &str,
    ) {
        let executable = crate::test_paths::from_env("ORCHESTRATOR_TEST_METERS_EXECUTABLE")
            .expect("set ORCHESTRATOR_TEST_METERS_EXECUTABLE to a real meters-tool executable");
        let executable = std::fs::canonicalize(executable).unwrap();
        let template = Template::from_json_str(
            &json!({
                "name": "Meters simulation vertical slice",
                "tool_instances": [{"id": "meters-1", "tool": "meters", "setup": setup}, {"id": "powers-1", "tool": "powers", "setup": {}}],
                "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps": [
                    {"type": "tool-action", "id": "measure", "target": "meters-1",
                     "action": "measure", "arguments": {}}
                ]}
            })
            .to_string(),
        )
        .unwrap();
        let mut config = super::Config::default();
        config.set_executable_path(&ToolId::meters(), &executable);
        let specs = super::prepare_worker_launch_specs(
            &template,
            super::ExecutionMode::Simulate,
            executable.parent().unwrap(),
            &config,
        )
        .unwrap();
        let args = specs[&ToolInstanceId::new("meters-1").unwrap()].arguments();
        assert!(args.iter().any(|arg| arg == "--simulate"));
        for expected in expected_arguments.iter().chain(
            [
                ["--auto-range", "off"],
                ["--nplc", "0.2"],
                ["--auto-zero", "once"],
                ["--trigger-mode", "software"],
            ]
            .iter(),
        ) {
            assert!(
                args.windows(2).any(|pair| pair == *expected),
                "missing {expected:?}: {args:?}"
            );
        }
        let run = crate::run::run_simulated_workflow(
            &template,
            &specs,
            std::time::Duration::from_secs(10),
            std::time::Duration::from_secs(10),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
        let results = run.step_executions();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].step_id().as_str(), "measure");
        let crate::workflow::StepOutcome::Succeeded { output } = results[0].outcome() else {
            panic!("Meter Measure failed: {:?}", results[0]);
        };
        assert_eq!(output["event"], "sample");
        assert_eq!(output["unit"], expected_unit);
        assert!(output["value"].as_f64().is_some());
    }

    #[test]
    fn preparation_without_meters_does_not_require_setup() {
        let template = Template::from_json_str(
            &json!({
                "name": "Wait only", "tool_instances": [],
                "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps": [{"type": "wait", "id": "wait-1", "duration_ms": 0}]}
            })
            .to_string(),
        )
        .unwrap();
        assert!(Template::from_json_str(&template.to_json_string().unwrap()).is_ok());
        for mode in [super::ExecutionMode::Simulate, super::ExecutionMode::Live] {
            let specs = super::prepare_worker_launch_specs(
                &template,
                mode,
                std::path::Path::new("unused"),
                &super::Config::default(),
            )
            .unwrap();
            assert!(specs.is_empty());
        }
    }

    #[test]
    fn live_preparation_requires_resources_before_executable_probing() {
        let template = instance_template();
        for resource in [None, Some(""), Some(" ")] {
            let mut config = Config::default();
            for instance in template.referenced_tool_instances() {
                if let Some(value) = resource {
                    config.set_live_resource(&instance.id, value);
                }
            }
            let error = prepare_worker_launch_specs(
                &template,
                ExecutionMode::Live,
                std::path::Path::new("unused"),
                &config,
            )
            .unwrap_err();
            assert!(
                error.contains("live resource") && error.contains("not configured"),
                "{error}"
            );
        }
    }

    #[test]
    fn live_preparation_rejects_duplicate_resources_before_executable_probing() {
        let template = instance_template();
        let mut config = Config::default();
        for instance in template.referenced_tool_instances() {
            let resource = match instance.id.as_str() {
                "meters-1" | "meters-2" => " USB0::Same::INSTR ",
                "powers-1" => "USB0::Power::INSTR",
                _ => unreachable!(),
            };
            config.set_live_resource(&instance.id, resource);
        }

        let error = prepare_worker_launch_specs(
            &template,
            ExecutionMode::Live,
            std::path::Path::new("unused"),
            &config,
        )
        .unwrap_err();

        assert!(error.contains("USB0::Same::INSTR"), "{error}");
        assert!(error.contains("meters-1"), "{error}");
        assert!(error.contains("meters-2"), "{error}");
        assert!(!error.contains("executable inspection"), "{error}");
    }

    fn instance_template() -> Template {
        Template::from_json_str(&json!({
            "name": "Instances",
            "tool_instances": [
                {"id": "meters-1", "tool": "meters", "setup": {
                    "measurement": "voltage-dc", "range_mode": "auto", "nplc": 1,
                    "auto_zero": "on", "manual_range": null, "dcv_input_impedance": null, "current_terminal": null
                }},
                {"id": "meters-2", "tool": "meters", "setup": {
                    "measurement": "current-dc", "range_mode": "manual", "nplc": 0.2,
                    "auto_zero": "once", "manual_range": 0.1, "dcv_input_impedance": null, "current_terminal": 3
                }},
                {"id": "powers-1", "tool": "powers", "setup": {}}
            ],
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps": [
                {"type": "tool-action", "id": "read-1", "target": "meters-1", "action": "measure", "arguments": {}},
                {"type": "tool-action", "id": "read-2", "target": "meters-2", "action": "measure", "arguments": {}},
                {"type": "tool-action", "id": "power-1", "target": "powers-1", "action": "output-off", "arguments": {"channel": 1}}
            ]}
        }).to_string()).unwrap()
    }
    fn unique_test_dir(prefix: &str) -> std::path::PathBuf {
        use std::{
            process,
            sync::atomic::{AtomicU64, Ordering},
            time::{SystemTime, UNIX_EPOCH},
        };

        static NEXT_ID: AtomicU64 = AtomicU64::new(0);

        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{timestamp}-{id}", process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
