use super::*;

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
