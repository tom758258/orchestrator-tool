use calamine::{Reader, open_workbook_auto};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const TEMPLATE: &str = "測試 workflow.json";

fn write(dir: &Path, steps: Value) {
    let wire = json!({"name":"Test","tool_instances":[],"workflow":{
        "interaction":{"enabled":false,"max_active_command_status":4096,
            "buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},
        "steps":steps}});
    fs::write(dir.join(TEMPLATE), wire.to_string()).unwrap();
}

fn cli(dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_orchestrator-tool"));
    command
        .current_dir(dir)
        .env("XDG_CONFIG_HOME", dir)
        .env("XDG_DATA_HOME", dir);
    command
}

fn document(output: Output, code: i32) -> Value {
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

fn artifact(report: &Value, index: usize) -> PathBuf {
    let path = Path::new(report["files"][index]["path"].as_str().unwrap());
    assert!(path.is_relative());
    Path::new(report["output_dir"].as_str().unwrap()).join(path)
}

#[test]
fn formats_use_only_committed_pages_and_leave_inputs_and_earlier_results_intact() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    write(
        dir,
        json!([
            {"type":"output","id":"one","name":"V","page":"A","value":{"source":"literal","value":3}},
            {"type":"output","id":"two","name":"I","page":"B","value":{"source":"literal","value":1.5}},
            {"type":"show-message","id":"show","target":"message-1","fields":[{"kind":"text","text":"測試 message","newline":true}]}
        ]),
    );
    let before = fs::read(dir.join(TEMPLATE)).unwrap();
    fs::write(dir.join("lab.toml"), "").unwrap();
    let mut paths = Vec::new();
    for format in ["csv", "xlsx", "stream-csv"] {
        let output = cli(dir)
            .args([
                "run",
                TEMPLATE,
                "--config",
                "lab.toml",
                "--mode",
                "simulation",
                "--format",
                format,
                "--json",
            ])
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("測試 message"),
            "{output:?}"
        );
        let report = document(output, 0);
        assert_eq!(report["workflow_status"], "succeeded");
        assert_eq!(
            report["pages"],
            json!([{"name":"A","committed_rows":1},{"name":"B","committed_rows":1}])
        );
        let files = report["files"].as_array().unwrap();
        assert!(files.iter().all(|file| file["complete"] == true));
        let path = artifact(&report, 0);
        assert!(path.starts_with(dir.join("Results")));
        if format == "xlsx" {
            assert_eq!(files.len(), 1);
            let mut book = open_workbook_auto(&path).unwrap();
            assert_eq!(book.sheet_names(), ["A", "B"]);
            assert_eq!(
                book.worksheet_range("B").unwrap()[(1, 0)],
                calamine::Data::Float(1.5)
            );
        } else {
            assert_eq!(files.len(), 2);
            assert_eq!(
                fs::read_to_string(artifact(&report, 1)).unwrap(),
                "I\n1.5\n"
            );
            paths.push(path);
        }
    }
    assert_ne!(paths[0], paths[1]);
    for path in paths {
        assert_eq!(fs::read_to_string(path).unwrap(), "V\n3\n");
    }
    assert_eq!(fs::read(dir.join(TEMPLATE)).unwrap(), before);
    assert_eq!(fs::read(dir.join("lab.toml")).unwrap(), b"");
}

#[cfg(target_os = "linux")]
#[test]
fn unwritable_terminal_returns_failure_without_panicking() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    write(dir, json!([{"type":"wait","id":"control","duration_ms":0}]));
    for command in ["validate", "run"] {
        for json in [false, true] {
            let mut child = cli(dir);
            child.args([command, TEMPLATE, "--mode", "simulation"]);
            if json {
                child.arg("--json");
            }
            let (reader, writer) = std::io::pipe().unwrap();
            drop(reader);
            let full = fs::File::options().write(true).open("/dev/full").unwrap();
            let read_only = fs::File::open(dir.join(TEMPLATE)).unwrap();
            for target in [
                std::process::Stdio::from(writer),
                full.into(),
                read_only.into(),
            ] {
                let result = child.stdout(target).output().unwrap();
                assert_eq!(
                    result.status.code(),
                    Some(1),
                    "{command} json={json}: {result:?}"
                );
            }
        }
        let result = cli(dir)
            .args([command, "missing.json", "--mode", "simulation"])
            .stderr(fs::File::options().write(true).open("/dev/full").unwrap())
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1));
    }
}

