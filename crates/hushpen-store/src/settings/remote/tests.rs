use super::*;
use crate::secrets::Secrets;

fn server() -> RemoteDevice {
    RemoteDevice {
        device: Device {
            id: "pixel".into(),
            name: "Lab server".into(),
            os: Os::Linux,
            serves: Serves {
                speech: true,
                cleanup: true,
            },
        },
        address: "pixel.local:6745".into(),
        static_public_key: [7; 32],
        transport: Transport::Lan,
        unload_rule: UnloadRule::AfterIdle(30),
        speech_model: Some("parakeet-tdt-0.6b-v3".into()),
    }
}

fn endpoint() -> RemoteEndpoint {
    RemoteEndpoint {
        id: "endpoint-1".into(),
        name: "Lab".into(),
        provider: EndpointProvider::Custom,
        base_url: "https://example.com/v1".into(),
        serves: Serves {
            speech: true,
            cleanup: false,
        },
        speech_model: Some("vendor/whisper-1:free".into()),
        cleanup_model: None,
    }
}

#[test]
fn endpoints_and_keys_survive_restart_without_changing_legacy_online() {
    let root = tempfile::tempdir().unwrap();
    let settings = SettingsStore::open(root.path()).unwrap();
    let endpoint = endpoint();
    let remote = RemoteSettings {
        enabled: true,
        endpoints: vec![endpoint.clone()],
        routes: Routes {
            speech: vec![endpoint.id.clone(), ONLINE.into()],
            cleanup: vec![endpoint.id.clone(), ONLINE.into()],
        },
        ..RemoteSettings::default()
    };
    settings.set_remote(&remote).unwrap();
    let secrets = Secrets::open(root.path()).unwrap();
    secrets
        .set_endpoint_key_for(&endpoint.id, "sk-first", &endpoint.base_url)
        .unwrap();
    secrets.set_endpoint_key("another", "sk-second").unwrap();
    assert!(secrets.set_endpoint_key("another", "bad\nkey").is_err());
    assert!(
        !std::fs::read_to_string(settings.path())
            .unwrap()
            .contains("sk-first")
    );
    let reopened = SettingsStore::open(root.path()).unwrap().remote();
    assert_eq!(reopened.endpoints, remote.endpoints);
    assert_eq!(reopened.routes.speech, ["endpoint-1"]);
    assert_eq!(reopened.routes.cleanup, [ONLINE]);
    let route = reopened.route(ModelKind::Speech);
    assert_eq!(
        hushpen_core::remote::next_probe(&route, &Default::default(), 0),
        None
    );
    assert_eq!(
        hushpen_core::remote::pick(&route, &Default::default(), 0),
        hushpen_core::remote::Choice::Device(endpoint.id.clone())
    );
    let secrets = Secrets::open(root.path()).unwrap();
    assert_eq!(
        secrets
            .endpoint_key_for(&endpoint.id, "https://example.com/v1/")
            .as_deref(),
        Some("sk-first")
    );
    assert_eq!(
        secrets.endpoint_key_for(&endpoint.id, "https://other.example/v1"),
        None
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(secrets.path())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
    secrets.remove_endpoint_key(&endpoint.id).unwrap();
    let secrets = Secrets::open(root.path()).unwrap();
    assert_eq!(secrets.endpoint_key(&endpoint.id), None);
    assert_eq!(
        secrets.endpoint_key("another").as_deref(),
        Some("sk-second")
    );
}

#[test]
fn endpoint_sanitization_drops_private_fields_and_rejects_invalid_destinations() {
    let mut entry = endpoint().to_json();
    entry["apiKey"] = json!("not for settings");
    assert_eq!(
        sanitize_endpoints(&json!([entry])),
        Some(json!([endpoint().to_json()]))
    );
    assert_eq!(sanitize_endpoints(&json!([entry, entry])), None);
    for (field, invalid) in [
        ("id", ONLINE),
        ("id", THIS_COMPUTER),
        ("provider", "unknown"),
        ("name", "  "),
        ("baseUrl", "http://remote.example/v1"),
        ("speechModel", "model\nname"),
    ] {
        let mut bad = entry.clone();
        bad[field] = json!(invalid);
        assert_eq!(sanitize_endpoints(&json!([bad])), None);
    }
    entry["provider"] = json!("claude");
    entry["baseUrl"] = json!(EndpointProvider::Claude.base_url());
    assert_eq!(sanitize_endpoints(&json!([entry])), None);
    entry["serves"] = json!({"speech": false, "cleanup": true});
    assert!(sanitize_endpoints(&json!([entry])).is_some());
}

#[test]
fn migration_adds_disabled_routes_without_changing_existing_settings_or_unknown_keys() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("settings.json");
    std::fs::write(&path, json!({"schemaVersion":4,"values":{"audio.inputGain":1.25,"shortcut.handsFree":"Ctrl+Alt+F9","future.setting":7,"_unknown":{"older":true}}}).to_string()).unwrap();
    let settings = SettingsStore::open(root.path()).unwrap();
    assert_eq!(settings.remote(), RemoteSettings::default());
    assert_eq!(settings.get("audio.inputGain"), Some(json!(1.25)));
    assert_eq!(
        settings.get("shortcut.handsFree"),
        Some(json!("Ctrl+Alt+F9"))
    );
    assert_eq!(settings.unknown().get("future.setting"), Some(&json!(7)));
    assert_eq!(settings.unknown().get("older"), Some(&json!(true)));
    let document: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(document["schemaVersion"], 10);
}

