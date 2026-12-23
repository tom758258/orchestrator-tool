//! Portable, opt-in output settings. An empty setup leaves the instrument alone.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WavegenSetup {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<OutputSetup>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputSetup {
    pub channels: Vec<Value>,
}

impl WavegenSetup {
    pub(crate) fn channels(&self) -> &[Value] {
        self.output.as_ref().map_or(&[], |output| &output.channels)
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.output.is_some() && self.channels().is_empty() {
            return Err("Select an output setting or omit output".into());
        }
        let mut seen = std::collections::HashSet::new();
        for args in self.channels() {
            crate::adapters::wavegen::validate_action("set-output", args, std::iter::empty())?;
            if !seen.insert(&args["channel"]) {
                return Err("Duplicate Wavegen setup channel".into());
            }
        }
        Ok(())
    }
}
