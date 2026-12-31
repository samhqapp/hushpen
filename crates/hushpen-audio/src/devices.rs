//! Input device list and the saved selection.

use crate::error::CaptureError;
use cpal::InterfaceType;
use cpal::traits::{DeviceTrait, HostTrait};

/// The value of `audio.inputDeviceId` that follows the system default.
pub const DEFAULT_ID: &str = "default";

/// How a microphone is connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    BuiltIn,
    Usb,
    Bluetooth,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InputDevice {
    /// Stable across restarts; the value saved in `audio.inputDeviceId`.
    pub id: String,
    pub name: String,
    pub is_default: bool,
    /// `None` when neither the system nor the id says.
    pub connection: Option<Connection>,
}

/// What the system says about the connection of a microphone, else what its id gives away:
/// macOS names built-in ones and USB ones and uses the address of a Bluetooth one, and
/// PulseAudio starts an id with the driver.
fn connection_of(id: &str, interface: InterfaceType) -> Option<Connection> {
    match interface {
        InterfaceType::BuiltIn | InterfaceType::Pci => return Some(Connection::BuiltIn),
        InterfaceType::Usb => return Some(Connection::Usb),
        InterfaceType::Bluetooth => return Some(Connection::Bluetooth),
        InterfaceType::Unknown => {}
        _ => return Some(Connection::Other),
    }
    let id = id.split_once(':').map_or(id, |(_, id)| id);
    let address = |id: &str| {
        id.len() == 17
            && id.split('-').count() == 6
            && id.chars().all(|ch| ch == '-' || ch.is_ascii_hexdigit())
    };
    if id.starts_with("BuiltIn") || id.starts_with("alsa_input.pci") {
        Some(Connection::BuiltIn)
    } else if id.starts_with("AppleUSBAudioEngine") || id.starts_with("alsa_input.usb") {
        Some(Connection::Usb)
    } else if id.starts_with("bluez_") || id.split(':').next().is_some_and(address) {
        Some(Connection::Bluetooth)
    } else {
        None
    }
}

/// What the saved setting means for the devices that exist now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    Default,
    Device(String),
    /// A specific device was saved and is not there now. Use the default and
    /// tell the user.
    Missing(String),
}

pub fn resolve_selection(saved: &str, devices: &[InputDevice]) -> Selection {
    if saved.is_empty() || saved == DEFAULT_ID {
        Selection::Default
    } else if devices.iter().any(|device| device.id == saved) {
        Selection::Device(saved.to_string())
    } else {
        Selection::Missing(saved.to_string())
    }
}

/// PulseAudio lists the monitor of every output as a source. They are not
/// microphones.
fn is_monitor(id: &str) -> bool {
    id.ends_with(".monitor")
}

/// Lists microphones. Opens no stream, so macOS shows no permission prompt.
pub fn list_inputs() -> Result<Vec<InputDevice>, CaptureError> {
    let host = crate::host::default_host();
    inputs_of(&host)
}

fn inputs_of(host: &cpal::Host) -> Result<Vec<InputDevice>, CaptureError> {
    let default_id = host
        .default_input_device()
        .and_then(|device| device.id().ok())
        .map(|id| id.to_string());
    let mut devices: Vec<InputDevice> = Vec::new();
    for device in host.input_devices()? {
        let Ok(id) = device.id() else { continue };
        let id = id.to_string();
        if is_monitor(&id) || devices.iter().any(|known| known.id == id) {
            continue;
        }
        let (name, interface) = device
            .description()
            .map(|about| (about.name().to_string(), about.interface_type()))
            .unwrap_or_else(|_| (id.clone(), InterfaceType::Unknown));
        let is_default = default_id.as_deref() == Some(id.as_str());
        devices.push(InputDevice {
            connection: connection_of(&id, interface),
            id,
            name,
            is_default,
        });
    }
    Ok(devices)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str) -> InputDevice {
        InputDevice {
            id: id.into(),
            name: id.into(),
            is_default: false,
            connection: None,
        }
    }

    #[test]
    fn the_connection_comes_from_the_system_or_from_the_id() {
        let by_id = |id: &str| connection_of(id, InterfaceType::Unknown);
        for (id, connection) in [
            (
                "coreaudio:BuiltInMicrophoneDevice",
                Some(Connection::BuiltIn),
            ),
            (
                "coreaudio:AppleUSBAudioEngine:Maker:Desk:1:2",
                Some(Connection::Usb),
            ),
            (
                "coreaudio:00-1A-7D-DA-71-13:input",
                Some(Connection::Bluetooth),
            ),
            (
                "pulseaudio:alsa_input.pci-0000_00_1f.3.analog-stereo",
                Some(Connection::BuiltIn),
            ),
            (
                "pulseaudio:alsa_input.usb-Maker_Desk-00.mono",
                Some(Connection::Usb),
            ),
            (
                "pulseaudio:bluez_input.00_1A_7D_DA_71_13.0",
                Some(Connection::Bluetooth),
            ),
            ("coreaudio:Loopback", None),
        ] {
            assert_eq!(by_id(id), connection, "{id}");
        }
        assert_eq!(
            connection_of("wasapi:{0.0.1}", InterfaceType::Usb),
            Some(Connection::Usb)
        );
        assert_eq!(
            connection_of("coreaudio:BuiltIn", InterfaceType::Virtual),
            Some(Connection::Other)
        );
    }

    #[test]
    fn default_and_empty_follow_the_system_default() {
        assert_eq!(resolve_selection("default", &[]), Selection::Default);
        assert_eq!(resolve_selection("", &[device("a")]), Selection::Default);
    }

    #[test]
    fn a_present_device_is_selected() {
        let devices = [
            device("pulseaudio:vmic_src"),
            device("pulseaudio:vmic2_src"),
        ];
        assert_eq!(
            resolve_selection("pulseaudio:vmic2_src", &devices),
            Selection::Device("pulseaudio:vmic2_src".into())
        );
    }

    #[test]
    fn a_device_that_is_gone_is_reported_missing() {
        assert_eq!(
            resolve_selection("pulseaudio:vmic2_src", &[device("pulseaudio:vmic_src")]),
            Selection::Missing("pulseaudio:vmic2_src".into())
        );
        assert_eq!(
            resolve_selection("coreaudio:x", &[]),
            Selection::Missing("coreaudio:x".into())
        );
    }

    #[test]
    fn monitors_are_not_microphones() {
        assert!(is_monitor("pulseaudio:vmic.monitor"));
        assert!(!is_monitor("pulseaudio:vmic_src"));
    }
}