#[test]
fn devices_routes_and_private_identity_survive_a_restart() {
    let root = tempfile::tempdir().unwrap();
    let settings = SettingsStore::open(root.path()).unwrap();
    let mut remote = RemoteSettings {
        enabled: true,
        devices: vec![server()],
        ..RemoteSettings::default()
    };
    remote.routes.speech = vec![THIS_COMPUTER.into(), "pixel".into(), "pixel".into()];
    remote.routes.cleanup = vec!["pixel".into()];
    settings.set_remote(&remote).unwrap();
    let secrets = Secrets::open(root.path()).unwrap();
    secrets.set_endpoint_api_key(Some("endpoint-test")).unwrap();
    secrets.set_noise_private_key(&[23; 32]).unwrap();
    secrets
        .set_pair_offer(Some("{\"code\":\"12345678\"}"))
        .unwrap();
    drop(settings);
    drop(secrets);
    let settings = SettingsStore::open(root.path()).unwrap();
    let remote = settings.remote();
    assert!(remote.enabled);
    assert_eq!(remote.devices, [server()]);
    assert_eq!(remote.routes.speech, [THIS_COMPUTER, "pixel"]);
    assert_eq!(remote.routes.cleanup, ["pixel"]);
    let secrets = Secrets::open(root.path()).unwrap();
    assert_eq!(secrets.noise_private_key(), Some([23; 32]));
    assert_eq!(secrets.endpoint_api_key().as_deref(), Some("endpoint-test"));
    assert_eq!(
        secrets.pair_offer().as_deref(),
        Some("{\"code\":\"12345678\"}")
    );
    secrets.set_pair_offer(None).unwrap();
    assert_eq!(Secrets::open(root.path()).unwrap().pair_offer(), None);
    let values = settings.values();
    assert!(
        values
            .keys()
            .all(|key| !key.to_ascii_lowercase().contains("private"))
    );
    let text = std::fs::read_to_string(settings.path()).unwrap();
    assert!(!text.contains("noiseStaticPrivateKey"));
    assert!(!text.contains("pairOffer"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(secrets.path())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
}

#[test]
fn each_transport_and_platform_rule_round_trips_and_unsupported_rules_are_refused() {
    let mut device = server();
    for transport in [
        Transport::Lan,
        Transport::Tailscale,
        Transport::Ssh {
            host: "lin1".into(),
            tunnel: true,
        },
    ] {
        device.transport = transport;
        assert_eq!(
            RemoteDevice::from_json(&device.to_json()),
            Some(device.clone())
        );
    }
    for (os, rule) in [
        (Os::Mac, UnloadRule::KeepLoaded),
        (Os::Windows, UnloadRule::AfterIdle(5)),
        (Os::Linux, UnloadRule::WhenMemoryLow),
        (Os::Ios, UnloadRule::KeepLoaded),
    ] {
        device.device.os = os;
        device.unload_rule = rule;
        assert_eq!(
            RemoteDevice::from_json(&device.to_json()),
            Some(device.clone())
        );
    }
    device.unload_rule = UnloadRule::WhenMemoryLow;
    assert_eq!(RemoteDevice::from_json(&device.to_json()), None);
}

#[test]
fn a_stored_phone_leaves_with_its_routes_and_the_rest_of_the_file_still_opens() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("settings.json");
    let phone = |id: &str, name: &str, os: &str, rule: &str| {
        let mut value = server().to_json();
        value["id"] = json!(id);
        value["name"] = json!(name);
        value["kind"] = json!("phone");
        value["os"] = json!(os);
        value["unloadRule"] = json!({"kind": rule});
        value
    };
    let mut desk = server().to_json();
    desk["id"] = json!("desk");
    desk["unloadRule"] = json!({"kind": "whileServerModeOpen"});
    std::fs::write(
        &path,
        json!({"schemaVersion": 10, "values": {
            "audio.inputGain": 1.25,
            "remote.enabled": true,
            "remote.devices": [
                phone("iphone", "My iPhone", "ios", "whileServerModeOpen"),
                desk,
                phone("pixel", "Pixel 10", "android", "keepLoaded"),
            ],
            "remote.routes": {"speech": ["iphone", "desk"], "cleanup": ["pixel", "iphone"]},
        }})
        .to_string(),
    )
    .unwrap();

    for _ in 0..2 {
        let settings = SettingsStore::open(root.path()).unwrap();
        let remote = settings.remote();
        assert!(remote.enabled);
        assert_eq!(settings.get("audio.inputGain"), Some(json!(1.25)));
        assert_eq!(remote.devices.len(), 1);
        assert_eq!(remote.devices[0].device.id, "desk");
        assert_eq!(remote.devices[0].unload_rule, UnloadRule::KeepLoaded);
        assert_eq!(remote.routes.speech, ["desk"]);
        // Only phones cleaned up, so this computer does again.
        assert_eq!(remote.routes.cleanup, [THIS_COMPUTER]);
        assert_eq!(
            settings.get("remote.removedPhones"),
            Some(json!(["My iPhone", "Pixel 10"]))
        );
    }
    let settings = SettingsStore::open(root.path()).unwrap();
    settings
        .set_internal("remote.removedPhones", json!([]))
        .unwrap();
    let reopened = SettingsStore::open(root.path()).unwrap();
    assert_eq!(reopened.get("remote.removedPhones"), Some(json!([])));
}

#[test]
fn an_invalid_device_change_keeps_existing_pins_and_routes() {
    let root = tempfile::tempdir().unwrap();
    let settings = SettingsStore::open(root.path()).unwrap();
    let valid = RemoteSettings {
        enabled: true,
        devices: vec![server()],
        ..RemoteSettings::default()
    };
    settings.set_remote(&valid).unwrap();
    let mut bad = valid.clone();
    bad.devices[0].static_public_key = [0; 32];
    assert!(settings.set_remote(&bad).is_err());
    assert_eq!(settings.remote(), valid);
    for address in [
        "",
        "pixel",
        "pixel:0",
        "pixel:65536",
        "pixel:abc",
        "user@pixel:6745",
        "pixel:6745/",
        "two words:6745",
    ] {
        bad = valid.clone();
        bad.devices[0].address = address.into();
        assert!(settings.set_remote(&bad).is_err(), "{address}");
        assert_eq!(settings.remote(), valid);
    }
    for address in ["100.64.0.1:6745", "pixel.tailnet.ts.net:6745", "[::1]:6745"] {
        assert!(valid_address(address), "{address}");
    }
    let duplicate = json!([server().to_json(), server().to_json()]);
    assert!(settings.set("remote.devices", duplicate).is_err());
    let mut json = server().to_json();
    json["os"] = json!("unknown");
    assert!(
        settings
            .set("remote.devices", Value::Array(vec![json]))
            .is_err()
    );
}

#[test]
fn local_routes_follow_the_switch_and_disabling_remote_restores_the_desktop_path() {
    let root = tempfile::tempdir().unwrap();
    let settings = SettingsStore::open(root.path()).unwrap();
    settings.set("remote.noLocalModels", json!(true)).unwrap();
    assert_eq!(settings.remote().routes.speech, Vec::<String>::new());
    assert!(settings.remote().local_models_allowed());
    assert_eq!(
        settings.remote().route(ModelKind::Speech).ids(),
        [THIS_COMPUTER]
    );
    settings.set("remote.enabled", json!(true)).unwrap();
    assert!(!settings.remote().local_models_allowed());
    assert!(settings.remote().route(ModelKind::Speech).ids().is_empty());
    settings.set("remote.noLocalModels", json!(false)).unwrap();
    assert!(settings.remote().routes.speech.is_empty());
}

#[test]
fn an_explicit_empty_route_survives_restart_and_remote_mode_changes() {
    let root = tempfile::tempdir().unwrap();
    let settings = SettingsStore::open(root.path()).unwrap();
    settings.set("remote.enabled", json!(true)).unwrap();
    settings
        .set(
            "remote.routes",
            json!({"speech":[], "cleanup":[THIS_COMPUTER]}),
        )
        .unwrap();
    let reopened = SettingsStore::open(root.path()).unwrap();
    assert!(!reopened.remote().local_allowed_for(ModelKind::Speech));
    assert!(reopened.remote().local_allowed_for(ModelKind::Cleanup));
    reopened.set("remote.enabled", json!(false)).unwrap();
    assert!(reopened.remote().local_allowed_for(ModelKind::Speech));
    reopened.set("remote.enabled", json!(true)).unwrap();
    assert!(reopened.remote().routes.speech.is_empty());
}

#[test]
fn public_device_json_drops_private_fields_and_routes_drop_unknown_or_unsupported_devices() {
    let mut device = server();
    device.device.serves.cleanup = false;
    let mut value = device.to_json();
    value["privateKey"] = json!("must not be saved");
    let cleaned = sanitize_devices(&json!([value])).unwrap();
    assert!(cleaned[0].get("privateKey").is_none());
    let mut values = Map::new();
    values.insert("remote.devices".into(), cleaned);
    values.insert(
        "remote.routes".into(),
        json!({"speech":["pixel","missing", "", null, "bad id"],"cleanup":["pixel"]}),
    );
    let remote = RemoteSettings::from_values(&values);
    assert_eq!(remote.routes.speech, ["pixel"]);
    assert!(remote.routes.cleanup.is_empty());
}

#[test]
fn an_entry_this_build_cannot_read_does_not_unpair_the_others() {
    let root = tempfile::tempdir().unwrap();
    let settings = SettingsStore::open(root.path()).unwrap();
    let mut remote = RemoteSettings {
        enabled: true,
        devices: vec![server()],
        endpoints: vec![endpoint()],
        ..RemoteSettings::default()
    };
    remote.routes.speech = vec!["pixel".into(), THIS_COMPUTER.into()];
    settings.set_remote(&remote).unwrap();
    let path = settings.path().to_owned();
    drop(settings);

    let mut document: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for (key, field) in [("remote.devices", "os"), ("remote.endpoints", "provider")] {
        let items = document["values"][key].as_array_mut().unwrap();
        let mut newer = items[0].clone();
        newer["id"] = json!("newer");
        newer[field] = json!("from a newer build");
        let twice = items[0].clone();
        items.extend([newer, twice]);
    }
    std::fs::write(&path, document.to_string()).unwrap();

    let remote = SettingsStore::open(root.path()).unwrap().remote();
    assert_eq!(remote.devices, [server()]);
    assert_eq!(remote.endpoints, [endpoint()]);
    assert_eq!(remote.routes.speech, ["pixel", THIS_COMPUTER]);
}