#[test]
fn usage_config_and_output_errors_do_not_start_runs() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    write(dir, json!([{"type":"wait","id":"control","duration_ms":0}]));
    for args in [vec![], vec!["--mode", "simulate"]] {
        assert_eq!(
            cli(dir)
                .args(["run", TEMPLATE])
                .args(args)
                .output()
                .unwrap()
                .status
                .code(),
            Some(2)
        );
    }
    let run = |extra: &[&str], code| {
        document(
            cli(dir)
                .args(["run", TEMPLATE, "--mode", "simulation", "--json"])
                .args(extra)
                .output()
                .unwrap(),
            code,
        )
    };
    fs::write(dir.join("good.toml"), "").unwrap();
    fs::write(dir.join("bad.toml"), "bad = [").unwrap();
    for args in [
        &["--config", "absent.toml"][..],
        &["--config", "bad.toml"],
        &["--config", "good.toml", "--output-dir", TEMPLATE],
        &["--serial-bin"],
        &["--confirm-live", "x"],
    ] {
        let report = run(args, 1);
        assert_eq!(report["workflow_status"], "not_started");
        assert!(report["output_dir"].is_null());
    }
    #[cfg(target_os = "linux")]
    {
        let app = dir.join("io.github.tom758258.orchestrator-tool");
        fs::create_dir(&app).unwrap();
        fs::copy(dir.join("bad.toml"), app.join("orchestrator.toml")).unwrap();
        assert_eq!(run(&[], 1)["errors"][0]["stage"], "configuration");
        for (args, code) in [(&[][..], 0), (&["--config", "bad.toml"][..], 1)] {
            let preview = document(
                cli(dir)
                    .args(["validate", TEMPLATE, "--mode", "live", "--json"])
                    .args(args)
                    .output()
                    .unwrap(),
                code,
            );
            assert_eq!(preview["valid"], code == 0);
        }
        use std::os::unix::ffi::OsStrExt;
        let invalid = std::ffi::OsStr::from_bytes(b"output-\xff");
        let failed = document(
            cli(dir)
                .args([
                    "run",
                    TEMPLATE,
                    "--mode",
                    "simulation",
                    "--config",
                    "good.toml",
                    "--json",
                    "--output-dir",
                ])
                .arg(invalid)
                .output()
                .unwrap(),
            1,
        );
        assert_eq!(failed["errors"][0]["stage"], "output");
        assert_eq!(failed["workflow_status"], "not_started");

        assert_eq!(
            document(
                cli(dir)
                    .args(["validate", TEMPLATE, "--json"])
                    .output()
                    .unwrap(),
                0
            )["valid"],
            true
        );
    }
    let report = run(&["--config", "good.toml", "--format", "stream-csv"], 0);
    assert_eq!(report["files"], json!([]));
    assert_eq!(report["pages"], json!([]));
}

#[test]
fn failure_keeps_previous_iteration_and_discards_the_uncommitted_one() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    write(
        dir,
        json!([{"type":"for","id":"loop","variable":"i","range":{"start":"0","stop":"2","step":"1"},"steps":[
            {"type":"output","id":"out","name":"n","page":"Values","value":{"source":"variable","variable":"i"}},
            {"type":"assert","id":"check","left":{"source":"variable","variable":"i"},"operator":"equal","right":{"source":"literal","value":0},"message":"second iteration"}
        ]}]),
    );
    fs::write(dir.join("lab.toml"), "").unwrap();
    let report = document(
        cli(dir)
            .args([
                "run",
                TEMPLATE,
                "--mode",
                "simulation",
                "--config",
                "lab.toml",
                "--json",
            ])
            .output()
            .unwrap(),
        1,
    );
    assert_eq!(report["workflow_status"], "failed", "{report}");
    assert_eq!(report["pages"][0]["committed_rows"], 1);
    assert_eq!(report["files"][0]["complete"], false);
    assert_eq!(
        fs::read_to_string(artifact(&report, 0))
            .unwrap()
            .lines()
            .count(),
        2
    );
}

