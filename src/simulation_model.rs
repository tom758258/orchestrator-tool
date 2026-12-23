//! Supported external Tool simulation identities (not instrument capabilities).
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct SimulationModel {
    pub tool: &'static str,
    pub id: &'static str,
    pub name: &'static str,
    #[serde(skip)]
    pub resource: Option<&'static str>,
}

const fn model(
    tool: &'static str,
    id: &'static str,
    name: &'static str,
    resource: Option<&'static str>,
) -> SimulationModel {
    SimulationModel {
        tool,
        id,
        name,
        resource,
    }
}

pub(crate) const METERS_DEFAULT_ID: &str = "keysight-34461a";
pub(crate) const METERS_DEFAULT_RESOURCE: &str = "SIM::34461A";
pub(crate) const POWERS_DEFAULT_ID: &str = "keysight-e36312a";
pub(crate) const POWERS_DEFAULT_RESOURCE: &str = "USB0::SIM::E36312A::INSTR";
pub(crate) const SCOPES_DEFAULT_ID: &str = "keysight-dsox4024a";
pub(crate) const WAVEGEN_DEFAULT_ID: &str = "keysight-33512b";
pub(crate) const LOAD_DEFAULT_ID: &str = "itech-it8812c";

// First entry for each tool preserves the existing default.
pub const MODELS: &[SimulationModel] = &[
    model(
        "meters",
        METERS_DEFAULT_ID,
        "Keysight 34461A",
        Some(METERS_DEFAULT_RESOURCE),
    ),
    model(
        "meters",
        "keysight-34460a",
        "Keysight 34460A",
        Some("SIM::34460A"),
    ),
    model(
        "powers",
        POWERS_DEFAULT_ID,
        "Keysight E36312A",
        Some(POWERS_DEFAULT_RESOURCE),
    ),
    model(
        "powers",
        "keysight-edu36311a",
        "Keysight EDU36311A",
        Some("USB0::SIM::EDU36311A::INSTR"),
    ),
    model(
        "powers",
        "keysight-e3646a",
        "Keysight E3646A",
        Some("ASRL1::SIM::E3646A::INSTR"),
    ),
    model(
        "powers",
        "gw-instek-psm-2010",
        "GW Instek PSM-2010",
        Some("ASRL1::SIM::PSM2010::INSTR"),
    ),
    model("scopes", SCOPES_DEFAULT_ID, "Keysight DSOX4024A", None),
    model("scopes", "keysight-dsox2004a", "Keysight DSOX2004A", None),
    model("scopes", "keysight-dsox3024a", "Keysight DSOX3024A", None),
    model("scopes", "keysight-dsox4034a", "Keysight DSOX4034A", None),
    model("scopes", "tektronix-tbs2074", "Tektronix TBS2074", None),
    model("scopes", "tektronix-tds2024b", "Tektronix TDS2024B", None),
    model("scopes", "tektronix-tbs1052b", "Tektronix TBS1052B", None),
    model("wavegen", WAVEGEN_DEFAULT_ID, "Keysight 33512B", None),
    model("wavegen", "keysight-33510b", "Keysight 33510B", None),
    model("wavegen", "keysight-33521b", "Keysight 33521B", None),
    model("electronicload", LOAD_DEFAULT_ID, "ITECH IT8812C", None),
];

/// Missing means the existing default. An explicit unknown identity is an error.
pub fn resolve(tool: &str, id: Option<&str>) -> Result<Option<&'static SimulationModel>, String> {
    let result = MODELS
        .iter()
        .find(|m| m.tool == tool && id.is_none_or(|id| m.id == id));
    if result.is_none() && id.is_some() {
        return Err(format!(
            "Invalid simulation model {:?} for {tool}",
            id.unwrap_or_default()
        ));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn simulation_catalog_is_scoped_to_tool_and_default() {
        assert_eq!(MODELS.len(), 17);
        for (tool, default, count) in [
            ("meters", "keysight-34461a", 2),
            ("powers", "keysight-e36312a", 4),
            ("scopes", "keysight-dsox4024a", 7),
            ("wavegen", "keysight-33512b", 3),
            ("electronicload", "itech-it8812c", 1),
        ] {
            assert_eq!(resolve(tool, None).unwrap().unwrap().id, default);
            assert_eq!(MODELS.iter().filter(|m| m.tool == tool).count(), count);
            for m in MODELS {
                assert_eq!(resolve(tool, Some(m.id)).is_ok(), m.tool == tool);
            }
        }
        assert!(resolve("serial", None).unwrap().is_none());
        assert!(resolve("serial", Some("keysight-34461a")).is_err());
    }
}
