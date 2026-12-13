//! Guard: a registry default that changes needs an `OLD_DEFAULTS` entry and a schema bump.
//! Settings files store every default, so without the entry a file written before the change
//! keeps the old default as if the user had chosen it.

use super::*;
use std::collections::BTreeSet;

const SNAPSHOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/src/settings/defaults-snapshot.json"
);
const OSES: [(&str, Os); 3] = [
    ("mac", Os::Mac),
    ("linux", Os::Linux),
    ("windows", Os::Windows),
];

fn current() -> Value {
    let mut now = Map::new();
    now.insert("schemaVersion".into(), json!(SCHEMA_VERSION));
    for (name, os) in OSES {
        now.insert(name.into(), Value::Object(State::defaults(os).values));
    }
    Value::Object(now)
}

/// What is still missing for the defaults in `now` to replace the ones in `snapshot`.
fn problems(
    snapshot: &Value,
    now: &Value,
    old_defaults: &[(&str, Old, i64)],
    schema: i64,
) -> Vec<String> {
    let saved = snapshot["schemaVersion"].as_i64().unwrap_or(0);
    let version = schema.max(saved + 1);
    let mut missing = BTreeSet::new();
    let mut changed = false;
    for (name, _) in OSES {
        let Some(after) = now[name].as_object() else {
            continue;
        };
        for (key, new) in after {
            let Some(old) = snapshot[name].get(key).filter(|old| *old != new) else {
                continue;
            };
            changed = true;
            let migrated = old_defaults
                .iter()
                .any(|(k, o, v)| k == key && o.is(old) && *v > saved);
            if !migrated {
                missing.insert(format!(
                    "{key} went from {old} to {new}: add `(\"{key}\", {}, {version}),` to \
                     OLD_DEFAULTS in settings/mod.rs",
                    old_variant(old)
                ));
            }
        }
    }
    if changed && schema <= saved {
        missing.insert(format!(
            "raise SCHEMA_VERSION in settings/mod.rs to {version} and add a doc line that says \
             which default changed"
        ));
    }
    missing.into_iter().collect()
}

fn old_variant(old: &Value) -> String {
    match old {
        Value::Bool(old) => format!("Old::Bool({old})"),
        Value::Number(old) => format!("Old::Number({:?})", old.as_f64().unwrap_or_default()),
        Value::String(old) => format!("Old::Text({old:?})"),
        other => format!("a new Old variant that matches {other}"),
    }
}

#[test]
fn every_changed_default_has_a_migration_and_a_schema_bump() {
    let now = current();
    let snapshot: Value = serde_json::from_str(&fs::read_to_string(SNAPSHOT).unwrap()).unwrap();
    let missing = problems(&snapshot, &now, &OLD_DEFAULTS, SCHEMA_VERSION);
    assert!(
        missing.is_empty(),
        "A settings default changed. Settings files store every default, so files written \
         before the change keep the old value unless it is migrated. To migrate:\n- {}\nThen \
         rerun this test with UPDATE_DEFAULTS_SNAPSHOT=1 to record the new defaults.",
        missing.join("\n- ")
    );
    if snapshot != now {
        if std::env::var_os("UPDATE_DEFAULTS_SNAPSHOT").is_some() {
            let text = serde_json::to_string_pretty(&now).unwrap() + "\n";
            fs::write(SNAPSHOT, text).unwrap();
            return;
        }
        panic!(
            "The defaults snapshot is out of date (a key was added or removed, or SCHEMA_VERSION \
             changed). Rerun this test with UPDATE_DEFAULTS_SNAPSHOT=1 to rewrite {SNAPSHOT}."
        );
    }
}

#[test]
fn a_changed_default_fails_until_it_has_an_entry_and_a_bump() {
    let defaults = |version: i64, eager: bool| {
        let values = json!({"cleanup.llm.eager": eager, "audio.cueVolume": 0.0625});
        json!({"schemaVersion": version, "mac": values, "linux": values, "windows": values})
    };
    let entry = [("cleanup.llm.eager", Old::Bool(false), 10)];

    // Fails: the default changed with neither an entry nor a bump.
    let missing = problems(&defaults(9, false), &defaults(9, true), &[], 9);
    assert_eq!(missing.len(), 2, "{missing:?}");
    assert!(missing[0].contains("add `(\"cleanup.llm.eager\", Old::Bool(false), 10),`"));
    assert!(missing[1].contains("raise SCHEMA_VERSION in settings/mod.rs to 10"));

    // Fails: the entry is there, but the schema was not bumped past the snapshot.
    let missing = problems(&defaults(10, false), &defaults(10, true), &entry, 10);
    assert_eq!(missing.len(), 2, "{missing:?}");

    // Passes: the entry is there and the schema was bumped.
    assert!(problems(&defaults(9, false), &defaults(10, true), &entry, 10).is_empty());
    // Passes: nothing changed.
    assert!(problems(&defaults(10, true), &defaults(10, true), &[], 10).is_empty());
}
