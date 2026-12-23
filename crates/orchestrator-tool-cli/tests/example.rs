use std::{fs, path::Path};

use orchestrator_tool::{
    adapters::serial::send_file_path_errors,
    example::{self, Example, Mode},
    template::Template,
};
use serde_json::{Value, json};

#[path = "../../../tests/support/paths.rs"]
mod test_paths;

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn write(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
}

fn component(id: &str, kind: &str, props: Value) -> Value {
    json!({"id":id,"content":{"type":kind,"props":props}})
}

fn template() -> Value {
    json!({
        "name":"Example Template",
        "tool_instances":[{"id":"serial","tool":"serial","setup":{"transport":"serial","baud":115200}}],
        "workflow":{
            "interaction":{"enabled":false,"max_active_command_status":4096,
                "buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},
            "steps":[{"type":"wait","id":"wait","duration_ms":1},
                {"type":"output","id":"voltage","name":"Voltage","page":"Results",
                 "value":{"source":"literal","value":3.3}}]
        }
    })
}

fn chart() -> Value {
    let axis = json!({"title":"","min":null,"max":null,"interval":null,
        "show_labels":true,"show_ticks":true,"show_major_grid":false});
    json!({
        "id":"chart-1","page":"Results","title":"Expected Voltage","outputs":["Voltage"],
        "type":"line","scatter_x_output":null,
        "scatter":{"display":"markers","marker_size":4.0,"line_width":2.0},
        "line":{"series":{}},"marker_styles":{},"series_colors":{},
        "show_legend":true,"legend_position":"top","image_background":"light",
        "show_all_raw_data":false,"zoom":{"enabled":false,"show_slider":true},
        "x_axis":axis,"y_axis":axis,
        "combo":{"series":{},"right_axis":axis},
        "histogram":{"mode":"auto","value":null,"show_normal_curve":false,"mean":null,"std_dev":null},
        "box_plot":{"show_outliers":true}
    })
}

fn graphic(id: &str, shape: &str, props: Value) -> Value {
    json!({"id":id,"transform":[1.0,0.25,0.1,1.0,20.0,30.0],
        "visible":true,"locked":false,"opacity":0.8,
        "shape":{"type":shape,"props":props}})
}

fn complete_source(parent: &Path) -> std::path::PathBuf {
    let root = parent.join("source");
    let template_path = parent.join("original.json");
    let mut wire = template();
    wire["output_views"] = json!({"charts":[chart()]});
    write(&template_path, &wire);
    example::init_from_template(
        &root,
        "example-1",
        "Example 一",
        Some(&template_path),
        false,
    )
    .unwrap();
    fs::create_dir(root.join("assets")).unwrap();
    // A one-pixel PNG, kept as original bytes, not a rendered canvas.
    fs::write(
        root.join("assets/pixel.png"),
        [
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 96, 96, 96,
            96, 0, 0, 0, 5, 0, 1, 165, 246, 69, 64, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
        ],
    )
    .unwrap();
    fs::write(root.join("assets/alpha.bin"), [0, 1, 254, 255, 10]).unwrap();
    fs::write(root.join("assets/bravo.bin"), [6, 7]).unwrap();
    let mut manifest = read(&root.join("manifest.json"));
    manifest["cover"] = json!("assets/pixel.png");
    write(&root.join("manifest.json"), &manifest);

    let mut document = read(&root.join("document.json"));
    let identity = |target: &str| {
        document["identities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["target"] == target)
            .unwrap()["id"]
            .clone()
    };
    let step = identity("wait");
    let tool = identity("serial");
    let rich = json!({"blocks":[
        {"type":"paragraph","props":{"alignment":"left","spans":[
            {"text":"繁體中文","style":{"bold":true,"italic":true,"underline":true,
                "strike":true,"font_size":18.0,"color":"#123456","highlight":"#ffff00",
                "script":"superscript","link":"https://example.com"}}
        ]}},
        {"type":"bullet-list","props":{"items":[{"alignment":"left","spans":[{"text":"one"}]}]}},
        {"type":"ordered-list","props":{"items":[{"alignment":"right","spans":[{"text":"two"}]}]}}
    ]});
    let paint = json!({"fill":"#123456","stroke":{"color":"#123456","width":1}});
    let stroke = json!({"color":"#123456","width":2});
    let start = json!({"x":0,"y":0});
    let end = json!({"x":10,"y":20});
    let objects = vec![
        graphic(
            "text",
            "text",
            json!({"text":"A","width":30,"font_size":12,
            "color":"#123456","alignment":"center","bold":true,"italic":false}),
        ),
        graphic(
            "rect",
            "rectangle",
            json!({"width":30,"height":20,"radius":2,"paint":paint}),
        ),
        graphic(
            "ellipse",
            "ellipse",
            json!({"width":30,"height":20,"paint":paint}),
        ),
        graphic(
            "line",
            "line",
            json!({"start":start,"end":end,"stroke":stroke}),
        ),
        graphic(
            "arrow",
            "arrow",
            json!({"start":start,"end":end,"stroke":stroke,"head_size":4}),
        ),
        graphic(
            "image",
            "image",
            json!({"asset":"assets/pixel.png","width":10,"height":10}),
        ),
        graphic(
            "free",
            "freehand",
            json!({"points":[start,end],"stroke":stroke}),
        ),
        graphic(
            "group",
            "group",
            json!({"children":[graphic("inside","line",
            json!({"start":start,"end":end,"stroke":stroke}))]}),
        ),
    ];
    document["components"] = json!([
        component(
            "heading",
            "heading",
            json!({"level":2,"text":"Introduction","alignment":"center"})
        ),
        component("rich", "rich-text", rich.clone()),
        component(
            "image",
            "image",
            json!({"asset":"assets/pixel.png","preserve_aspect":true,"alignment":"center"})
        ),
        component(
            "table",
            "table",
            json!({"headers":["A","B"],"rows":[["1","2"]]})
        ),
        component(
            "callout",
            "callout",
            json!({"tone":"warning","title":"Safety","text":rich})
        ),
        component(
            "code",
            "code-block",
            json!({"language":"python","text":"print('text only')"})
        ),
        component(
            "attachment",
            "file-attachment",
            json!({"file":"assets/alpha.bin"})
        ),
        component(
            "column",
            "column",
            json!({"gap":8,"children":[
                component("row", "row", json!({"gap":4,"widths":[0.001,0.002],"children":[
                    component("divider", "divider", json!({"thickness":1,"color":"#000000"})),
                    component("spacer", "spacer", json!({"size":12}))
                ]})),
                component("grid", "grid", json!({"gap":4,"columns":2,"children":[
                    component("panel", "panel", json!({"title":"Panel","children":[]}))
                ]}))
            ]})
        ),
        component(
            "step-reference",
            "step-reference",
            json!({"identity":step,"fields":["position","type"],"note":"Wait"})
        ),
        component(
            "overview",
            "workflow-overview",
            json!({"roots":[],"note":"Workflow"})
        ),
        component(
            "tool-reference",
            "tool-reference",
            json!({"identity":tool,"fields":["setup"],"note":"Serial"})
        ),
        component(
            "chart-reference",
            "chart-reference",
            json!({"chart_id":"chart-1","fields":["settings"],"note":"Expected","expected_text":"3.3 V"})
        ),
        component(
            "canvas",
            "graphic-canvas",
            json!({"mode":"annotation","width":400,"height":300,
            "background":{"asset":"assets/pixel.png","fit":"contain","locked":true},"objects":objects})
        )
    ]);
    write(&root.join("document.json"), &document);
    root
}

#[test]
fn all_component_types_round_trip_with_original_resource_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let source = complete_source(dir.path());
    let example = Example::open(&source, Mode::Strict).unwrap();
    assert!(example.report.valid(), "{:?}", example.report);
    assert_eq!(example.report.diagnostics.len(), 1); // unused bravo.bin
    let archive = dir.path().join("test.example");
    example.pack(&archive, false).unwrap();
    assert!(example.pack(&archive, false).is_err());
    // Explicit replacement must publish a different valid package, not
    // merely return success while keeping the previous bytes.
    let before = fs::read(&archive).unwrap();
    let replacement = source.join("assets/bravo.bin");
    fs::write(&replacement, [7, 8, 9]).unwrap();
    let updated = Example::open(&source, Mode::Strict).unwrap();
    updated.pack(&archive, true).unwrap();
    assert_ne!(fs::read(&archive).unwrap(), before);
    let loaded = Example::open(&archive, Mode::Strict).unwrap();
    assert!(loaded.report.valid());
    assert_eq!(loaded.document, example.document);
    assert_eq!(loaded.manifest, example.manifest);
    let unpacked = dir.path().join("unpacked");
    loaded.unpack(&unpacked).unwrap();
    assert!(loaded.unpack(&unpacked).is_err());
    for name in [
        "manifest.json",
        "template.json",
        "document.json",
        "assets/pixel.png",
        "assets/alpha.bin",
        "assets/bravo.bin",
    ] {
        assert_eq!(
            fs::read(source.join(name)).unwrap(),
            fs::read(unpacked.join(name)).unwrap()
        );
    }
    assert!(example::validate(&unpacked, Mode::Strict).valid());
}

fn image_bytes(hex: &str) -> Vec<u8> {
    let (pairs, remainder) = hex.as_bytes().as_chunks::<2>();
    assert!(remainder.is_empty());
    pairs
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn compatible_image_headers_and_legacy_chart_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let root = complete_source(dir.path());
    // Real 3x2 images, including both BMP header variants and progressive JPEG.
    let bmp = image_bytes(concat!(
        "424d4e000000000000003600000028000000030000000200000001001800000000001800",
        "0000c40e0000c40e000000000000000000004646465a5a5a6e6e6e0000000a0a0a1e1e1e",
        "323232000000",
    ));
    let top = image_bytes(concat!(
        "424d4e00000000000000360000002800000003000000feffffff01001800000000001800",
        "0000c40e0000c40e000000000000000000000a0a0a1e1e1e3232320000004646465a5a5a",
        "6e6e6e000000",
    ));
    let core = image_bytes(concat!(
        "424d32000000000000001a0000000c00000003000200010018004646465a5a5a6e6e6e00",
        "00000a0a0a1e1e1e323232000000",
    ));
    let jpeg = image_bytes(concat!(
        "ffd8ffe000104a46494600010100000100010000ffdb0043000806060706050807070709",
        "09080a0c140d0c0b0b0c1912130f141d1a1f1e1d1a1c1c20242e2720222c231c1c283729",
        "2c30313434341f27393d38323c2e333432ffc0000b080002000301011100ffc400140001",
        "00000000000000000000000000000006ffc4001b10000201050000000000000000000000",
        "000304000114243253ffda0008010100003f003c922a590b141af3a4ffd9",
    ));
    let progressive = image_bytes(concat!(
        "ffd8ffe000104a46494600010100000100010000ffdb00430008060607060508",
        "0707070909080a0c140d0c0b0b0c1912130f141d1a1f1e1d1a1c1c20242e2720",
        "222c231c1c2837292c30313434341f27393d38323c2e333432ffc2000b080002",
        "000301011100ffc40014000100000000000000000000000000000005ffda0008",
        "0101000000013bffc4001510010100000000000000000000000000000212ffda",
        "000801010001050200c7ffc40017100100030000000000000000000000000001",
        "002291ffda0008010100063f022a64ffc4001510010100000000000000000000",
        "000000000061ffda0008010100013f218ccfffda0008010100000010ff00ffc4",
        "0015100101000000000000000000000000000000b1ffda0008010100013f1097",
        "47ffd9",
    ));
    let gif = image_bytes(concat!(
        "474946383761030002008200000a0a0a1e1e1e3232324646465a5a5a6e6e6e0000000000",
        "002c0000000003000200000809000104103080408180003b",
    ));
    let webp = image_bytes(concat!(
        "5249464630000000574542505650384c240000002f024000002f2024483ad9ff673d7105",
        "8a2b50cc7f621b6ada3660439d7f3935a2ff31bd",
    ));
    let mut filled = jpeg.clone();
    filled.insert(2, 0xff);
    let images = [
        ("assets/bottom.bmp", bmp.clone()),
        ("assets/top.bmp", top),
        ("assets/core.bmp", core),
        ("assets/plain.jpg", jpeg.clone()),
        ("assets/filled.jpg", filled),
        ("assets/progressive.jpg", progressive),
        ("assets/sample.gif", gif),
        ("assets/sample.webp", webp),
    ];
    for (name, bytes) in &images {
        fs::write(root.join(name), bytes).unwrap();
    }

    let template_path = root.join("template.json");
    let mut wire = read(&template_path);
    let chart = chart();
    let legacy = json!([
        chart["page"],
        chart["source"],
        chart["title"],
        chart["outputs"],
        chart["type"],
        chart["scatter_x_output"],
        chart["scatter"],
        chart["line"],
        chart["marker_styles"],
        chart["series_colors"],
        chart["show_legend"],
        chart["legend_position"],
        chart["image_background"],
        chart["show_all_raw_data"],
        chart["zoom"],
        chart["x_axis"],
        chart["y_axis"],
        chart["combo"],
        chart["histogram"],
        chart["box_plot"],
    ]);
    wire["output_views"]["charts"] = json!([legacy, chart]);
    write(&template_path, &wire);

    let manifest_path = root.join("manifest.json");
    let mut manifest = read(&manifest_path);
    manifest["cover"] = json!("assets/top.bmp");
    write(&manifest_path, &manifest);
    let document_path = root.join("document.json");
    let mut document = read(&document_path);
    document["components"][2]["content"]["props"]["asset"] = json!("assets/core.bmp");
    document["components"][11]["content"]["props"]["expected_image"] = json!("assets/filled.jpg");
    let canvas = &mut document["components"][12]["content"]["props"];
    canvas["background"]["asset"] = json!("assets/progressive.jpg");
    canvas["objects"][5]["shape"]["props"]["asset"] = json!("assets/bottom.bmp");
    let components = document["components"].as_array_mut().unwrap();
    for (id, asset) in [
        ("jpeg", "assets/plain.jpg"),
        ("gif", "assets/sample.gif"),
        ("webp", "assets/sample.webp"),
    ] {
        components.push(component(
            id,
            "image",
            json!({"asset":asset,"preserve_aspect":true,"alignment":"center"}),
        ));
    }
    write(&document_path, &document);
    for mode in [Mode::Normal, Mode::Strict] {
        let report = example::validate(&root, mode);
        assert!(report.valid(), "{report:?}");
    }

    // The shared validator is exercised through the real engineering CLI,
    // without duplicating every format case at the process boundary.
    let cli = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_orchestrator-tool"))
            .args(args)
            .output()
            .unwrap()
    };
    let archive = dir.path().join("compatible.example");
    let unpacked = dir.path().join("unpacked");
    let exported = dir.path().join("exported.json");
    let imported = dir.path().join("imported");
    let source = root.to_str().unwrap();
    let archive_arg = archive.to_str().unwrap();
    for args in [
        vec![
            "example",
            "init",
            imported.to_str().unwrap(),
            "--id",
            "legacy",
            "--title",
            "Legacy",
            "--template",
            template_path.to_str().unwrap(),
        ],
        vec!["example", "validate", source, "--strict", "--json"],
        vec!["example", "pack", source, archive_arg, "--strict"],
        vec!["example", "inspect", archive_arg],
        vec!["example", "unpack", archive_arg, unpacked.to_str().unwrap()],
        vec![
            "example",
            "extract-template",
            archive_arg,
            exported.to_str().unwrap(),
        ],
    ] {
        let output = cli(&args);
        assert!(output.status.success(), "{args:?}: {output:?}");
    }
    assert!(example::validate(&unpacked, Mode::Strict).valid());
    assert_eq!(
        fs::read(unpacked.join("template.json")).unwrap(),
        fs::read(&template_path).unwrap()
    );
    for (name, bytes) in &images {
        assert_eq!(fs::read(unpacked.join(name)).unwrap(), *bytes);
    }
    let expected = Template::from_json_str(&wire.to_string()).unwrap();
    for path in [imported.join("template.json"), exported] {
        let text = fs::read_to_string(path).unwrap();
        assert_eq!(Template::from_json_str(&text).unwrap(), expected);
    }

    let sof = jpeg
        .windows(2)
        .position(|pair| pair == [0xff, 0xc0])
        .unwrap();
    let mut zero_bmp = bmp.clone();
    zero_bmp[18..22].copy_from_slice(&0_i32.to_le_bytes());
    let mut negative_bmp = bmp.clone();
    negative_bmp[18..22].copy_from_slice(&(-1_i32).to_le_bytes());
    let mut large_bmp = bmp.clone();
    large_bmp[22..26].copy_from_slice(&i32::MIN.to_le_bytes());
    let mut bad_length = jpeg.clone();
    bad_length[4..6].copy_from_slice(&1_u16.to_be_bytes());
    let mut large_jpeg = jpeg.clone();
    large_jpeg[sof + 5..sof + 7].copy_from_slice(&4000_u16.to_be_bytes());
    large_jpeg[sof + 7..sof + 9].copy_from_slice(&4001_u16.to_be_bytes());
    for (name, bytes) in [
        ("assets/bad.bmp", bmp[..25].to_vec()),
        ("assets/bad.bmp", zero_bmp),
        ("assets/bad.bmp", negative_bmp),
        ("assets/bad.bmp", large_bmp),
        ("assets/bad.jpg", jpeg[..sof + 6].to_vec()),
        ("assets/bad.jpg", bad_length),
        ("assets/bad.jpg", vec![0xff, 0xd8, 0xff, 0xd9]),
        ("assets/bad.jpg", large_jpeg),
        ("assets/bad.png", bmp),
    ] {
        fs::write(root.join(name), bytes).unwrap();
        manifest["cover"] = json!(name);
        write(&manifest_path, &manifest);
        for mode in [Mode::Normal, Mode::Strict] {
            let report = example::validate(&root, mode);
            assert!(!report.valid(), "{name}: {report:?}");
            assert_eq!(report.diagnostics[0].code, "invalid-data");
        }
    }

    let before = fs::read(&archive).unwrap();
    let output = cli(&["example", "pack", source, archive_arg, "--overwrite"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(fs::read(&archive).unwrap(), before);
    assert!(!cli(&["example", "inspect", source]).status.success());
    for (command, name) in [
        ("unpack", "invalid-directory"),
        ("extract-template", "invalid-template.json"),
    ] {
        let destination = dir.path().join(name);
        let output = cli(&["example", command, source, destination.to_str().unwrap()]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(!destination.exists());
    }

    // A malformed image used solely as an opaque attachment is not decoded.
    manifest["cover"] = json!("assets/top.bmp");
    write(&manifest_path, &manifest);
    document["components"][6]["content"]["props"]["file"] = json!("assets/bad.bmp");
    write(&document_path, &document);
    assert!(example::validate(&root, Mode::Strict).valid());

    // The byte limit still applies before the header probe.
    let oversized = fs::File::create(root.join("assets/oversized.bmp")).unwrap();
    oversized.set_len(20 * 1024 * 1024 + 1).unwrap();
    drop(oversized);
    manifest["cover"] = json!("assets/oversized.bmp");
    write(&manifest_path, &manifest);
    let report = example::validate(&root, Mode::Strict);
    assert!(!report.valid(), "{report:?}");
    assert_eq!(report.diagnostics[0].code, "invalid-data");
}

#[test]
fn invalid_documents_and_deleted_identity_are_not_silently_rebound() {
    let dir = tempfile::tempdir().unwrap();
    let root = complete_source(dir.path());
    let path = root.join("document.json");
    let original = read(&path);
    let manifest_path = root.join("manifest.json");
    let original_manifest = read(&manifest_path);
    let positional_manifest = json!([
        original_manifest["version"],
        original_manifest["id"],
        original_manifest["title"],
        original_manifest["description"],
        original_manifest["category"],
        original_manifest["tags"],
        original_manifest["difficulty"],
        original_manifest["language"],
        original_manifest["author"],
        original_manifest["created_at"],
        original_manifest["modified_at"],
        original_manifest["cover"],
        original_manifest["required_tools"]
    ]);
    write(&manifest_path, &positional_manifest);
    for mode in [Mode::Normal, Mode::Strict] {
        let report = example::validate(&root, mode);
        assert!(!report.valid(), "{report:?}");
        assert_eq!(report.diagnostics[0].code, "json");
        assert_eq!(report.diagnostics[0].location, "manifest.json");
    }
    write(&manifest_path, &original_manifest);

    let positional_document = json!([
        original["version"],
        original["identities"],
        original["components"]
    ]);
    let mut positional_props = original.clone();
    positional_props["components"][0]["content"]["props"] =
        json!([2, "Introduction", null, null, "center"]);
    let mut positional_tag = original.clone();
    positional_tag["components"][0]["content"] =
        json!(["heading", original["components"][0]["content"]["props"]]);
    let mut positional_common = original.clone();
    positional_common["components"][0]["common"] =
        json!([null, null, null, null, null, null, null, null, null]);
    let mut positional_point = original.clone();
    *positional_point
        .pointer_mut("/components/12/content/props/objects/3/shape/props/start")
        .unwrap() = json!([0, 0]);
    for (candidate, location) in [
        (positional_document, "document.json"),
        (positional_props, "document.json/components/0/content/props"),
        (positional_tag, "document.json/components/0/content"),
        (positional_common, "document.json/components/0/common"),
        (
            positional_point,
            "document.json/components/12/content/props/objects/3/shape/props/start",
        ),
    ] {
        write(&path, &candidate);
        for mode in [Mode::Normal, Mode::Strict] {
            let report = example::validate(&root, mode);
            assert!(!report.valid(), "{report:?}");
            let error = &report.diagnostics[0];
            assert_eq!(error.code, "json");
            assert!(
                error.location == location || error.location == "document.json",
                "{error:?}"
            );
        }
    }

    // Null optional fields are valid; duplicates must still fail before any
    // Value conversion could discard them.
    let mut nullable = original.clone();
    nullable["components"][0]["common"] = json!({"width":null});
    write(&path, &nullable);
    assert!(example::validate(&root, Mode::Strict).valid());
    let text = original.to_string();
    let duplicate = format!("{{\"version\":1,{}", text.strip_prefix('{').unwrap());
    fs::write(&path, duplicate).unwrap();
    for mode in [Mode::Normal, Mode::Strict] {
        let report = example::validate(&root, mode);
        assert!(!report.valid());
        assert_eq!(report.diagnostics[0].code, "json");
    }

    for case in [
        "unknown-component",
        "unknown-property",
        "wrong-type",
        "duplicate",
        "missing-asset",
        "wrong-case-asset",
        "wrong-case-attachment",
        "table-shape",
        "singular-transform",
        "duplicate-graphic",
        "contradictory-identity",
        "duplicate-target",
        "version",
    ] {
        let mut bad = original.clone();
        match case {
            "unknown-component" => bad["components"][0]["content"]["type"] = json!("script"),
            "unknown-property" => {
                bad["components"][0]["content"]["props"]["html"] = json!("<script>")
            }
            "wrong-type" => bad["components"][0]["content"]["props"]["level"] = json!("2"),
            "duplicate" => bad["components"][1]["id"] = json!("heading"),
            "missing-asset" => {
                bad["components"][2]["content"]["props"]["asset"] = json!("assets/missing.png")
            }
            "wrong-case-asset" => {
                bad["components"][2]["content"]["props"]["asset"] = json!("assets/PIXEL.png")
            }
            "wrong-case-attachment" => {
                bad["components"][6]["content"]["props"]["file"] = json!("assets/ALPHA.bin")
            }
            "table-shape" => bad["components"][3]["content"]["props"]["rows"] = json!([["one"]]),
            "singular-transform" => {
                bad["components"][12]["content"]["props"]["objects"][0]["transform"] =
                    json!([1, 0, 0, 0, 0, 0])
            }
            "duplicate-graphic" => {
                bad["components"][12]["content"]["props"]["objects"][1]["id"] = json!("text")
            }
            "contradictory-identity" => {
                let target = bad["identities"][0]["target"].clone();
                bad["identities"][0]["deleted_target"] = target;
            }
            "duplicate-target" => {
                let mut duplicate = bad["identities"][0].clone();
                duplicate["id"] = json!("duplicate-identity");
                bad["identities"].as_array_mut().unwrap().push(duplicate);
            }
            "version" => bad["version"] = json!(2),
            _ => unreachable!(),
        }
        write(&path, &bad);
        assert!(!example::validate(&root, Mode::Normal).valid(), "{case}");
        assert!(!example::validate(&root, Mode::Strict).valid(), "{case}");
    }
    // Row widths are dimensionless ratios, not logical pixel dimensions.
    for (widths, valid) in [
        (json!([1, 2]), true),
        (json!([0.001, 0.002]), true),
        (json!([100000, 200000]), true),
        (json!([1, 0]), false),
        (json!([1, -2]), false),
        (json!([1]), false),
        (json!([1, 2, 3]), false),
    ] {
        let mut candidate = original.clone();
        let row = &mut candidate["components"][7]["content"]["props"]["children"][0];
        row["content"]["props"]["widths"] = widths;
        write(&path, &candidate);
        for mode in [Mode::Normal, Mode::Strict] {
            let report = example::validate(&root, mode);
            assert_eq!(report.valid(), valid, "{mode:?}: {report:?}");
            if !valid {
                assert_eq!(report.diagnostics[0].code, "invalid-data");
            }
        }
    }

    // Manifest references and nested directory names obey the same rule.
    let manifest_path = root.join("manifest.json");
    let manifest = read(&manifest_path);
    let nested = root.join("assets/Nested");
    fs::create_dir(&nested).unwrap();
    fs::copy(root.join("assets/pixel.png"), nested.join("pixel.png")).unwrap();
    write(&path, &original);
    for (key, valid) in [
        ("assets/Nested/pixel.png", true),
        ("assets/nested/pixel.png", false),
        ("assets/Nested/PIXEL.png", false),
    ] {
        let mut candidate = manifest.clone();
        candidate["cover"] = json!(key);
        write(&manifest_path, &candidate);
        for mode in [Mode::Normal, Mode::Strict] {
            let report = example::validate(&root, mode);
            assert_eq!(report.valid(), valid, "{key}: {report:?}");
            if !valid {
                assert_eq!(report.diagnostics[0].code, "resource");
            }
        }
    }
    let destination = dir.path().join("bad-key.example");
    let opened = Example::open(&root, Mode::Strict);
    let result = opened.and_then(|example| example.pack(&destination, false));
    assert!(result.is_err());
    assert!(!destination.exists());
    write(&manifest_path, &manifest);
    fs::remove_dir_all(nested).unwrap();

    // Preserve the explicit scheme/character policy and reject malformed URLs
    // even when their scheme is allowed. Callout shares this RichText validator.
    for (link, valid) in [
        ("javascript:alert(1)", false),
        ("https://[invalid", false),
        ("http://:", false),
        ("https://@", false),
        ("https://example.com:99999", false),
        ("https:///example.com", false),
        ("https://example.com/path", true),
        ("http://localhost:8080/path", true),
        ("https://[::1]:443/", true),
    ] {
        let mut document = original.clone();
        let link_path = "/components/1/content/props/blocks/0/props/spans/0/style/link";
        *document.pointer_mut(link_path).unwrap() = json!(link);
        write(&path, &document);
        for mode in [Mode::Normal, Mode::Strict] {
            let report = example::validate(&root, mode);
            assert_eq!(report.valid(), valid, "{link} ({mode:?})");
        }
    }
    // Every component variant must reject a property outside its contract,
    // including nested containers and leaf nodes.
    fn component_paths(nodes: &Value, prefix: &str, paths: &mut Vec<String>) {
        for (index, component) in nodes.as_array().unwrap().iter().enumerate() {
            let pointer = format!("{prefix}/{index}/content/props");
            paths.push(pointer.clone());
            if let Some(children) = component["content"]["props"].get("children") {
                component_paths(children, &format!("{pointer}/children"), paths);
            }
        }
    }
    let mut paths = Vec::new();
    component_paths(&original["components"], "/components", &mut paths);
    assert_eq!(paths.len(), 18);
    for pointer in paths {
        let mut bad = original.clone();
        bad.pointer_mut(&pointer).unwrap()["unsupported"] = json!(true);
        write(&path, &bad);
        assert!(!example::validate(&root, Mode::Normal).valid(), "{pointer}");
    }

    let mut too_large = original.clone();
    too_large["components"][0]["content"]["props"]["level"] = json!(4);
    write(&path, &too_large);
    assert!(!example::validate(&root, Mode::Normal).valid());
    let mut deep = component("leaf", "spacer", json!({"size": 1}));
    for index in 0..20 {
        deep = component(
            &format!("column-{index}"),
            "column",
            json!({"gap": 1, "children": [deep]}),
        );
    }
    let mut too_deep = original.clone();
    too_deep["components"] = json!([deep]);
    write(&path, &too_deep);
    assert!(!example::validate(&root, Mode::Normal).valid());

    let mut deleted = original;
    let identity = deleted["identities"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|identity| identity["target"] == "wait")
        .unwrap();
    identity.as_object_mut().unwrap().remove("target");
    identity["deleted_target"] = json!("wait");
    deleted["identities"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"step-new","kind":"step","target":"wait"}));
    write(&path, &deleted);
    let normal = example::validate(&root, Mode::Normal);
    assert!(normal.valid(), "{normal:?}");
    assert!(
        normal
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "unresolved-reference")
    );
    let strict = example::validate(&root, Mode::Strict);
    assert!(!strict.valid());
    assert!(
        strict
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "unresolved-reference")
    );
    deleted["identities"].as_array_mut().unwrap().pop();
    write(&path, &deleted);
    assert!(!example::validate(&root, Mode::Normal).valid());
}

#[test]
fn workflow_identity_transaction_preserves_rename_and_rejects_incomplete_mapping() {
    let dir = tempfile::tempdir().unwrap();
    let root = complete_source(dir.path());
    let loaded = Example::open(&root, Mode::Normal).unwrap();
    let editor = example::editing::Editor::new(loaded).unwrap();
    let mut wire: Value =
        serde_json::from_str(&editor.current().template().to_json_string().unwrap()).unwrap();
    let step = wire["workflow"]["steps"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|step| step["id"] == "wait")
        .unwrap();
    step["id"] = json!("renamed-wait");
    let mut identities = editor.current().document.identities.clone();
    let identity = identities
        .iter_mut()
        .find(|identity| identity.target.as_deref() == Some("wait"))
        .unwrap();
    let original_id = identity.id.clone();
    identity.target = Some("renamed-wait".into());
    let mut invalid = identities.clone();
    invalid.retain(|identity| identity.id != original_id);
    assert!(
        editor
            .revise_with_identities(&wire.to_string(), editor.draft().unwrap(), &[], &invalid)
            .is_err()
    );
    let revised = editor
        .revise_with_identities(&wire.to_string(), editor.draft().unwrap(), &[], &identities)
        .unwrap();
    assert_eq!(revised.current().document.identities, identities);
    assert!(
        !revised
            .current()
            .report
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "unresolved-reference")
    );
}

