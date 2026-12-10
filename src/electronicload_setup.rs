use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ElectronicLoadSetup {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protection: Option<ProtectionSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub average: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub von: Option<VonSettings>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProtectionSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub software_current_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub software_current_limit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub software_current_delay: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub software_power_limit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub software_power_delay: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardware_power_limit: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VonSettings {
    pub voltage: f64,
    pub latch: VonLatch,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VonLatch {
    On,
    Off,
}

impl ElectronicLoadSetup {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if let Some(settings) = &self.protection {
            if *settings == ProtectionSettings::default() {
                return Err("Protection requires at least one setting".into());
            }
            if [
                settings.software_current_limit,
                settings.software_current_delay,
                settings.software_power_limit,
                settings.software_power_delay,
                settings.hardware_power_limit,
            ]
            .into_iter()
            .flatten()
            .any(|number| !number.is_finite() || number < 0.0)
            {
                return Err("Protection settings must be finite nonnegative numbers".into());
            }
        }
        if self.average == Some(0) {
            return Err("Average count must be a positive integer".into());
        }
        if self
            .von
            .as_ref()
            .is_some_and(|von| !von.voltage.is_finite() || von.voltage < 0.0)
        {
            return Err("VON voltage must be a finite nonnegative number".into());
        }
        Ok(())
    }

    pub(crate) fn writes_settings(&self) -> bool {
        self.protection.is_some() || self.average.is_some() || self.von.is_some()
    }

    pub(crate) fn commands(&self) -> impl Iterator<Item = (&'static str, Value)> {
        let protection = self.protection.as_ref().map(|settings| {
            let mut arguments = json!(settings);
            arguments["confirm"] = json!(true);
            ("protection-set", arguments)
        });
        [
            protection,
            self.average
                .map(|count| ("set-average", json!({"count": count}))),
            self.von.as_ref().map(|von| ("set-von", json!(von))),
        ]
        .into_iter()
        .flatten()
    }
}
