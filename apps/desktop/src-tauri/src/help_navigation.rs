pub(super) fn help_url(locale: &str, theme: &str) -> Result<tauri::WebviewUrl, String> {
    let page = match locale {
        "en" => "desktop.html",
        "zh-TW" => "desktop.zh-TW.html",
        _ => return Err("Help locale must be en or zh-TW".to_owned()),
    };
    if !matches!(theme, "system" | "light" | "dark") {
        return Err("Help theme must be system, light, or dark".to_owned());
    }
    Ok(tauri::WebviewUrl::App(
        format!("help/{page}?theme={theme}").into(),
    ))
}

pub(super) fn help_navigation_target(
    main_url: &tauri::Url,
    current_url: &tauri::Url,
    url: &tauri::WebviewUrl,
) -> Result<Option<tauri::Url>, String> {
    let tauri::WebviewUrl::App(path) = url else {
        return Err("Help requires an application asset".to_owned());
    };
    let target = main_url
        .join(&format!("/{}", path.to_string_lossy()))
        .map_err(|error| error.to_string())?;
    // A second Help click should not reset a chapter when locale and theme match.
    // Preserve the selected chapter when the Desktop preference changes.
    let current_page = current_url.path().rsplit('/').next().unwrap_or("");
    let (stem, current_locale) = if let Some(base) = current_page.strip_suffix(".zh-TW.html") {
        (base, "zh-TW")
    } else if let Some(base) = current_page.strip_suffix(".html") {
        (base, "en")
    } else {
        ("desktop", "")
    };
    let valid_stem = matches!(
        stem,
        "desktop"
            | "guide-getting-started"
            | "guide-external-tools"
            | "guide-tool-setup"
            | "guide-workflow-editor"
            | "steps-input-values"
            | "steps-powers"
            | "steps-wavegen"
            | "steps-meters"
            | "steps-electronicload"
            | "steps-workflow"
            | "steps-scopes"
            | "steps-background"
            | "guide-execution"
            | "guide-background-streaming"
            | "guide-results"
            | "guide-charts"
            | "guide-results-and-export"
            | "guide-templates-and-settings"
            | "guide-development-and-automation"
            | "guide-troubleshooting"
            | "steps-serial"
    );
    let desired_locale = if target.path().ends_with(".zh-TW.html") {
        "zh-TW"
    } else {
        "en"
    };
    let desired_theme = target.query().unwrap_or("theme=system");
    if current_url.origin() == target.origin()
        && current_url.path().starts_with("/help/")
        && valid_stem
        && current_locale == desired_locale
        && current_url.query() == Some(desired_theme)
    {
        return Ok(None);
    }
    if current_url.origin() != target.origin()
        || !valid_stem
        || !current_url.path().starts_with("/help/")
    {
        return Ok(Some(target));
    }
    let locale_suffix = if desired_locale == "zh-TW" {
        ".zh-TW"
    } else {
        ""
    };
    Ok(Some(
        main_url
            .join(&format!("/help/{stem}{locale_suffix}.html?{desired_theme}"))
            .map_err(|error| error.to_string())?,
    ))
}