#[test]
fn serial_snapshot_lease_and_permanent_export_preserve_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let left = dir.path().join("原始 files");
    let right = dir.path().join("other");
    fs::create_dir(&left).unwrap();
    fs::create_dir(&right).unwrap();
    let left = left.join("command.bin");
    let right = right.join("command.bin");
    fs::write(&left, [0, 1, 254, 255, 10]).unwrap();
    fs::write(&right, [42, 43]).unwrap();

    let mut wire = template();
    wire["tool_instances"].as_array_mut().unwrap().push(
        json!({"id":"serial-bg","tool":"serial","setup":{"transport":"serial","baud":115200}}),
    );
    wire["backgrounds"] = json!([{"id":"bg","tool_instance_id":"serial-bg","limit_count":null}]);
    wire["workflow"]["interaction"]["enabled"] = json!(true);
    let fg = |id: &str, path: &Path| {
        json!({"type":"tool-action","id":id,"target":"serial",
        "action":"send-file","arguments":{"path":path}})
    };
    wire["workflow"]["steps"] = json!([
        {"type":"for","id":"loop","variable":"i","range":{"start":"1","stop":"1","step":"1"},
            "steps":[{"type":"if","id":"conditional",
                "left":{"source":"literal","value":1},"operator":"equal",
                "right":{"source":"literal","value":1},
                "then_steps":[fg("fg-1",&left)],
                "else_steps":[{"type":"while","id":"while-loop",
                    "left":{"source":"literal","value":1},"operator":"equal",
                    "right":{"source":"literal","value":1},"max_iterations":1,
                    "steps":[fg("fg-2",&right)]}]}]},
        {"type":"for","id":"bg-loop","variable":"j","range":{"start":"1","stop":"1","step":"1"},
            "steps":[{"type":"bg-interaction","id":"bg-file","background_id":"bg",
                "operation":{"kind":"command","command":"serial-send-file",
                    "wait_for_completion":true,"arguments":{"path":right}}}]}
    ]);
    let template_path = dir.path().join("input.json");
    write(&template_path, &wire);
    let root = dir.path().join("source");
    assert!(
        example::init_from_template(
            &root,
            "serial-example",
            "Serial",
            Some(&template_path),
            false
        )
        .is_err()
    );
    assert!(!root.exists());
    example::init_from_template(
        &root,
        "serial-example",
        "Serial",
        Some(&template_path),
        true,
    )
    .unwrap();
    fs::write(&left, [99]).unwrap();
    fs::remove_file(&right).unwrap();

    // A case mismatch, missing resource or empty file must not be accepted
    // in either mode. Exercise both supported Send File wire locations.
    let packaged_path = root.join("template.json");
    let packaged = read(&packaged_path);
    {
        use example::editing::Editor;
        let editor = Editor::new(Example::open(&root, Mode::Normal).unwrap()).unwrap();
        let resolved = editor.current().template().to_json_string().unwrap();
        let draft = editor.draft().unwrap();
        let key = packaged
            .pointer("/workflow/steps/0/steps/0/else_steps/0/steps/0/arguments/path")
            .unwrap()
            .as_str()
            .unwrap();
        let binding = draft.files[key].binding.unwrap();
        let references = editor.execution_references(&resolved).unwrap();
        assert_eq!(
            references[&binding],
            [
                "FG / template.json/step/fg-2",
                "BG / template.json/step/bg-file"
            ]
        );
        let mut revised: Value = serde_json::from_str(&resolved).unwrap();
        revised["workflow"]["steps"].as_array_mut().unwrap().pop();
        let refs = editor.execution_references(&revised.to_string()).unwrap();
        assert_eq!(refs[&binding], ["FG / template.json/step/fg-2"]);
    }
    for pointer in [
        "/workflow/steps/0/steps/0/then_steps/0/arguments/path",
        "/workflow/steps/1/steps/0/operation/arguments/path",
    ] {
        let key = packaged.pointer(pointer).unwrap().as_str().unwrap();
        let basename = key.strip_prefix("resources/").unwrap();
        let wrong_case = format!("resources/{}", basename.to_ascii_uppercase());
        for invalid in [wrong_case, "resources/missing.bin".to_owned()] {
            let mut bad = packaged.clone();
            *bad.pointer_mut(pointer).unwrap() = json!(invalid);
            write(&packaged_path, &bad);
            for mode in [Mode::Normal, Mode::Strict] {
                let report = example::validate(&root, mode);
                assert!(!report.valid(), "{pointer}: {report:?}");
            }
        }
        write(&packaged_path, &packaged);
        let resource = root.join(key);
        let bytes = fs::read(&resource).unwrap();
        fs::write(&resource, b"").unwrap();
        for mode in [Mode::Normal, Mode::Strict] {
            assert!(!example::validate(&root, mode).valid(), "{pointer}");
        }
        fs::write(&resource, bytes).unwrap();
    }

    // Exercise the same nested FG/BG paths through a positional Template
    // representation, without changing the original import/negative cases.
    let mut alternate = packaged.clone();
    for instance in alternate["tool_instances"].as_array_mut().unwrap() {
        *instance = json!([
            instance["id"],
            instance["display_name"],
            instance["tool"],
            instance["setup"]
        ]);
    }
    alternate["workflow"] = json!([
        alternate["workflow"]["interaction"],
        alternate["workflow"]["steps"]
    ]);
    write(&packaged_path, &alternate);

    let loaded = Example::open(&root, Mode::Strict).unwrap();
    assert!(loaded.report.valid(), "{:?}", loaded.report);
    assert!(send_file_path_errors(loaded.template()).is_empty());
    let lease = loaded.lease();
    let path = lease.path();
    let permanent = dir.path().join("輸出 with space");
    fs::create_dir(&permanent).unwrap();
    let exported = permanent.join("standalone.json");
    assert!(loaded.standalone_template(None).is_err());
    let installed = loaded.standalone_template(Some(&exported)).unwrap();
    assert_eq!(fs::read_to_string(&exported).unwrap().trim_end(), installed);
    let before = fs::read(&exported).unwrap();
    let entries = fs::read_dir(&permanent).unwrap().count();
    assert!(loaded.extract_template(&exported).is_err());
    assert_eq!(fs::read(&exported).unwrap(), before);
    assert_eq!(fs::read_dir(&permanent).unwrap().count(), entries);
    let archive = dir.path().join("serial.example");
    loaded.pack(&archive, false).unwrap();
    drop(loaded);
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_orchestrator-tool"))
        .args(["example", "validate"])
        .arg(&archive)
        .arg("--strict")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let another = Example::open(&archive, Mode::Strict).unwrap();
    assert!(another.report.valid());
    assert!(
        path.exists(),
        "another open must not clean a leased workspace"
    );
    drop(lease);
    assert!(!path.exists(), "last lease must release workspace");
    drop(another);
    fs::remove_dir_all(root).unwrap();
    fs::remove_file(archive).unwrap();
    let standalone = Template::load_from_file(&exported).unwrap();
    assert!(send_file_path_errors(&standalone).is_empty());
    let json = standalone.to_json_string().unwrap();
    let wire: Value = serde_json::from_str(&json).unwrap();
    let steps = &wire["workflow"]["steps"];
    let fg_left = &steps[0]["steps"][0]["then_steps"][0]["arguments"]["path"];
    let fg_right = &steps[0]["steps"][0]["else_steps"][0]["steps"][0]["arguments"]["path"];
    let bg_right = &steps[1]["steps"][0]["operation"]["arguments"]["path"];
    assert_eq!(
        fs::read(fg_left.as_str().unwrap()).unwrap(),
        [0, 1, 254, 255, 10]
    );
    assert_eq!(fs::read(fg_right.as_str().unwrap()).unwrap(), [42, 43]);
    assert_eq!(fs::read(bg_right.as_str().unwrap()).unwrap(), [42, 43]);
    assert_ne!(fg_left, fg_right);
    assert_eq!(fg_right, bg_right);
}

#[test]
fn example_uses_parsed_template_for_dependencies_and_identities() {
    fn positional(value: &Value, fields: &[&str]) -> Value {
        Value::Array(fields.iter().map(|field| value[*field].clone()).collect())
    }

    fn alternate_wire(mut wire: Value) -> Value {
        wire["tool_instances"][0] = positional(
            &wire["tool_instances"][0],
            &["id", "display_name", "tool", "setup"],
        );
        wire["workflow"] = positional(&wire["workflow"], &["interaction", "steps"]);
        wire["output_views"]["charts"][0] = positional(
            &wire["output_views"]["charts"][0],
            &[
                "page",
                "source",
                "title",
                "outputs",
                "type",
                "scatter_x_output",
                "scatter",
                "line",
                "marker_styles",
                "series_colors",
                "show_legend",
                "legend_position",
                "image_background",
                "show_all_raw_data",
                "zoom",
                "x_axis",
                "y_axis",
                "combo",
                "histogram",
                "box_plot",
                "id",
            ],
        );
        wire["output_views"] = positional(&wire["output_views"], &["charts"]);
        wire
    }

    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("command.bin");
    let payload = [0, 1, 254, 255, 10];
    fs::write(&original, payload).unwrap();
    let mut wire = template();
    wire["workflow"]["steps"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "type":"tool-action","id":"send","target":"serial","action":"send-file",
            "arguments":{"path":original}
        }));
    wire["output_views"] = json!({"charts":[chart()]});

    // The ordinary parser accepts positional named structs. Test a single
    // alternate Tool representation before combining the affected shapes.
    let expected = Template::from_json_str(&wire.to_string()).unwrap();
    let mut tool_only = wire.clone();
    tool_only["tool_instances"][0] = positional(
        &wire["tool_instances"][0],
        &["id", "display_name", "tool", "setup"],
    );
    let alternate = alternate_wire(wire);
    let input = dir.path().join("input.json");
    let source = dir.path().join("source");
    for candidate in [&tool_only, &alternate] {
        let text = candidate.to_string();
        assert_eq!(Template::from_json_str(&text).unwrap(), expected);
        assert_eq!(
            example::template_resource_sources(&text).unwrap(),
            vec![original.to_str().unwrap().to_owned()]
        );
        write(&input, candidate);
        let error =
            example::init_from_template(&source, "demo", "Demo", Some(&input), false).unwrap_err();
        assert_eq!(error.code, "import-confirmation-required");
        assert!(error.message.contains(original.to_str().unwrap()));
        assert!(!source.exists());
    }
    example::init_from_template(&source, "demo", "Demo", Some(&input), true).unwrap();

    let manifest = read(&source.join("manifest.json"));
    assert_eq!(manifest["required_tools"], json!(["serial"]));
    let document_path = source.join("document.json");
    let mut document = read(&document_path);
    let tool_identity = document["identities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|identity| identity["kind"] == "tool" && identity["target"] == "serial")
        .unwrap()["id"]
        .clone();
    document["components"] = json!([
        component(
            "tool-ref",
            "tool-reference",
            json!({"identity":tool_identity,"fields":["setup"],"note":""}),
        ),
        component(
            "chart-ref",
            "chart-reference",
            json!({"chart_id":"chart-1","fields":["settings"],"note":""}),
        ),
    ]);
    write(&document_path, &document);
    let template_path = source.join("template.json");
    let packaged = read(&template_path);
    let key = packaged["workflow"]["steps"][2]["arguments"]["path"]
        .as_str()
        .unwrap();
    assert!(key.starts_with("resources/"));
    assert_eq!(fs::read(source.join(key)).unwrap(), payload);

    // The same alternate representation in a package must not authorize
    // access to an external absolute path, even if that file still exists.
    let mut external = packaged.clone();
    external["workflow"]["steps"][2]["arguments"]["path"] = json!(original);
    write(&template_path, &alternate_wire(external));
    for mode in [Mode::Normal, Mode::Strict] {
        let report = example::validate(&source, mode);
        assert!(!report.valid(), "{report:?}");
        assert_eq!(report.diagnostics[0].code, "resource");
    }

    // Valid package bytes must survive pack/unpack without being rewritten.
    write(&template_path, &alternate_wire(packaged));
    let before = fs::read(&template_path).unwrap();
    fs::remove_file(&original).unwrap();
    let loaded = Example::open(&source, Mode::Strict).unwrap();
    assert!(loaded.report.valid(), "{:?}", loaded.report);
    assert!(send_file_path_errors(loaded.template()).is_empty());
    let archive = dir.path().join("portable.example");
    loaded.pack(&archive, false).unwrap();
    drop(loaded);
    let loaded = Example::open(&archive, Mode::Strict).unwrap();
    assert!(loaded.report.valid(), "{:?}", loaded.report);
    let unpacked = dir.path().join("unpacked");
    loaded.unpack(&unpacked).unwrap();
    assert_eq!(fs::read(unpacked.join("template.json")).unwrap(), before);
    assert!(example::validate(&unpacked, Mode::Strict).valid());

    let exported = dir.path().join("standalone.json");
    loaded.extract_template(&exported).unwrap();
    drop(loaded);
    fs::remove_dir_all(source).unwrap();
    fs::remove_dir_all(unpacked).unwrap();
    fs::remove_file(archive).unwrap();
    let standalone = Template::load_from_file(&exported).unwrap();
    assert!(send_file_path_errors(&standalone).is_empty());
    let wire = read(&exported);
    assert_eq!(wire["output_views"]["charts"][0]["id"], "chart-1");
    let path = Path::new(
        wire["workflow"]["steps"][2]["arguments"]["path"]
            .as_str()
            .unwrap(),
    );
    assert!(
        fs::canonicalize(path)
            .unwrap()
            .starts_with(fs::canonicalize(dir.path()).unwrap())
    );
    assert_ne!(path, original.as_path());
    assert_eq!(fs::read(path).unwrap(), payload);
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn unsafe_output_parent_rejects_publication_without_touching_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = complete_source(dir.path());
    let example = Example::open(&root, Mode::Strict).unwrap();
    let real_output = dir.path().join("output");
    fs::create_dir(&real_output).unwrap();
    let original = real_output.join("existing.example");
    example.pack(&original, false).unwrap();
    let before = fs::read(&original).unwrap();

    #[cfg(target_os = "linux")]
    let output = {
        use std::os::unix::fs::PermissionsExt;

        fs::set_permissions(&real_output, fs::Permissions::from_mode(0o777)).unwrap();
        real_output.clone()
    };
    #[cfg(windows)]
    let output = {
        let junction = dir.path().join("junction");
        let result = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&real_output)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        junction
    };
    // All publication entry points share the same checked parent boundary.
    assert!(
        example
            .pack(&output.join("existing.example"), true)
            .is_err()
    );
    assert!(example.unpack(&output.join("unpacked")).is_err());
    assert!(
        example
            .extract_template(&output.join("standalone.json"))
            .is_err()
    );
    assert!(example::init(&output.join("new-source"), "demo", "Demo").is_err());
    assert_eq!(fs::read(&original).unwrap(), before);
    assert_eq!(fs::read_dir(&real_output).unwrap().count(), 1);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;

        fs::set_permissions(&real_output, fs::Permissions::from_mode(0o700)).unwrap();
    }
    #[cfg(windows)]
    fs::remove_dir(output).unwrap();
}

#[test]
fn zip_rejects_duplicate_names_traversal_header_mismatch_and_truncation() {
    let dir = tempfile::tempdir().unwrap();
    let source = complete_source(dir.path());
    let valid = dir.path().join("valid.example");
    Example::open(&source, Mode::Normal)
        .unwrap()
        .pack(&valid, false)
        .unwrap();
    assert!(example::validate(&valid, Mode::Strict).valid());
    let original = fs::read(&valid).unwrap();
    let name = b"assets/bravo.bin";
    let offsets: Vec<_> = original
        .windows(name.len())
        .enumerate()
        .filter_map(|(index, bytes)| (bytes == name).then_some(index))
        .collect();
    assert_eq!(offsets.len(), 2);
    for (replacement, both) in [
        (b"assets/alpha.bin", true),
        (b"assets/ALPHA.bin", true),
        (b"assets/../xx.bin", true),
        (b"assets/CON.x.bin", true),
        (b"assets/alpha.bin", false),
    ] {
        let mut bytes = original.clone();
        for index in offsets.iter().take(if both { 2 } else { 1 }) {
            bytes[*index..*index + name.len()].copy_from_slice(replacement);
        }
        let invalid = dir.path().join("invalid.example");
        fs::write(&invalid, bytes).unwrap();
        assert!(!example::validate(&invalid, Mode::Normal).valid());
    }
    // Alter both advertised CRCs while leaving the compressed bytes intact.
    let mut bytes = original.clone();
    let local = offsets[0] - 30;
    let central = offsets[1] - 46;
    assert_eq!(&bytes[local..local + 4], b"PK\x03\x04");
    assert_eq!(&bytes[central..central + 4], b"PK\x01\x02");
    bytes[local + 14] ^= 1;
    bytes[central + 16] ^= 1;
    let invalid = dir.path().join("bad-crc.example");
    fs::write(&invalid, bytes).unwrap();
    assert!(!example::validate(&invalid, Mode::Normal).valid());

    let mut bytes = original.clone();
    bytes[local + 22..local + 26].copy_from_slice(&u32::MAX.to_le_bytes());
    bytes[central + 24..central + 28].copy_from_slice(&u32::MAX.to_le_bytes());
    let invalid = dir.path().join("oversized.example");
    fs::write(&invalid, bytes).unwrap();
    assert!(!example::validate(&invalid, Mode::Normal).valid());

    let mut bytes = original.clone();
    bytes[local + 6] |= 1;
    bytes[central + 8] |= 1;
    let invalid = dir.path().join("encrypted.example");
    fs::write(&invalid, bytes).unwrap();
    assert!(!example::validate(&invalid, Mode::Normal).valid());

    // Unsupported methods/flags are rejected even if local and central
    // fields agree. Also reject a claimed expanded size that is too large
    // for the actual decoded data, despite being within the package limit.
    for (label, local_field, central_field, value) in
        [("method", 8, 10, 99u16), ("descriptor", 6, 8, 8u16)]
    {
        let mut bytes = original.clone();
        let local_range = local + local_field..local + local_field + 2;
        let central_range = central + central_field..central + central_field + 2;
        bytes[local_range].copy_from_slice(&value.to_le_bytes());
        bytes[central_range].copy_from_slice(&value.to_le_bytes());
        let invalid = dir.path().join(format!("{label}.example"));
        fs::write(&invalid, bytes).unwrap();
        assert!(!example::validate(&invalid, Mode::Normal).valid());
    }
    let mut bytes = original.clone();
    let size_bytes = bytes[central + 24..central + 28].try_into().unwrap();
    let size = u32::from_le_bytes(size_bytes) + 1;
    bytes[local + 22..local + 26].copy_from_slice(&size.to_le_bytes());
    bytes[central + 24..central + 28].copy_from_slice(&size.to_le_bytes());
    let invalid = dir.path().join("wrong-expanded-size.example");
    fs::write(&invalid, bytes).unwrap();
    assert!(!example::validate(&invalid, Mode::Normal).valid());

    let mut bytes = original.clone();
    let eocd = bytes.len() - 22;
    assert_eq!(&bytes[eocd..eocd + 4], b"PK\x05\x06");
    bytes[eocd + 8..eocd + 12].fill(0xff);
    let invalid = dir.path().join("zip64-count.example");
    fs::write(&invalid, bytes).unwrap();
    assert!(!example::validate(&invalid, Mode::Normal).valid());

    // Reject raw special-file types even when the creator system is forged.
    // A directory flag without a slash, volume label or reparse entry is invalid.
    for (creator, attributes) in [
        (3, 0o120777u32 << 16),
        (0, 0o120777u32 << 16),
        (10, 0o120777u32 << 16),
        (255, 0o120777u32 << 16),
        (3, 0o140777u32 << 16),
        (0, 0o010644u32 << 16),
        (3, 0o040755u32 << 16),
        (0, 0x10),
        (0, 0x08),
        (3, (0o100644u32 << 16) | 0x08),
        (10, 0x400),
    ] {
        let mut bytes = original.clone();
        bytes[central + 5] = creator;
        bytes[central + 38..central + 42].copy_from_slice(&attributes.to_le_bytes());
        let invalid = dir.path().join("special-entry.example");
        fs::write(&invalid, bytes).unwrap();
        for mode in [Mode::Normal, Mode::Strict] {
            let report = example::validate(&invalid, mode);
            assert!(!report.valid(), "{creator}: {attributes:#x}");
            assert_eq!(report.diagnostics[0].code, "zip");
        }
    }

    let mut bytes = original.clone();
    bytes[central + 42..central + 46].fill(0);
    let invalid = dir.path().join("wrong-local-offset.example");
    fs::write(&invalid, bytes).unwrap();
    assert!(!example::validate(&invalid, Mode::Normal).valid());
    let output = dir.path().join("rejected-output");
    let opened = Example::open(&invalid, Mode::Normal);
    let result = opened.and_then(|example| example.unpack(&output));
    assert!(result.is_err());
    assert!(!output.exists());

    // The last local file ends immediately before the central directory.
    // Add bytes after its valid Deflate stream, then adjust both headers
    // and the directory offset so all metadata and the expanded CRC agree.
    let mut bytes = original.clone();
    let eocd = bytes.len() - 22;
    let directory = u32::from_le_bytes(bytes[eocd + 16..eocd + 20].try_into().unwrap());
    let directory = directory as usize;
    let central = directory
        + bytes[directory..eocd]
            .windows(4)
            .rposition(|signature| signature == b"PK\x01\x02")
            .unwrap();
    let local = u32::from_le_bytes(bytes[central + 42..central + 46].try_into().unwrap());
    let local = local as usize;
    let compressed = u32::from_le_bytes(bytes[local + 18..local + 22].try_into().unwrap());
    let name_len = u16::from_le_bytes(bytes[local + 26..local + 28].try_into().unwrap());
    let extra_len = u16::from_le_bytes(bytes[local + 28..local + 30].try_into().unwrap());
    let data_start = local + 30 + usize::from(name_len) + usize::from(extra_len);
    assert_eq!(data_start + compressed as usize, directory);
    assert_eq!(&bytes[local + 8..local + 10], &8u16.to_le_bytes());
    let suffix = b"EXTRA";
    let new_size = compressed + suffix.len() as u32;
    bytes[local + 18..local + 22].copy_from_slice(&new_size.to_le_bytes());
    bytes[central + 20..central + 24].copy_from_slice(&new_size.to_le_bytes());
    let new_directory = directory as u32 + suffix.len() as u32;
    bytes[eocd + 16..eocd + 20].copy_from_slice(&new_directory.to_le_bytes());
    drop(bytes.splice(directory..directory, suffix.iter().copied()));
    let invalid = dir.path().join("deflate-tail.example");
    fs::write(&invalid, bytes).unwrap();
    for mode in [Mode::Normal, Mode::Strict] {
        let report = example::validate(&invalid, mode);
        assert!(!report.valid());
        assert_eq!(report.diagnostics[0].code, "zip");
    }
    assert!(
        Example::open(&invalid, Mode::Normal)
            .and_then(|example| example.unpack(&output))
            .is_err()
    );
    assert!(!output.exists());
    assert!(
        Example::open(&invalid, Mode::Strict)
            .and_then(|example| example.pack(&valid, true))
            .is_err()
    );
    assert_eq!(fs::read(&valid).unwrap(), original);

    let invalid = dir.path().join("truncated.example");
    fs::write(&invalid, &original[..original.len() - 5]).unwrap();
    assert!(!example::validate(&invalid, Mode::Normal).valid());
}

#[cfg(windows)]
#[test]
fn locked_destination_is_not_replaced() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempfile::tempdir().unwrap();
    let root = complete_source(dir.path());
    let archive = dir.path().join("locked.example");
    let example = Example::open(&root, Mode::Normal).unwrap();
    example.pack(&archive, false).unwrap();
    let before = fs::read(&archive).unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&archive)
        .unwrap();
    assert!(example.pack(&archive, true).is_err());
    drop(lock);
    assert_eq!(fs::read(archive).unwrap(), before);
}

#[test]
fn legal_component_and_graphic_depths_round_trip_together() {
    let dir = tempfile::tempdir().unwrap();
    let source = complete_source(dir.path());
    let path = source.join("document.json");
    let mut document = read(&path);
    let mut object = graphic(
        "leaf",
        "rectangle",
        json!({"width":1,"height":1,"radius":0,"paint":{}}),
    );
    for index in 0..20 {
        object = graphic(
            &format!("group-{index}"),
            "group",
            json!({"children":[object]}),
        );
    }
    let canvas = |object: Value| {
        component(
            "canvas",
            "graphic-canvas",
            json!({"mode":"diagram","width":10,"height":10,"objects":[object]}),
        )
    };
    let nested = |mut node: Value| {
        for index in 0..19 {
            node = component(
                &format!("column-{index}"),
                "column",
                json!({"gap":1,"children":[node]}),
            );
        }
        node
    };
    document["components"] = json!([nested(canvas(object.clone()))]);
    write(&path, &document);
    let example = Example::open(&source, Mode::Strict).unwrap();
    assert!(example.report.valid(), "{:?}", example.report);
    let archive = dir.path().join("deep.example");
    example.pack(&archive, false).unwrap();
    let loaded = Example::open(&archive, Mode::Strict).unwrap();
    let unpacked = dir.path().join("unpacked");
    loaded.unpack(&unpacked).unwrap();
    assert_eq!(
        fs::read(&path).unwrap(),
        fs::read(unpacked.join("document.json")).unwrap()
    );
    assert!(example::validate(&unpacked, Mode::Strict).valid());

    // Component depth includes the leaf; graphic depth counts only groups.
    let extra = graphic("extra", "group", json!({"children":[object.clone()]}));
    for candidate in [
        nested(canvas(extra)),
        component(
            "extra-column",
            "column",
            json!({"gap":1,"children":[nested(canvas(object))]}),
        ),
        canvas(graphic("empty", "group", json!({"children":[]}))),
    ] {
        document["components"] = json!([candidate]);
        write(&path, &document);
        for mode in [Mode::Normal, Mode::Strict] {
            let report = example::validate(&source, mode);
            assert!(!report.valid(), "{mode:?}: {report:?}");
            assert_eq!(report.diagnostics[0].code, "invalid-data");
        }
    }

    // The parser's own bound remains in force even before model validation.
    let wire = format!("{}0{}", "[".repeat(193), "]".repeat(193));
    fs::write(&path, wire).unwrap();
    let report = example::validate(&source, Mode::Normal);
    assert!(!report.valid());
    assert_eq!(report.diagnostics[0].code, "limit");

    // Check the count boundaries with shallow trees so depth cannot cause
    // the rejection instead of the count limit.
    let mut components: Vec<_> = (0..5001)
        .map(|index| component(&format!("spacer-{index}"), "spacer", json!({"size":1})))
        .collect();
    let extra = components.pop().unwrap();
    document["components"] = json!(components);
    write(&path, &document);
    assert!(example::validate(&source, Mode::Strict).valid());
    document["components"].as_array_mut().unwrap().push(extra);
    write(&path, &document);
    assert!(!example::validate(&source, Mode::Normal).valid());

    // The group itself counts alongside its 999 leaf objects.
    let mut objects: Vec<_> = (0..1000)
        .map(|index| {
            graphic(
                &format!("rect-{index}"),
                "rectangle",
                json!({"width":1,"height":1,"radius":0,"paint":{}}),
            )
        })
        .collect();
    let extra = objects.pop().unwrap();
    document["components"] = json!([canvas(graphic(
        "count-group",
        "group",
        json!({"children":objects}),
    ))]);
    write(&path, &document);
    assert!(example::validate(&source, Mode::Strict).valid());
    document["components"][0]["content"]["props"]["objects"]
        .as_array_mut()
        .unwrap()
        .push(extra);
    write(&path, &document);
    assert!(!example::validate(&source, Mode::Normal).valid());
}

#[cfg(target_os = "linux")]
#[test]
fn special_sources_are_rejected_without_waiting_for_fifo_data() {
    use std::{
        process::{Command, Stdio},
        time::{Duration, Instant},
    };

    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("pipe");
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );

    let run = |args: &[&std::ffi::OsStr]| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_orchestrator-tool"))
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(!status.success());
                break;
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("special source blocked the CLI");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let os = std::ffi::OsStr::new;
    run(&[os("example"), os("validate"), fifo.as_os_str()]);
    let output = dir.path().join("source");
    run(&[
        os("example"),
        os("init"),
        output.as_os_str(),
        os("--id"),
        os("demo"),
        os("--title"),
        os("Demo"),
        os("--template"),
        fifo.as_os_str(),
    ]);
    assert!(!output.exists());
    let mut wire = template();
    wire["workflow"]["steps"] = json!([{
        "type":"tool-action","id":"send","target":"serial","action":"send-file",
        "arguments":{"path":fifo}
    }]);
    let template_path = dir.path().join("template.json");
    write(&template_path, &wire);
    run(&[
        os("example"),
        os("init"),
        output.as_os_str(),
        os("--id"),
        os("demo"),
        os("--title"),
        os("Demo"),
        os("--template"),
        template_path.as_os_str(),
        os("--import-resources"),
    ]);
    assert!(!output.exists());
}

#[test]
fn editor_applies_only_valid_snapshots_and_preserves_all_components() {
    use example::editing::Editor;
    let dir = tempfile::tempdir().unwrap();
    let source = complete_source(dir.path());
    let mut editor = Editor::new(Example::open(&source, Mode::Normal).unwrap()).unwrap();
    let original = editor.draft().unwrap();
    let template = editor.current().template().to_json_string().unwrap();
    let pixel = original.files["assets/pixel.png"].token;
    let preview = editor.preview(pixel, "assets/pixel.png").unwrap();
    assert!(preview.starts_with(b"\x89PNG"));
    let mut bad = original.clone();
    bad.files.remove("assets/pixel.png");
    assert!(editor.revise(&template, bad, &[]).is_err());
    let bytes = fs::read(source.join("assets/pixel.png")).unwrap();
    let mut corrupt = bytes.clone();
    *corrupt.last_mut().unwrap() ^= 1;
    for damaged in [&bytes[..33], &bytes[..bytes.len() - 4], &corrupt] {
        assert!(editor.import("assets/bad.png", damaged, true).is_err());
        // An attachment can become a referenced image later.
        let file = editor.import("assets/bad.bin", damaged, false).unwrap();
        let mut replacement = original.clone();
        replacement.files.insert("assets/pixel.png".into(), file);
        assert!(editor.revise(&template, replacement, &[]).is_err());
        assert_eq!(editor.preview(pixel, "assets/pixel.png").unwrap(), preview);
    }
    // A tolerant decoder may still return pixels after losing the end of a file.
    let image =
        image::RgbImage::from_fn(96, 96, |x, y| image::Rgb([x as u8, y as u8, (x * y) as u8]));
    for (key, format) in [
        ("assets/new.jpg", image::ImageFormat::Jpeg),
        ("assets/new.webp", image::ImageFormat::WebP),
    ] {
        let mut encoded = std::io::Cursor::new(Vec::new());
        image.write_to(&mut encoded, format).unwrap();
        let data = encoded.into_inner();
        let valid = editor.import(key, &data, true).unwrap();
        assert!(editor.preview(valid.token, key).is_ok());
        for length in [data.len() / 2, data.len() - 2] {
            let partial = &data[..length];
            assert!(editor.import(key, partial, true).is_err(), "{key} {length}");
            let file = editor.import(key, partial, false).unwrap();
            let mut replacement = original.clone();
            replacement.manifest.cover = Some(key.into());
            replacement.files.insert(key.into(), file);
            assert!(editor.revise(&template, replacement, &[]).is_err());
            assert_eq!(editor.preview(pixel, "assets/pixel.png").unwrap(), preview);
        }
    }
    // A damaged entropy-coded scan can still have the outer EOI marker.
    let mut seed = 3u32;
    let noisy = image::RgbImage::from_fn(160, 160, |_, _| {
        let mut byte = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 24) as u8
        };
        image::Rgb([byte(), byte(), byte()])
    });
    let mut encoded = std::io::Cursor::new(Vec::new());
    let format = image::ImageFormat::Jpeg;
    noisy.write_to(&mut encoded, format).unwrap();
    let jpeg = encoded.into_inner();
    let key = "assets/scan.jpg";
    let valid = editor.import(key, &jpeg, true).unwrap();
    assert!(editor.preview(valid.token, key).is_ok());
    let mut damaged = jpeg[..jpeg.len() / 2].to_vec();
    damaged.extend_from_slice(&jpeg[jpeg.len() - 2..]);
    assert!(editor.import(key, &damaged, true).is_err());
    let file = editor.import(key, &damaged, false).unwrap();
    let mut replacement = original.clone();
    replacement.manifest.cover = Some(key.into());
    replacement.files.insert(key.into(), file);
    assert!(editor.revise(&template, replacement, &[]).is_err());
    assert_eq!(editor.preview(pixel, "assets/pixel.png").unwrap(), preview);
    assert!(editor.import("assets/../escape", &bytes, false).is_err());
    let mut next = original.clone();
    next.manifest.title = "New title".into();
    // Import original PNG bytes as an attachment, then use a new image key.
    let renamed = editor.import("assets/pic.bin", &bytes, false).unwrap();
    let picture = renamed.token;
    let image_key = "assets/pic.png";
    assert!(editor.preview(picture, "assets/pic.bin").is_err());
    assert!(editor.preview(picture, "assets/pic.jpg").is_err());
    assert!(editor.preview(picture, "assets/../pic.png").is_err());
    let before = editor.preview(picture, image_key).unwrap();
    next.files.insert(image_key.into(), renamed);
    let file = editor.import("assets/extra.bin", b"hello", false).unwrap();
    let token = file.token;
    next.files.insert("assets/extra.bin".into(), file);
    let mut document: Value = serde_json::from_str(&next.document).unwrap();
    document["components"]
        .as_array_mut()
        .unwrap()
        .push(component("space", "spacer", json!({"size":20})));
    document["components"]
        .as_array_mut()
        .unwrap()
        .push(component(
            "renamed-image",
            "image",
            json!({"asset":image_key,"preserve_aspect":true,"alignment":"center"}),
        ));
    next.document = document.to_string();
    let changed = editor.revise(&template, next, &[]).unwrap();
    assert_eq!(changed.preview(picture, image_key).unwrap(), before);
    assert_eq!(editor.draft().unwrap().document, original.document);
    let output = dir.path().join("edited.example");
    changed.current().pack(&output, false).unwrap();
    let loaded = Example::open(&output, Mode::Strict).unwrap();
    assert!(loaded.report.valid());
    assert_eq!(loaded.manifest.title, "New title");
    assert_eq!(
        serde_json::to_value(&loaded.document).unwrap()["components"]
            .as_array()
            .unwrap()
            .len(),
        editor.current().document.components.len() + 2
    );
    let reopened = Editor::new(loaded).unwrap();
    let reopened_token = reopened.draft().unwrap().files[image_key].token;
    assert_eq!(reopened.preview(reopened_token, image_key).unwrap(), before);
    let image_copy = dir.path().join("picture.png");
    reopened.save_file(reopened_token, &image_copy).unwrap();
    assert_eq!(fs::read(image_copy).unwrap(), bytes);
    let saved = dir.path().join("extra.bin");
    changed.save_file(token, &saved).unwrap();
    assert_eq!(fs::read(&saved).unwrap(), b"hello");
    assert!(changed.save_file(token, &saved).is_err());
    let mut undo = changed.revise(&template, original, &[]).unwrap();
    assert_eq!(undo.current().document, editor.current().document);
    undo.retain(&[], token - 1);
    undo.save_file(token, &dir.path().join("in-flight"))
        .unwrap();
    undo.retain(&[], token);
    assert!(undo.save_file(token, &dir.path().join("removed")).is_err());
}