#[test]
fn live_review_binds_external_file_contents_and_saved_targets_without_starting_programs() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut wire: Value = serde_json::from_str(include_str!(
        "../../../examples/serial-03-send-file/template.json"
    ))
    .unwrap();
    let bytes = dir.join("data.bin");
    fs::write(&bytes, b"first").unwrap();
    wire["workflow"]["steps"][0]["arguments"]["path"] = json!(bytes);
    fs::write(dir.join(TEMPLATE), wire.to_string()).unwrap();
    let config = "[tools]\nserial='data.bin'\n[live_resources]\nserial='COM1'\n";
    fs::write(dir.join("lab.toml"), config).unwrap();
    let call = |command: &str, extra: &[&str], code| {
        document(
            cli(dir)
                .args([
                    command, TEMPLATE, "--config", "lab.toml", "--mode", "live", "--json",
                ])
                .args(extra)
                .output()
                .unwrap(),
            code,
        )
    };
    let preview = call("validate", &[], 0);
    assert_eq!(preview["referenced_tools"], json!(["serial"]));
    let code = preview["live"]["confirmation_code"].as_str().unwrap();
    assert_eq!(code.len(), 64);
    assert_eq!(call("run", &[], 1)["errors"][0]["stage"], "confirmation");
    for changed in [
        config.replace("COM1", "COM2"),
        format!("{config}[live_backends]\nserial='@py'\n"),
    ] {
        fs::write(dir.join("lab.toml"), changed).unwrap();
        assert_eq!(
            call("run", &["--confirm-live", code], 1)["errors"][0]["stage"],
            "confirmation"
        );
    }
    fs::write(dir.join("lab.toml"), config).unwrap();
    fs::write(&bytes, b"other").unwrap();
    assert_eq!(
        call("run", &["--confirm-live", code], 1)["errors"][0]["stage"],
        "confirmation"
    );
    fs::write(&bytes, b"first").unwrap();
    wire["name"] = json!("changed");
    fs::write(dir.join(TEMPLATE), wire.to_string()).unwrap();
    assert_eq!(
        call("run", &["--confirm-live", code], 1)["errors"][0]["stage"],
        "confirmation"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn desktop_lock_excludes_live_across_processes_and_releases_without_deleting_the_file() {
    use orchestrator_tool::live_run::{LiveAccess, try_live_lock};

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    write(dir, json!([{"type":"wait","id":"control","duration_ms":0}]));
    let handle = try_live_lock(
        &dir.join("io.github.tom758258.orchestrator-tool"),
        LiveAccess::Shared,
    )
    .unwrap();
    let preview = document(
        cli(dir)
            .args(["validate", TEMPLATE, "--mode", "live", "--json"])
            .output()
            .unwrap(),
        0,
    );
    let code = preview["live"]["confirmation_code"].as_str().unwrap();
    let run = |expected| {
        document(
            cli(dir)
                .args([
                    "run",
                    TEMPLATE,
                    "--mode",
                    "live",
                    "--confirm-live",
                    code,
                    "--json",
                ])
                .output()
                .unwrap(),
            expected,
        )
    };
    let busy = run(1);
    assert_eq!(busy["errors"][0]["stage"], "live_lock");
    assert_eq!(busy["workflow_status"], "not_started");
    drop(handle);
    assert_eq!(run(0)["workflow_status"], "succeeded");
}

#[test]
fn step_progress_stays_on_stderr_with_a_single_json_summary() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    write(
        dir,
        json!([{"type":"wait","id":"wait","duration_ms":300},
        {"type":"wait","id":"next","duration_ms":1}]),
    );
    fs::write(dir.join("lab.toml"), "").unwrap();
    let output = cli(dir)
        .args([
            "run",
            TEMPLATE,
            "--config",
            "lab.toml",
            "--mode",
            "simulation",
            "--json",
        ])
        .output()
        .unwrap();
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    assert!(
        diagnostics.contains("Progress: steps finished=1, rows committed=0"),
        "{diagnostics}"
    );
    assert_eq!(document(output, 0)["status"], "succeeded");
}

#[test]
fn validation_reports_first_reference_per_tool_and_no_partial_list_on_error() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let validate = |wire: &Value, code| {
        fs::write(dir.join(TEMPLATE), wire.to_string()).unwrap();
        document(
            cli(dir)
                .args(["validate", TEMPLATE, "--json"])
                .output()
                .unwrap(),
            code,
        )
    };
    let mut wire: Value = serde_json::from_str(include_str!(
        "../../../examples/integration-01-dc-voltage/template.json"
    ))
    .unwrap();
    wire.as_object_mut().unwrap().remove("output_views");
    let steps = &wire["workflow"]["steps"];
    let measure = steps[2].clone();
    let supply = steps[0].clone();
    let mut second = wire["tool_instances"][1].clone();
    second["id"] = json!("other");
    wire["tool_instances"].as_array_mut().unwrap().push(second);
    wire["workflow"]["steps"] = json!([{"type":"wait","id":"pause","duration_ms":1}]);
    assert_eq!(validate(&wire, 0)["referenced_tools"], json!([]));
    wire["workflow"]["steps"] = json!([measure,supply,{"type":"tool-action","id":"next","target":"other","action":"measure","arguments":{}}]);
    assert_eq!(
        validate(&wire, 0)["referenced_tools"],
        json!(["meters", "powers"])
    );
    wire["workflow"]["steps"][2]["target"] = json!("unknown");
    assert_eq!(
        validate(&wire, 1).get("referenced_tools"),
        Some(&Value::Null)
    );
    let background: Value = serde_json::from_str(include_str!(
        "../../../examples/meters-04-background-capture/template.json"
    ))
    .unwrap();
    assert_eq!(
        validate(&background, 0)["referenced_tools"],
        json!(["meters"])
    );
}
