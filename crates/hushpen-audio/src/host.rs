//! Keep the Linux audio server connection alive across device polls and players.

use cpal::traits::{DeviceTrait, HostTrait};
use std::sync::Arc;

pub(crate) fn default_host() -> Arc<cpal::Host> {
    #[cfg(target_os = "linux")]
    {
        // CPAL's PulseAudio reactor can outlive its last client handle. Creating a host on
        // every device poll exhausts the server's client limit. All audio users share one.
        static HOST: std::sync::OnceLock<Arc<cpal::Host>> = std::sync::OnceLock::new();
        Arc::clone(HOST.get_or_init(|| Arc::new(cpal::default_host())))
    }
    #[cfg(not(target_os = "linux"))]
    {
        Arc::new(cpal::default_host())
    }
}

/// Reads the format of `device`, and returns the device to open with it.
///
/// Windows opens "the default device" on the thread that also reports device changes. When a
/// device goes away while a stream is open, such as the speakers of a screen that sleeps, cpal
/// sets that thread's COM mode, and from then on Windows refuses the default device with
/// "Cannot change thread mode after it is set". The device named by its id still opens.
pub(crate) fn with_config<C>(
    host: &cpal::Host,
    device: cpal::Device,
    config: impl Fn(&cpal::Device) -> Result<C, cpal::Error>,
) -> Result<(cpal::Device, C), cpal::Error> {
    let error = match config(&device) {
        Ok(found) => return Ok((device, found)),
        Err(error) => error,
    };
    let Some(named) = device.id().ok().and_then(|id| host.device_by_id(&id)) else {
        return Err(error);
    };
    log::info!("opening the audio device by its id: {error}");
    let found = config(&named)?;
    Ok((named, found))
}

/// Whether a stream goes on after `error`: a hiccup on a busy computer, a default device that
/// moved (the stream moves with it), or a thread without real-time priority.
pub(crate) fn stream_goes_on(error: &cpal::Error) -> bool {
    use cpal::ErrorKind::{DeviceChanged, RealtimeDenied, Xrun};
    matches!(error.kind(), DeviceChanged | Xrun | RealtimeDenied)
}

#[cfg(test)]
mod stream_tests {
    use super::{stream_goes_on, with_config};
    use cpal::traits::{DeviceTrait, HostTrait};
    use cpal::{Error, ErrorKind};
    use std::cell::Cell;

    #[test]
    fn a_refused_default_device_opens_by_its_id() {
        let host = super::default_host();
        let Some(device) = host.default_output_device() else {
            return; // a build machine without a sound device
        };
        let id = device.id().unwrap();
        if host.device_by_id(&id).is_none() {
            return; // a Linux build machine names a default device that does not exist
        }
        let tries = Cell::new(0);
        let (opened, ()) = with_config(&host, device, |_| {
            tries.set(tries.get() + 1);
            if tries.get() == 1 {
                Err(Error::new(ErrorKind::Other))
            } else {
                Ok(())
            }
        })
        .unwrap();
        assert_eq!((tries.get(), opened.id().unwrap()), (2, id));
    }

    #[test]
    fn a_hiccup_does_not_close_a_stream() {
        assert!(stream_goes_on(&Error::new(ErrorKind::Xrun)));
        assert!(stream_goes_on(&Error::new(ErrorKind::DeviceChanged)));
        assert!(!stream_goes_on(&Error::new(ErrorKind::DeviceNotAvailable)));
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::process::Command;
    use std::sync::mpsc;
    use std::time::Duration;

    fn client_count() -> usize {
        let output = Command::new("timeout")
            .args(["5", "pactl", "--format=json", "list", "clients"])
            .output()
            .expect("pactl must be installed");
        assert!(output.status.success(), "pactl must reach the real server");
        let clients: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let name = format!("cpal-pulseaudio-{}", std::process::id());
        clients
            .as_array()
            .unwrap()
            .iter()
            .filter(|client| {
                client["properties"]["application.name"].as_str() == Some(name.as_str())
            })
            .count()
    }

    #[test]
    #[ignore = "needs a real PulseAudio server, pactl, timeout, and a microphone"]
    fn repeated_real_input_lists_keep_one_pulse_connection() {
        // Keep an independent client alive so the process-name filter is checked even if
        // short-lived hosts are correctly released before pactl takes its snapshot.
        let pulse = cpal::host_from_id(cpal::HostId::PulseAudio)
            .expect("the real PulseAudio host must open");
        let baseline = client_count();
        assert!(baseline > 0, "pactl must see the retained PulseAudio host");
        for attempt in 1..=100 {
            let (send, receive) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = send.send(crate::list_inputs());
            });
            let inputs = receive
                .recv_timeout(Duration::from_secs(5))
                .expect("microphone enumeration must finish")
                .expect("microphones must be listed");
            assert!(!inputs.is_empty(), "the real microphone must be found");
            std::thread::sleep(Duration::from_millis(20));
            let clients = client_count();
            assert!(
                clients <= baseline + 1,
                "enumeration {attempt} leaked PulseAudio clients: baseline={baseline}, current={clients}"
            );
        }
        drop(pulse);
    }
}