#[test]
fn editor_keeps_approved_execution_resources_through_rename_and_export() {
    use example::editing::Editor;
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("test.bin");
    fs::write(&input, b"abc").unwrap();
    let mut wire = template();
    wire["workflow"]["steps"] = json!([{"type":"tool-action","id":"send","target":"serial","action":"send-file","arguments":{"path":input}}]);
    let json = wire.to_string();
    assert!(Editor::create("demo", "Demo", &json, &[]).is_err());
    let e = Editor::create("demo", "Demo", &json, &[input.to_str().unwrap().into()]).unwrap();
    fs::remove_file(input).unwrap();
    let json = e.current().template().to_json_string().unwrap();
    assert!(e.pending(&json).unwrap().is_empty());
    let mut draft = e.draft().unwrap();
    let (_, file) = draft.files.pop_first().unwrap();
    assert!(e.revise(&json, draft.clone(), &[]).is_err());
    draft.files.insert("resources/renamed.bin".into(), file);
    let changed = e.revise(&json, draft, &[]).unwrap();
    let out = dir.path().join("standalone.json");
    changed.current().extract_template(&out).unwrap();
    drop(changed);
    drop(e);
    assert_eq!(
        fs::read(
            read(&out)["workflow"]["steps"][0]["arguments"]["path"]
                .as_str()
                .unwrap()
        )
        .unwrap(),
        b"abc"
    );
}

#[test]
fn editor_releases_obsolete_snapshots_and_keeps_history_bytes() {
    use example::editing::Editor;
    let dir = tempfile::tempdir().unwrap();
    let mut editor =
        Editor::new(Example::open(&complete_source(dir.path()), Mode::Normal).unwrap()).unwrap();
    let initial = editor.draft().unwrap();
    let mut previous = editor.current().lease().path();
    let mut current_template = editor.current().template().to_json_string().unwrap();
    for n in 0u8..4 {
        let input = dir.path().join(format!("dependency-{n}.bin"));
        fs::write(&input, [n]).unwrap();
        let mut wire: Value = serde_json::from_str(&current_template).unwrap();
        wire["workflow"]["steps"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "type": "tool-action",
                "id": format!("dependency-{n}"),
                "target": "serial",
                "action": "send-file",
                "arguments": {"path": input}
            }));
        let template = wire.to_string();
        let approved = editor.pending(&template).unwrap();
        assert_eq!(approved.len(), 1);
        let draft = editor.draft().unwrap();
        editor = editor.revise(&template, draft, &approved).unwrap();
        editor.retain(&[], u64::MAX);
        assert!(!previous.exists(), "obsolete snapshot still exists");
        previous = editor.current().lease().path();
        current_template = editor.current().template().to_json_string().unwrap();
    }
    let pixel = initial.files["assets/pixel.png"].token;
    let preview = editor.preview(pixel, "assets/pixel.png").unwrap();
    let mut draft = editor.draft().unwrap();
    let file = editor
        .import("assets/history.bin", b"history", false)
        .unwrap();
    draft
        .files
        .insert("assets/history.bin".into(), file.clone());
    editor = editor.revise(&current_template, draft, &[]).unwrap();
    current_template = editor.current().template().to_json_string().unwrap();
    let lease = editor.current().lease();
    let old = lease.path();
    let history = editor.draft().unwrap();
    let mut draft = history.clone();
    draft.files.remove("assets/history.bin");
    editor = editor.revise(&current_template, draft, &[]).unwrap();
    editor.retain(&[file.token], u64::MAX);
    assert!(old.exists());
    drop(lease);
    assert!(!old.exists());
    let copy = dir.path().join("history-copy.bin");
    editor.save_file(file.token, &copy).unwrap();
    assert_eq!(fs::read(copy).unwrap(), b"history");
    assert_eq!(editor.preview(pixel, "assets/pixel.png").unwrap(), preview);
    let template = editor.current().template().to_json_string().unwrap();
    let restored = editor.revise(&template, history, &[]).unwrap();
    let restored_path = dir.path().join("restored.bin");
    restored.save_file(file.token, &restored_path).unwrap();
    assert_eq!(fs::read(restored_path).unwrap(), b"history");
    editor.retain(&[], u64::MAX);
    assert!(
        editor
            .save_file(file.token, &dir.path().join("expired"))
            .is_err()
    );
}

#[test]
fn editor_imports_execution_dependencies_without_package_key_collisions() {
    use example::editing::Editor;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("template.json");
    write(&source, &template());
    let root = dir.path().join("example");
    example::init_from_template(&root, "demo", "Demo", Some(&source), false).unwrap();
    fs::create_dir_all(root.join("resources/import-4-2.bin")).unwrap();
    let existing = [
        "resources/import-4-0.bin",
        "resources/IMPORT-4-1.BIN",
        "resources/import-4-2.bin/child.bin",
    ];
    for (index, key) in existing.iter().enumerate() {
        fs::write(root.join(key), [index as u8]).unwrap();
    }
    let editor = Editor::new(Example::open(&root, Mode::Normal).unwrap()).unwrap();
    let first = dir.path().join("first.bin");
    let second = dir.path().join("second.bin");
    fs::write(&first, b"first").unwrap();
    fs::write(&second, b"second").unwrap();
    let mut wire = template();
    let steps = wire["workflow"]["steps"].as_array_mut().unwrap();
    for (id, path) in [("send-first", &first), ("send-second", &second)] {
        steps.push(json!({
            "type":"tool-action","id":id,"target":"serial",
            "action":"send-file","arguments":{"path":path}
        }));
    }
    let json = wire.to_string();
    let approved = editor.pending(&json).unwrap();
    assert_eq!(approved.len(), 2);
    let changed = editor
        .revise(&json, editor.draft().unwrap(), &approved)
        .unwrap();
    let archive = dir.path().join("changed.example");
    changed.current().pack(&archive, false).unwrap();
    let reopened = Example::open(&archive, Mode::Strict).unwrap();
    assert!(reopened.report.valid(), "{:?}", reopened.report);
    let lease = reopened.lease();
    for (index, key) in existing.iter().enumerate() {
        assert_eq!(fs::read(lease.path().join(key)).unwrap(), [index as u8]);
    }
    let resolved: Value =
        serde_json::from_str(&reopened.template().to_json_string().unwrap()).unwrap();
    let steps = resolved["workflow"]["steps"].as_array().unwrap();
    let path = |index: usize| steps[index]["arguments"]["path"].as_str().unwrap();
    assert_ne!(path(2), path(3));
    assert_eq!(fs::read(path(2)).unwrap(), b"first");
    assert_eq!(fs::read(path(3)).unwrap(), b"second");
    assert!(send_file_path_errors(reopened.template()).is_empty());
}

#[test]
fn editor_retains_tombstones_and_cross_document_files() {
    use example::editing::Editor;
    let dir = tempfile::tempdir().unwrap();
    let mut editor =
        Editor::new(Example::open(&complete_source(dir.path()), Mode::Normal).unwrap()).unwrap();
    let draft = editor.draft().unwrap();
    let id = editor
        .current()
        .document
        .identities
        .iter()
        .find(|i| i.target.as_deref() == Some("wait"))
        .unwrap()
        .id
        .clone();
    let template = editor.current().template().to_json_string().unwrap();
    let next = editor
        .revise_workflow(&template, draft, &[], std::slice::from_ref(&id))
        .unwrap();
    let identities = &next.current().document.identities;
    assert!(
        identities
            .iter()
            .any(|i| i.id == id && i.deleted_target.as_deref() == Some("wait"))
    );
    assert!(
        identities
            .iter()
            .any(|i| i.id != id && i.target.as_deref() == Some("wait"))
    );
    let file = dir.path().join("reused.example");
    next.current().pack(&file, false).unwrap();
    assert!(!Example::open(&file, Mode::Strict).unwrap().report.valid());
    let source = editor
        .import("assets/sample.bin", b"original", false)
        .unwrap();
    let clipboard = editor.copy_files(&[source.token]).unwrap();
    drop(editor);
    let mut dest = Editor::create("new", "New", &template, &[]).unwrap();
    let copy = dest.paste_files(&clipboard).unwrap();
    drop(clipboard);
    let path = dir.path().join("copy.bin");
    dest.save_file(copy[&source.token].token, &path).unwrap();
    assert_eq!(fs::read(path).unwrap(), b"original");
}

#[test]
fn html_export_uses_the_complete_example_model_and_publishes_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let source = complete_source(dir.path());
    let path = source.join("document.json");
    let mut document = read(&path);
    document["components"][0]["content"]["props"]["text"] = json!("Guide <tag> & \"quotes\"");
    let mut hidden = component(
        "hidden-heading",
        "heading",
        json!({"level":2,"text":"Hidden example text","alignment":"left"}),
    );
    hidden["common"] = json!({"visible":false});
    fs::create_dir(source.join("assets/setup")).unwrap();
    fs::write(source.join("assets/setup/alpha.bin"), [5, 4, 3, 2, 1]).unwrap();
    document["components"].as_array_mut().unwrap().extend([
        hidden,
        component(
            "setup-attachment",
            "file-attachment",
            json!({"file":"assets/setup/alpha.bin"}),
        ),
    ]);
    // Readable references: author field order, special characters, a
    // duplicate tool name, unknown nested settings, an unavailable
    // reference, and author JSON code that must stay verbatim.
    let template_path = source.join("template.json");
    let mut wire = read(&template_path);
    wire["tool_instances"][0]["display_name"] = json!("Serial <Lab> & \"A\"");
    let duplicate = wire["tool_instances"][0].clone();
    wire["tool_instances"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"serial-2","tool":"serial",
            "display_name":duplicate["display_name"],"setup":duplicate["setup"]}));
    wire["workflow"]["steps"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "type":"output","id":"custom-output","name":"Custom","page":"Results",
            "value":{"source":"literal","value":{"custom_group":{
                "zero":0,"off":false,"empty":"","nothing":null,"blank":{},
                "items":[0,false,"",null],"label":"<b>&"}}}
        }));
    wire["workflow"]["steps"].as_array_mut().unwrap().extend([
        json!({"type":"set-variable","id":"set-x","variable":"x",
            "value":{"source":"expression","left":{"source":"literal","value":1},
                "operator":"add","right":{"source":"literal","value":2}}}),
        json!({"type":"if","id":"check-x",
            "left":{"source":"variable","variable":"x"},"operator":"greater-than",
            "right":{"source":"literal","value":0},
            "then_steps":[{"type":"wait","id":"then-wait","duration_ms":5}],
            "else_steps":[{"type":"wait","id":"else-wait","duration_ms":6}]}),
        json!({"type":"for","id":"loop-i","variable":"i",
            "range":{"start":"1","stop":"3","step":"1"},
            "steps":[{"type":"wait","id":"for-wait","duration_ms":7}]}),
        json!({"type":"while","id":"loop-x",
            "left":{"source":"variable","variable":"x"},"operator":"less-than",
            "right":{"source":"literal","value":10},"max_iterations":null,
            "steps":[{"type":"wait","id":"while-wait","duration_ms":8}]}),
    ]);
    write(&template_path, &wire);
    let voltage = document["identities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["target"] == "voltage")
        .unwrap()["id"]
        .clone();
    document["components"][8]["content"]["props"]["fields"] =
        json!(["name", "position", "type", "arguments", "bindings"]);
    document["components"][10]["content"]["props"]["fields"] = json!(["setup", "name", "tool"]);
    document["components"][11]["content"]["props"]["fields"] =
        json!(["settings", "source", "title"]);
    document["identities"].as_array_mut().unwrap().extend([
        json!({"id":"step-custom","kind":"step","target":"custom-output"}),
        json!({"id":"tool-serial-2","kind":"tool","target":"serial-2"}),
        json!({"id":"step-set-x","kind":"step","target":"set-x"}),
        json!({"id":"step-check-x","kind":"step","target":"check-x"}),
        json!({"id":"step-then-wait","kind":"step","target":"then-wait"}),
        json!({"id":"step-else-wait","kind":"step","target":"else-wait"}),
        json!({"id":"step-loop-i","kind":"step","target":"loop-i"}),
        json!({"id":"step-for-wait","kind":"step","target":"for-wait"}),
        json!({"id":"step-loop-x","kind":"step","target":"loop-x"}),
        json!({"id":"step-while-wait","kind":"step","target":"while-wait"}),
    ]);
    document["components"].as_array_mut().unwrap().extend([
        component(
            "custom-reference",
            "step-reference",
            json!({"identity":"step-custom","fields":["bindings"],"note":""}),
        ),
        component(
            "output-reference",
            "step-reference",
            json!({"identity":voltage,"fields":["name","arguments","bindings"],"note":""}),
        ),
        component(
            "author-json",
            "code-block",
            json!({"language":"json","text":"{\"mode\": \"json\"}"}),
        ),
    ]);
    write(&path, &document);

    let example = Example::open(&source, Mode::Strict).unwrap();
    let archive = dir.path().join("complete.example");
    let core = dir.path().join("core.html");
    let cli = dir.path().join("cli.html");
    example.pack(&archive, false).unwrap();
    example.export_html(&core, false).unwrap();
    let output = fs::read_to_string(&core).unwrap();
    for expected in [
        "href=\"#component-heading\"",
        "Guide &lt;tag&gt; &amp; &quot;quotes&quot;",
        "id=\"component-rich\"",
        "<sup>",
        "<thead>",
        "class=\"warning\"",
        "text only",
        "data:image/png;base64,",
        "assets/alpha.bin · 5 bytes",
        "assets/setup/alpha.bin · 5 bytes",
        "grid-template-columns",
        "minmax(0,0.5fr) minmax(0,1fr)",
        "repeat(2,",
        "<section class=\"panel\">",
        "<hr",
        "height:12px",
        "Step reference",
        "Workflow overview",
        "Tool reference",
        "Chart reference",
        "Expected result",
        "3.3 V",
        // References are readable text, not JSON dumps or raw step IDs.
        "Step 1",
        "Duration (ms): </span>1",
        "1. Wait</strong> <span class=\"muted\">— 1 ms",
        "2. Output</strong> <span class=\"muted\">— Voltage: Fixed value 3.3, Page name: Results",
        "Transport: </span>UART (COM Port)",
        "Baud Rate: </span>115200 baud",
        "Serial &lt;Lab&gt; &amp; &quot;A&quot; · Serial (serial)",
        "Chart type: </span>Line",
        "Page: </span>Results",
        "Output field: </span>Voltage (Fixed value 3.3)",
        "custom_group",
        "zero: </span>0",
        "off: </span>Off",
        "empty: </span>(empty)",
        "items: </span>0, False, (empty)",
        "label: </span>&lt;b&gt;&amp;",
        "{&quot;mode&quot;: &quot;json&quot;}",
        // Branch and loop positions are shown once, never renumbered;
        // duplicate step names are disambiguated by position.
        "Wait (Step 1)",
        "x: Fixed value 1 + Fixed value 2",
        "the value of variable &quot;x&quot; &gt; Fixed value 0",
        "5.IF.1. Wait",
        "5.ELSE.1. Wait",
        "For i = 1..3",
        "6.1. Wait",
        "7.1. Wait",
        "Max iterations: Unlimited",
        "viewBox=\"0 0 400 300\"",
        "matrix(1 0.25 0.1 1 20 30)",
        "<ellipse",
        "<polyline",
        "<foreignObject",
    ] {
        assert!(output.contains(expected), "missing {expected:?}");
    }
    assert!(!output.contains("Hidden example text"));
    assert!(!output.contains("Guide <tag>"));
    assert!(!output.contains("data:application/"));
    assert!(!output.contains("orchestrator-example-workspaces"));
    // No auto-generated JSON, raw identifiers, inactive chart groups, or
    // meaningless values; author-selected field order is preserved.
    for absent in [
        "\"baud\"",
        "\"transport\"",
        "\"show_all_raw_data\"",
        "<code>wait</code>",
        "Serial <Lab>",
        "Scatter settings",
        "Show All Raw Data",
        "nothing:",
        "blank:",
    ] {
        assert!(!output.contains(absent), "unexpected {absent:?}");
    }
    let tool_section = output.split("Tool reference").nth(1).unwrap();
    assert!(
        tool_section.find("Baud Rate").unwrap() < tool_section.find("Serial &lt;Lab&gt;").unwrap(),
        "setup was selected before name"
    );
    let chart_section = output.split("Chart reference").nth(1).unwrap();
    assert!(
        chart_section.find("Chart type").unwrap() < chart_section.find("Output field").unwrap()
            && chart_section.find("Output field").unwrap()
                < chart_section.find("Expected Voltage").unwrap(),
        "settings, source, then title"
    );
    assert!(example.export_html(&core, false).is_err());
    assert_eq!(fs::read_to_string(&core).unwrap(), output);
    let run = |source: &Path, args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_orchestrator-tool"))
            .args(["example", "export-html"])
            .arg(source)
            .arg(&cli)
            .args(args)
            .output()
            .unwrap()
    };
    assert!(run(&archive, &[]).status.success());
    assert_eq!(fs::read_to_string(&cli).unwrap(), output);
    assert_eq!(run(&source, &[]).status.code(), Some(1));
    assert!(run(&source, &["--overwrite"]).status.success());
    assert_eq!(fs::read_to_string(&cli).unwrap(), output);
}

// A01-A09, A12-A14 (HTML/model layer): teaching titles and step
// summaries escape author text, blank titles fall back to the
// localized component name, presentation order matches the reader,
// summary selection skips hidden/blank/deleted references, and legacy
// documents without the new fields round-trip with them omitted.
#[test]
fn html_export_teaching_titles_summaries_and_legacy_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let source = complete_source(dir.path());

    // Legacy document: no new fields anywhere, pack/unpack is unchanged.
    let legacy = Example::open(&source, Mode::Strict).unwrap();
    let legacy_json = serde_json::to_value(&legacy.document).unwrap();
    assert!(!legacy_json.to_string().contains("teaching_title"));
    assert!(!legacy_json.to_string().contains("step_summary"));
    let archive = dir.path().join("legacy.example");
    legacy.pack(&archive, false).unwrap();
    let unpacked = dir.path().join("legacy-unpacked");
    Example::open(&archive, Mode::Strict)
        .unwrap()
        .unpack(&unpacked)
        .unwrap();
    assert_eq!(
        fs::read(source.join("document.json")).unwrap(),
        fs::read(unpacked.join("document.json")).unwrap()
    );

    let template_path = source.join("template.json");
    let mut wire = read(&template_path);
    wire["workflow"]["steps"].as_array_mut().unwrap().extend([
        json!({"type":"if","id":"branch",
            "left":{"source":"literal","value":1},"operator":"equal",
            "right":{"source":"literal","value":1},
            "then_steps":[{"type":"wait","id":"inside","duration_ms":5}],
            "else_steps":[{"type":"wait","id":"other","duration_ms":6}]}),
        json!({"type":"for","id":"loop","variable":"i",
            "range":{"start":"1","stop":"3","step":"1"},
            "steps":[{"type":"wait","id":"nested","duration_ms":7}]}),
    ]);
    write(&template_path, &wire);

    let document_path = source.join("document.json");
    let mut document = read(&document_path);
    let identity = |document: &Value, target: &str| {
        document["identities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["target"] == target)
            .unwrap()["id"]
            .clone()
    };
    let wait = identity(&document, "wait");
    let tool = identity(&document, "serial");
    document["identities"].as_array_mut().unwrap().extend([
        json!({"id":"step-branch","kind":"step","target":"branch"}),
        json!({"id":"step-inside","kind":"step","target":"inside"}),
        json!({"id":"step-other","kind":"step","target":"other"}),
        json!({"id":"step-loop","kind":"step","target":"loop"}),
        json!({"id":"step-nested","kind":"step","target":"nested"}),
        json!({"id":"step-gone","kind":"step","deleted_target":"wait"}),
    ]);
    let step_ref = |id: &str, identity: Value, extra: Value| {
        let mut props = json!({"identity":identity,"fields":["name"],"note":""});
        props.as_object_mut().unwrap().extend(
            extra
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), v.clone())),
        );
        component(id, "step-reference", props)
    };
    let mut hidden = component(
        "hidden-panel",
        "panel",
        json!({"children":[step_ref("hidden-ref", wait.clone(),
            json!({"step_summary":"Hidden purpose"}))]}),
    );
    hidden["common"] = json!({"visible":false});
    document["components"] = json!([
        hidden,
        step_ref(
            "blank-ref",
            wait.clone(),
            json!({"teaching_title":" \u{0085}\u{feff} ","step_summary":"\u{0085}\u{feff} "})
        ),
        step_ref(
            "wait-ref",
            wait.clone(),
            json!({
            "teaching_title":"Wait <now> & \"settle\" 'please'\n第二行",
            "note":"Why <wait>",
            "step_summary":"Let it <settle> & read"})
        ),
        step_ref(
            "later-ref",
            wait.clone(),
            json!({"step_summary":"Later purpose"})
        ),
        component(
            "tool-ref",
            "tool-reference",
            json!({
            "identity":tool,"teaching_title":"Meet <Serial>","fields":["name"],"note":"Tool why"})
        ),
        component(
            "chart-ref",
            "chart-reference",
            json!({
            "chart_id":"chart-1","teaching_title":"Read <chart>","fields":["title"],
            "note":"Chart why","expected_text":"Flat <line>",
            "expected_image":"assets/pixel.png"})
        ),
        component(
            "overview",
            "workflow-overview",
            json!({
            "roots":[],"teaching_title":"Whole <flow>","note":"Overview why"})
        ),
        component(
            "scoped",
            "workflow-overview",
            json!({
            "roots":["step-branch"],"teaching_title":"\u{feff}","note":" \u{0085}\u{feff} "})
        ),
        step_ref(
            "inside-ref",
            json!("step-inside"),
            json!({"step_summary":"Inside branch"})
        ),
        step_ref(
            "branch-ref",
            json!("step-branch"),
            json!({"step_summary":"Branch purpose"})
        ),
        step_ref(
            "other-ref",
            json!("step-other"),
            json!({"step_summary":"Else purpose"})
        ),
        step_ref(
            "loop-ref",
            json!("step-loop"),
            json!({"step_summary":"Loop purpose"})
        ),
        step_ref(
            "nested-ref",
            json!("step-nested"),
            json!({"step_summary":"Nested purpose"})
        ),
        step_ref(
            "gone-ref",
            json!("step-gone"),
            json!({
            "teaching_title":"Gone <step>","note":"Still explained",
            "step_summary":"Deleted purpose"})
        ),
    ]);
    write(&document_path, &document);

    let example = Example::open(&source, Mode::Normal).unwrap();
    // Unused optional fields are omitted from the serialized model;
    // used ones keep their exact author text.
    let serialized = serde_json::to_value(&example.document).unwrap();
    let props_of = |id: &str| {
        serialized["components"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["id"] == id)
            .unwrap()["content"]["props"]
            .clone()
    };
    assert!(props_of("blank-ref").get("teaching_title").is_some());
    assert!(props_of("tool-ref").get("step_summary").is_none());
    assert_eq!(
        props_of("wait-ref")["step_summary"],
        "Let it <settle> & read"
    );

    // New fields survive pack and reopening unchanged.
    let teaching_archive = dir.path().join("teaching.example");
    example.pack(&teaching_archive, false).unwrap();
    assert_eq!(
        Example::open(&teaching_archive, Mode::Normal)
            .unwrap()
            .document,
        example.document
    );

    let html_path = dir.path().join("teaching.html");
    example.export_html(&html_path, false).unwrap();
    let html = fs::read_to_string(&html_path).unwrap();
    // Author text is escaped, never raw markup.
    for escaped in [
        "Wait &lt;now&gt; &amp; &quot;settle&quot; &#39;please&#39;\n第二行",
        "Why &lt;wait&gt;",
        "Meet &lt;Serial&gt;",
        "Read &lt;chart&gt;",
        "Whole &lt;flow&gt;",
        "Gone &lt;step&gt;",
        "Let it &lt;settle&gt; &amp; read",
        "Flat &lt;line&gt;",
    ] {
        assert!(html.contains(escaped), "missing {escaped}");
    }
    assert!(!html.contains("<now>"));
    assert!(!html.contains(['\u{0085}', '\u{feff}']));
    // Exactly one title each: blank titles fall back, custom titles
    // replace the localized component name.
    // Seven step references have no custom title (blank, later and the
    // five summary carriers); each shows the fallback exactly once.
    assert_eq!(html.matches("Step reference").count(), 7);
    assert_eq!(html.matches("Workflow overview").count(), 1);
    assert!(!html.contains("Tool reference"));
    assert!(!html.contains("Chart reference"));
    // Teaching order: title, note, fields, expected result and image.
    let order = [
        "Wait &lt;now&gt;",
        "Why &lt;wait&gt;",
        "<dt>Name</dt>",
        "Meet &lt;Serial&gt;",
        "Tool why",
        "Read &lt;chart&gt;",
        "Chart why",
        "Expected Voltage",
        "Expected result",
        "Flat &lt;line&gt;",
        "<img",
        "Whole &lt;flow&gt;",
        "Overview why",
        "1. Wait",
        "Let it &lt;settle&gt;",
    ];
    // Search sequentially so earlier references and the cover image do
    // not satisfy a later position.
    let mut positions = Vec::new();
    let mut from = 0;
    for part in order {
        let at = html[from..]
            .find(part)
            .map(|offset| from + offset)
            .unwrap_or_else(|| panic!("missing {part} after {from}"));
        positions.push(at);
        from = at + part.len();
    }
    // Summary selection: first visible valid non-blank wins; hidden,
    // later and deleted summaries never appear, and the detailed
    // reference does not repeat the chosen summary.
    assert_eq!(html.matches("Let it &lt;settle&gt; &amp; read").count(), 1);
    for absent in ["Hidden purpose", "Later purpose", "Deleted purpose"] {
        assert!(!html.contains(absent), "unexpected {absent}");
    }
    for present in ["Branch purpose", "Inside branch", "Else purpose"] {
        assert_eq!(
            html.matches(present).count(),
            2,
            "{present} in both overviews"
        );
    }
    for present in ["Loop purpose", "Nested purpose"] {
        assert_eq!(html.matches(present).count(), 1, "{present}");
    }
    // The unavailable reference keeps its title, note and warning.
    assert!(html.contains("Still explained"));
    assert!(html.contains("Reference unavailable: wait"));
    // Blank notes leave no empty paragraph (the only one is the
    // manifest description in the page header).
    assert_eq!(html.matches("<p></p>").count(), 1);
    assert!(!html.contains("<p>  </p>"));

    // The same document in Traditional Chinese falls back to the
    // localized names and keeps custom titles.
    let manifest_path = source.join("manifest.json");
    let mut manifest = read(&manifest_path);
    manifest["language"] = json!("zh-TW");
    write(&manifest_path, &manifest);
    let zh_path = dir.path().join("teaching-zh.html");
    Example::open(&source, Mode::Normal)
        .unwrap()
        .export_html(&zh_path, false)
        .unwrap();
    let zh = fs::read_to_string(&zh_path).unwrap();
    assert_eq!(zh.matches("步驟引用").count(), 7);
    assert_eq!(zh.matches("流程概覽").count(), 1);
    assert!(zh.contains("Whole &lt;flow&gt;"));
    assert!(zh.contains("預期結果"));

    // Every reference type x absent/empty/whitespace/custom title in
    // one export: three fallbacks and one custom title per type.
    manifest["language"] = json!("en");
    write(&manifest_path, &manifest);
    let mut components = Vec::new();
    for (kind, base) in [
        (
            "step-reference",
            json!({"identity":wait,"fields":[],"note":""}),
        ),
        (
            "tool-reference",
            json!({"identity":tool,"fields":[],"note":""}),
        ),
        (
            "chart-reference",
            json!({"chart_id":"chart-1","fields":[],"note":""}),
        ),
        ("workflow-overview", json!({"roots":[],"note":""})),
    ] {
        for (suffix, title) in [
            ("absent", None),
            ("empty", Some("")),
            ("blank", Some(" \t\n\u{00a0}\u{3000}")),
            ("custom", Some("Custom title")),
        ] {
            let mut props = base.clone();
            if let Some(title) = title {
                props["teaching_title"] = json!(if suffix == "custom" {
                    format!("Custom {kind}")
                } else {
                    title.to_owned()
                });
            }
            components.push(component(&format!("{kind}-{suffix}"), kind, props));
        }
    }
    document["components"] = Value::Array(components);
    write(&document_path, &document);
    let matrix_path = dir.path().join("teaching-matrix.html");
    Example::open(&source, Mode::Normal)
        .unwrap()
        .export_html(&matrix_path, false)
        .unwrap();
    let matrix = fs::read_to_string(&matrix_path).unwrap();
    for fallback in [
        "Step reference",
        "Tool reference",
        "Chart reference",
        "Workflow overview",
    ] {
        assert_eq!(matrix.matches(fallback).count(), 3, "{fallback}");
    }
    for kind in [
        "step-reference",
        "tool-reference",
        "chart-reference",
        "workflow-overview",
    ] {
        assert_eq!(
            matrix.matches(&format!("Custom {kind}")).count(),
            1,
            "{kind}"
        );
    }
}

