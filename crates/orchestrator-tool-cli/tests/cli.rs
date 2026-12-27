use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn run_cli(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_orchestrator-tool"))
        .args(arguments)
        .output()
        .unwrap()
}

#[test]
fn tools_list_succeeds_and_lists_built_in_tools() {
    let output = run_cli(&["tools", "list"]);

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("not-configured"), "output: {stdout}");
    for tool_id in [
        "meters",
        "powers",
        "scopes",
        "wavegen",
        "serial",
        "electronicload",
    ] {
        assert!(
            stdout.contains(tool_id),
            "missing {tool_id} in output: {stdout}"
        );
    }
}

#[test]
fn tools_list_uses_configured_executable_path() {
    let test_dir = tempfile::Builder::new()
        .prefix("orchestrator-tool-cli-test-")
        .tempdir()
        .unwrap();
    let config_path = test_dir.path().join("orchestrator.toml");
    let configured_path = test_dir.path().join("configured-meters.exe");
    fs::write(
        &config_path,
        "[tools]\nmeters = \"configured-meters.exe\"\n",
    )
    .unwrap();

    let output = run_cli(&["--config", config_path.to_str().unwrap(), "tools", "list"]);

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("source: configured"), "output: {stdout}");
    assert!(
        stdout.contains(&format!("path: {}", configured_path.display())),
        "output: {stdout}"
    );
}

#[test]
fn tools_list_fails_when_config_cannot_be_read() {
    let test_dir = tempfile::Builder::new()
        .prefix("orchestrator-tool-cli-test-")
        .tempdir()
        .unwrap();
    let config_path = test_dir.path().join("missing.toml");

    let output = run_cli(&["--config", config_path.to_str().unwrap(), "tools", "list"]);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("config read error"), "stderr: {stderr}");
}

#[test]
fn doctor_succeeds_and_reports_environment_sections() {
    let output = run_cli(&["doctor"]);

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    for section in ["Application", "Configuration", "External tools", "Summary"] {
        assert!(
            stdout.contains(section),
            "missing {section} in output: {stdout}"
        );
    }
    for tool_id in [
        "meters",
        "powers",
        "scopes",
        "wavegen",
        "serial",
        "electronicload",
    ] {
        assert!(
            stdout.contains(tool_id),
            "missing {tool_id} in output: {stdout}"
        );
    }
}

#[test]
fn doctor_uses_valid_config() {
    let test_dir = tempfile::Builder::new()
        .prefix("orchestrator-tool-cli-test-")
        .tempdir()
        .unwrap();
    let config_path = test_dir.path().join("orchestrator.toml");
    fs::write(
        &config_path,
        "[tools]\nmeters = \"configured-meters.exe\"\n",
    )
    .unwrap();

    let output = run_cli(&["--config", config_path.to_str().unwrap(), "doctor"]);

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Configuration"), "output: {stdout}");
    assert!(
        stdout.contains(&format!("path: {}", config_path.display())),
        "output: {stdout}"
    );
    assert!(stdout.contains("status: ok"), "output: {stdout}");
}

#[test]
fn doctor_fails_when_config_cannot_be_read() {
    let test_dir = tempfile::Builder::new()
        .prefix("orchestrator-tool-cli-test-")
        .tempdir()
        .unwrap();
    let config_path = test_dir.path().join("missing.toml");

    let output = run_cli(&["--config", config_path.to_str().unwrap(), "doctor"]);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("config read error"), "stderr: {stderr}");
}

#[test]
fn tools_inspect_reports_missing_without_probe() {
    let test_dir = tempfile::Builder::new()
        .prefix("orchestrator-tool-cli-test-")
        .tempdir()
        .unwrap();
    let missing_path = test_dir.path().join("missing-meters.exe");
    let config_path = test_dir.path().join("orchestrator.toml");
    let config_value = format!("{:?}", missing_path.to_string_lossy().to_string());
    fs::write(&config_path, format!("[tools]\nmeters = {config_value}\n")).unwrap();

    let output = run_cli(&[
        "--config",
        config_path.to_str().unwrap(),
        "tools",
        "inspect",
        "meters",
    ]);

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("meters"), "output: {stdout}");
    assert!(stdout.contains("missing"), "output: {stdout}");
    assert!(stdout.contains("not-probed"), "output: {stdout}");
}

#[test]
fn tools_inspect_rejects_unknown_tool_id() {
    let output = run_cli(&["tools", "inspect", "electronic-load"]);

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unknown tool ID"), "stderr: {stderr}");
}

