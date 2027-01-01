use cpal::traits::{DeviceTrait, HostTrait};

#[derive(Debug, Clone)]
pub struct OutputDeviceInfo {
    pub name: String,
    pub is_default: bool,
    pub supported_configs: Vec<String>,
}

pub fn enumerate_output_devices() -> Result<Vec<OutputDeviceInfo>, String> {
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|device| device.name().ok());

    let devices = host
        .output_devices()
        .map_err(|error| format!("Could not enumerate audio output devices: {error}"))?;

    let mut result = Vec::new();
    for device in devices {
        let name = device
            .name()
            .unwrap_or_else(|_| "Unnamed audio output device".to_owned());
        let mut supported_configs = Vec::new();

        match device.supported_output_configs() {
            Ok(configs) => {
                for config in configs.take(16) {
                    supported_configs.push(format!(
                        "{} ch · {}–{} Hz · {:?}",
                        config.channels(),
                        config.min_sample_rate().0,
                        config.max_sample_rate().0,
                        config.sample_format()
                    ));
                }
                if supported_configs.is_empty() {
                    supported_configs.push("No supported output formats reported".to_owned());
                }
            }
            Err(error) => supported_configs.push(format!("Format query unavailable: {error}")),
        }

        result.push(OutputDeviceInfo {
            is_default: default_name.as_deref() == Some(name.as_str()),
            name,
            supported_configs,
        });
    }

    result.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(result)
}

#[cfg(test)]
mod tests {
    #[test]
    fn output_device_info_is_cloneable_for_ui_snapshots() {
        let device = super::OutputDeviceInfo {
            name: "Test output".to_owned(),
            is_default: true,
            supported_configs: vec!["2 ch · 44100–192000 Hz · F32".to_owned()],
        };
        let copy = device.clone();
        assert_eq!(copy.name, "Test output");
        assert!(copy.is_default);
        assert_eq!(copy.supported_configs.len(), 1);
    }
}