#[test]
fn html_export_readable_references_match_builtin_examples() {
    let dir = tempfile::tempdir().unwrap();
    let export = |name: &str, language: &str| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(name);
        let source = dir.path().join(format!("{name}-{language}"));
        fs::create_dir_all(&source).unwrap();
        for file in ["manifest.json", "document.json"] {
            fs::copy(root.join(language).join(file), source.join(file)).unwrap();
        }
        fs::copy(root.join("template.json"), source.join("template.json")).unwrap();
        let resources = root.join("resources");
        if resources.is_dir() {
            fs::create_dir_all(source.join("resources")).unwrap();
            for entry in fs::read_dir(&resources).unwrap() {
                let entry = entry.unwrap();
                fs::copy(
                    entry.path(),
                    source.join("resources").join(entry.file_name()),
                )
                .unwrap();
            }
        }
        let example = Example::open(&source, Mode::Strict).unwrap();
        let path = dir.path().join(format!("{name}-{language}.html"));
        example.export_html(&path, false).unwrap();
        fs::read_to_string(path).unwrap()
    };

    let basic_zh = export("basic-dc-voltage", "zh-TW");
    for expected in [
        "直流電壓",
        "自動量程",
        "NPLC：</span>1",
        "自動歸零：</span>開啟",
        "觸發模式：</span>軟體觸發",
        "1. 設定電源輸出",
        "CH1、電壓：2.5 V、電流上限：0.1 A",
        "開啟電源輸出",
        "電表量測",
        "關閉電源輸出",
        "5. 輸出</strong>",
        "取第 3 步的量測值、頁面名稱：DC Voltage",
        "頁面：</span>DC Voltage",
        "輸出欄位：</span>Voltage (V)（取第 3 步的量測值）",
        "折線圖",
        "可能與 Powers 的 2.5 V 設定值不同",
        "請確認關閉輸出步驟成功",
        "第 1 步：設定電源（先設定、還不供電）",
        "決定通道 1 要輸出的電壓與電流上限，但還不開啟輸出。",
        "把第 3 步的讀值寫入 DC Voltage 頁面的 Voltage (V) 欄位。",
    ] {
        assert!(basic_zh.contains(expected), "missing {expected:?}");
    }
    // Powers has no initial setup, so its reference has no settings area;
    // no raw IDs or JSON keys appear anywhere in the generated references.
    let chart_zh = basic_zh
        .split("圖表：DC Voltage 讀值從哪裡來")
        .nth(1)
        .unwrap();
    assert!(
        chart_zh.contains("輸出欄位：</span>Voltage (V)（取第 3 步的量測值）"),
        "{chart_zh}"
    );
    let powers = basic_zh
        .split("工具分工：Powers 電源（supply）")
        .nth(1)
        .unwrap()
        .split("工具分工：Meters 電表（meter）")
        .next()
        .unwrap();
    assert!(!powers.contains("<dt>設定</dt>"), "{powers}");
    for absent in ["\"measurement\"", "set-voltage", "measure-dc", "<button"] {
        assert!(!basic_zh.contains(absent), "unexpected {absent:?}");
    }

    let basic_en = export("basic-dc-voltage", "en");
    for expected in [
        "DC Voltage",
        "Auto Range",
        "NPLC: </span>1",
        "Auto Zero: </span>On",
        "Trigger Mode: </span>Software Trigger",
        "CH1, Voltage: 2.5 V, Current Limit: 0.1 A",
        "5. Output</strong>",
        "Voltage (V): measurement value from step 3, Page name: DC Voltage",
        "Output field: </span>Voltage (V) (measurement value from step 3)",
        "Chart type: </span>Line",
        "Step 1: Set the supply (set first, no power yet)",
        "Decide channel 1&#39;s voltage and current limit without turning the output on.",
        "Write step 3&#39;s reading into the Voltage (V) field on the DC Voltage page.",
    ] {
        assert!(basic_en.contains(expected), "missing {expected:?}");
    }

    let serial_zh = export("serial-send-file", "zh-TW");
    for expected in [
        "鮑率：</span>115200 baud",
        "Serial 傳送檔案",
        "檔案：</span>command.bin（4 個位元組）",
        "四個位元組",
        "2. 輸出</strong>",
        "取第 1 步的已傳送位元組數、頁面名稱：Serial TX",
        "41 42 0D 0A",
        "第 1 步：傳送檔案 command.bin",
        "讀取封裝內的 command.bin，傳送其四個位元組。",
        "把第 1 步的傳送位元組數寫入 Serial TX 頁面的 Sent bytes 欄位。",
    ] {
        assert!(serial_zh.contains(expected), "missing {expected:?}");
    }
    assert!(!serial_zh.contains("send-command"));

    let serial_en = export("serial-send-file", "en");
    for expected in [
        "Baud Rate: </span>115200 baud",
        "Serial Send File",
        "File: </span>command.bin (4 bytes)",
        "four sent bytes",
        "2. Output</strong>",
        "Sent bytes: bytes sent from step 1, Page name: Serial TX",
        "41 42 0D 0A",
        "Step 1: Send the file command.bin",
        "Read the bundled command.bin and send its four bytes.",
        "Write step 1&#39;s sent-byte count into the Sent bytes field on the Serial TX page.",
    ] {
        assert!(serial_en.contains(expected), "missing {expected:?}");
    }

    // An unavailable reference is labelled as such (never redirected to a
    // same-named new step), and a selected root keeps its real position.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/basic-dc-voltage");
    let source = dir.path().join("basic-unavailable");
    fs::create_dir_all(&source).unwrap();
    for file in ["manifest.json", "document.json"] {
        fs::copy(root.join("zh-TW").join(file), source.join(file)).unwrap();
    }
    fs::copy(root.join("template.json"), source.join("template.json")).unwrap();
    let document_path = source.join("document.json");
    let mut document = read(&document_path);
    document["identities"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"missing-step","kind":"step","deleted_target":"gone-step"}));
    document["components"].as_array_mut().unwrap().extend([
        component(
            "missing-reference",
            "step-reference",
            json!({"identity":"missing-step","fields":["name"],"note":""}),
        ),
        component(
            "partial-overview",
            "workflow-overview",
            json!({"roots":["missing-step","step-measure-dc"],"note":""}),
        ),
    ]);
    write(&document_path, &document);
    let example = Example::open(&source, Mode::Normal).unwrap();
    let path = dir.path().join("basic-unavailable.html");
    example.export_html(&path, false).unwrap();
    let output = fs::read_to_string(path).unwrap();
    assert!(output.contains("引用已失效：gone-step"));
    assert!(output.contains("3. 電表量測"));
    assert!(!output.contains("1. 電表量測"));
}

#[test]
fn html_export_preserves_example_sources_and_non_html_files_even_with_overwrite() {
    use example::editing::Editor;

    let dir = tempfile::tempdir().unwrap();
    let source = complete_source(dir.path());
    let archive = dir.path().join("complete.example");
    let example = Example::open(&source, Mode::Strict).unwrap();
    example.pack(&archive, false).unwrap();
    let archive_contents = fs::read(&archive).unwrap();
    let manifest = source.join("assets/../manifest.json");
    let manifest_contents = fs::read(&manifest).unwrap();

    for (input, output) in [
        (archive.as_path(), archive.as_path()),
        (source.as_path(), manifest.as_path()),
    ] {
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_orchestrator-tool"))
            .args(["example", "export-html"])
            .arg(input)
            .arg(output)
            .arg("--overwrite")
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&result.stderr).contains("destination-overlaps-source"));
    }
    assert_eq!(fs::read(&archive).unwrap(), archive_contents);
    assert_eq!(fs::read(&manifest).unwrap(), manifest_contents);

    // Overwrite replaces an existing HTML document, not any regular file.
    // In particular, another valid package remains protected when it is
    // renamed to look like HTML.
    let other = dir.path().join("other.example");
    example.pack(&other, false).unwrap();
    let other_contents = fs::read(&other).unwrap();
    let renamed = dir.path().join("renamed.html");
    fs::write(&renamed, &other_contents).unwrap();
    for output in [&other, &renamed] {
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_orchestrator-tool"))
            .args(["example", "export-html"])
            .arg(&archive)
            .arg(output)
            .arg("--overwrite")
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&result.stderr).contains("destination-not-html"));
        assert_eq!(fs::read(output).unwrap(), other_contents);
    }
    let notes = dir.path().join("notes.html");
    fs::write(&notes, b"previous notes").unwrap();
    let error = example.export_html(&notes, false).unwrap_err();
    assert_eq!(error.code, "destination-not-html");
    assert_eq!(fs::read(&notes).unwrap(), b"previous notes");

    // An XML prolog or leading comment does not make a file HTML: XML, SVG
    // and comment-only content survive even with overwrite, renamed or not.
    for (name, contents) in [
        (
            "calibration.xml",
            &b"<?xml version=\"1.0\"?>\n<calibration><value>1.23</value></calibration>\n"[..],
        ),
        (
            "renamed-calibration.html",
            &b"<?xml version=\"1.0\"?>\n<calibration/>\n"[..],
        ),
        (
            "drawing.svg",
            &b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\"/>\n"[..],
        ),
        (
            "maintenance-note.md",
            &b"<!-- recalibrate monthly -->\n"[..],
        ),
        ("comment-only.txt", &b"<!-- unfinished note\n"[..]),
        // XML roots sharing HTML tag names are data unless XHTML.
        (
            "docbook-title.xml",
            &b"<?xml version=\"1.0\"?>\n<title xmlns=\"http://docbook.org/ns/docbook\">Calibration</title>\n"[..],
        ),
        (
            "calibration-body.html",
            &b"<?xml version=\"1.0\"?>\n<body xmlns=\"urn:calibration:v1\">data</body>\n"[..],
        ),
        (
            "docbook-html.html",
            &b"<?xml version=\"1.0\"?>\n<html xmlns=\"http://docbook.org/ns/docbook\"></html>\n"[..],
        ),
        (
            "namespaced-title.html",
            &b"<title xmlns=\"http://docbook.org/ns/docbook\">Calibration</title>\n"[..],
        ),
        (
            "xml-html.html",
            &b"<?xml version=\"1.0\"?>\n<html></html>\n"[..],
        ),
        // A doctype does not launder a non-XHTML root, with or without an
        // XML prolog, stylesheet instruction, comment or internal subset.
        (
            "doctype-urn.xml",
            &b"<?xml version=\"1.0\"?>\n<!DOCTYPE html [ <!ELEMENT html ANY> ]>\n<html xmlns=\"urn:calibration:v1\"><offset>0.012</offset></html>"[..],
        ),
        (
            "doctype-urn.html",
            &b"<!DOCTYPE html>\n<html xmlns=\"urn:calibration:v1\"></html>"[..],
        ),
        (
            "stylesheet-doctype-urn.xml",
            &b"<?xml-stylesheet type=\"text/xsl\" href=\"a.xsl\"?>\n<!DOCTYPE html>\n<html xmlns=\"urn:calibration:v1\"></html>"[..],
        ),
        (
            "doctype-comment-urn.xml",
            &b"<?xml version=\"1.0\"?>\n<!DOCTYPE html><!-- c --><html xmlns=\"urn:calibration:v1\"></html>"[..],
        ),
        (
            "doctype-subset-urn.xml",
            &b"<?xml version=\"1.0\"?>\n<!DOCTYPE html [ <!ENTITY x \"a>b\"> ]><html xmlns=\"urn:calibration:v1\"></html>"[..],
        ),
        (
            "doctype-svg.html",
            &b"<!DOCTYPE html><svg xmlns=\"http://www.w3.org/2000/svg\"></svg>"[..],
        ),
        (
            "prolog-doctype-only.xml",
            &b"<?xml version=\"1.0\"?>\n<!DOCTYPE html>"[..],
        ),
        (
            "duplicate-xmlns.xml",
            &b"<?xml version=\"1.0\"?>\n<html xmlns=\"urn:calibration:v1\" xmlns=\"http://www.w3.org/1999/xhtml\"></html>"[..],
        ),
        // A DTD can supply the root namespace by default attribute, so an
        // internal subset or custom external DTD without an explicit XHTML
        // root is not proven HTML, with or without a prolog.
        (
            "dtd-attlist-urn.html",
            &b"<!DOCTYPE html [\n<!ELEMENT html (offset)>\n<!ATTLIST html xmlns CDATA #FIXED \"urn:calibration:v1\">\n<!ELEMENT offset (#PCDATA)>\n]>\n<html><offset>0.012</offset></html>"[..],
        ),
        (
            "dtd-element-only.html",
            &b"<!DOCTYPE html [<!ELEMENT html ANY>]>\n<html></html>"[..],
        ),
        (
            "dtd-entity.html",
            &b"<!DOCTYPE html [<!ENTITY greeting \"hi\">]>\n<html><body>&greeting;</body></html>"[..],
        ),
        (
            "dtd-subset-text.html",
            &b"<!DOCTYPE html [<!ENTITY x \"y\">]>hello"[..],
        ),
        (
            "ext-custom-system.html",
            &b"<!DOCTYPE html SYSTEM \"calibration.dtd\">\n<html></html>"[..],
        ),
        (
            "ext-custom-public.html",
            &b"<!DOCTYPE html PUBLIC \"-//CAL//DTD DATA//EN\" \"calibration.dtd\">\n<html></html>"[..],
        ),
        // A standard-looking public identifier paired with a local system
        // literal still names a custom DTD, as does a local path that
        // merely contains a W3C-looking substring.
        (
            "pub-std-local.html",
            &b"<!DOCTYPE html PUBLIC \"-//W3C//DTD HTML 4.01//EN\" \"calibration.dtd\">\n<html></html>"[..],
        ),
        (
            "sys-local-w3path.html",
            &b"<!DOCTYPE html SYSTEM \"schemas/w3.org/TR/html4/calibration.dtd\">\n<html></html>"[..],
        ),
        (
            "sys-userinfo.html",
            &b"<!DOCTYPE html SYSTEM \"http://www.w3.org@example.com/TR/html4/strict.dtd\">\n<html></html>"[..],
        ),
        (
            "sys-query.html",
            &b"<!DOCTYPE html SYSTEM \"http://www.w3.org/TR/html4/strict.dtd?x=1\">\n<html></html>"[..],
        ),
    ] {
        let output = dir.path().join(name);
        fs::write(&output, contents).unwrap();
        for overwrite in [false, true] {
            let error = example.export_html(&output, overwrite).unwrap_err();
            assert_eq!(error.code, "destination-not-html", "{name}");
            assert_eq!(fs::read(&output).unwrap(), contents, "{name}");
        }
    }

    let inside = source.join("assets/new.html");
    let error = example.export_html(&inside, false).unwrap_err();
    assert_eq!(error.code, "destination-overlaps-source");
    assert!(!inside.exists());

    // Desktop exports a revised snapshot and can save a copy in the same session.
    let mut editor = Editor::new(Example::open(&archive, Mode::Strict).unwrap()).unwrap();
    let first_saved = dir.path().join("first-saved.example");
    editor.save(&first_saved, false).unwrap();
    let first_saved_contents = fs::read(&first_saved).unwrap();
    let saved = dir.path().join("saved.example");
    editor.save(&saved, false).unwrap();
    let saved_contents = fs::read(&saved).unwrap();
    let template = editor.current().template().to_json_string().unwrap();
    let revised = editor
        .revise(&template, editor.draft().unwrap(), &[])
        .unwrap();
    for path in [&archive, &saved] {
        let error = revised.current().export_html(path, true).unwrap_err();
        assert_eq!(error.code, "destination-overlaps-source");
    }
    // An earlier save in the same session is no longer the tracked latest
    // archive, but its package contents still make it non-HTML.
    let error = revised
        .current()
        .export_html(&first_saved, true)
        .unwrap_err();
    assert_eq!(error.code, "destination-not-html");
    assert_eq!(fs::read(&first_saved).unwrap(), first_saved_contents);
    #[cfg(windows)]
    {
        let alias = dir.path().join("COMPLETE.EXAMPLE");
        if alias.is_file() {
            let error = revised.current().export_html(&alias, true).unwrap_err();
            assert_eq!(error.code, "destination-overlaps-source");
        }
    }
    assert_eq!(fs::read(&archive).unwrap(), archive_contents);
    assert_eq!(fs::read(&saved).unwrap(), saved_contents);

    #[cfg(target_os = "linux")]
    {
        let link = dir.path().join("linked.html");
        std::os::unix::fs::symlink(&other, &link).unwrap();
        let error = revised.current().export_html(&link, true).unwrap_err();
        assert_eq!(error.code, "unsafe-path");
        assert_eq!(fs::read(&other).unwrap(), other_contents);
    }

    let previous = dir.path().join("previous.html");
    fs::write(
        &previous,
        b"\xef\xbb\xbf\n<!-- previous -->\n<!DOCTYPE HTML><html></html>",
    )
    .unwrap();
    let error = revised.current().export_html(&previous, false).unwrap_err();
    assert_eq!(error.code, "destination-exists");
    revised.current().export_html(&previous, true).unwrap();
    assert!(
        fs::read_to_string(&previous)
            .unwrap()
            .starts_with("<!doctype html>")
    );

    // A long leading comment or an XML prolog before the HTML document
    // element still counts as an existing HTML file (XHTML included).
    let long_comment = dir.path().join("long-comment.html");
    fs::write(
        &long_comment,
        format!(
            "<!--{}-->\n<!DOCTYPE html><html><head><title>T</title></head></html>",
            "x".repeat(1100)
        ),
    )
    .unwrap();
    let error = revised
        .current()
        .export_html(&long_comment, false)
        .unwrap_err();
    assert_eq!(error.code, "destination-exists");
    revised.current().export_html(&long_comment, true).unwrap();
    let xhtml = dir.path().join("previous.xhtml");
    fs::write(
        &xhtml,
        b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\"></html>",
    )
    .unwrap();
    revised.current().export_html(&xhtml, true).unwrap();

    // Doctype whitespace beyond a single space and UTF-16 HTML with a byte
    // order mark are existing HTML files too.
    for (name, contents) in [
        (
            "doctype-tab.html",
            b"<!DOCTYPE\thtml>\n<html><head><title>T</title></head></html>".to_vec(),
        ),
        (
            "doctype-newline.html",
            b"<!DOCTYPE\nhtml>\n<html><head><title>T</title></head></html>".to_vec(),
        ),
        (
            "prefixed.xhtml",
            b"<?xml version=\"1.0\"?>\n<x:html xmlns:x=\"http://www.w3.org/1999/xhtml\"></x:html>"
                .to_vec(),
        ),
        (
            "doctype-pi-xhtml.xhtml",
            b"<?xml version=\"1.0\"?>\n<!DOCTYPE html><?pi data?><html xmlns=\"http://www.w3.org/1999/xhtml\"></html>"
                .to_vec(),
        ),
        (
            "doctype-system-xhtml.xhtml",
            b"<?xml version=\"1.0\"?>\n<!DOCTYPE html SYSTEM \"a>b\"><html xmlns=\"http://www.w3.org/1999/xhtml\"></html>"
                .to_vec(),
        ),
        (
            "abrupt-comment.html",
            b"<!--><!DOCTYPE html><html></html>".to_vec(),
        ),
        (
            "bang-comment.html",
            b"<!-- c --!><!DOCTYPE html><html></html>".to_vec(),
        ),
        ("doctype-only.html", b"<!DOCTYPE html>".to_vec()),
        (
            "dtd-explicit-xhtml.xhtml",
            b"<!DOCTYPE html [<!ELEMENT html ANY>]>\n<html xmlns=\"http://www.w3.org/1999/xhtml\"></html>"
                .to_vec(),
        ),
        (
            "legacy-compat.html",
            b"<!DOCTYPE html SYSTEM \"about:legacy-compat\">\n<html></html>".to_vec(),
        ),
        (
            "html4-public.html",
            b"<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 4.01//EN\" \"http://www.w3.org/TR/html4/strict.dtd\">\n<html></html>"
                .to_vec(),
        ),
        (
            "html4-https.html",
            b"<!DOCTYPE html PUBLIC \"-//W3C//DTD HTML 4.01//EN\" \"https://www.w3.org/TR/html4/strict.dtd\">\n<html></html>"
                .to_vec(),
        ),
        (
            "html32.html",
            b"<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 3.2 Final//EN\">\n<html></html>".to_vec(),
        ),
        (
            "xhtml1-public.xhtml",
            b"<?xml version=\"1.0\"?>\n<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Strict//EN\" \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd\">\n<html xmlns=\"http://www.w3.org/1999/xhtml\"></html>"
                .to_vec(),
        ),
    ] {
        let output = dir.path().join(name);
        fs::write(&output, &contents).unwrap();
        let error = revised.current().export_html(&output, false).unwrap_err();
        assert_eq!(error.code, "destination-exists", "{name}");
        revised.current().export_html(&output, true).unwrap();
    }
    for (name, bom, little_endian) in [
        ("utf16le.html", [0xff, 0xfe], true),
        ("utf16be.html", [0xfe, 0xff], false),
    ] {
        let output = dir.path().join(name);
        let mut contents = bom.to_vec();
        for unit in "<!DOCTYPE html><html><head><title>T</title></head></html>".encode_utf16() {
            contents.extend(if little_endian {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            });
        }
        fs::write(&output, &contents).unwrap();
        let error = revised.current().export_html(&output, false).unwrap_err();
        assert_eq!(error.code, "destination-exists", "{name}");
        revised.current().export_html(&output, true).unwrap();
    }

    // A supplementary character split by the 64 KiB inspection boundary,
    // and UTF-16 without a byte order mark, are still existing HTML.
    for (name, bom, little_endian) in [
        ("utf16le-boundary.html", Some([0xff, 0xfe]), true),
        ("utf16be-boundary.html", Some([0xfe, 0xff]), false),
        ("utf16le-nobom.html", None, true),
        ("utf16be-nobom.html", None, false),
    ] {
        let output = dir.path().join(name);
        let head = "<!DOCTYPE html><html><head><title>T</title></head><body>";
        let text = if bom.is_some() {
            let chars = (65_534 - 2) / 2;
            format!(
                "{head}{}\u{1f600}</body></html>",
                "x".repeat(chars - head.len())
            )
        } else {
            format!("{head}hi</body></html>")
        };
        let mut contents = bom.map(|bom| bom.to_vec()).unwrap_or_default();
        for unit in text.encode_utf16() {
            contents.extend(if little_endian {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            });
        }
        fs::write(&output, &contents).unwrap();
        let error = revised.current().export_html(&output, false).unwrap_err();
        assert_eq!(error.code, "destination-exists", "{name}");
        revised.current().export_html(&output, true).unwrap();
    }

    let placeholder = dir.path().join("placeholder.html");
    fs::write(&placeholder, b"").unwrap();
    revised.current().export_html(&placeholder, true).unwrap();
    revised
        .current()
        .export_html(&dir.path().join("complete.html"), false)
        .unwrap();
}

#[test]
fn library_metadata_scan_isolates_failures_and_keeps_equal_ids_distinct() {
    let dir = tempfile::tempdir().unwrap();
    let source = complete_source(dir.path());
    let example = Example::open(&source, Mode::Strict).unwrap();
    let nested = dir.path().join("nested");
    fs::create_dir(&nested).unwrap();
    let first = dir.path().join("first.example");
    let second = nested.join("second.EXAMPLE");
    example.pack(&first, false).unwrap();
    example.pack(&second, false).unwrap();
    fs::write(dir.path().join("broken.example"), "not a package").unwrap();
    // Valid ZIP directory and manifest with an invalid document. Listing the
    // metadata must succeed without implying that the package can be opened.
    let partial = nested.join("metadata-only.example");
    {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(fs::File::create(&partial).unwrap());
        for name in ["manifest.json", "template.json", "document.json"] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            if name == "document.json" {
                zip.write_all(b"").unwrap();
            } else {
                zip.write_all(&fs::read(source.join(name)).unwrap())
                    .unwrap();
            }
        }
        zip.finish().unwrap();
    }
    #[cfg(target_os = "linux")]
    {
        let link = nested.join("loop");
        std::os::unix::fs::symlink(dir.path(), &link).unwrap();
        for source in [link.clone(), link.join("nested")] {
            let error = example::library::source_path(&source).unwrap_err();
            assert!(error.to_string().contains("symbolic link"), "{error}");
        }
    }
    let scan = example::library::scan(dir.path(), || false);
    assert_eq!(scan.skipped_links, usize::from(cfg!(target_os = "linux")));
    assert_eq!(scan.warning_count, 1, "{:?}", scan.warnings);
    assert_eq!(scan.entries.len(), 3);
    assert!(
        scan.entries
            .iter()
            .all(|item| item.manifest.id == example.manifest.id)
    );
    for path in [&first, &second, &partial] {
        assert!(scan.entries.iter().any(|entry| &entry.path == path));
    }
    assert!(!example::validate(&partial, Mode::Normal).valid());
    let cancel_source = dir.path().join("cancel-source");
    fs::create_dir(&cancel_source).unwrap();
    fs::copy(first, cancel_source.join("first.example")).unwrap();
    fs::copy(second, cancel_source.join("second.example")).unwrap();
    let checks = std::cell::Cell::new(0);
    let cancelled = example::library::scan(&cancel_source, || {
        let count = checks.get();
        checks.set(count + 1);
        count > 0
    });
    assert!(cancelled.cancelled);
    assert_eq!(cancelled.entries.len(), 1);
}

#[test]
fn html_export_chart_source_effective_defaults_and_binding_dedupe() {
    let dir = tempfile::tempdir().unwrap();
    let source = complete_source(dir.path());
    // Serial TCP timeouts omit their effective defaults from the wire.
    let template_path = source.join("template.json");
    let mut wire = read(&template_path);
    wire["tool_instances"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"tcp","tool":"serial",
            "setup":{"transport":"tcp","baud":115200}}));
    write(&template_path, &wire);
    let document_path = source.join("document.json");
    let mut document = read(&document_path);
    let voltage = document["identities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["target"] == "voltage")
        .unwrap()["id"]
        .clone();
    document["identities"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"tool-tcp","kind":"tool","target":"tcp"}));
    // Only a chart reference (plus the tool/step checks below): the
    // chart source must trace Voltage to its producing step inside the
    // chart section itself, not borrow text from an overview.
    document["components"] = json!([
        component(
            "chart-only",
            "chart-reference",
            json!({"chart_id":"chart-1","fields":["source","settings"],"note":""})
        ),
        component(
            "tcp-reference",
            "tool-reference",
            json!({"identity":"tool-tcp","fields":["setup"],"note":""})
        ),
        component(
            "output-both",
            "step-reference",
            json!({"identity":voltage,"fields":["arguments","bindings"],"note":""})
        ),
    ]);
    write(&document_path, &document);
    let example = Example::open(&source, Mode::Strict).unwrap();
    let path = dir.path().join("chart-only.html");
    example.export_html(&path, false).unwrap();
    let output = fs::read_to_string(path).unwrap();
    let chart_section = output
        .split("Chart reference")
        .nth(1)
        .unwrap()
        .split("Tool reference")
        .next()
        .unwrap();
    assert!(
        chart_section.contains("Output field: </span>Voltage (Fixed value 3.3)"),
        "{chart_section}"
    );
    // A custom empty X-axis title differs from the Iteration default and
    // is kept, matching the reader; the empty Y title is the default.
    assert!(chart_section.contains("X Axis"), "{chart_section}");
    assert!(
        chart_section.contains("Title: </span>(empty)"),
        "{chart_section}"
    );
    assert_eq!(
        chart_section.matches("(empty)").count(),
        1,
        "{chart_section}"
    );
    let tool_section = output.split("Tool reference").nth(1).unwrap();
    assert!(tool_section.contains("3000"), "{tool_section}");
    assert!(tool_section.contains("1000"), "{tool_section}");
    // Output data source is already in Arguments; selecting Bindings as
    // well must not repeat it as a second section.
    let step_section = output.split("Step reference").nth(1).unwrap();
    assert!(step_section.contains("Arguments"), "{step_section}");
    assert!(!step_section.contains("Data sources"), "{step_section}");
}

#[test]
fn html_export_bg_serial_bindings_tcp_setup_and_exact_for_step() {
    let dir = tempfile::tempdir().unwrap();
    let source = complete_source(dir.path());
    let template_path = source.join("template.json");
    let mut wire = read(&template_path);
    // TCP setup still stores the UART fields; only TCP fields are
    // effective. The I/O timeout is explicit and distinct from both
    // defaults so labels cannot be confused with the UART timeout.
    wire["tool_instances"].as_array_mut().unwrap().extend([
        json!({"id":"tcp","tool":"serial","setup":{"transport":"tcp","baud":115200,
            "data_bits":8,"parity":"none","stop_bits":1,"flow_control":"none",
            "timeout_ms":777,"io_timeout_ms":4567}}),
        json!({"id":"uart","tool":"serial","setup":{"transport":"serial","baud":9600,
            "timeout_ms":2222,"connect_timeout_ms":3333,"io_timeout_ms":4444}}),
    ]);
    wire["backgrounds"] = json!([{"id":"bg","tool_instance_id":"serial","limit_count":null}]);
    wire["workflow"]["interaction"]["enabled"] = json!(true);
    wire["workflow"]["steps"].as_array_mut().unwrap().extend([
        json!({"type":"set-variable","id":"set-payload","variable":"payload-data",
            "value":{"source":"literal","value":"hello"}}),
        json!({"type":"bg-interaction","id":"bg-send","background_id":"bg",
            "timeout_ms":null,
            "operation":{"kind":"command","command":"serial-send",
                "wait_for_completion":false,
                "arguments":{"tx_format":"text","tx_value":"hello"},
                "bindings":{"tx_value":{"source":"variable","variable":"payload-data"}}}}),
        json!({"type":"for","id":"loop-exact","variable":"i",
            "range":{"start":"0","stop":"2","step":"1.0000000000000001"},
            "steps":[{"type":"wait","id":"exact-wait","duration_ms":1}]}),
        json!({"type":"for","id":"loop-default","variable":"j",
            "range":{"start":"0","stop":"2","step":"+1.00"},
            "steps":[{"type":"wait","id":"default-wait","duration_ms":1}]}),
    ]);
    write(&template_path, &wire);
    let document_path = source.join("document.json");
    let mut document = read(&document_path);
    document["identities"].as_array_mut().unwrap().extend([
        json!({"id":"step-set-payload","kind":"step","target":"set-payload"}),
        json!({"id":"step-bg-send","kind":"step","target":"bg-send"}),
        json!({"id":"step-loop-exact","kind":"step","target":"loop-exact"}),
        json!({"id":"step-loop-default","kind":"step","target":"loop-default"}),
        json!({"id":"step-exact-wait","kind":"step","target":"exact-wait"}),
        json!({"id":"step-default-wait","kind":"step","target":"default-wait"}),
        json!({"id":"tool-tcp","kind":"tool","target":"tcp"}),
        json!({"id":"tool-uart","kind":"tool","target":"uart"}),
    ]);
    document["components"] = json!([
        component(
            "bg-args",
            "step-reference",
            json!({"identity":"step-bg-send","fields":["arguments"],"note":""})
        ),
        component(
            "bg-bindings",
            "step-reference",
            json!({"identity":"step-bg-send","fields":["bindings"],"note":""})
        ),
        component(
            "bg-both",
            "step-reference",
            json!({"identity":"step-bg-send","fields":["arguments","bindings"],"note":""})
        ),
        component(
            "overview",
            "workflow-overview",
            json!({"roots":[],"note":""})
        ),
        component(
            "tcp-reference",
            "tool-reference",
            json!({"identity":"tool-tcp","fields":["setup"],"note":""})
        ),
        component(
            "uart-reference",
            "tool-reference",
            json!({"identity":"tool-uart","fields":["setup"],"note":""})
        ),
    ]);
    write(&document_path, &document);
    let example = Example::open(&source, Mode::Strict).unwrap();
    let path = dir.path().join("bg.html");
    example.export_html(&path, false).unwrap();
    let output = fs::read_to_string(&path).unwrap();
    // Arguments alone must not leak the unselected DATA source through
    // the nested operation; bindings alone and both show it once.
    let sections: Vec<&str> = output.split("Step reference").skip(1).collect();
    assert_eq!(sections.len(), 3, "{output}");
    for (section, expected) in sections.iter().zip([0, 1, 1]) {
        let section = section.split("</section>").next().unwrap();
        assert_eq!(
            section.matches("payload-data").count(),
            expected,
            "{section}"
        );
    }
    let overview = output
        .split("Workflow overview")
        .nth(1)
        .unwrap()
        .split("</section>")
        .next()
        .unwrap();
    // Once from its definition, once as the bound source.
    assert_eq!(overview.matches("payload-data").count(), 2, "{overview}");
    // The exact increment differs from the default 1; +1.00 is it.
    assert!(overview.contains("Step 1.0000000000000001"), "{overview}");
    assert!(!overview.contains("step +1.00"), "{overview}");
    let tools: Vec<&str> = output.split("Tool reference").skip(1).collect();
    assert_eq!(tools.len(), 2, "{output}");
    let tcp = tools[0].split("</section>").next().unwrap();
    assert!(
        tcp.contains("TCP Connect Timeout (ms): </span>3000"),
        "{tcp}"
    );
    assert!(tcp.contains("TCP I/O Timeout (ms): </span>4567"), "{tcp}");
    for absent in [
        "115200",
        "Baud",
        "777",
        "connect_timeout_ms",
        "io_timeout_ms",
    ] {
        assert!(!tcp.contains(absent), "{absent} in {tcp}");
    }
    let uart = tools[1].split("</section>").next().unwrap();
    assert!(
        uart.contains("UART I/O Timeout (ms): </span>2222"),
        "{uart}"
    );
    assert!(uart.contains("9600"), "{uart}");
    for absent in ["3333", "4444", "TCP"] {
        assert!(!uart.contains(absent), "{absent} in {uart}");
    }
    // Traditional Chinese labels for the same TCP fields.
    let mut manifest = read(&source.join("manifest.json"));
    manifest["language"] = json!("zh-TW");
    write(&source.join("manifest.json"), &manifest);
    let example = Example::open(&source, Mode::Strict).unwrap();
    let zh_path = dir.path().join("bg-zh.html");
    example.export_html(&zh_path, false).unwrap();
    let zh = fs::read_to_string(&zh_path).unwrap();
    assert!(zh.contains("TCP 連線逾時（ms）：</span>3000"), "{zh}");
    assert!(zh.contains("TCP I/O 逾時（ms）：</span>4567"), "{zh}");
    assert!(zh.contains("步進 1.0000000000000001"), "{zh}");
}