#[test]
fn tools_inspect_reports_non_zero_probe() {
    let test_dir = tempfile::Builder::new()
        .prefix("orchestrator-tool-cli-test-")
        .tempdir()
        .unwrap();
    let config_path = test_dir.path().join("orchestrator.toml");
    let current_exe = env!("CARGO_BIN_EXE_orchestrator-tool");
    let config_value = format!("{:?}", current_exe);
    fs::write(&config_path, format!("[tools]\nmeters = {config_value}\n")).unwrap();

    let output = run_cli(&[
        "--config",
        config_path.to_str().unwrap(),
        "tools",
        "inspect",
        "meters",
    ]);

    assert!(!output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{stdout}{stderr}");
    assert!(
        stdout.contains("available"),
        "stdout should show available: {stdout}"
    );
    assert!(
        combined.contains("manifest probe failed")
            || combined.contains("non-zero")
            || combined.contains("error"),
        "combined: {combined}"
    );
}

#[test]
fn example_cli_round_trip_and_json_error_status() {
    let test_dir = tempfile::Builder::new()
        .prefix("orchestrator-tool-cli-test-")
        .tempdir()
        .unwrap();
    let source = test_dir.path().join("example");
    let archive = test_dir.path().join("test.example");
    let unpacked = test_dir.path().join("unpacked");
    let standalone = test_dir.path().join("template.json");
    let source = source.to_str().unwrap();
    let archive = archive.to_str().unwrap();
    let unpacked = unpacked.to_str().unwrap();
    let standalone = standalone.to_str().unwrap();
    let output = run_cli(&["example", "init", source, "--id", "demo", "--title", "Demo"]);
    assert!(output.status.success(), "{output:?}");
    let output = run_cli(&["example", "validate", source, "--strict", "--json"]);
    assert!(output.status.success(), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["valid"], true);
    // Verify current named Workflow through the package round trip.
    let template_path = Path::new(source).join("template.json");
    let template: serde_json::Value =
        serde_json::from_slice(&fs::read(&template_path).unwrap()).unwrap();
    let template_bytes = serde_json::to_vec(&template).unwrap();
    fs::write(&template_path, &template_bytes).unwrap();
    let output = run_cli(&["example", "validate", source, "--strict", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["valid"], true);

    // A valid unused file warns in both modes; I/O commands must not hide it.
    fs::create_dir(Path::new(source).join("assets")).unwrap();
    fs::write(Path::new(source).join("assets/unused.bin"), b"unused").unwrap();
    assert!(
        run_cli(&["example", "pack", source, archive, "--strict"])
            .status
            .success()
    );
    assert!(run_cli(&["example", "inspect", archive]).status.success());
    for (command, destination) in [("unpack", unpacked), ("extract-template", standalone)] {
        let output = run_cli(&["example", command, archive, destination]);
        assert!(output.status.success(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("unused-file"),
            "{output:?}"
        );
    }
    assert!(
        run_cli(&["example", "validate", unpacked, "--strict"])
            .status
            .success()
    );
    assert_eq!(
        fs::read(Path::new(unpacked).join("template.json")).unwrap(),
        template_bytes
    );

    // Invalid Template input must still return JSON diagnostics and never
    // replace an existing archive or publish a new directory/Template.
    let text = std::str::from_utf8(&template_bytes).unwrap();
    let duplicate = format!(
        "{{\"name\":\"duplicate\",{}",
        text.strip_prefix('{').unwrap()
    );
    fs::write(&template_path, duplicate).unwrap();
    for args in [
        vec!["example", "validate", source, "--json"],
        vec!["example", "validate", source, "--strict", "--json"],
    ] {
        let output = run_cli(&args);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["valid"], false);
        assert_eq!(report["diagnostics"][0]["code"], "template");
    }
    let before = fs::read(archive).unwrap();
    let output = run_cli(&[
        "example",
        "pack",
        source,
        archive,
        "--strict",
        "--overwrite",
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(fs::read(archive).unwrap(), before);
    for (command, name) in [
        ("unpack", "invalid-unpack"),
        ("extract-template", "invalid-template.json"),
    ] {
        let destination = test_dir.path().join(name);
        let output = run_cli(&["example", command, source, destination.to_str().unwrap()]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(!destination.exists());
    }
    fs::write(&template_path, &template_bytes).unwrap();

    // A missing saved Chart is a legitimate unresolved teaching reference:
    // Normal I/O succeeds with a warning, while Strict rejects the same data.
    let document = serde_json::json!({
        "version": 1,
        "identities": [],
        "components": [{
            "id": "chart-reference",
            "content": {
                "type": "chart-reference",
                "props": {"chart_id": "missing-chart", "fields": ["settings"], "note": ""}
            }
        }]
    });
    fs::write(
        Path::new(source).join("document.json"),
        serde_json::to_vec(&document).unwrap(),
    )
    .unwrap();
    assert!(
        !run_cli(&["example", "validate", source, "--strict"])
            .status
            .success()
    );
    // Strict pack reports each validation diagnostic once, without
    // publishing an archive or replacing an existing one.
    let strict_archive = test_dir.path().join("strict.example");
    let strict_archive = strict_archive.to_str().unwrap();
    let output = run_cli(&["example", "pack", source, strict_archive, "--strict"]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        stderr.matches("unresolved-reference").count(),
        1,
        "{stderr}"
    );
    assert_eq!(stderr.matches("unused-file").count(), 1, "{stderr}");
    assert!(!Path::new(strict_archive).exists());
    let before = fs::read(archive).unwrap();
    let output = run_cli(&[
        "example",
        "pack",
        source,
        archive,
        "--strict",
        "--overwrite",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(fs::read(archive).unwrap(), before);
    // A valid Normal report still allows the actual write error to surface.
    let output = run_cli(&["example", "pack", source, archive]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        stderr.matches("unresolved-reference").count(),
        1,
        "{stderr}"
    );
    assert!(stderr.contains("io [filesystem]"), "{stderr}");
    assert_eq!(stderr.lines().rev().nth(1), Some(""), "{stderr}");
    assert_eq!(fs::read(archive).unwrap(), before);

    let normal_unpacked = test_dir.path().join("normal-unpacked");
    let normal_template = test_dir.path().join("normal-template.json");
    for (command, destination) in [
        ("unpack", normal_unpacked),
        ("extract-template", normal_template),
    ] {
        let output = run_cli(&["example", command, source, destination.to_str().unwrap()]);
        assert!(output.status.success(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("unresolved-reference"),
            "{output:?}"
        );
    }

    let bytes = fs::read(archive).unwrap();
    for invalid in [b"{}".as_slice(), b"[1,[],[]]".as_slice()] {
        fs::write(Path::new(source).join("document.json"), invalid).unwrap();
        let output = run_cli(&["example", "validate", source, "--json"]);
        assert!(!output.status.success());
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["valid"], false);
        assert!(
            !run_cli(&["example", "pack", source, archive, "--overwrite"])
                .status
                .success()
        );
        let output = run_cli(&[
            "example",
            "pack",
            source,
            archive,
            "--strict",
            "--overwrite",
        ]);
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(fs::read(archive).unwrap(), bytes);
        assert!(
            !run_cli(&["example", "pack", source, strict_archive, "--strict"])
                .status
                .success()
        );
        assert!(!Path::new(strict_archive).exists());
    }
}

#[test]
fn diagnostic_inventory_and_inspection_distinguish_missing_from_failure() {
    use serde_json::{Value, json};
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("tools.toml"),
        "[tools]\nmeters='missing'\npowers='.'\n",
    )
    .unwrap();
    let call = |args: &[&str], config: &str, code| {
        let out = Command::new(env!("CARGO_BIN_EXE_orchestrator-tool"))
            .current_dir(root.path())
            .args(args)
            .args(["--json", "--config", config])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let list = call(&["tools", "list"], "tools.toml", 0);
    let tools = list["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 6);
    let meter = tools.iter().find(|t| t["tool"] == "meters").unwrap();
    assert_eq!(meter["source"], "configured");
    assert_eq!(meter["executable_status"], "missing");
    assert!(Path::new(meter["path"].as_str().unwrap()).ends_with("missing"));
    let doctor = call(&["doctor"], "tools.toml", 0);
    assert_eq!(
        doctor["summary"],
        json!({"available":0,"missing":1,"not-file":1,"not-configured":4})
    );
    let inspect = call(&["tools", "inspect", "meters"], "tools.toml", 0);
    assert_eq!(inspect["path"], meter["path"]);
    assert_eq!(inspect["manifest_status"], "not-probed");
    assert_eq!(inspect.get("compatible"), Some(&Value::Null));
    let failed = call(&["doctor"], "absent.toml", 1);
    assert_eq!(failed["error_stage"], "context");
    assert_eq!(failed.get("summary"), Some(&Value::Null));
    assert_eq!(failed.get("tools"), Some(&Value::Null));
    assert_eq!(
        call(&["tools", "inspect", "Bad_ID"], "absent.toml", 1)["error_stage"],
        "tool"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn diagnostic_stdout_distinguishes_io_errors_from_discarded_output() {
    use std::process::Stdio;

    let exe = env!("CARGO_BIN_EXE_orchestrator-tool");
    let doctor = |stdout: Stdio| {
        Command::new(exe)
            .args(["doctor", "--json"])
            .stdout(stdout)
            .output()
            .unwrap()
    };
    let read_only = fs::File::open("/dev/null").unwrap();
    let full = fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();
    for target in [read_only, full] {
        assert_eq!(doctor(target.into()).status.code(), Some(1));
    }

    // Rust can fill a descriptor closed before exec with a writable /dev/null.
    let closed = Command::new("/bin/sh")
        .args(["-c", r#"exec "$0" doctor --json 1>&-"#, exe])
        .output()
        .unwrap();
    for discarded in [doctor(Stdio::null()), closed] {
        assert_eq!(discarded.status.code(), Some(0), "{discarded:?}");
        assert!(discarded.stdout.is_empty());
    }
}