#[test]
fn html_export_readable_reference_matrix_steps_and_overview() {
    let dir = tempfile::tempdir().unwrap();
    let source = complete_source(dir.path());
    let template_path = source.join("template.json");
    let mut wire = read(&template_path);
    wire["tool_instances"].as_array_mut().unwrap().extend([
        json!({"id":"supply","tool":"powers","setup":{}}),
        json!({"id":"scope","tool":"scopes","setup":{}}),
        json!({"id":"load","tool":"electronicload","setup":{}}),
        json!({"id":"bg-serial","tool":"serial","setup":{"transport":"serial","baud":9600}}),
    ]);
    wire["backgrounds"] = json!([{"id":"bg","tool_instance_id":"bg-serial","limit_count":null}]);
    wire["workflow"]["interaction"]["enabled"] = json!(true);
    wire["workflow"]["interaction"]["buffer"]["enabled"] = json!(true);
    wire["workflow"]["steps"].as_array_mut().unwrap().extend([
        json!({"type":"set-variable","id":"set-setpoint","variable":"setpoint",
            "value":{"source":"literal","value":3.3}}),
        json!({"type":"set-variable","id":"set-x","variable":"x",
            "value":{"source":"literal","value":1}}),
        json!({"type":"set-variable","id":"set-payload","variable":"payload",
            "value":{"source":"literal","value":"hello"}}),
        // Bound voltage: the overview must show the source alone, not
        // the stored 9.9 V it replaces.
        json!({"type":"tool-action","id":"set-output","target":"supply","action":"set-output",
            "arguments":{"channel":1,"voltage":9.9,"current":0.1},
            "bindings":{"voltage":{"source":"variable","variable":"setpoint"}}}),
        json!({"type":"tool-action","id":"receive","target":"serial","action":"receive",
            "arguments":{"receive_mode":"delimiter","delimiter_format":"hex",
                "delimiter_value":"0A","max_bytes":64,"expected_bytes":4,
                "idle_gap_ms":20,"fail_on_read_timeout":true,"enable_rx_text":true}}),
        json!({"type":"tool-action","id":"load-led","target":"load","action":"set-load",
            "arguments":{"mode":"CR-LED","resistance":10,"vdrop":1.2,"range":"low"}}),
        json!({"type":"tool-action","id":"load-cc","target":"load","action":"set-load",
            "arguments":{"mode":"CC","current":1,"range":"auto","rise_slew":0.5,"fall_slew":0.25}}),
        json!({"type":"tool-action","id":"scope-measure","target":"scope","action":"measure",
            "arguments":{"source_channel":[1,2],"item":"vpp","acquire_mode":"current",
                "trigger_timeout_ms":500,"trigger_poll_interval_ms":10}}),
        json!({"type":"tool-action","id":"scope-capture","target":"scope","action":"capture",
            "arguments":{"channels":"displayed","points":1000,"format":"png"}}),
        json!({"type":"tool-action","id":"scope-scale","target":"scope","action":"channel-scale",
            "arguments":{"channel":1,"volts_per_division":0.5,"volts":0.1}}),
        json!({"type":"tool-action","id":"scope-trigger","target":"scope","action":"trigger-edge",
            "arguments":{"source_channel":1,"level":1.5,"slope":"positive"}}),
        json!({"type":"if","id":"check","operator":"greater-than",
            "left":{"source":"variable","variable":"x"},
            "right":{"source":"literal","value":0},
            "then_steps":[{"type":"wait","id":"then-wait","duration_ms":1}],
            "else_steps":[]}),
        json!({"type":"show-message","id":"message","target":"message-2","fields":[
            {"kind":"text","text":"Voltage: ","newline":true},
            {"kind":"output","step_id":"voltage","pointer":"","newline":false}]}),
        json!({"type":"string-process","id":"extract","operation":"substring","arguments":{
            "input":{"source":"literal","value":"STATUS:PASS"},
            "start_index":{"source":"literal","value":7},
            "length":{"source":"literal","value":4}}}),
        json!({"type":"string-process","id":"join","operation":"concat","arguments":{
            "input":{"source":"literal","value":"PASS"},
            "append":{"source":"literal","value":"!"}}}),
        json!({"type":"string-process","id":"contains","operation":"contains","arguments":{
            "input":{"source":"literal","value":"STATUS:PASS"},
            "search":{"source":"literal","value":"PASS"}}}),
        json!({"type":"string-process","id":"replace","operation":"replace","arguments":{
            "input":{"source":"literal","value":"STATUS:PASS"},
            "search":{"source":"literal","value":"PASS"},
            "replacement":{"source":"literal","value":"OK"}}}),
        json!({"type":"byte-process","id":"decode",
            "operation":{"kind":"hex-to-number","byte_order":"msb-first",
                "number_format":"unsigned"},
            "arguments":{"input":{"source":"literal","value":"AA01"},
                "start_index":{"source":"literal","value":0},
                "byte_count":{"source":"literal","value":2}}}),
        json!({"type":"byte-process","id":"get-byte",
            "operation":{"kind":"get-byte"},
            "arguments":{"input":{"source":"literal","value":"AA01"},
                "byte_index":{"source":"literal","value":1}}}),
        json!({"type":"set-variable","id":"set-items","variable":"items",
            "value":{"source":"literal","value":[10,20]}}),
        json!({"type":"array-process","id":"pick","operation":"get-item","arguments":{
            "input":{"source":"variable","variable":"items"},
            "index":{"source":"literal","value":1}}}),
        json!({"type":"output","id":"stamp","name":"Stamp","page":"Results",
            "value":{"source":"timestamp"},
            "time_format":{"kind":"timestamp","include_date":true,
                "include_utc_offset":false}}),
        json!({"type":"for","id":"loop","variable":"i",
            "range":{"start":"0","stop":"2","step":"1"},
            "steps":[{"type":"wait","id":"loop-wait","duration_ms":1}]}),
        json!({"type":"background","id":"bg-on","background_id":"bg",
            "action":"worker-on","capture":false}),
        json!({"type":"bg-interaction","id":"bg-send","background_id":"bg","timeout_ms":null,
            "operation":{"kind":"command","command":"serial-send",
                "wait_for_completion":true,
                "arguments":{"tx_format":"text","tx_value":"stored"},
                "bindings":{"tx_value":{"source":"variable","variable":"payload"}}}}),
        json!({"type":"bg-interaction","id":"bg-plain","background_id":"bg","timeout_ms":null,
            "operation":{"kind":"command","command":"serial-send",
                "wait_for_completion":false,
                "arguments":{"tx_format":"text","tx_value":"plain"}}}),
        json!({"type":"bg-interaction","id":"bg-buffer","background_id":"bg","timeout_ms":null,
            "operation":{"kind":"get-buffer-data","read_mode":"pop",
                "selection":{"kind":"all"}}}),
        json!({"type":"bg-interaction","id":"bg-latest","background_id":"bg","timeout_ms":null,
            "operation":{"kind":"get-latest"}}),
    ]);
    write(&template_path, &wire);
    let document_path = source.join("document.json");
    let mut document = read(&document_path);
    let identities: Vec<Value> = [
        "set-setpoint",
        "set-x",
        "set-payload",
        "set-output",
        "receive",
        "load-led",
        "load-cc",
        "scope-measure",
        "scope-capture",
        "scope-scale",
        "scope-trigger",
        "check",
        "then-wait",
        "message",
        "extract",
        "join",
        "contains",
        "replace",
        "decode",
        "get-byte",
        "set-items",
        "pick",
        "stamp",
        "loop",
        "loop-wait",
        "bg-on",
        "bg-send",
        "bg-plain",
        "bg-buffer",
        "bg-latest",
    ]
    .iter()
    .map(|target| json!({"id":format!("step-{target}"),"kind":"step","target":target}))
    .chain(
        ["supply", "scope", "load", "bg-serial"]
            .iter()
            .map(|target| json!({"id":format!("tool-{target}"),"kind":"tool","target":target})),
    )
    .collect();
    document["identities"]
        .as_array_mut()
        .unwrap()
        .extend(identities);
    let reference = |id: &str, target: &str, fields: Value| {
        component(
            id,
            "step-reference",
            json!({"identity":format!("step-{target}"),"fields":fields,"note":""}),
        )
    };
    let wait_identity = document["identities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["target"] == "wait")
        .unwrap()["id"]
        .clone();
    document["components"] = json!([
        // No bindings anywhere: no placeholder data-source row.
        component(
            "wait-bindings",
            "step-reference",
            json!({"identity":wait_identity,"fields":["bindings"],"note":""})
        ),
        reference("receive-bindings", "receive", json!(["bindings"])),
        reference("loop-bindings", "loop", json!(["bindings"])),
        reference("bg-bindings", "bg-on", json!(["bindings"])),
        reference("latest-bindings", "bg-latest", json!(["bindings"])),
        reference("plain-bindings", "bg-plain", json!(["bindings"])),
        reference(
            "message-both",
            "message",
            json!(["target", "arguments", "bindings"])
        ),
        reference("check-both", "check", json!(["arguments", "bindings"])),
        reference("receive-args", "receive", json!(["arguments"])),
        reference("extract-args", "extract", json!(["arguments"])),
        reference("decode-args", "decode", json!(["arguments"])),
        reference("stamp-args", "stamp", json!(["arguments"])),
        component(
            "overview",
            "workflow-overview",
            json!({"roots":[],"note":""})
        ),
    ]);
    write(&document_path, &document);
    let mut manifest = read(&source.join("manifest.json"));
    manifest["required_tools"] = json!(["electronicload", "powers", "scopes", "serial"]);
    write(&source.join("manifest.json"), &manifest);
    let example = Example::open(&source, Mode::Strict).unwrap();
    let path = dir.path().join("matrix.html");
    example.export_html(&path, false).unwrap();
    let output = fs::read_to_string(&path).unwrap();
    let sections: Vec<&str> = output
        .split("Step reference")
        .skip(1)
        .map(|section| section.split("</section>").next().unwrap())
        .collect();
    assert_eq!(sections.len(), 12, "{output}");
    for section in &sections[..6] {
        assert!(!section.contains("Data sources"), "{section}");
        assert!(!section.contains("(no value)"), "{section}");
    }
    // Show-message target is a message window, fields keep newline
    // flags, and selecting both fields does not repeat output fields.
    let message = sections[6];
    assert!(message.contains("Message 2"), "{message}");
    assert!(!message.contains("Reference unavailable"), "{message}");
    assert!(
        message.contains("Text: Voltage:  · Newline after this field: On"),
        "{message}"
    );
    assert!(
        message.contains("Newline after this field: Off"),
        "{message}"
    );
    assert!(!message.contains("Data sources"), "{message}");
    assert_eq!(
        message.matches("Newline after this field").count(),
        2,
        "{message}"
    );
    // Condition operands appear once when both fields are selected.
    let check = sections[7];
    assert!(!check.contains("Data sources"), "{check}");
    assert_eq!(check.matches("the value of variable").count(), 1, "{check}");
    assert!(
        check.contains("&quot;x&quot; &gt; Fixed value 0"),
        "{check}"
    );
    // Label and enumeration spot checks (editor wording, no raw keys).
    for expected in [
        "Receive Mode: </span>Until Delimiter",
        "RX Delimiter Format: </span>Hex Byte String",
        "Start Index: </span>Fixed value 7",
        "Append: Fixed value !",
        "Search: Fixed value PASS",
        "Replacement: Fixed value OK",
        "Byte Order: </span>MSB First (Big Endian)",
        "Number Format: </span>Unsigned",
        "Byte Index: Fixed value 1",
        "Byte Count: </span>Fixed value 2",
        "Include Date: </span>On",
        "Include UTC Offset: </span>Off",
        "Vdrop: 1.2 V",
        "Rise slew: 0.5",
        "Fall slew: 0.25",
        "Range: Low",
        "Measurement Item: Vp-p",
        "Volts per Division: 0.5 V",
        "Level (V): 1.5",
        "Slope: Positive",
        "Index: Fixed value 1",
    ] {
        assert!(output.contains(expected), "missing {expected:?}");
    }
    for absent in [
        "receive_mode",
        "expected_bytes",
        "idle_gap_ms",
        "trigger_timeout_ms",
        "acquire_mode",
        "byte_order",
        "number_format",
        "start_index",
        "byte_count",
        "time_format",
        "include_date",
        "rise_slew",
        "greater-than",
        "message-2",
        // Stored residues from other modes/actions do not run and
        // are not taught: delimiter-mode expected/idle values, and
        // scopes parameters belonging to other actions.
        "Expected RX Bytes",
        "Idle Gap (ms)",
        "Acquire Mode",
        "Trigger Timeout (ms)",
        "Channels Mode",
        "Image Format",
        "Offset (V)",
    ] {
        assert!(!output.contains(absent), "unexpected {absent:?}");
    }
    // Overview: bound values show sources alone; capture off, read
    // mode, wait-for-completion and newline flags are explicit.
    let overview = output
        .split("Workflow overview")
        .nth(1)
        .unwrap()
        .split("</section>")
        .next()
        .unwrap();
    assert!(
        overview.contains("Voltage: the value of variable &quot;setpoint&quot;"),
        "{overview}"
    );
    assert!(!overview.contains("9.9"), "{overview}");
    assert!(
        overview.contains("TX Data: the value of variable &quot;payload&quot;"),
        "{overview}"
    );
    assert!(!overview.contains("stored"), "{overview}");
    assert!(overview.contains("Wait for Completion: On"), "{overview}");
    assert!(overview.contains("Wait for Completion: Off"), "{overview}");
    assert!(overview.contains("Simultaneous Capture: Off"), "{overview}");
    assert!(
        overview.contains("Read Mode: Pop (remove data)"),
        "{overview}"
    );
    assert!(overview.contains("Message 2"), "{overview}");
    assert!(
        overview.contains("Newline after this field: On"),
        "{overview}"
    );
}

#[test]
fn html_export_readable_reference_matrix_setup_and_charts() {
    let dir = tempfile::tempdir().unwrap();
    let source = complete_source(dir.path());
    let template_path = source.join("template.json");
    let mut wire = read(&template_path);
    wire["tool_instances"].as_array_mut().unwrap().extend([
        json!({"id":"supply","tool":"powers","setup":{"protection":{"channels":[
            {"channel":1,"ovp_voltage":5,"ocp":"off","ocp_delay":0.1,
             "ocp_delay_trigger":"cc-transition"}]}}}),
        json!({"id":"scope","tool":"scopes","setup":{
            "acquisition":{"acquisition_type":"average","average_count":16},
            "channels":[{"channel":2,"coupling":"dc","probe_ratio":10,
                "bandwidth_limit":true,"invert":false,"units":"amp"}]}}),
        // Auto range hides the stored manual range; the omitted custom
        // sample count is effectively 1, the overflow flag is not
        // restored.
        json!({"id":"meter-auto","tool":"meters","setup":{
            "measurement":"voltage-dc","range_mode":"auto","manual_range":99,
            "nplc":1,"auto_zero":"on","dcv_input_impedance":"ten-megohm",
            "vm_comp_slope":"pos","trigger_mode":"external-custom",
            "hw_trigger_slope":"neg","hw_trigger_delay_s":0.001,
            "buffer_drain_size":100}}),
        json!({"id":"meter-manual","tool":"meters","setup":{
            "measurement":"current-dc","range_mode":"manual","manual_range":3,
            "nplc":1,"auto_zero":"off","current_terminal":10,
            "trigger_mode":"software"}}),
        json!({"id":"load","tool":"electronicload","setup":{
            "protection":{"software_current_enabled":true,
                "software_current_limit":2,"software_current_delay":0.5,
                "software_power_limit":50,"software_power_delay":1,
                "hardware_power_limit":60},
            "average":8,"von":{"voltage":1.5,"latch":"on"}}}),
    ]);
    wire["backgrounds"] = json!([{"id":"bg","tool_instance_id":"meter-manual","limit_count":null,"timer_interval_ms":1000}]);
    wire["workflow"]["steps"].as_array_mut().unwrap().extend([
        json!({"type":"output","id":"current","name":"Current","page":"Results",
            "value":{"source":"literal","value":0.5}}),
        json!({"type":"output","id":"other-voltage","name":"OtherVoltage","page":"Other",
            "value":{"source":"literal","value":1}}),
    ]);
    // Scatter chart with every setting at its default; a histogram
    // with custom bins; two untitled charts; a background chart.
    let axis = |title: &str, grid: bool| {
        json!({"title":title,"min":null,"max":null,"interval":null,
            "show_labels":true,"show_ticks":true,"show_major_grid":grid})
    };
    let chart = |id: &str, title: &str, page: Option<&str>, outputs: Value, kind: &str| {
        let mut chart = json!({
            "id":id,"title":title,"outputs":outputs,"type":kind,
            "scatter_x_output":null,
            "scatter":{"display":"markers","marker_size":4.0,"line_width":2.0},
            "line":{"series":{}},"marker_styles":{},"series_colors":{},
            "show_legend":true,"legend_position":"top","image_background":"light",
            "show_all_raw_data":false,"zoom":{"enabled":false,"show_slider":true},
            "x_axis":axis("Iteration", false),"y_axis":axis("", true),
            "combo":{"series":{},"right_axis":axis("", false)},
            "histogram":{"mode":"auto","value":null,"show_normal_curve":false,
                "mean":null,"std_dev":null},
            "box_plot":{"show_outliers":true}});
        if let Some(page) = page {
            chart["page"] = json!(page);
        }
        chart
    };
    let mut scatter = chart(
        "scatter-1",
        "Scatter",
        Some("Results"),
        json!(["Voltage"]),
        "scatter",
    );
    scatter["scatter_x_output"] = json!("Current");
    let mut histogram = chart(
        "hist-1",
        "Histogram",
        Some("Results"),
        json!(["Voltage"]),
        "histogram",
    );
    histogram["histogram"] = json!({"mode":"count","value":10,
        "show_normal_curve":true,"mean":3.3,"std_dev":0.1});
    histogram["show_legend"] = json!(false);
    histogram["image_background"] = json!("dark");
    histogram["show_all_raw_data"] = json!(true);
    histogram["zoom"] = json!({"enabled":true,"show_slider":false});
    let mut background = chart("bg-chart", "Background", None, json!(["value"]), "line");
    background["source"] = json!({"kind":"background","background_id":"bg",
        "field":"value","x_axis":"timestamp"});
    background["x_axis"] = axis("Timestamp", false);
    wire["output_views"]["charts"] = json!([
        scatter,
        histogram,
        chart(
            "untitled-1",
            "",
            Some("Results"),
            json!(["Voltage"]),
            "line"
        ),
        chart(
            "untitled-2",
            "",
            Some("Other"),
            json!(["OtherVoltage"]),
            "line"
        ),
        background,
    ]);
    write(&template_path, &wire);
    let document_path = source.join("document.json");
    let mut document = read(&document_path);
    document["identities"].as_array_mut().unwrap().extend(
        ["supply", "scope", "meter-auto", "meter-manual", "load"]
            .iter()
            .map(|target| json!({"id":format!("tool-{target}"),"kind":"tool","target":target}))
            .chain(["current", "other-voltage"].iter().map(
                |target| json!({"id":format!("step-{target}"),"kind":"step","target":target}),
            )),
    );
    let tool_reference = |id: &str, target: &str| {
        component(
            id,
            "tool-reference",
            json!({"identity":format!("tool-{target}"),"fields":["setup"],"note":""}),
        )
    };
    let chart_reference = |id: &str, fields: Value| {
        component(
            id,
            "chart-reference",
            json!({"chart_id":id,"fields":fields,"note":""}),
        )
    };
    document["components"] = json!([
        tool_reference("supply-ref", "supply"),
        tool_reference("scope-ref", "scope"),
        tool_reference("meter-auto-ref", "meter-auto"),
        tool_reference("meter-manual-ref", "meter-manual"),
        tool_reference("load-ref", "load"),
        chart_reference("scatter-1", json!(["settings"])),
        chart_reference("hist-1", json!(["settings"])),
        chart_reference("untitled-1", json!(["title"])),
        chart_reference("untitled-2", json!(["title"])),
        chart_reference("bg-chart", json!(["source"])),
    ]);
    write(&document_path, &document);
    let mut manifest = read(&source.join("manifest.json"));
    manifest["required_tools"] = json!(["electronicload", "meters", "powers", "scopes", "serial"]);
    write(&source.join("manifest.json"), &manifest);
    let example = Example::open(&source, Mode::Strict).unwrap();
    let path = dir.path().join("setup-charts.html");
    example.export_html(&path, false).unwrap();
    let output = fs::read_to_string(&path).unwrap();
    for expected in [
        // Powers / scopes channel records use editor labels.
        "Protection Setup",
        "OVP Voltage (V): </span>5",
        "OCP: </span>Off",
        "OCP Delay (s): </span>0.1",
        "OCP Delay Trigger: </span>CC Transition",
        "Acquisition Setup",
        "Acquisition Type: </span>Average",
        "Average Count: </span>16",
        "Channel Configuration",
        "Input Coupling: </span>DC",
        "Probe Ratio: </span>10",
        "Bandwidth Limit: </span>On",
        "Waveform Invert: </span>Off",
        "Channel Units: </span>Amp",
        // Meters setup labels, enumerations and restored defaults.
        "Input Impedance: </span>10 MΩ",
        "VM Comp Slope: </span>Positive",
        "Hardware Trigger Slope: </span>Negative",
        "Hardware Trigger Delay (s): </span>0.001",
        "Sample Count: </span>1",
        "Buffer Drain Size (optional): </span>100",
        "Range Mode: </span>Manual 3 A",
        "Current Terminal (optional): </span>10 A terminal",
        // Electronic load protection and VON.
        "Software overcurrent protection: </span>On",
        "Software current limit: </span>2",
        "Software power delay: </span>1",
        "Hardware power limit: </span>60",
        "Average count: </span>8",
        "VON threshold: </span>1.5 V",
        "VON latch: </span>On",
        // Scatter X traces to its producing step; custom histogram
        // settings stay; untitled charts are qualified by source.
        "X source: </span>Current (Fixed value 0.5)",
        "Bins: </span>Count",
        "Show normal curve: </span>On",
        "Background: </span>Dark",
        "Untitled chart (Results · Voltage)",
        "Untitled chart (Other · OtherVoltage)",
        // Background chart source field and X axis are labelled.
        "Output field: </span>Value",
        "X Axis: </span>Timestamp",
    ] {
        assert!(output.contains(expected), "missing {expected:?}");
    }
    for absent in [
        // Auto range hides the stored manual range; the overflow risk
        // flag is never restored; raw setup keys never appear.
        "99",
        "Allow Buffer Overflow Risk",
        "dcv_input_impedance",
        "ten-megohm",
        "vm_comp_slope",
        "hw_trigger_delay_s",
        "buffer_drain_size",
        "ocp_delay_trigger",
        "cc-transition",
        "acquisition_type",
        "average_count",
        "software_current_limit",
        "rx_hex",
    ] {
        assert!(!output.contains(absent), "unexpected {absent:?}");
    }
    // Legend, raw data and zoom do not apply to a histogram, so the
    // stored non-default values stay out of its section.
    let histogram_section = output
        .split("Chart reference")
        .nth(2)
        .unwrap()
        .split("</section>")
        .next()
        .unwrap();
    for absent in ["Show legend", "Show All Raw Data", "Zoom"] {
        assert!(
            !histogram_section.contains(absent),
            "{absent} in {histogram_section}"
        );
    }
    // The scatter chart's stored "Iteration" X title is custom (its
    // X source is Current), so it stays; the rest is default.
    let scatter_section = output
        .split("Chart reference")
        .nth(1)
        .unwrap()
        .split("</section>")
        .next()
        .unwrap();
    for absent in [
        "Show legend",
        "Show All Raw Data",
        "Zoom",
        "Y Axis",
        "Marker size",
        "Histogram",
    ] {
        assert!(
            !scatter_section.contains(absent),
            "{absent} in {scatter_section}"
        );
    }
    assert!(
        scatter_section.contains("Chart type: </span>XY Scatter"),
        "{scatter_section}"
    );
    assert!(
        scatter_section.contains("X Axis: </span><ul")
            && scatter_section.contains("Title: </span>Iteration"),
        "{scatter_section}"
    );
}

#[test]
fn html_export_readable_reference_full_matrix() {
    let dir = tempfile::tempdir().unwrap();
    let source = complete_source(dir.path());
    let meters = |measurement: &str, range_mode: &str, extra: Value| {
        let mut setup = json!({"measurement":measurement,"range_mode":range_mode,
            "manual_range":null,"nplc":1,"auto_zero":"on",
            "dcv_input_impedance":null,"current_terminal":null});
        for (key, value) in extra.as_object().unwrap() {
            setup[key] = value.clone();
        }
        setup
    };
    let tools = json!([
        {"id":"meter-a","tool":"meters","setup":meters("voltage-dc","manual",json!({"manual_range":10,"nplc":0.2,"auto_zero":"once","dcv_input_impedance":"ten-megohm","vm_comp_slope":"pos","trigger_mode":"external","hw_trigger_slope":"pos","hw_trigger_delay_s":0.5}))},
        {"id":"meter-b","tool":"meters","setup":meters("current-dc","auto",json!({"manual_range":99,"auto_zero":"off","current_terminal":3,"vm_comp_slope":"neg","trigger_mode":"software-custom","hw_trigger_slope":"neg","hw_trigger_delay_s":0.25,"buffer_drain_size":4,"allow_buffer_overflow_risk":true}))},
        {"id":"meter-c","tool":"meters","setup":meters("voltage-dc","auto",json!({"dcv_input_impedance":"auto","trigger_mode":"immediate-custom","sample_count":5}))},
        {"id":"meter-d","tool":"meters","setup":meters("current-dc","manual",json!({"manual_range":3,"current_terminal":10,"trigger_mode":"external-custom","sample_count":2,"hw_trigger_slope":"neg","hw_trigger_delay_s":0}))},
        {"id":"meter-e","tool":"meters","setup":meters("voltage-dc","auto",json!({"dcv_input_impedance":"default","trigger_mode":"immediate"}))},
        {"id":"meter-f","tool":"meters","setup":meters("voltage-dc","auto",json!({}))},
        {"id":"supply-a","tool":"powers","setup":{"protection":{"channels":[
            {"channel":1,"ovp_voltage":5.5,"ocp":"on","ocp_delay":0.05,"ocp_delay_trigger":"setting-change"},
            {"channel":2,"ocp":"off","ocp_delay_trigger":"cc-transition"}]}}},
        {"id":"supply-b","tool":"powers","display_name":"Bench","setup":{}},
        {"id":"supply-c","tool":"powers","display_name":"Bench","setup":{}},
        {"id":"scope-a","tool":"scopes","setup":{"acquisition":{"acquisition_type":"average","average_count":16},
            "channels":[{"channel":1,"coupling":"ac","probe_ratio":10,"bandwidth_limit":true,"invert":true,"units":"volt"},
                        {"channel":2,"coupling":"dc","probe_ratio":1,"bandwidth_limit":false,"invert":false,"units":"amp"}]}},
        {"id":"scope-b","tool":"scopes","setup":{"acquisition":{"acquisition_type":"normal"}}},
        {"id":"scope-c","tool":"scopes","setup":{"acquisition":{"acquisition_type":"high_resolution"}}},
        {"id":"scope-d","tool":"scopes","setup":{"acquisition":{"acquisition_type":"peak"}}},
        {"id":"serial-a","tool":"serial","setup":{"transport":"serial","baud":9600,"data_bits":7,"parity":"odd","stop_bits":2,"flow_control":"software","timeout_ms":2222,"connect_timeout_ms":3333,"io_timeout_ms":4444}},
        {"id":"serial-b","tool":"serial","setup":{"transport":"tcp","baud":115200,"connect_timeout_ms":4500}},
        {"id":"serial-c","tool":"serial","setup":{"transport":"serial","baud":57600,"data_bits":5,"parity":"even","stop_bits":1,"flow_control":"hardware","timeout_ms":0}},
        {"id":"serial-d","tool":"serial","setup":{"transport":"tcp","baud":115200}},
        {"id":"load-a","tool":"electronicload","setup":{"protection":{"software_current_enabled":true,"software_current_limit":2,"software_current_delay":0.5,"software_power_limit":50,"software_power_delay":1,"hardware_power_limit":60},"average":8,"von":{"voltage":1.5,"latch":"on"}}},
        {"id":"load-b","tool":"electronicload","setup":{"protection":{"software_current_enabled":false},"von":{"voltage":0,"latch":"off"}}},
        {"id":"load-c","tool":"electronicload","setup":{}},
        {"id":"wavegen-a","tool":"wavegen","setup":{}},
        {"id":"custom-a","tool":"custom-tool","setup":{}},
        {"id":"meter-bg","tool":"meters","setup":meters("voltage-dc","auto",json!({}))},
        {"id":"meter-bg2","tool":"meters","setup":meters("voltage-dc","auto",json!({}))},
        {"id":"scope-bg","tool":"scopes","setup":{}},
        {"id":"serial-bg","tool":"serial","setup":{"transport":"serial","baud":115200}}
    ]);
    let lit = |value: Value| json!({"source":"literal","value":value});
    let var = |name: &str| json!({"source":"variable","variable":name});
    let out_ref = |step: &str, pointer: &str| json!({"source":"step-output","step_id":step,"pointer":pointer});
    let mut steps: Vec<Value> = vec![
        json!({"type":"set-variable","id":"set-num","variable":"setpoint","value":lit(json!(3.3))}),
        json!({"type":"set-variable","id":"set-text","variable":"payload","value":lit(json!("hello <&>"))}),
        json!({"type":"set-variable","id":"set-bool","variable":"flag","value":lit(json!(false))}),
        json!({"type":"set-variable","id":"set-null","variable":"nothing","value":lit(Value::Null)}),
        json!({"type":"set-variable","id":"set-obj","variable":"record","value":lit(json!({"voltage":1,"custom_flag":true,"nested":{"enabled":false}}))}),
        json!({"type":"set-variable","id":"set-arr","variable":"items","value":lit(json!([10,20]))}),
        json!({"type":"set-variable","id":"set-empty","variable":"blank","value":lit(json!(""))}),
        json!({"type":"tool-action","id":"meter-measure","target":"meter-f","action":"measure","arguments":{}}),
        json!({"type":"tool-action","id":"meter-measure-2","target":"meter-f","action":"measure","arguments":{}}),
    ];
    for (index, operator) in ["add", "subtract", "multiply", "divide"].iter().enumerate() {
        steps.push(json!({"type":"set-variable","id":format!("expr-{index}"),"variable":format!("calc{index}"),
            "value":{"source":"expression","left":var("setpoint"),"operator":operator,"right":lit(json!(2))}}));
    }
    for (index, operator) in ["round", "floor", "ceil", "trunc"].iter().enumerate() {
        steps.push(json!({"type":"set-variable","id":format!("unary-{index}"),"variable":format!("rounded{index}"),
            "value":{"source":"expression","left":out_ref("meter-measure","/value"),"operator":operator}}));
    }
    steps.extend([
        json!({"type":"set-variable","id":"set-elapsed","variable":"elapsed","value":{"source":"elapsed-time"}}),
        json!({"type":"set-variable","id":"set-stamp","variable":"stamp","value":{"source":"timestamp"}}),
        json!({"type":"tool-action","id":"power-set","target":"supply-a","action":"set-output","arguments":{"channel":1,"voltage":5,"current":0.2}}),
        json!({"type":"tool-action","id":"power-set-bound","target":"supply-b","action":"set-output","arguments":{"channel":2,"voltage":9.9},
            "bindings":{"voltage":var("setpoint"),"current":{"source":"expression","left":lit(json!(0.1)),"operator":"multiply","right":lit(json!(2))}}}),
        json!({"type":"tool-action","id":"power-prot-all","target":"supply-a","action":"protection-status","arguments":{"channel":"all"}}),
        json!({"type":"tool-action","id":"power-prot-2","target":"supply-a","action":"protection-status","arguments":{"channel":2}}),
        json!({"type":"tool-action","id":"power-measure","target":"supply-a","action":"measure","arguments":{"channel":1}}),
        json!({"type":"tool-action","id":"power-on","target":"supply-a","action":"output-on","arguments":{"channel":1}}),
        json!({"type":"tool-action","id":"power-off","target":"supply-a","action":"output-off","arguments":{"channel":2}}),
        json!({"type":"tool-action","id":"scope-display-on","target":"scope-a","action":"channel-display","arguments":{"channel":1,"on":true}}),
        json!({"type":"tool-action","id":"scope-display-off","target":"scope-a","action":"channel-display","arguments":{"channel":2,"off":true}}),
        json!({"type":"tool-action","id":"scope-scale","target":"scope-a","action":"channel-scale","arguments":{"channel":1,"volts_per_division":0.5}}),
        json!({"type":"tool-action","id":"scope-offset","target":"scope-a","action":"channel-offset","arguments":{"channel":1,"volts":-0.25}}),
        json!({"type":"tool-action","id":"scope-hscale","target":"scope-a","action":"timebase-scale","arguments":{"seconds_per_division":0.001}}),
        json!({"type":"tool-action","id":"scope-hpos","target":"scope-a","action":"timebase-position","arguments":{"seconds":0}}),
    ]);
    for (index, slope) in ["positive", "negative", "either", "alternate"]
        .iter()
        .enumerate()
    {
        steps.push(json!({"type":"tool-action","id":format!("scope-trigger-{index}"),"target":"scope-a","action":"trigger-edge",
            "arguments":{"source_channel":1,"level":1.5,"slope":slope}}));
    }
    for (index, item) in [
        "frequency",
        "period",
        "vpp",
        "vrms",
        "vmax",
        "vmin",
        "vavg",
        "amplitude",
        "rise_time",
        "fall_time",
        "duty_cycle",
        "mean",
        "rms",
        "count",
        "width",
    ]
    .iter()
    .enumerate()
    {
        steps.push(json!({"type":"tool-action","id":format!("scope-measure-{index}"),"target":"scope-a","action":"measure",
            "arguments":{"channel":1,"item":item}}));
    }
    steps.extend([
        json!({"type":"tool-action","id":"scope-capture","target":"scope-a","action":"capture","arguments":{"channel":[1,2],"points":1000}}),
        json!({"type":"tool-action","id":"scope-capture-bound","target":"scope-a","action":"capture","arguments":{"channel":[1],"points":500},
            "bindings":{"channel":{"source":"literal","value":[1,2]}}}),
        json!({"type":"tool-action","id":"scope-shot-png","target":"scope-a","action":"screenshot","arguments":{"format":"png"}}),
        json!({"type":"tool-action","id":"scope-shot-bmp","target":"scope-a","action":"screenshot","arguments":{"format":"bmp"}}),
        json!({"type":"tool-action","id":"scope-shot-bmp8","target":"scope-a","action":"screenshot","arguments":{"format":"bmp8bit"}}),
        json!({"type":"tool-action","id":"scope-auto-empty","target":"scope-a","action":"autoscale","arguments":{}}),
        json!({"type":"tool-action","id":"scope-auto-full","target":"scope-a","action":"autoscale","arguments":{"source_channel":[1,2],"acquire_mode":"normal","channels":"all"}}),
        json!({"type":"tool-action","id":"scope-auto-current","target":"scope-a","action":"autoscale","arguments":{"acquire_mode":"current","channels":"displayed"}}),
        json!({"type":"tool-action","id":"scope-single-empty","target":"scope-a","action":"single-wait","arguments":{}}),
        json!({"type":"tool-action","id":"scope-single-full","target":"scope-a","action":"single-wait","arguments":{"trigger_timeout_ms":5000,"trigger_poll_interval_ms":100}}),
        json!({"type":"tool-action","id":"serial-send-text","target":"serial-a","action":"send","arguments":{"tx_format":"text","tx_value":"AT\r\n"}}),
        json!({"type":"tool-action","id":"serial-send-hex","target":"serial-a","action":"send","arguments":{"tx_format":"hex-byte","tx_value":65}}),
        json!({"type":"tool-action","id":"serial-send-bound","target":"serial-a","action":"send","arguments":{"tx_format":"text","tx_value":"stored"},
            "bindings":{"tx_value":var("payload")}}),
        json!({"type":"tool-action","id":"serial-send-file","target":"serial-a","action":"send-file","arguments":{"path":"resources/command.bin"}}),
        json!({"type":"tool-action","id":"serial-recv-single","target":"serial-a","action":"receive","arguments":{"receive_mode":"single","max_bytes":1024,"fail_on_read_timeout":false,"enable_rx_text":false}}),
        json!({"type":"tool-action","id":"serial-recv-delim","target":"serial-a","action":"receive","arguments":{"receive_mode":"delimiter","delimiter_format":"hex","delimiter_value":"0A","max_bytes":64,"fail_on_read_timeout":true,"enable_rx_text":true}}),
        json!({"type":"tool-action","id":"serial-recv-fixed","target":"serial-a","action":"receive","arguments":{"receive_mode":"fixed","expected_bytes":4}}),
        json!({"type":"tool-action","id":"serial-recv-idle","target":"serial-a","action":"receive","arguments":{"receive_mode":"idle","idle_gap_ms":20,"max_bytes":64}}),
        json!({"type":"tool-action","id":"serial-query-delim","target":"serial-a","action":"query","arguments":{"tx_format":"text","tx_value":"READ?","receive_mode":"delimiter","delimiter_format":"text","delimiter_value":"\r\n","max_bytes":64,"fail_on_read_timeout":true}}),
        json!({"type":"tool-action","id":"serial-query-fixed","target":"serial-a","action":"query","arguments":{"tx_format":"hex-byte","tx_value":66,"receive_mode":"fixed","expected_bytes":2}}),
        json!({"type":"tool-action","id":"serial-query-idle","target":"serial-a","action":"query","arguments":{"tx_format":"text","tx_value":"Q","receive_mode":"idle","idle_gap_ms":10}}),
        json!({"type":"tool-action","id":"load-cc","target":"load-a","action":"set-load","arguments":{"mode":"CC","current":1,"range":"auto","rise_slew":0.5,"fall_slew":0.25}}),
        json!({"type":"tool-action","id":"load-cv","target":"load-a","action":"set-load","arguments":{"mode":"CV","voltage":5,"range":"low"}}),
        json!({"type":"tool-action","id":"load-cr","target":"load-a","action":"set-load","arguments":{"mode":"CR","resistance":10,"range":"high"}}),
        json!({"type":"tool-action","id":"load-cw","target":"load-a","action":"set-load","arguments":{"mode":"CW","power":20}}),
        json!({"type":"tool-action","id":"load-led","target":"load-a","action":"set-load","arguments":{"mode":"CR-LED","resistance":10,"vdrop":1.2,"range":"low"}}),
        json!({"type":"tool-action","id":"load-bound","target":"load-a","action":"set-load","arguments":{"mode":"CC","range":"auto"},
            "bindings":{"current":out_ref("meter-measure","/value"),"rise_slew":{"source":"elapsed-time"},"fall_slew":{"source":"literal","value":0.1}}}),
        json!({"type":"tool-action","id":"load-input-on","target":"load-a","action":"input-on","arguments":{}}),
        json!({"type":"tool-action","id":"load-input-off","target":"load-a","action":"input-off","arguments":{}}),
        json!({"type":"tool-action","id":"load-measure","target":"load-a","action":"measure","arguments":{}}),
        json!({"type":"tool-action","id":"load-input-state","target":"load-a","action":"input-state","arguments":{}}),
        json!({"type":"tool-action","id":"load-readback","target":"load-a","action":"readback","arguments":{}}),
        json!({"type":"tool-action","id":"load-protection","target":"load-a","action":"protection-status","arguments":{}}),
        json!({"type":"tool-action","id":"wavegen-set","target":"wavegen-a","action":"set-waveform","arguments":{"channel":1,"frequency_hz":1000,"amplitude_vpp":2,"offset_v":-0.5,"duty_cycle_percent":50,"phase_deg":90,"waveform":"square"}}),
        json!({"type":"tool-action","id":"wavegen-custom","target":"custom-a","action":"custom-action","arguments":{"custom_flag":true,"mode":"fifo","type":"line","baud":9600,"tx_format":"text","range":"auto","format":"seconds","kind":"background"}}),
        json!({"type":"tool-action","id":"custom-act","target":"custom-a","action":"do-thing","arguments":{"voltage":1,"custom":[1,null,{},"",0,false],"channel":"all"}}),
        json!({"type":"wait","id":"wait-zero","duration_ms":0}),
        json!({"type":"wait","id":"wait-half","duration_ms":500}),
        json!({"type":"output","id":"out-voltage","name":"Voltage","page":"Results","value":out_ref("meter-measure","/value")}),
        json!({"type":"output","id":"out-current","name":"Current","page":"Results","value":lit(json!(0.5))}),
        json!({"type":"output","id":"out-voltage-other","name":"VoltageOther","page":"Other","value":lit(json!(1))}),
        json!({"type":"output","id":"out-bool","name":"Flag","page":"Results","value":lit(json!(false))}),
        json!({"type":"output","id":"out-empty","name":"Blank","page":"Results","value":lit(json!(""))}),
        json!({"type":"output","id":"out-big1","name":"Big1","page":"Results","value":lit(json!(1e15))}),
        json!({"type":"output","id":"out-big2","name":"Big2","page":"Results","value":lit(json!(1e21))}),
        json!({"type":"output","id":"out-small","name":"Small","page":"Results","value":lit(json!(1e-6))}),
        json!({"type":"output","id":"out-small2","name":"Small2","page":"Results","value":lit(json!(5e-7))}),
        json!({"type":"output","id":"out-negzero","name":"NegZero","page":"Results","value":lit(json!(-0.0))}),
        json!({"type":"output","id":"out-precise","name":"Precise","page":"Results","value":lit(json!(0.30000000000000004))}),
        json!({"type":"output","id":"out-big3","name":"Big3","page":"Results","value":lit(json!(1e20))}),
        json!({"type":"output","id":"out-big4","name":"Big4","page":"Results","value":lit(json!(18446744073709551615_u64))}),
        json!({"type":"output","id":"out-escape","name":"Escape<script>","page":"Results","value":lit(json!("<script>alert(1)</script>"))}),
    ]);
    for (index, format) in [
        "seconds",
        "minutes-seconds",
        "hours-minutes-seconds",
        "days-decimal",
    ]
    .iter()
    .enumerate()
    {
        steps.push(json!({"type":"output","id":format!("out-elapsed-{index}"),"name":format!("Elapsed{index}"),"page":"Results",
            "value":{"source":"elapsed-time"},"time_format":{"kind":"elapsed-time","format":format}}));
    }
    steps.extend([
        json!({"type":"output","id":"out-stamp-full","name":"StampFull","page":"Results","value":{"source":"timestamp"},
            "time_format":{"kind":"timestamp","include_date":true,"include_utc_offset":true}}),
        json!({"type":"output","id":"out-stamp-bare","name":"StampBare","page":"Results","value":{"source":"timestamp"},
            "time_format":{"kind":"timestamp","include_date":false,"include_utc_offset":false}}),
    ]);
    for (index, operator) in [
        "equal",
        "not-equal",
        "greater-than",
        "greater-than-or-equal",
        "less-than",
        "less-than-or-equal",
    ]
    .iter()
    .enumerate()
    {
        steps.push(json!({"type":"if","id":format!("if-{index}"),"left":var("setpoint"),"operator":operator,
            "right":lit(json!(0)),
            "then_steps":[{"type":"wait","id":format!("if-then-{index}"),"duration_ms":1}],
            "else_steps":[{"type":"wait","id":format!("if-else-{index}"),"duration_ms":2}]}));
    }
    steps.extend([
        json!({"type":"while","id":"while-unlimited","left":var("setpoint"),"operator":"less-than","right":lit(json!(10)),
            "max_iterations":null,"steps":[{"type":"wait","id":"while-wait","duration_ms":1}]}),
        json!({"type":"while","id":"while-limited","left":lit(json!(0)),"operator":"less-than","right":lit(json!(3)),
            "max_iterations":10,"steps":[{"type":"wait","id":"while-limited-wait","duration_ms":1}]}),
        json!({"type":"assert","id":"assert-step","left":out_ref("meter-measure","/value"),"operator":"greater-than-or-equal",
            "right":lit(json!(0)),"message":"Voltage <must> be & positive"}),
        json!({"type":"for","id":"for-default","variable":"i","range":{"start":"1","stop":"3","step":"1"},
            "steps":[{"type":"wait","id":"for-default-wait","duration_ms":1}]}),
        json!({"type":"for","id":"for-half","variable":"x","range":{"start":"0","stop":"1","step":"0.5"},
            "steps":[{"type":"wait","id":"for-half-wait","duration_ms":1}]}),
        json!({"type":"for","id":"for-down","variable":"y","range":{"start":"3","stop":"1","step":"-1"},
            "steps":[{"type":"wait","id":"for-down-wait","duration_ms":1}]}),
        json!({"type":"for","id":"for-exact","variable":"z","range":{"start":"0","stop":"2","step":"1.0000000000000001"},
            "steps":[{"type":"while","id":"nested-while","left":lit(json!(0)),"operator":"less-than","right":lit(json!(1)),
                "max_iterations":2,"steps":[{"type":"if","id":"nested-if","left":lit(json!(1)),"operator":"equal","right":lit(json!(1)),
                    "then_steps":[{"type":"wait","id":"nested-then","duration_ms":3}],
                    "else_steps":[{"type":"wait","id":"nested-else","duration_ms":4}]}]}]}),
    ]);
    let string_ops: Vec<(&str, Value)> = vec![
        ("length", json!({"input":lit(json!("abc"))})),
        (
            "substring",
            json!({"input":lit(json!("STATUS:PASS")),"start_index":lit(json!(7)),"length":lit(json!(4))}),
        ),
        (
            "concat",
            json!({"input":var("payload"),"append":lit(json!("!"))}),
        ),
        (
            "contains",
            json!({"input":lit(json!("abc")),"search":lit(json!("b"))}),
        ),
        (
            "index-of",
            json!({"input":lit(json!("abc")),"search":lit(json!("b"))}),
        ),
        (
            "replace",
            json!({"input":lit(json!("abc")),"search":lit(json!("b")),"replacement":lit(json!("X"))}),
        ),
        ("trim", json!({"input":lit(json!(" abc "))})),
        ("to-upper-case", json!({"input":lit(json!("abc"))})),
        ("to-lower-case", json!({"input":lit(json!("ABC"))})),
        ("to-number", json!({"input":lit(json!("42"))})),
    ];
    for (index, (operation, arguments)) in string_ops.into_iter().enumerate() {
        steps.push(json!({"type":"string-process","id":format!("string-{index}"),"operation":operation,"arguments":arguments}));
    }
    let byte_ops: Vec<(Value, Value)> = vec![
        (
            json!({"kind":"byte-length"}),
            json!({"input":lit(json!("AA01"))}),
        ),
        (
            json!({"kind":"get-byte"}),
            json!({"input":lit(json!("AA01")),"byte_index":lit(json!(1))}),
        ),
        (
            json!({"kind":"get-bytes"}),
            json!({"input":lit(json!("AA01")),"start_index":lit(json!(0)),"byte_count":lit(json!(1))}),
        ),
        (
            json!({"kind":"concat"}),
            json!({"input":lit(json!("AA")),"append":lit(json!("01"))}),
        ),
        (
            json!({"kind":"contains"}),
            json!({"input":lit(json!("AA01")),"search":lit(json!("01"))}),
        ),
        (
            json!({"kind":"hex-to-number","byte_order":"msb-first","number_format":"signed"}),
            json!({"input":lit(json!("AA01")),"start_index":lit(json!(0)),"byte_count":lit(json!(2))}),
        ),
        (
            json!({"kind":"hex-to-number","byte_order":"lsb-first","number_format":"unsigned"}),
            json!({"input":lit(json!("AA01")),"start_index":lit(json!(0)),"byte_count":lit(json!(2))}),
        ),
        (
            json!({"kind":"number-to-hex","byte_order":"msb-first","number_format":"unsigned"}),
            json!({"input":lit(json!(258)),"byte_count":lit(json!(2))}),
        ),
        (
            json!({"kind":"number-to-hex","byte_order":"lsb-first","number_format":"signed"}),
            json!({"input":lit(json!(-2)),"byte_count":lit(json!(2))}),
        ),
        (
            json!({"kind":"hex-to-text"}),
            json!({"input":lit(json!("4142"))}),
        ),
        (
            json!({"kind":"text-to-hex"}),
            json!({"input":lit(json!("AB"))}),
        ),
    ];
    for (index, (operation, arguments)) in byte_ops.into_iter().enumerate() {
        steps.push(json!({"type":"byte-process","id":format!("byte-{index}"),"operation":operation,"arguments":arguments}));
    }
    steps.extend([
        json!({"type":"array-process","id":"array-length","operation":"length","arguments":{"input":var("items")}}),
        json!({"type":"array-process","id":"array-item","operation":"get-item","arguments":{"input":var("items"),"index":lit(json!(1))}}),
        json!({"type":"show-message","id":"message-1-step","target":"message-1","fields":[
            {"kind":"text","text":"Voltage: ","newline":true},
            {"kind":"output","step_id":"out-voltage","pointer":"","newline":false}]}),
        json!({"type":"show-message","id":"message-2-step","target":"message-2","fields":[
            {"kind":"text","text":"","newline":false},
            {"kind":"output","step_id":"out-current","pointer":"/value","newline":true}]}),
        json!({"type":"show-message","id":"message-3-step","target":"message-3","fields":[
            {"kind":"text","text":"Done <&>","newline":false}]}),
        json!({"type":"background","id":"bg-worker-on-cap","background_id":"bg-meter","action":"worker-on","capture":true}),
        json!({"type":"background","id":"bg-worker-on-nocap","background_id":"bg-meter","action":"worker-on","capture":false}),
        json!({"type":"background","id":"bg-worker-off-cap","background_id":"bg-meter","action":"worker-off","capture":true}),
        json!({"type":"background","id":"bg-worker-off-nocap","background_id":"bg-meter","action":"worker-off","capture":false}),
        json!({"type":"background","id":"bg-capture-on","background_id":"bg-meter","action":"capture-on","capture":false}),
        json!({"type":"background","id":"bg-capture-off","background_id":"bg-meter","action":"capture-off","capture":false}),
        json!({"type":"bg-interaction","id":"bg-trigger","background_id":"bg-meter2","timeout_ms":5000,
            "operation":{"kind":"command","command":"software-trigger","wait_for_completion":true}}),
        json!({"type":"bg-interaction","id":"bg-trigger-nowait","background_id":"bg-meter2","timeout_ms":null,
            "operation":{"kind":"command","command":"software-trigger","wait_for_completion":false}}),
        json!({"type":"bg-interaction","id":"bg-serial-send","background_id":"bg-serial","timeout_ms":null,
            "operation":{"kind":"command","command":"serial-send","wait_for_completion":true,
                "arguments":{"tx_format":"text","tx_value":"stored"},"bindings":{"tx_value":var("payload")}}}),
        json!({"type":"bg-interaction","id":"bg-serial-file","background_id":"bg-serial","timeout_ms":null,
            "operation":{"kind":"command","command":"serial-send-file","wait_for_completion":false,
                "arguments":{"path":"resources/command.bin"}}}),
        json!({"type":"bg-interaction","id":"bg-latest","background_id":"bg-meter","timeout_ms":null,"operation":{"kind":"get-latest"}}),
        json!({"type":"bg-interaction","id":"bg-wait-next","background_id":"bg-scope","timeout_ms":null,"operation":{"kind":"wait-next"}}),
        json!({"type":"bg-interaction","id":"bg-result","background_id":"bg-serial","timeout_ms":null,
            "operation":{"kind":"get-command-result","source_step":"bg-serial-send"}}),
        json!({"type":"bg-interaction","id":"bg-buffer-peek-all","background_id":"bg-meter","timeout_ms":null,
            "operation":{"kind":"get-buffer-data","read_mode":"peek","selection":{"kind":"all"}}}),
        json!({"type":"bg-interaction","id":"bg-buffer-pop-count","background_id":"bg-meter","timeout_ms":null,
            "operation":{"kind":"get-buffer-data","read_mode":"pop","selection":{"kind":"count","count":lit(json!(3))}}}),
        json!({"type":"bg-interaction","id":"bg-buffer-status","background_id":"bg-meter","timeout_ms":null,
            "operation":{"kind":"get-buffer-status"}}),
    ]);
    for (index, pointer) in [
        "/value",
        "/unit",
        "/tx_hex",
        "/result/tx_hex",
        "/data/measurements/voltage",
        "/values/freq1/value",
        "/status/count",
        "/capture_allowed",
        "/input_state",
        "/active_mode",
        "/protection_tripped",
        "/over_voltage_tripped",
        "/settings",
        "/configuration",
        "/condition",
        "/function",
        "/points",
        "/unknown_field",
        "/data/0/value",
        "/bytes_written",
        "/file_bytes",
        "/rx_text",
        "/valid",
        "/item",
        "/voltage_v",
        "/current_a",
        "/power_w",
        "/channel",
        "/outcome",
        "/timed_out",
    ]
    .iter()
    .enumerate()
    {
        steps.push(json!({"type":"set-variable","id":format!("pointer-{index}"),"variable":format!("ptr{index}"),
            "value":out_ref("meter-measure", pointer)}));
    }
    let axis = |title: &str, grid: bool| {
        json!({"title":title,"min":null,"max":null,"interval":null,
            "show_labels":true,"show_ticks":true,"show_major_grid":grid})
    };
    let chart = |id: &str, title: &str, outputs: Value, kind: &str| {
        json!({"id":id,"page":"Results","title":title,"outputs":outputs,"type":kind,
            "scatter_x_output":null,
            "scatter":{"display":"markers","marker_size":4.0,"line_width":2.0},
            "line":{"series":{}},"marker_styles":{},"series_colors":{},
            "show_legend":true,"legend_position":"top","image_background":"light",
            "show_all_raw_data":false,"zoom":{"enabled":false,"show_slider":true},
            "x_axis":axis("Iteration", false),"y_axis":axis("", true),
            "combo":{"series":{},"right_axis":axis("", false)},
            "histogram":{"mode":"auto","value":null,"show_normal_curve":false,"mean":null,"std_dev":null},
            "box_plot":{"show_outliers":true}})
    };
    let mut line = chart("chart-line", "Plot", json!(["Voltage", "Current"]), "line");
    line["line"] = json!({"series":{"Voltage":{"markers":true},"Current":{"markers":false}}});
    line["marker_styles"] = json!({
        "Voltage":{"shape":"circle","size":5,"fill_color":"#ff0000","border_color":null},
        "Current":{"shape":"square","size":6,"fill_color":null,"border_color":"#00ff00"},
        "ExtraA":{"shape":"diamond","size":4,"fill_color":null,"border_color":null},
        "ExtraB":{"shape":"triangle","size":4,"fill_color":null,"border_color":null}});
    line["series_colors"] = json!({"Voltage":"#123456"});
    line["show_all_raw_data"] = json!(true);
    line["zoom"] = json!({"enabled":true,"show_slider":false});
    line["x_axis"] = json!({"title":"Sample","min":0,"max":10,"interval":2,"show_labels":false,"show_ticks":false,"show_major_grid":true});
    line["y_axis"] = json!({"title":"Volts","min":-1,"max":5,"interval":1,"show_labels":true,"show_ticks":true,"show_major_grid":false});
    let mut scatter = chart("chart-scatter", "Plot", json!(["Voltage"]), "scatter");
    scatter["scatter_x_output"] = json!("Current");
    scatter["scatter"] = json!({"display":"lines-markers","marker_size":6,"line_width":3});
    scatter["show_legend"] = json!(false);
    scatter["image_background"] = json!("dark");
    let mut column = chart("chart-column", "Column", json!(["Voltage"]), "column");
    column["legend_position"] = json!("bottom");
    column["zoom"] = json!({"enabled":true,"show_slider":true});
    let mut area = chart("chart-area", "Area", json!(["Voltage"]), "area");
    area["legend_position"] = json!("left");
    let mut bar = chart("chart-bar", "Bar", json!(["Voltage"]), "bar");
    bar["legend_position"] = json!("right");
    let mut combo = chart(
        "chart-combo",
        "Combo",
        json!(["Voltage", "Current"]),
        "combo",
    );
    combo["combo"] = json!({"series":{
        "Voltage":{"kind":"line","axis":"left","markers":true},
        "Current":{"kind":"column","axis":"right","markers":false}},
        "right_axis":{"title":"Amps","min":0,"max":1,"interval":0.5,"show_labels":true,"show_ticks":true,"show_major_grid":true}});
    combo["show_legend"] = json!(false);
    combo["zoom"] = json!({"enabled":true,"show_slider":false});
    let mut histogram = chart(
        "chart-histogram",
        "Histogram",
        json!(["Voltage"]),
        "histogram",
    );
    histogram["histogram"] =
        json!({"mode":"width","value":0.5,"show_normal_curve":true,"mean":3.3,"std_dev":0.1});
    histogram["show_legend"] = json!(false);
    histogram["show_all_raw_data"] = json!(true);
    histogram["zoom"] = json!({"enabled":true,"show_slider":false});
    let mut boxplot = chart(
        "chart-boxplot",
        "Box",
        json!(["Voltage", "Current"]),
        "boxplot",
    );
    boxplot["box_plot"] = json!({"show_outliers":false});
    let wire = json!({
        "name":"Probe",
        "tool_instances":tools,
        "backgrounds":[
            {"id":"bg-meter","tool_instance_id":"meter-bg","live_monitor":true,"limit_count":1000,"timer_interval_ms":1000},
            {"id":"bg-meter2","tool_instance_id":"meter-bg2","command_trigger":true,"limit_count":10,"timer_interval_ms":null},
            {"id":"bg-scope","tool_instance_id":"scope-bg","limit_count":null,
             "scopes_measurements":[
                {"id":"freq1","channel":1,"item":"frequency","reference_channel":2,"time_s":0.001,"level":1.5,"slope":"positive","occurrence":2},
                {"id":"vpp2","channel":2,"item":"vpp"}],
             "scopes_interval_seconds":2},
            {"id":"bg-serial","tool_instance_id":"serial-bg","limit_count":null}
        ],
        "workflow":{"interaction":{"enabled":true,"max_active_command_status":4096,
            "buffer":{"enabled":true,"mode":"ring","overflow_policy":"continue"}},
            "steps":steps},
        "output_views":{"charts":[line,scatter,column,area,bar,combo,histogram,boxplot]}
    });
    write(&source.join("template.json"), &wire);
    fs::create_dir_all(source.join("resources")).unwrap();
    fs::write(
        source.join("resources/command.bin"),
        [0x41, 0x42, 0x0d, 0x0a],
    )
    .unwrap();
    let mut document = read(&source.join("document.json"));
    let mut identities: Vec<Value> = Vec::new();
    let mut components: Vec<Value> = vec![component(
        "overview",
        "workflow-overview",
        json!({"roots":[],"note":""}),
    )];
    fn collect_steps(steps: &[Value], ids: &mut Vec<String>) {
        for step in steps {
            ids.push(step["id"].as_str().unwrap().to_owned());
            for branch in ["steps", "then_steps", "else_steps"] {
                if let Some(children) = step[branch].as_array() {
                    collect_steps(children, ids);
                }
            }
        }
    }
    let mut step_ids = Vec::new();
    collect_steps(wire["workflow"]["steps"].as_array().unwrap(), &mut step_ids);
    for id in &step_ids {
        identities.push(json!({"id":format!("step-{id}"),"kind":"step","target":id}));
        components.push(component(
            &format!("ref-{id}"),
            "step-reference",
            json!({"identity":format!("step-{id}"),
                "fields":["name","position","type","target","arguments","bindings"],"note":""}),
        ));
    }
    for tool in wire["tool_instances"].as_array().unwrap() {
        let id = tool["id"].as_str().unwrap();
        identities.push(json!({"id":format!("tool-{id}"),"kind":"tool","target":id}));
        components.push(component(
            &format!("toolref-{id}"),
            "tool-reference",
            json!({"identity":format!("tool-{id}"),"fields":["name","tool","setup"],"note":""}),
        ));
    }
    for chart in wire["output_views"]["charts"].as_array().unwrap() {
        let id = chart["id"].as_str().unwrap();
        components.push(component(
            &format!("chartref-{id}"),
            "chart-reference",
            json!({"chart_id":id,"fields":["title","source","settings"],"note":""}),
        ));
    }
    // Deleted and unknown identities degrade to unavailable.
    identities.push(json!({"id":"step-gone","kind":"step","deleted_target":"gone-step"}));
    identities.push(json!({"id":"tool-gone","kind":"tool","deleted_target":"gone-tool"}));
    components.push(component(
        "ref-gone-step",
        "step-reference",
        json!({"identity":"step-gone","fields":["name"],"note":""}),
    ));
    components.push(component(
        "ref-gone-tool",
        "tool-reference",
        json!({"identity":"tool-gone","fields":["name"],"note":""}),
    ));
    components.push(component(
        "ref-gone-chart",
        "chart-reference",
        json!({"chart_id":"gone-chart","fields":["title"],"note":""}),
    ));
    components.push(component(
        "ref-duplicate-fields",
        "step-reference",
        json!({"identity":"step-wait-half","fields":["name","name","arguments","arguments"],"note":"<b>note</b>"}),
    ));
    components.push(component(
        "overview-roots",
        "workflow-overview",
        json!({"roots":["step-nested-if","step-gone","step-wait-half"],"note":""}),
    ));
    document["identities"] = json!(identities);
    document["components"] = json!(components);
    write(&source.join("document.json"), &document);
    let mut manifest = read(&source.join("manifest.json"));
    manifest["required_tools"] = json!([
        "custom-tool",
        "electronicload",
        "meters",
        "powers",
        "scopes",
        "serial",
        "wavegen"
    ]);
    write(&source.join("manifest.json"), &manifest);
    let example = Example::open(&source, Mode::Normal).unwrap();
    let path = dir.path().join("matrix-en.html");
    example.export_html(&path, false).unwrap();
    let output = fs::read_to_string(&path).unwrap();
    // Every legal action, parameter, enumeration and step kind in the
    // matrix renders with editor labels in both languages; raw keys
    // survive only for genuinely unknown fields (custom_flag,
    // unknown_field, and tx_format on a custom action).
    for expected in [
        "Display: Off",
        "Amplitude (Vpp): 2",
        "Duty cycle (%): 50",
        "Offset (V): -0.5",
        "Phase (°): 90",
        "Waveform: square",
        "flag: Fixed value False",
        "Big1: Fixed value 1000000000000000, Page name: Results",
        "Big2: Fixed value 1e+21, Page name: Results",
        "Small: Fixed value 0.000001, Page name: Results",
        "Small2: Fixed value 5e-7, Page name: Results",
        "NegZero: Fixed value -0, Page name: Results",
        // Output overview carries the time format, scoped to the
        // overview section below.
        "Time Format: Seconds",
        "Time Format: Minutes:Seconds",
        "Time Format: Hours:Minutes:Seconds",
        "Time Format: Days (Decimal)",
        "Include Date: On, Include UTC Offset: On",
        "Include Date: Off, Include UTC Offset: Off",
        "result / transmitted data (hex) from step 8",
        "capture allowed flag from step 8",
        "input state from step 8",
        "active mode from step 8",
        "protection tripped flag from step 8",
        "over-voltage tripped flag from step 8",
        "Mode: Constant Current (CC), Current: 1 A, Rise slew: 0.5, Fall slew: 0.25, Range: Auto",
        "custom_flag: True",
        "Channel: Fixed value CH1, CH2",
        "Big3: Fixed value 100000000000000000000, Page name: Results",
        "Big4: Fixed value 18446744073709551615, Page name: Results",
        "&lt;script&gt;alert(1)&lt;/script&gt;",
        "&lt;b&gt;note&lt;/b&gt;",
        "tx_format: text",
        "Reference unavailable: gone-step",
        "Reference unavailable: gone-chart",
    ] {
        assert!(output.contains(expected), "missing {expected:?}");
    }
    for absent in [
        "off: On",
        "amplitude:",
        "duty_cycle",
        "capture_allowed",
        "input_state",
        "active_mode",
        "protection_tripped",
        "tx_hex",
        "1000000000000000.0",
        "Fixed value Off",
        // Unknown custom fields must not borrow other editors'
        // enumerations.
        "Type: Line",
        "Kind: Background data",
        "Mode: FIFO",
        ">Format: </span>Seconds",
        "Baud Rate: 9600",
        "<script>alert",
        "<b>note</b>",
    ] {
        assert!(!output.contains(absent), "unexpected {absent:?}");
    }
    // Overview-only checks: time formats and capture semantics.
    let overview = output
        .split("Workflow overview")
        .nth(1)
        .unwrap()
        .split("</section>")
        .next()
        .unwrap();
    for expected in [
        "Elapsed0: Elapsed time, Page name: Results, Time Format: Seconds",
        "StampFull: Timestamp, Page name: Results, Include Date: On",
        "Background Capture ON</strong> <span class=\"muted\">— Background bg-meter · Meters (meter-bg)</span>",
    ] {
        assert!(overview.contains(expected), "overview missing {expected:?}");
    }
    assert_eq!(
        overview.matches("Simultaneous Capture").count(),
        4,
        "{overview}"
    );
    // Derived data sources are not repeated as a Bindings section;
    // only the five steps with real bindings show one.
    assert_eq!(output.matches("<dt>Bindings</dt>").count(), 5);
    // Duplicate selected fields render once. (Duplicate overview
    // roots are rejected by document validation.)
    // The author note precedes the fields, so take the whole section
    // that carries it.
    let duplicate = output
        .split("<section class=\"reference\">")
        .find(|section| section.contains("&lt;b&gt;note&lt;/b&gt;"))
        .unwrap()
        .split("</section>")
        .next()
        .unwrap();
    assert_eq!(duplicate.matches("<dt>Name</dt>").count(), 1, "{duplicate}");
    assert_eq!(
        duplicate.matches("<dt>Arguments</dt>").count(),
        1,
        "{duplicate}"
    );
    manifest["language"] = json!("zh-TW");
    write(&source.join("manifest.json"), &manifest);
    let example = Example::open(&source, Mode::Normal).unwrap();
    let zh_path = dir.path().join("matrix-zh.html");
    example.export_html(&zh_path, false).unwrap();
    let zh = fs::read_to_string(&zh_path).unwrap();
    for expected in [
        "顯示：關閉",
        "振幅 (Vpp)：2",
        "工作週期 (%)：50",
        "偏移 (V)：-0.5",
        "相位 (°)：90",
        "波形：square",
        "固定值 假",
        "時間格式：秒",
        "包含日期：開啟",
        "包含 UTC 時差：關閉",
        "custom_flag：真",
    ] {
        assert!(zh.contains(expected), "zh missing {expected:?}");
    }
    for absent in [
        "off：開啟",
        "amplitude：",
        "duty_cycle",
        "固定值關閉",
        "類型：折線圖",
    ] {
        assert!(!zh.contains(absent), "zh unexpected {absent:?}");
    }
    // Same-title charts differing only by X axis, field, page or
    // outputs: title-only references must still tell them apart.
    let bg_chart = |id: &str, background: &str, field: &str, x_axis: &str, kind: &str| {
        let mut chart = chart(id, "Plot", json!(["value"]), kind);
        chart.as_object_mut().unwrap().remove("page");
        chart["source"] =
            json!({"kind":"background","background_id":background,"field":field,"x_axis":x_axis});
        chart
    };
    let mut other_chart = chart("plot-other", "Plot", json!(["VoltageOther"]), "area");
    other_chart["page"] = json!("Other");
    let mut wire = read(&source.join("template.json"));
    wire["output_views"]["charts"] = json!([
        bg_chart("plot-elapsed", "bg-meter", "value", "elapsed", "line"),
        bg_chart("plot-index", "bg-meter", "value", "index", "line"),
        bg_chart("plot-stamp", "bg-meter", "value", "timestamp", "scatter"),
        bg_chart("plot-freq", "bg-scope", "freq1", "elapsed", "line"),
        bg_chart("plot-vpp", "bg-scope", "vpp2", "elapsed", "column"),
        chart("plot-results-voltage", "Plot", json!(["Voltage"]), "line"),
        chart("plot-results-current", "Plot", json!(["Current"]), "bar"),
        other_chart
    ]);
    write(&source.join("template.json"), &wire);
    let mut document = read(&source.join("document.json"));
    document["components"] = json!([
        component(
            "t1",
            "chart-reference",
            json!({"chart_id":"plot-elapsed","fields":["title","source"],"note":""})
        ),
        component(
            "t2",
            "chart-reference",
            json!({"chart_id":"plot-index","fields":["title","source"],"note":""})
        ),
        component(
            "t3",
            "chart-reference",
            json!({"chart_id":"plot-stamp","fields":["title"],"note":""})
        ),
        component(
            "t4",
            "chart-reference",
            json!({"chart_id":"plot-freq","fields":["title","source"],"note":""})
        ),
        component(
            "t5",
            "chart-reference",
            json!({"chart_id":"plot-vpp","fields":["title"],"note":""})
        ),
        component(
            "t6",
            "chart-reference",
            json!({"chart_id":"plot-results-voltage","fields":["title"],"note":""})
        ),
        component(
            "t7",
            "chart-reference",
            json!({"chart_id":"plot-results-current","fields":["title"],"note":""})
        ),
        component(
            "t8",
            "chart-reference",
            json!({"chart_id":"plot-other","fields":["title"],"note":""})
        )
    ]);
    write(&source.join("document.json"), &document);
    manifest["language"] = json!("en");
    write(&source.join("manifest.json"), &manifest);
    let example = Example::open(&source, Mode::Normal).unwrap();
    let path = dir.path().join("matrix-charts.html");
    example.export_html(&path, false).unwrap();
    let output = fs::read_to_string(&path).unwrap();
    // Same title, same background, different X axis or field: the
    // visible names differ by chart id; foreground charts already
    // differ by page and outputs.
    for expected in [
        "Plot (Background bg-meter · Meters (meter-bg) · plot-elapsed)",
        "Plot (Background bg-meter · Meters (meter-bg) · plot-index)",
        "Plot (Background bg-meter · Meters (meter-bg) · plot-stamp)",
        "Plot (Background bg-scope · Scopes (scope-bg) · plot-freq)",
        "Plot (Background bg-scope · Scopes (scope-bg) · plot-vpp)",
        "Plot (Results · Voltage)",
        "Plot (Results · Current)",
        "Plot (Other · VoltageOther)",
        "Sample Index",
    ] {
        assert!(output.contains(expected), "missing {expected:?}");
    }
}

#[test]
fn html_export_readable_reference_round4_matrix() {
    // Fourth-round matrix: omitted execution defaults, stored
    // residues from other modes, visible Serial control characters,
    // nested background file information, process input types,
    // single-field references for every step kind, -0, labels and
    // units, and chart axis/series semantics for every chart type.
    // Assertions are scoped to each step's own section or overview
    // line, never to whole-document hits.
    let dir = tempfile::tempdir().unwrap();
    let source = complete_source(dir.path());
    let lit = |value: Value| json!({"source":"literal","value":value});
    let var = |name: &str| json!({"source":"variable","variable":name});
    let all_controls: String = (0u8..=31).chain([127]).map(|byte| byte as char).collect();
    let mut steps = json!([
        {"type":"output","id":"out-voltage","name":"Voltage","page":"Results","value":lit(json!(3.3))},
        {"type":"output","id":"out-current","name":"Current","page":"Results","value":lit(json!(0.5))},
        {"type":"set-variable","id":"set-point","variable":"setpoint","value":lit(json!(3.3))},
        // Omitted defaults (Core applies them) and residues.
        {"type":"tool-action","id":"single-empty","target":"scope","action":"single-wait","arguments":{}},
        {"type":"tool-action","id":"single-partial","target":"scope","action":"single-wait",
            "arguments":{"trigger_timeout_ms":7000}},
        {"type":"tool-action","id":"recv-empty","target":"serial","action":"receive","arguments":{}},
        {"type":"tool-action","id":"recv-fixed","target":"serial","action":"receive",
            "arguments":{"receive_mode":"fixed","expected_bytes":4,"max_bytes":777,
                "idle_gap_ms":99,"delimiter_format":"text","delimiter_value":"ABC"}},
        {"type":"tool-action","id":"recv-delim","target":"serial","action":"receive",
            "arguments":{"receive_mode":"delimiter","delimiter_format":"text",
                "delimiter_value":"\r\n","expected_bytes":44,"idle_gap_ms":55}},
        {"type":"tool-action","id":"recv-idle","target":"serial","action":"receive",
            "arguments":{"receive_mode":"idle","idle_gap_ms":20,
                "delimiter_format":"text","delimiter_value":"XYZ","expected_bytes":33}},
        {"type":"tool-action","id":"recv-single","target":"serial","action":"receive",
            "arguments":{"receive_mode":"single","delimiter_value":"XYZ",
                "expected_bytes":33,"idle_gap_ms":55}},
        {"type":"tool-action","id":"query-empty","target":"serial","action":"query",
            "arguments":{"tx_format":"text","tx_value":"AT\r\n",
                "delimiter_format":"text","delimiter_value":"\r\n"}},
        {"type":"tool-action","id":"query-fixed","target":"serial","action":"query",
            "arguments":{"tx_format":"text","tx_value":"AT","receive_mode":"fixed",
                "expected_bytes":2,"max_bytes":777}},
        {"type":"tool-action","id":"shot-empty","target":"scope","action":"screenshot","arguments":{}},
        {"type":"tool-action","id":"shot-bmp","target":"scope","action":"screenshot",
            "arguments":{"format":"bmp","channel":1,"points":10}},
        {"type":"tool-action","id":"autoscale-empty","target":"scope","action":"autoscale","arguments":{}},
    ]);
    steps.as_array_mut().unwrap().extend(
        json!([
            {"type":"tool-action","id":"load-cw","target":"load","action":"set-load",
                "arguments":{"mode":"CW","power":20}},
            {"type":"tool-action","id":"load-cc","target":"load","action":"set-load",
                "arguments":{"mode":"CC","current":1,"range":"auto","rise_slew":0.5,
                    "fall_slew":0.25}},
            {"type":"tool-action","id":"load-led","target":"load","action":"set-load",
                "arguments":{"mode":"CR-LED","resistance":10,"vdrop":1.2,"range":"low"}},
            {"type":"tool-action","id":"power-set","target":"supply","action":"set-output",
                "arguments":{"channel":1,"voltage":5,"current":0.2,"frequency":999,"custom_x":1},
                "bindings":{"voltage":var("setpoint")}},
            {"type":"tool-action","id":"power-measure","target":"supply","action":"measure",
                "arguments":{"channel":1}},
            {"type":"tool-action","id":"meter-measure","target":"meter","action":"measure",
                "arguments":{"channel":1,"voltage":9}},
            {"type":"tool-action","id":"scope-measure","target":"scope","action":"measure",
                "arguments":{"channel":1,"item":"vpp","source_channel":[2],
                    "acquire_mode":"current","trigger_timeout_ms":500,"format":"png",
                    "points":10,"level":1,"slope":"positive","volts":1,"seconds":1,
                    "channels":"all","on":true}},
            {"type":"tool-action","id":"scope-display","target":"scope","action":"channel-display",
                "arguments":{"channel":1,"on":true,"volts":9}},
            {"type":"tool-action","id":"serial-send","target":"serial","action":"send",
                "arguments":{"tx_format":"text","tx_value":"A\tB\u{0}C\\r\\n"}},
            {"type":"tool-action","id":"serial-controls","target":"serial","action":"send",
                "arguments":{"tx_format":"text","tx_value":all_controls}},
            {"type":"tool-action","id":"fg-file","target":"serial","action":"send-file",
                "arguments":{"path":"resources/command.bin"}},
        ])
        .as_array()
        .unwrap()
        .iter()
        .cloned(),
    );
    steps.as_array_mut().unwrap().extend(json!([
        {"type":"bg-interaction","id":"bg-file","background_id":"bg","timeout_ms":null,
            "operation":{"kind":"command","command":"serial-send-file",
                "wait_for_completion":false,
                "arguments":{"path":"resources/command.bin"}}},
        {"type":"bg-interaction","id":"bg-send","background_id":"bg","timeout_ms":null,
            "operation":{"kind":"command","command":"serial-send",
                "wait_for_completion":true,
                "arguments":{"tx_format":"text","tx_value":"X\rY\n"},
                "bindings":{"tx_value":lit(json!("P\tQ"))}}},
        {"type":"byte-process","id":"byte-number",
            "operation":{"kind":"number-to-hex","byte_order":"lsb-first","number_format":"signed"},
            "arguments":{"input":lit(json!(-2)),"byte_count":lit(json!(2))}},
        {"type":"byte-process","id":"byte-text","operation":{"kind":"text-to-hex"},
            "arguments":{"input":lit(json!("AB"))}},
        {"type":"byte-process","id":"byte-hex-text","operation":{"kind":"hex-to-text"},
            "arguments":{"input":lit(json!("4142"))}},
        {"type":"byte-process","id":"byte-concat","operation":{"kind":"concat"},
            "arguments":{"input":lit(json!("AA")),"append":lit(json!("01"))}},
        {"type":"output","id":"out-negzero","name":"NegZero","page":"Results",
            "value":lit(json!(-0.0))},
        {"type":"output","id":"out-bigint","name":"BigInt","page":"Results",
            "value":lit(json!(18446744073709551615_u64))},
        // Single-field representatives, one per step kind.
    ]).as_array().unwrap().iter().cloned());
    steps.as_array_mut().unwrap().extend(
        json!([
            {"type":"wait","id":"rep-wait","duration_ms":250},
            {"type":"if","id":"rep-if","operator":"greater-than","left":var("setpoint"),
                "right":lit(json!(0)),
                "then_steps":[{"type":"wait","id":"rep-if-then","duration_ms":1}],"else_steps":[]},
            {"type":"for","id":"rep-for","variable":"i",
                "range":{"start":"0","stop":"3","step":"1"},
                "steps":[{"type":"wait","id":"rep-for-wait","duration_ms":1}]},
            {"type":"while","id":"rep-while","operator":"less-than","left":var("setpoint"),
                "right":lit(json!(10)),"max_iterations":5,
                "steps":[{"type":"wait","id":"rep-while-wait","duration_ms":1}]},
            {"type":"assert","id":"rep-assert","operator":"greater-than-or-equal",
                "left":var("setpoint"),"right":lit(json!(0)),"message":"too low"},
            {"type":"show-message","id":"rep-message","target":"message-1","fields":[
                {"kind":"text","text":"Voltage: ","newline":true},
                {"kind":"output","step_id":"out-voltage","pointer":"","newline":false}]},
            {"type":"string-process","id":"rep-string","operation":"substring",
                "arguments":{"input":lit(json!("STATUS:PASS")),
                    "start_index":lit(json!(7)),"length":lit(json!(4))}},
            {"type":"set-variable","id":"set-items","variable":"items","value":lit(json!([10, 20]))},
        {"type":"array-process","id":"rep-array","operation":"get-item",
                "arguments":{"input":var("items"),"index":lit(json!(1))}},
            {"type":"background","id":"rep-background","background_id":"bg",
                "action":"worker-on","capture":true},
            {"type":"bg-interaction","id":"rep-buffer","background_id":"bg","timeout_ms":null,
                "operation":{"kind":"get-buffer-data","read_mode":"pop",
                    "selection":{"kind":"count","count":lit(json!(3))}}},
        ])
        .as_array()
        .unwrap()
        .iter()
        .cloned(),
    );
    let axis = |title: &str, grid: bool| {
        json!({"title":title,"min":null,"max":null,"interval":null,
            "show_labels":true,"show_ticks":true,"show_major_grid":grid})
    };
    let chart = |id: &str, kind: &str, outputs: Value| {
        json!({"id":id,"page":"Results","title":id,"outputs":outputs,"type":kind,
            "scatter_x_output":null,
            "scatter":{"display":"markers","marker_size":4.0,"line_width":2.0},
            "line":{"series":{}},"marker_styles":{},"series_colors":{},
            "show_legend":true,"legend_position":"top","image_background":"light",
            "show_all_raw_data":false,"zoom":{"enabled":false,"show_slider":true},
            "x_axis":axis("Iteration", false),"y_axis":axis("", true),
            "combo":{"series":{},"right_axis":axis("", false)},
            "histogram":{"mode":"auto","value":null,"show_normal_curve":false,
                "mean":null,"std_dev":null},
            "box_plot":{"show_outliers":true}})
    };
    let style = |shape: &str, size: u64| json!({"shape":shape,"size":size,"fill_color":null,"border_color":null});
    let mut line = chart("c-line", "line", json!(["Voltage", "Current"]));
    line["line"] = json!({"series":{"Voltage":{"markers":true},
        "Current":{"markers":false},"Ghost":{"markers":true}}});
    line["marker_styles"] = json!({"Voltage":style("square", 7),
        "Current":style("diamond", 8),"Ghost":style("triangle", 9)});
    line["series_colors"] = json!({"Voltage":"#111111","Current":"#222222","Ghost":"#333333"});
    line["y_axis"] = axis("Volts", true);
    let mut scatter_lines = chart("c-scatter-lines", "scatter", json!(["Voltage"]));
    scatter_lines["scatter_x_output"] = json!("Current");
    scatter_lines["scatter"] = json!({"display":"lines","marker_size":9,"line_width":3});
    scatter_lines["marker_styles"] = json!({"Voltage":style("square", 7)});
    scatter_lines["series_colors"] = json!({"Voltage":"#111111","Ghost":"#333333"});
    let mut scatter_markers = chart("c-scatter-markers", "scatter", json!(["Voltage"]));
    scatter_markers["scatter_x_output"] = json!("Current");
    scatter_markers["scatter"] = json!({"display":"markers","marker_size":6,"line_width":9});
    scatter_markers["marker_styles"] = json!({"Voltage":
        {"shape":"diamond","size":99,"fill_color":"#444444","border_color":null}});
    scatter_markers["x_axis"] = axis("Current", false);
    let mut column = chart("c-column", "column", json!(["Voltage"]));
    column["marker_styles"] = json!({"Voltage":style("square", 7)});
    column["series_colors"] = json!({"Voltage":"#111111","Ghost":"#333333"});
    column["legend_position"] = json!("bottom");
    column["zoom"] = json!({"enabled":true,"show_slider":false});
    let mut area = chart("c-area", "area", json!(["Voltage"]));
    area["show_all_raw_data"] = json!(true);
    area["line"] = json!({"series":{"Voltage":{"markers":true}}});
    area["marker_styles"] = json!({"Voltage":style("square", 7)});
    area["series_colors"] = json!({"Voltage":"#111111"});
    area["zoom"] = json!({"enabled":true,"show_slider":true});
    let mut bar = chart("c-bar", "bar", json!(["Voltage"]));
    bar["x_axis"] = json!({"title":"Sample","min":0,"max":10,"interval":2,
        "show_labels":false,"show_ticks":true,"show_major_grid":false});
    bar["y_axis"] = json!({"title":"Volts","min":-1,"max":5,"interval":1,
        "show_labels":true,"show_ticks":true,"show_major_grid":true});
    bar["marker_styles"] = json!({"Voltage":style("square", 7)});
    bar["series_colors"] = json!({"Voltage":"#111111","Ghost":"#333333"});
    bar["zoom"] = json!({"enabled":true,"show_slider":false});
    bar["legend_position"] = json!("right");
    let mut combo_default = chart("c-combo-default", "combo", json!(["Voltage", "Current"]));
    combo_default["combo"]["right_axis"] = axis("Amps", false);
    combo_default["y_axis"] = axis("Volts", true);
    combo_default["marker_styles"] =
        json!({"Voltage":style("square", 7),"Current":style("diamond", 8)});
    combo_default["series_colors"] = json!({"Voltage":"#111111","Current":"#222222"});
    let mut combo_left = chart("c-combo-left", "combo", json!(["Voltage", "Current"]));
    combo_left["combo"] = json!({"series":{
        "Voltage":{"kind":"column","axis":"left","markers":false},
        "Current":{"kind":"line","axis":"left","markers":true},
        "Ghost":{"kind":"line","axis":"right","markers":true}},
        "right_axis":axis("Amps", false)});
    combo_left["marker_styles"] =
        json!({"Voltage":style("square", 7),"Current":style("diamond", 8)});
    let mut combo_partial = chart("c-combo-partial", "combo", json!(["Voltage", "Current"]));
    combo_partial["combo"]["series"] =
        json!({"Current":{"kind":"line","axis":"right","markers":true}});
    combo_partial["marker_styles"] = json!({"Current":style("diamond", 8)});
    let mut histogram = chart("c-histogram", "histogram", json!(["Voltage"]));
    histogram["x_axis"] = json!({"title":"Iteration","min":0,"max":10,"interval":2,
        "show_labels":true,"show_ticks":true,"show_major_grid":false});
    histogram["y_axis"] = axis("Count", true);
    histogram["histogram"] = json!({"mode":"auto","value":10,
        "show_normal_curve":true,"mean":3.3,"std_dev":0.1});
    histogram["series_colors"] = json!({"Voltage":"#111111","Current":"#222222"});
    histogram["marker_styles"] = json!({"Voltage":style("square", 7)});
    histogram["show_legend"] = json!(false);
    let mut boxplot = chart("c-boxplot", "boxplot", json!(["Voltage", "Current"]));
    boxplot["x_axis"] = json!({"title":"Iteration","min":0,"max":10,"interval":2,
        "show_labels":true,"show_ticks":true,"show_major_grid":false});
    boxplot["box_plot"] = json!({"show_outliers":false});
    boxplot["series_colors"] = json!({"Voltage":"#111111"});
    boxplot["marker_styles"] = json!({"Voltage":style("square", 7)});
    boxplot["show_legend"] = json!(false);
    let charts = json!([
        line,
        scatter_lines,
        scatter_markers,
        column,
        area,
        bar,
        combo_default,
        combo_left,
        combo_partial,
        histogram,
        boxplot
    ]);
    let wire = json!({
        "name":"Round4",
        "tool_instances":[
            {"id":"supply","tool":"powers","setup":{}},
            {"id":"meter","tool":"meters","setup":{"measurement":"voltage-dc",
                "range_mode":"auto","manual_range":null,"nplc":1,"auto_zero":"on",
                "dcv_input_impedance":null,"current_terminal":null}},
            {"id":"scope","tool":"scopes","setup":{}},
            {"id":"serial","tool":"serial","setup":{"transport":"serial","baud":115200}},
            {"id":"load","tool":"electronicload","setup":{}},
            {"id":"bg-serial","tool":"serial","setup":{"transport":"serial","baud":9600}}
        ],
        "backgrounds":[{"id":"bg","tool_instance_id":"bg-serial","limit_count":null}],
        "workflow":{"interaction":{"enabled":true,"max_active_command_status":4096,
            "buffer":{"enabled":true,"mode":"fifo","overflow_policy":"fail-run"}},
            "steps":steps},
        "output_views":{"charts":charts.as_array().unwrap()[..8]}
    });
    write(&source.join("template.json"), &wire);
    fs::create_dir_all(source.join("resources")).unwrap();
    fs::write(
        source.join("resources/command.bin"),
        [0x41, 0x42, 0x0d, 0x0a],
    )
    .unwrap();
    // Identities for every step, then components: one Arguments
    // reference per step, overview roots for the default/file steps,
    // the full single-field grid for representatives, chart
    // settings, and one whole-workflow overview.
    fn collect(steps: &[Value], ids: &mut Vec<String>) {
        for step in steps {
            ids.push(step["id"].as_str().unwrap().to_owned());
            for branch in ["steps", "then_steps", "else_steps"] {
                if let Some(children) = step[branch].as_array() {
                    collect(children, ids);
                }
            }
        }
    }
    let mut step_ids = Vec::new();
    collect(wire["workflow"]["steps"].as_array().unwrap(), &mut step_ids);
    let mut document = read(&source.join("document.json"));
    document["identities"] = json!(
        step_ids
            .iter()
            .map(|id| json!({"id":format!("step-{id}"),"kind":"step","target":id}))
            .chain(
                ["supply", "meter", "scope", "serial", "load", "bg-serial"]
                    .iter()
                    .map(|id| json!({"id":format!("tool-{id}"),"kind":"tool","target":id})),
            )
            .collect::<Vec<_>>()
    );
    let mut components: Vec<Value> = Vec::new();
    for id in &step_ids {
        components.push(component(
            &format!("args-{id}"),
            "step-reference",
            json!({"identity":format!("step-{id}"),"fields":["arguments"],"note":""}),
        ));
    }
    components.push(component(
        "bind-bg-send",
        "step-reference",
        json!({"identity":"step-bg-send","fields":["bindings"],"note":""}),
    ));
    let overview_roots = [
        "single-empty",
        "recv-empty",
        "query-empty",
        "fg-file",
        "bg-file",
        "bg-send",
    ];
    for id in overview_roots {
        components.push(component(
            &format!("ov-{id}"),
            "workflow-overview",
            json!({"roots":[format!("step-{id}")],"note":""}),
        ));
    }
    // 14 step kinds x 6 fields, one field selected at a time.
    let representatives = [
        "power-set",
        "rep-wait",
        "out-voltage",
        "set-point",
        "rep-if",
        "rep-for",
        "rep-while",
        "rep-assert",
        "rep-message",
        "rep-string",
        "byte-number",
        "rep-array",
        "rep-background",
        "bg-send",
    ];
    let fields = [
        "name",
        "position",
        "type",
        "target",
        "arguments",
        "bindings",
    ];
    for id in representatives {
        for field in fields {
            components.push(component(
                &format!("single-{id}-{field}"),
                "step-reference",
                json!({"identity":format!("step-{id}"),"fields":[field],"note":""}),
            ));
        }
    }
    for chart in charts.as_array().unwrap() {
        let id = chart["id"].as_str().unwrap();
        components.push(component(
            &format!("chart-{id}"),
            "chart-reference",
            json!({"chart_id":id,"fields":["settings"],"note":""}),
        ));
    }
    components.push(component(
        "tool-serial-ref",
        "tool-reference",
        json!({"identity":"tool-serial","fields":["setup"],"note":""}),
    ));
    components.push(component(
        "overview-all",
        "workflow-overview",
        json!({"roots":[],"note":""}),
    ));
    document["components"] = json!(components);
    write(&source.join("document.json"), &document);
    let mut manifest = read(&source.join("manifest.json"));
    manifest["required_tools"] = json!(["electronicload", "meters", "powers", "scopes", "serial"]);
    write(&source.join("manifest.json"), &manifest);
    let example = Example::open(&source, Mode::Normal).unwrap();
    let path = dir.path().join("round4-en.html");
    example.export_html(&path, false).unwrap();
    let output = fs::read_to_string(&path).unwrap();
    let step_sections: Vec<&str> = output
        .split("Step reference")
        .skip(1)
        .map(|section| section.split("</section>").next().unwrap())
        .collect();
    let args = |id: &str| {
        let index = step_ids.iter().position(|step| step == id).unwrap();
        step_sections[index]
    };
    let bind = |id: &str| {
        let index = step_ids.len() + ["bg-send"].iter().position(|b| *b == id).unwrap();
        step_sections[index]
    };
    let overviews: Vec<&str> = output
        .split("Workflow overview")
        .skip(1)
        .map(|section| section.split("</section>").next().unwrap())
        .collect();
    let overview =
        |id: &str| overviews[overview_roots.iter().position(|root| *root == id).unwrap()];
    let chart_sections: Vec<&str> = output
        .split("Chart reference")
        .skip(1)
        .map(|section| section.split("</section>").next().unwrap())
        .collect();
    let chart_section = |id: &str| {
        let index = charts
            .as_array()
            .unwrap()
            .iter()
            .position(|chart| chart["id"] == id)
            .unwrap();
        chart_sections[index]
    };
    // Omitted defaults appear in Arguments and in the overview line
    // of the same step; explicit values are never overwritten.
    for (id, expected) in [
        (
            "single-empty",
            vec![
                "Trigger Timeout (ms): </span>5000",
                "Poll Interval (ms): </span>100",
            ],
        ),
        (
            "single-partial",
            vec![
                "Trigger Timeout (ms): </span>7000",
                "Poll Interval (ms): </span>100",
            ],
        ),
        (
            "recv-empty",
            vec![
                "Receive Mode: </span>Single Read",
                "Max RX Bytes (1–1048576): </span>1024",
                "Fail on Read Timeout: </span>Off",
                "Enable RX Text (UTF-8): </span>Off",
            ],
        ),
        (
            "query-empty",
            vec![
                "Receive Mode: </span>Until Delimiter",
                "Max RX Bytes (1–1048576): </span>1024",
                "TX Data: </span>AT[CR][LF]",
            ],
        ),
        ("shot-empty", vec!["Image Format: </span>PNG"]),
    ] {
        for text in expected {
            assert!(
                args(id).contains(text),
                "{id} arguments missing {text:?}: {}",
                args(id)
            );
        }
    }
    for absent in ["CH9", "channel"] {
        assert!(
            !args("single-partial").contains(absent),
            "{}",
            args("single-partial")
        );
    }
    assert!(
        overview("single-empty").contains("Trigger Timeout (ms): 5000"),
        "{}",
        overview("single-empty")
    );
    assert!(
        overview("single-empty").contains("Poll Interval (ms): 100"),
        "{}",
        overview("single-empty")
    );
    assert!(
        overview("recv-empty").contains("Single Read"),
        "{}",
        overview("recv-empty")
    );
    assert!(
        overview("recv-empty").contains("1024"),
        "{}",
        overview("recv-empty")
    );
    assert!(
        overview("query-empty").contains("Until Delimiter"),
        "{}",
        overview("query-empty")
    );
    assert!(
        overview("query-empty").contains("1024"),
        "{}",
        overview("query-empty")
    );
    // Autoscale omission is "not specified", not an invented default.
    assert!(
        !args("autoscale-empty").contains("Arguments"),
        "{}",
        args("autoscale-empty")
    );
    // Residues from other modes/actions are not taught; the
    // effective parameters of the selected mode remain.
    for (id, present, absent) in [
        (
            "recv-fixed",
            vec![
                "Fixed Length",
                "Expected RX Bytes: </span>4",
                "Fail on Read Timeout: </span>Off",
            ],
            vec!["777", "99", "ABC", "Max RX Bytes", "Idle Gap", "Delimiter"],
        ),
        (
            "recv-delim",
            vec![
                "Until Delimiter",
                "RX Delimiter: </span>[CR][LF]",
                "Max RX Bytes (1–1048576): </span>1024",
            ],
            vec!["44", "55", "Expected RX Bytes", "Idle Gap"],
        ),
        (
            "recv-idle",
            vec![
                "Idle Gap (ms): </span>20",
                "Max RX Bytes (1–1048576): </span>1024",
            ],
            vec!["XYZ", "33", "Expected RX Bytes", "Delimiter"],
        ),
        (
            "recv-single",
            vec!["Single Read", "1024"],
            vec![
                "XYZ",
                "33",
                "55",
                "Expected RX Bytes",
                "Idle Gap",
                "Delimiter",
            ],
        ),
        (
            "query-fixed",
            vec!["Fixed Length", "Expected RX Bytes: </span>2"],
            vec!["777", "Max RX Bytes"],
        ),
        (
            "shot-bmp",
            vec!["Image Format: </span>BMP"],
            vec!["CH1", "Points"],
        ),
        (
            "load-cw",
            vec!["Mode: </span>Constant Power (CW)", "Power: </span>20 W"],
            vec![
                "Range",
                "Current",
                "Voltage",
                "Resistance",
                "Vdrop",
                "slew",
                "9",
            ],
        ),
        (
            "load-cc",
            vec![
                "Current: </span>1 A",
                "Rise slew: </span>0.5",
                "Fall slew: </span>0.25",
            ],
            vec!["A/µs", "Voltage", "Resistance", "Power", "Vdrop"],
        ),
        (
            "load-led",
            vec!["Resistance: </span>10 Ω", "Vdrop: </span>1.2 V"],
            vec!["Current"],
        ),
        (
            "power-set",
            vec![
                "Voltage: </span>5 V",
                "Current Limit: </span>0.2 A",
                "custom_x: </span>1",
            ],
            vec!["Frequency", "999"],
        ),
        ("power-measure", vec!["CH1"], vec!["Voltage", "Current"]),
        (
            "scope-measure",
            vec!["Measurement Item: </span>Vp-p"],
            vec![
                "Source Channel",
                "Acquire Mode",
                "Trigger Timeout",
                "Image Format",
                "Points",
                "Level",
                "Slope",
                "Offset",
                "Position",
                "Channels Mode",
                "Display",
            ],
        ),
        (
            "scope-display",
            vec!["Display: </span>On"],
            vec!["Offset", "9"],
        ),
        (
            "serial-send",
            vec!["TX Data: </span>A[TAB]B[NUL]C\\r\\n"],
            vec!["Receive Mode", "777", "command.bin", "File"],
        ),
    ] {
        for text in present {
            assert!(
                args(id).contains(text),
                "{id} missing {text:?}: {}",
                args(id)
            );
        }
        for text in absent {
            assert!(
                !args(id).contains(text),
                "{id} unexpected {text:?}: {}",
                args(id)
            );
        }
    }
    assert!(
        !args("meter-measure").contains("Arguments"),
        "{}",
        args("meter-measure")
    );
    // Every C0 control and DEL is named; raw controls never reach
    // the browser-visible text. Empty stays (empty), distinct from
    // a literal backslash sequence (asserted above).
    let controls = args("serial-controls");
    for name in [
        "NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "BEL", "BS", "TAB", "LF", "VT", "FF",
        "CR", "SO", "SI", "DLE", "DC1", "DC2", "DC3", "DC4", "NAK", "SYN", "ETB", "CAN", "EM",
        "SUB", "ESC", "FS", "GS", "RS", "US", "DEL",
    ] {
        assert!(
            controls.contains(&format!("[{name}]")),
            "missing [{name}]: {controls}"
        );
    }
    for raw in ['\r', '\u{0}', '\u{7}', '\u{1b}', '\u{7f}'] {
        assert!(
            !controls.contains(raw),
            "raw control {raw:?} in {controls:?}"
        );
    }
    // File information in foreground/background x overview/reference,
    // Path bindings are not a Serial contract, so stored paths only.
    assert!(
        args("fg-file").contains("File: </span>command.bin (4 bytes)"),
        "{}",
        args("fg-file")
    );
    assert!(
        overview("fg-file").contains("command.bin (4 bytes)"),
        "{}",
        overview("fg-file")
    );
    assert!(
        args("bg-file").contains("File: </span>command.bin (4 bytes)"),
        "{}",
        args("bg-file")
    );
    assert!(
        overview("bg-file").contains("Command: Serial Send File"),
        "{}",
        overview("bg-file")
    );
    assert!(
        overview("bg-file").contains("command.bin (4 bytes)"),
        "{}",
        overview("bg-file")
    );
    assert!(
        args("bg-send").contains("TX Data: </span>X[CR]Y[LF]"),
        "{}",
        args("bg-send")
    );
    assert!(
        bind("bg-send").contains("TX Data: </span>Fixed value P[TAB]Q"),
        "{}",
        bind("bg-send")
    );
    assert!(
        overview("bg-send").contains("Command: Serial Send"),
        "{}",
        overview("bg-send")
    );
    assert!(
        overview("bg-send").contains("Fixed value P[TAB]Q"),
        "{}",
        overview("bg-send")
    );
    assert!(
        !overview("bg-send").contains("X[CR]"),
        "{}",
        overview("bg-send")
    );
    // Process input labels name the input type per operation, in
    // Arguments and in the overview summary alike.
    let overview_all = overviews[overviews.len() - 1];
    let overview_line = |needle: &str| {
        overview_all
            .split("<li><strong>")
            .find(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("overview line {needle:?} in {overview_all}"))
    };
    for (id, label, absent) in [
        (
            "byte-number",
            "Input Number: Fixed value -2",
            "Input Hex String",
        ),
        (
            "byte-text",
            "Input String: Fixed value AB",
            "Input Hex String",
        ),
        (
            "byte-hex-text",
            "Input Hex String: Fixed value 4142",
            "Input Number",
        ),
        (
            "byte-concat",
            "Input Hex String: Fixed value AA",
            "Input Number",
        ),
    ] {
        assert!(
            args(id).contains(&label.replace(": ", ": </span>")),
            "{id}: {}",
            args(id)
        );
        assert!(!args(id).contains(absent), "{id}: {}", args(id));
        assert!(overview_line(label).contains(label), "{id} overview");
    }
    assert!(
        args("byte-concat").contains("Append: </span>Fixed value 01"),
        "{}",
        args("byte-concat")
    );
    // -0 keeps its sign; the largest u64 stays exact.
    assert!(
        args("out-negzero").contains("Fixed value -0"),
        "{}",
        args("out-negzero")
    );
    assert!(
        overview_line("NegZero").contains("Fixed value -0"),
        "{}",
        overview_line("NegZero")
    );
    assert!(
        args("out-bigint").contains("18446744073709551615"),
        "{}",
        args("out-bigint")
    );
    // Single-field grid: each selected field alone gives only that
    // field's row (or no row where the field does not apply).
    let single_base = step_ids.len() + 1;
    let single = |id: &str, field: &str| {
        let index = single_base
            + representatives.iter().position(|rep| *rep == id).unwrap() * fields.len()
            + fields.iter().position(|name| *name == field).unwrap();
        step_sections[index]
    };
    let field_labels = [
        ("name", "Name"),
        ("position", "Position"),
        ("type", "Type"),
        ("target", "Target"),
        ("arguments", "Arguments"),
        ("bindings", "Bindings"),
    ];
    // Fields that produce no row for a representative.
    let no_row: &[(&str, &str)] = &[
        ("rep-wait", "target"),
        ("rep-wait", "bindings"),
        ("out-voltage", "target"),
        ("set-point", "target"),
        ("rep-if", "target"),
        ("rep-for", "target"),
        ("rep-for", "bindings"),
        ("rep-while", "target"),
        ("rep-assert", "target"),
        ("rep-string", "target"),
        ("byte-number", "target"),
        ("rep-array", "target"),
        ("rep-background", "bindings"),
    ];
    for id in representatives {
        for (field, label) in field_labels {
            let section = single(id, field);
            if no_row.contains(&(id, field)) {
                assert!(!section.contains("<dt>"), "{id}/{field}: {section}");
            } else {
                assert_eq!(
                    section.matches("<dt>").count(),
                    1,
                    "{id}/{field}: {section}"
                );
                assert!(
                    section.contains(&format!("<dt>{label}</dt>")),
                    "{id}/{field}: {section}"
                );
            }
        }
    }
    // The three named alignments, plus the same rule for neighbours.
    assert!(
        single("set-point", "name").contains("Set Variable: setpoint"),
        "{}",
        single("set-point", "name")
    );
    assert!(
        single("rep-for", "type").contains("For loop"),
        "{}",
        single("rep-for", "type")
    );
    assert!(
        single("bg-send", "name").contains("BG Command: Serial Send"),
        "{}",
        single("bg-send", "name")
    );
    assert!(
        single("out-voltage", "name").contains("Output: Voltage"),
        "{}",
        single("out-voltage", "name")
    );
    assert!(
        single("power-set", "type").contains("Tool action (Power Set Output)"),
        "{}",
        single("power-set", "type")
    );
    assert!(
        single("rep-wait", "arguments").contains("Duration (ms): </span>250"),
        "{}",
        single("rep-wait", "arguments")
    );
    assert!(
        single("rep-background", "name").contains("Background Worker ON"),
        "{}",
        single("rep-background", "name")
    );
    // Chart axis semantics and series filtering per type.
    let line = chart_section("c-line");
    for present in ["Voltage", "Square", "#111111", "#222222", "Y Axis", "Volts"] {
        assert!(line.contains(present), "line missing {present:?}: {line}");
    }
    for absent in ["Ghost", "Diamond", "Triangle", "#333333", "Iteration"] {
        assert!(!line.contains(absent), "line unexpected {absent:?}: {line}");
    }
    let scatter_lines = chart_section("c-scatter-lines");
    for present in [
        "Display: </span>Lines",
        "Line width: </span>3",
        "#111111",
        "Title: </span>Iteration",
    ] {
        assert!(
            scatter_lines.contains(present),
            "scatter-lines missing {present:?}: {scatter_lines}"
        );
    }
    for absent in ["Marker size", "Square", "Ghost", "#333333"] {
        assert!(
            !scatter_lines.contains(absent),
            "scatter-lines unexpected {absent:?}: {scatter_lines}"
        );
    }
    let scatter_markers = chart_section("c-scatter-markers");
    for present in ["Marker size: </span>6", "Diamond", "#444444"] {
        assert!(
            scatter_markers.contains(present),
            "scatter-markers missing {present:?}: {scatter_markers}"
        );
    }
    for absent in ["Line width", "99", "X Axis"] {
        assert!(
            !scatter_markers.contains(absent),
            "scatter-markers unexpected {absent:?}: {scatter_markers}"
        );
    }
    let column = chart_section("c-column");
    for present in [
        "#111111",
        "Legend position: </span>Bottom",
        "Enable zoom: </span>On",
        "Show zoom slider: </span>Off",
    ] {
        assert!(
            column.contains(present),
            "column missing {present:?}: {column}"
        );
    }
    for absent in ["Square", "Ghost", "#333333"] {
        assert!(
            !column.contains(absent),
            "column unexpected {absent:?}: {column}"
        );
    }
    let area = chart_section("c-area");
    assert!(area.contains("#111111"), "{area}");
    for absent in ["Square", "Show All Raw Data", ">Series:"] {
        assert!(!area.contains(absent), "area unexpected {absent:?}: {area}");
    }
    // Bar: the stored X axis is drawn vertically (Y Axis heading,
    // category title/bounds), the stored Y axis horizontally.
    let bar = chart_section("c-bar");
    let bar_y = bar
        .split("Y Axis")
        .nth(1)
        .unwrap()
        .split("X Axis")
        .next()
        .unwrap();
    for present in [
        "Title: </span>Sample",
        "Minimum: </span>0",
        "Maximum: </span>10",
        "Major unit: </span>2",
    ] {
        assert!(bar_y.contains(present), "bar Y missing {present:?}: {bar}");
    }
    let bar_x = bar.split("X Axis").nth(1).unwrap();
    for present in [
        "Title: </span>Volts",
        "Minimum: </span>-1",
        "Maximum: </span>5",
    ] {
        assert!(bar_x.contains(present), "bar X missing {present:?}: {bar}");
    }
    for absent in ["Square", "Ghost", "Zoom"] {
        assert!(!bar.contains(absent), "bar unexpected {absent:?}: {bar}");
    }
    // Combo default allocation and right-axis gating.
    let combo_default = chart_section("c-combo-default");
    for present in [
        "Voltage",
        "Column",
        "Left Y Axis",
        "Current",
        "Line",
        "Right Y Axis",
        "Amps",
        "Volts",
        "#111111",
        "#222222",
    ] {
        assert!(
            combo_default.contains(present),
            "combo-default missing {present:?}: {combo_default}"
        );
    }
    for absent in ["Square", "Diamond"] {
        assert!(
            !combo_default.contains(absent),
            "combo-default unexpected {absent:?}: {combo_default}"
        );
    }
    let combo_left = chart_section("c-combo-left");
    for present in ["Diamond", "Lines + markers"] {
        assert!(
            combo_left.contains(present),
            "combo-left missing {present:?}: {combo_left}"
        );
    }
    for absent in ["Ghost", "Square", "Amps", "Right Y Axis"] {
        assert!(
            !combo_left.contains(absent),
            "combo-left unexpected {absent:?}: {combo_left}"
        );
    }
    // A template saves at most 8 charts; the remaining chart types
    // are exported in a second document with the same steps.
    let mut wire = read(&source.join("template.json"));
    wire["output_views"]["charts"] = json!(charts.as_array().unwrap()[8..]);
    write(&source.join("template.json"), &wire);
    let example = Example::open(&source, Mode::Normal).unwrap();
    let path = dir.path().join("round4-charts.html");
    example.export_html(&path, false).unwrap();
    let output = fs::read_to_string(&path).unwrap();
    let chart_sections: Vec<&str> = output
        .split("Chart reference")
        .skip(1)
        .map(|section| section.split("</section>").next().unwrap())
        .collect();
    let chart_section = |id: &str| {
        let index = charts.as_array().unwrap()[8..]
            .iter()
            .position(|chart| chart["id"] == id)
            .unwrap();
        chart_sections[index + 8]
    };
    let combo_partial = chart_section("c-combo-partial");
    for present in ["Voltage", "Column", "Left Y", "Current", "Diamond"] {
        assert!(
            combo_partial.contains(present),
            "combo-partial missing {present:?}: {combo_partial}"
        );
    }
    let histogram = chart_section("c-histogram");
    for present in [
        "Title: </span>Iteration",
        "Show normal curve: </span>On",
        "Mean: </span>3.3",
        "#111111",
    ] {
        assert!(
            histogram.contains(present),
            "histogram missing {present:?}: {histogram}"
        );
    }
    for absent in [
        "Minimum",
        "Maximum",
        "Major unit",
        "Count",
        "Bins",
        "#222222",
        "Square",
        "Show legend",
    ] {
        assert!(
            !histogram.contains(absent),
            "histogram unexpected {absent:?}: {histogram}"
        );
    }
    let boxplot = chart_section("c-boxplot");
    for present in ["Title: </span>Iteration", "Show outliers: </span>Off"] {
        assert!(
            boxplot.contains(present),
            "boxplot missing {present:?}: {boxplot}"
        );
    }
    for absent in [
        "Minimum",
        "Maximum",
        "Major unit",
        "#111111",
        "Square",
        "Series colors",
        "Show legend",
    ] {
        assert!(
            !boxplot.contains(absent),
            "boxplot unexpected {absent:?}: {boxplot}"
        );
    }
    // Omitted UART setup fields run with the Core defaults.
    let tool_section = output
        .split("Tool reference")
        .nth(1)
        .unwrap()
        .split("</section>")
        .next()
        .unwrap();
    for present in [
        "Data Bits: </span>8",
        "Parity: </span>None",
        "Stop Bits: </span>1",
        "Flow Control: </span>None",
        "UART I/O Timeout (ms): </span>1000",
    ] {
        assert!(
            tool_section.contains(present),
            "setup missing {present:?}: {tool_section}"
        );
    }
    // No raw snake_case keys in either language, except the
    // deliberately unknown custom parameters kept verbatim.
    let raw_keys = [
        "tx_format",
        "tx_value",
        "delimiter_format",
        "delimiter_value",
        "receive_mode",
        "max_bytes",
        "expected_bytes",
        "idle_gap_ms",
        "fail_on_read_timeout",
        "enable_rx_text",
        "trigger_timeout_ms",
        "trigger_poll_interval_ms",
        "acquire_mode",
        "source_channel",
        "volts_per_division",
        "seconds_per_division",
        "rise_slew",
        "fall_slew",
        "byte_order",
        "number_format",
        "start_index",
        "byte_count",
        "byte_index",
        "duration_ms",
        "max_iterations",
        "wait_for_completion",
        "scatter_x_output",
        "marker_styles",
        "series_colors",
        "show_legend",
        "legend_position",
        "image_background",
        "show_all_raw_data",
        "show_slider",
        "x_axis",
        "y_axis",
        "right_axis",
        "show_labels",
        "show_ticks",
        "show_major_grid",
        "marker_size",
        "line_width",
        "show_normal_curve",
        "std_dev",
        "show_outliers",
        "fill_color",
        "border_color",
        "background_id",
        "tool_instance_id",
        "source_step",
        "step_id",
    ];
    for key in raw_keys {
        assert!(!output.contains(key), "raw key {key} in en output");
    }
    assert!(output.contains("custom_x"), "unknown custom key kept");
    assert!(!output.contains("A/µs"), "unbased slew unit in en output");
    // Traditional Chinese: same semantics, localized labels.
    manifest["language"] = json!("zh-TW");
    write(&source.join("manifest.json"), &manifest);
    let example = Example::open(&source, Mode::Normal).unwrap();
    let zh_path = dir.path().join("round4-zh.html");
    example.export_html(&zh_path, false).unwrap();
    let zh = fs::read_to_string(&zh_path).unwrap();
    for expected in [
        "設定變數：setpoint",
        "For i = 0..3",
        "背景命令",
        "背景命令：Serial 傳送",
        "傳送內容：</span>AT[CR][LF]",
        "輸入數值：</span>固定值 -2",
        "輸入字串：</span>固定值 AB",
        "檔案：</span>command.bin（4 個位元組）",
        "左 Y 軸",
        "右 Y 軸",
        "持續時間（ms）：</span>250",
        "上升斜率：</span>0.5",
    ] {
        assert!(zh.contains(expected), "zh missing {expected:?}");
    }
    for key in raw_keys {
        assert!(!zh.contains(key), "raw key {key} in zh output");
    }
    assert!(!zh.contains("A/µs"), "unbased slew unit in zh output");
}

/// Differential verification twin of the Desktop reader test in
/// apps/desktop/tests/reference-differential.test.tsx: both sides
/// render the same shared fixture probe by probe and must produce
/// the same canonical text per locale (probes x 2 cells).
/// Canonicalization only removes presentation format without
/// semantics, identically on both sides; see the frontend test.
/// Run with DIFF_DUMP=/tmp/rust.json to inspect actual output while
/// reconciling the two sides.
#[test]
fn html_export_reference_differential() {
    fn canonical_line(raw: &str) -> String {
        let mut line = String::new();
        for ch in raw.chars() {
            match ch {
                '\r' => line.push_str("<CR>"),
                '\t' => line.push_str("<TAB>"),
                ch if ch.is_control() => line.push_str(&format!("<U+{:04X}>", ch as u32)),
                '：' => line.push(':'),
                '（' => line.push('('),
                '）' => line.push(')'),
                '、' => line.push(','),
                '／' => line.push('/'),
                '；' => line.push(';'),
                ch => line.push(ch),
            }
        }
        let mut out = String::new();
        let mut chars = line.chars().peekable();
        while let Some(ch) = chars.next() {
            out.push(ch);
            if ch == ':' || ch == ',' {
                while chars.peek() == Some(&' ') {
                    chars.next();
                }
            }
        }
        let indent_len = out.len() - out.trim_start().len();
        let (indent, body) = out.split_at(indent_len);
        let body = body.trim_end();
        let position = |text: &str| {
            !text.is_empty()
                && text
                    .chars()
                    .all(|ch| ch.is_ascii_digit() || ch == '.' || ch.is_ascii_uppercase())
        };
        let body = if let Some(rest) = body.strip_prefix("Step ").filter(|rest| position(rest)) {
            rest.to_owned()
        } else if let Some(rest) = body
            .strip_prefix("第 ")
            .and_then(|rest| rest.strip_suffix(" 步"))
            .filter(|rest| position(rest))
        {
            rest.to_owned()
        } else if let Some((head, tail)) = body.split_once(" · ")
            && position(head)
        {
            format!("{head}. {tail}")
        } else {
            body.to_owned()
        };
        let body = body
            .replace(" · ", ",")
            .replace(" (", "(")
            .replace("開啟(ON)", "開啟")
            .replace("關閉(OFF)", "關閉");
        let body = match body
            .split_once("the value of variable \"")
            .and_then(|(before, rest)| {
                rest.split_once('"')
                    .map(|(name, after)| format!("{before}Variable {name}{after}"))
            }) {
            Some(body) => body,
            None => body,
        };
        let body = match body.split_once("變數「").and_then(|(before, rest)| {
            rest.split_once("」的值")
                .map(|(name, after)| format!("{before}變數 {name}{after}"))
        }) {
            Some(body) => body,
            None => body,
        };
        let body = match body.strip_prefix("筆數:") {
            Some(rest) => format!("Count(組數):{rest}"),
            None => body,
        };
        let body = match body.as_str() {
            "Kind:All" => "Get Mode:All".to_owned(),
            "種類:全部" => "取得模式:全部".to_owned(),
            _ => body,
        };
        let body = body.strip_suffix(':').unwrap_or(&body);
        format!("{indent}{body}")
    }
    fn canonical(text: &str) -> String {
        text.replace('\r', "<CR>")
            .lines()
            .map(canonical_line)
            .filter(|line| !line.trim().is_empty())
            // Overview summary segment order is presentation (stored
            // order in the reader, editor rank in the export); the
            // title stays first.
            .map(|line| match line.split_once(" — ") {
                Some((title, summary)) => {
                    let mut segments: Vec<&str> = summary.split(',').collect();
                    segments.sort();
                    format!("{title} — {}", segments.join(","))
                }
                None => line,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    // Reference fields: field order is the author's selection and
    // stays; within a field, parameter order is presentation (stored
    // order in the reader, editor rank in the export), so sibling
    // lines sort. Group headers one side prints and the other
    // flattens away are format only; their children carry semantics.
    fn canonical_fields(fields: &[(String, Vec<String>)]) -> String {
        #[derive(Clone)]
        struct Node {
            text: String,
            children: Vec<Node>,
        }
        const DROP_HEADERS: &[&str] = &[
            "Arguments",
            "參數",
            "Range",
            "範圍",
            "Fields",
            "欄位",
            "Combo",
            "組合圖",
            "Selection",
            "選取範圍",
            "Box & Whisker",
            "盒鬚圖",
        ];
        const DROP_LINES: &[&str] = &[
            "Operation:BG Command",
            "操作:背景命令",
            "Operation:Get Latest",
            "操作:取得最新資料",
            "Operation:Wait Next",
            "操作:等待下一筆",
            "Operation:Get Buffer Data",
            "操作:取得 Buffer 資料(Get Buffer Data)",
            "Operation:Get Buffer Status",
            "操作:取得 Buffer 狀態(Get Buffer Status)",
            "Operation:Get Command Result",
            "操作:取得命令結果",
            "Kind:Count",
            "種類:筆數",
        ];
        fn transform(nodes: Vec<Node>) -> Vec<Node> {
            nodes
                .into_iter()
                .flat_map(|mut node| {
                    node.children = transform(node.children);
                    if DROP_LINES.contains(&node.text.as_str())
                        || DROP_HEADERS.contains(&node.text.as_str())
                    {
                        node.children
                    } else if (node.text.starts_with("Operation:")
                        || node.text.starts_with("操作:"))
                        && !node.children.is_empty()
                    {
                        let children = std::mem::take(&mut node.children);
                        let mut rows = vec![node];
                        rows.extend(children);
                        rows
                    } else {
                        vec![node]
                    }
                })
                .collect()
        }
        fn sort(nodes: &mut [Node]) {
            for node in nodes.iter_mut() {
                sort(&mut node.children);
            }
            nodes.sort_by(|a, b| a.text.cmp(&b.text));
        }
        fn emit(nodes: &[Node], depth: usize, out: &mut Vec<String>) {
            for node in nodes {
                out.push(format!("{}{}", "  ".repeat(depth), node.text));
                emit(&node.children, depth + 1, out);
            }
        }
        let mut out = Vec::new();
        for (label, lines) in fields {
            let mut roots: Vec<Node> = Vec::new();
            // Stack of (depth, path) is avoided by rebuilding with an
            // explicit parent stack of node pointers via recursion on
            // (depth, text) rows.
            let rows: Vec<(usize, String)> = lines
                .iter()
                .flat_map(|line| {
                    line.replace('\r', "<CR>")
                        .lines()
                        .map(str::to_owned)
                        .collect::<Vec<_>>()
                })
                .map(|line| canonical_line(&line))
                .filter(|line| !line.trim().is_empty())
                .map(|line| {
                    let indent = line.len() - line.trim_start().len();
                    (indent / 2, line.trim().to_owned())
                })
                .collect();
            fn build(rows: &[(usize, String)], index: &mut usize, depth: usize) -> Vec<Node> {
                let mut nodes: Vec<Node> = Vec::new();
                while *index < rows.len() && rows[*index].0 >= depth {
                    if rows[*index].0 > depth {
                        // Deeper than expected: attach to the last node.
                        let children = build(rows, index, rows[*index].0);
                        if let Some(last) = nodes.last_mut() {
                            last.children.extend(children);
                        } else {
                            nodes.extend(children);
                        }
                        continue;
                    }
                    let text = rows[*index].1.clone();
                    *index += 1;
                    let children = build(rows, index, depth + 1);
                    nodes.push(Node { text, children });
                }
                nodes
            }
            let mut index = 0;
            roots.extend(build(&rows, &mut index, 0));
            let mut content = transform(roots);
            if content.is_empty() {
                continue;
            }
            sort(&mut content);
            out.push(canonical_line(&format!("{label}:")));
            emit(&content, 0, &mut out);
        }
        out.join("\n")
    }
    fn unescape(text: &str) -> String {
        text.replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&amp;", "&")
    }
    // HTML fragment to indented text lines: <li> starts a line at the
    // current list depth, nested <ul> deepens, other tags are inline.
    fn html_lines(html: &str) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        let mut current = String::new();
        let mut depth = 0usize;
        let mut rest = html;
        let flush = |lines: &mut Vec<String>, current: &mut String, depth: usize| {
            let text = unescape(current).trim().to_owned();
            if !text.is_empty() {
                lines.push(format!("{}{text}", "  ".repeat(depth)));
            }
            current.clear();
        };
        while let Some(open) = rest.find('<') {
            current.push_str(&rest[..open]);
            let Some(close) = rest[open..].find('>') else {
                break;
            };
            let tag = &rest[open + 1..open + close];
            let name = tag
                .trim_start_matches('/')
                .split([' ', '/'])
                .next()
                .unwrap_or("");
            match (tag.starts_with('/'), name) {
                (false, "ul") => {
                    flush(&mut lines, &mut current, depth.saturating_sub(1));
                    depth += 1;
                }
                (true, "ul") => {
                    flush(&mut lines, &mut current, depth.saturating_sub(1));
                    depth = depth.saturating_sub(1);
                }
                (false, "li") => flush(&mut lines, &mut current, depth.saturating_sub(1)),
                (true, "li") => flush(&mut lines, &mut current, depth.saturating_sub(1)),
                (false, "p") => flush(&mut lines, &mut current, depth.saturating_sub(1)),
                (true, "p") => flush(&mut lines, &mut current, depth),
                _ => {}
            }
            rest = &rest[open + close + 1..];
        }
        current.push_str(rest);
        flush(&mut lines, &mut current, depth.saturating_sub(1));
        lines
    }
    fn section_text(section: &str, kind: &str, single_root: bool) -> String {
        if kind == "overview" {
            let mut lines = html_lines(section);
            // Drop the section heading line.
            if !lines.is_empty() {
                lines.remove(0);
            }
            if single_root {
                lines.truncate(1);
            }
            return canonical(&lines.join("\n"));
        }
        let mut fields: Vec<(String, Vec<String>)> = Vec::new();
        let mut rest = section;
        while let Some(dt) = rest.find("<dt>") {
            let after = &rest[dt + 4..];
            let Some(dt_end) = after.find("</dt>") else {
                break;
            };
            let label = unescape(&after[..dt_end]);
            let after = &after[dt_end + 5..];
            let Some(dd) = after.find("<dd>") else { break };
            let after = &after[dd + 4..];
            let Some(dd_end) = after.find("</dd>") else {
                break;
            };
            fields.push((label, html_lines(&after[..dd_end])));
            rest = &after[dd_end + 5..];
        }
        if fields.is_empty() && section.contains("muted") {
            return "UNAVAILABLE".to_owned();
        }
        canonical_fields(&fields)
    }

    let fixture: Value = serde_json::from_str(include_str!(
        "../../../apps/desktop/tests/fixtures/reference-differential.json"
    ))
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let source = complete_source(dir.path());
    fs::create_dir_all(source.join("resources")).unwrap();
    for (path, content) in fixture["resources"].as_object().unwrap() {
        fs::write(source.join(path), content.as_str().unwrap()).unwrap();
    }
    let probes = fixture["probes"].as_array().unwrap();
    let charts = fixture["template"]["output_views"]["charts"]
        .as_array()
        .unwrap()
        .clone();
    let mut actual = serde_json::Map::new();
    for (locale, language) in [("en", "en"), ("zh-TW", "zh-TW")] {
        // A template saves at most 8 charts: export the chart probes
        // in their legal group, everything else with the first group.
        for group in 0..2 {
            let group_charts: Vec<Value> = if group == 0 {
                charts.iter().take(8).cloned().collect()
            } else {
                charts.iter().skip(8).cloned().collect()
            };
            let group_ids: Vec<&str> = group_charts
                .iter()
                .filter_map(|chart| chart["id"].as_str())
                .collect();
            let selected: Vec<&Value> = probes
                .iter()
                .filter(|probe| {
                    if probe["kind"] == "chart" {
                        group_ids.contains(&probe["target"].as_str().unwrap_or_default())
                    } else {
                        group == 0
                    }
                })
                .collect();
            let mut wire = fixture["template"].clone();
            wire["output_views"]["charts"] = json!(group_charts);
            write(&source.join("template.json"), &wire);
            let mut document = read(&source.join("document.json"));
            fn collect(steps: &[Value], ids: &mut Vec<String>) {
                for step in steps {
                    ids.push(step["id"].as_str().unwrap().to_owned());
                    for branch in ["steps", "then_steps", "else_steps"] {
                        if let Some(children) = step[branch].as_array() {
                            collect(children, ids);
                        }
                    }
                }
            }
            let mut step_ids = Vec::new();
            collect(wire["workflow"]["steps"].as_array().unwrap(), &mut step_ids);
            document["identities"] = json!(
                step_ids
                    .iter()
                    .map(|id| json!({"id":format!("id-{id}"),"kind":"step","target":id}))
                    .chain(
                        wire["tool_instances"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|tool| {
                                let id = tool["id"].as_str().unwrap();
                                json!({"id":format!("id-{id}"),"kind":"tool","target":id})
                            }),
                    )
                    .collect::<Vec<_>>()
            );
            document["components"] = json!(
                selected
                    .iter()
                    .enumerate()
                    .map(|(index, probe)| {
                        let kind = probe["kind"].as_str().unwrap();
                        let props = match kind {
                            "overview" => json!({
                                "roots": probe["target"].as_str()
                                    .map(|target| vec![format!("id-{target}")])
                                    .unwrap_or_default(),
                                "note": ""
                            }),
                            "chart" => json!({
                                "chart_id": probe["target"],
                                "fields": probe["fields"],
                                "note": ""
                            }),
                            _ => json!({
                                "identity": format!("id-{}", probe["target"].as_str().unwrap()),
                                "fields": probe["fields"],
                                "note": ""
                            }),
                        };
                        let component_kind = match kind {
                            "overview" => "workflow-overview",
                            "step" => "step-reference",
                            "tool" => "tool-reference",
                            _ => "chart-reference",
                        };
                        component(&format!("probe-{index}"), component_kind, props)
                    })
                    .collect::<Vec<_>>()
            );
            write(&source.join("document.json"), &document);
            let mut manifest = read(&source.join("manifest.json"));
            manifest["language"] = json!(language);
            manifest["required_tools"] = json!([
                "electronicload",
                "meters",
                "powers",
                "scopes",
                "serial",
                "wavegen"
            ]);
            write(&source.join("manifest.json"), &manifest);
            let example = Example::open(&source, Mode::Normal).unwrap();
            let path = dir.path().join(format!("diff-{locale}-{group}.html"));
            example.export_html(&path, false).unwrap();
            let output = fs::read_to_string(&path).unwrap();
            let sections: Vec<&str> = output
                .split("<section class=\"reference\">")
                .skip(1)
                .map(|section| section.split("</section>").next().unwrap())
                .collect();
            assert_eq!(
                sections.len(),
                selected.len(),
                "section count {locale} group {group}"
            );
            for (probe, section) in selected.iter().zip(&sections) {
                let kind = probe["kind"].as_str().unwrap();
                let text = section_text(section, kind, !probe["target"].is_null());
                actual
                    .entry(probe["id"].as_str().unwrap().to_owned())
                    .or_insert_with(|| json!({}))[locale] = json!(text);
            }
        }
    }
    if let Some(dump) = test_paths::from_env("DIFF_DUMP") {
        fs::write(
            dump,
            serde_json::to_string_pretty(&Value::Object(actual.clone())).unwrap(),
        )
        .unwrap();
    }
    let allowed: std::collections::HashMap<String, String> = fixture["allowedDifferences"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["side"] == "rust")
        .map(|entry| {
            (
                format!(
                    "{}|{}",
                    entry["probe"].as_str().unwrap(),
                    entry["locale"].as_str().unwrap()
                ),
                entry["text"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let mut failures = Vec::new();
    for probe in probes {
        for locale in ["en", "zh-TW"] {
            let id = probe["id"].as_str().unwrap();
            let expected = allowed
                .get(&format!("{id}|{locale}"))
                .map(String::as_str)
                .or_else(|| fixture["expected"][id][locale].as_str());
            let got = actual[id][locale].as_str().unwrap_or_default();
            match expected {
                None => failures.push(format!("{id} {locale}: no expected text")),
                Some(expected) if expected != got => failures.push(format!(
                    "{id} {locale}:\n--- expected ---\n{expected}\n--- actual ---\n{got}"
                )),
                _ => {}
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
