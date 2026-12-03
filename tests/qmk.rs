use keyforge::{
    domain::keymap::{
        Behavior, KeyCode, Layer, Media, Modifier, NamedKey, Profile, SystemKeyboardLayout,
    },
    infrastructure::{layouts, qmk},
};
use std::collections::{BTreeMap, BTreeSet};

fn profile() -> Profile {
    let mut profile = Profile::blank(layouts::demo().unwrap()).unwrap();
    profile.layout.id = "test/keyboard/LAYOUT_test".into();
    profile.layout.variant = "LAYOUT_test".into();
    profile.system_keyboard_layout = SystemKeyboardLayout::SpanishSpain;

    let keys: Vec<_> = profile
        .layout
        .keys
        .iter()
        .map(|key| key.id.clone())
        .collect();
    let mut base = profile.layers[0].bindings.clone();
    base.insert(
        keys[0].clone(),
        Behavior::Modified {
            key: KeyCode::Letter('A'),
            modifiers: BTreeSet::from([Modifier::LeftShift, Modifier::RightAlt]),
        },
    );
    base.insert(keys[1].clone(), Behavior::Momentary { layer: 42 });
    base.insert(keys[2].clone(), Behavior::Toggle { layer: 10 });
    base.insert(
        keys[3].clone(),
        Behavior::ModTap {
            key: KeyCode::Named(NamedKey::Enter),
            modifier: Modifier::RightAlt,
        },
    );
    base.insert(
        keys[4].clone(),
        Behavior::LayerTap {
            key: KeyCode::Named(NamedKey::Space),
            layer: 42,
        },
    );
    base.insert(
        keys[5].clone(),
        Behavior::Media {
            action: Media::VolumeDown,
        },
    );
    base.insert(
        keys[6].clone(),
        Behavior::Key {
            key: KeyCode::Named(NamedKey::NonUsHash),
        },
    );
    profile.layers[0] = Layer {
        id: 10,
        name: "Base española".into(),
        bindings: base,
    };
    profile.layers.push(Layer {
        id: 42,
        name: "Navegación".into(),
        bindings: keys
            .into_iter()
            .map(|key| (key, Behavior::Transparent))
            .collect::<BTreeMap<_, _>>(),
    });
    profile.validate().unwrap();
    profile
}

#[test]
fn qmk_json_export_import_roundtrips_supported_behaviors_and_layer_positions() {
    let original = profile();
    let json = qmk::serialize(&original).unwrap();
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["keyboard"], "test/keyboard");
    assert_eq!(value["layout"], "LAYOUT_test");
    assert_eq!(value["keymap"], "keyforge");
    assert_eq!(value["layers"][0][0], "RALT(LSFT(KC_A))");
    assert_eq!(value["layers"][0][1], "MO(1)");
    assert_eq!(value["layers"][0][2], "TG(0)");
    assert_eq!(value["layers"][0][3], "MT(MOD_RALT, KC_ENT)");
    assert_eq!(value["layers"][0][4], "LT(1, KC_SPC)");
    assert_eq!(value["layers"][0][5], "KC_VOLD");
    assert_eq!(value["layers"][0][6], "KC_NUHS");

    let imported = qmk::parse(&json, &original).unwrap();
    assert_eq!(
        imported.system_keyboard_layout,
        SystemKeyboardLayout::SpanishSpain
    );
    assert_eq!(imported.layers[0].id, 0);
    assert_eq!(imported.layers[1].id, 1);
    assert_eq!(imported.layers[0].name, "Base");
    assert_eq!(imported.layers[1].name, "Capa 1");
    assert_eq!(
        imported.layers[0].bindings[&original.layout.keys[1].id],
        Behavior::Momentary { layer: 1 }
    );
    assert_eq!(
        imported.layers[0].bindings[&original.layout.keys[2].id],
        Behavior::Toggle { layer: 0 }
    );
    let roundtrip: serde_json::Value =
        serde_json::from_str(&qmk::serialize(&imported).unwrap()).unwrap();
    assert_eq!(roundtrip["layers"], value["layers"]);
}

#[test]
fn qmk_import_accepts_configurator_metadata_and_common_keycode_aliases() {
    let original = profile();
    let mut value: serde_json::Value =
        serde_json::from_str(&qmk::serialize(&original).unwrap()).unwrap();
    value.as_object_mut().unwrap().remove("version");
    value["host_language"] = "spanish".into();
    value["layers"][0][0] = "C(KC_A)".into();
    value["layers"][0][1] = "ES_AT".into();
    value["layers"][0][2] = "KC_PIPE".into();
    value["layers"][0][3] = "KC_ENTER".into();
    value["layers"][1][0] = "ES_NTIL".into();

    let imported = qmk::parse(&serde_json::to_string(&value).unwrap(), &original).unwrap();
    assert_eq!(
        imported.layers[0].bindings[&original.layout.keys[0].id],
        Behavior::Modified {
            key: KeyCode::Letter('A'),
            modifiers: BTreeSet::from([Modifier::LeftCtrl]),
        }
    );
    assert_eq!(
        imported.layers[0].bindings[&original.layout.keys[3].id],
        Behavior::Key {
            key: KeyCode::Named(NamedKey::Enter),
        }
    );
    assert_eq!(
        imported.layers[0].bindings[&original.layout.keys[1].id],
        Behavior::Modified {
            key: KeyCode::Digit(2),
            modifiers: BTreeSet::from([Modifier::RightAlt]),
        }
    );
    assert_eq!(
        imported.layers[0].bindings[&original.layout.keys[2].id],
        Behavior::Modified {
            key: KeyCode::Named(NamedKey::Backslash),
            modifiers: BTreeSet::from([Modifier::LeftShift]),
        }
    );
    assert_eq!(
        imported.layers[1].bindings[&original.layout.keys[0].id],
        Behavior::Key {
            key: KeyCode::Named(NamedKey::Semicolon),
        }
    );
}

#[test]
fn qmk_import_rejects_mismatched_layouts_and_unsupported_keycodes() {
    let original = profile();
    let mut value: serde_json::Value =
        serde_json::from_str(&qmk::serialize(&original).unwrap()).unwrap();
    value["layout"] = "LAYOUT_other".into();
    let error = qmk::parse(&serde_json::to_string(&value).unwrap(), &original).unwrap_err();
    assert!(error.to_string().contains("no coincide"));

    value["layout"] = "LAYOUT_test".into();
    value["layers"][0][0] = "QK_BOOT".into();
    let error = qmk::parse(&serde_json::to_string(&value).unwrap(), &original).unwrap_err();
    assert!(error.to_string().contains("capa 0"));
    assert!(error.to_string().contains("k0_0"));
    assert!(error.to_string().contains("QK_BOOT"));
}

#[test]
fn qmk_export_rejects_profiles_without_catalog_qmk_identity() {
    let mut original = profile();
    original.layout.id = "local-layout".into();
    assert!(
        qmk::serialize(&original)
            .unwrap_err()
            .to_string()
            .contains("no incluye un target y macro QMK")
    );
}

#[test]
fn qmk_file_save_and_load_roundtrip_through_atomic_json_path() {
    let original = profile();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("keymap.json");

    qmk::save(&path, &original).unwrap();
    let imported = qmk::load(&path, &original).unwrap();

    assert_eq!(
        imported.system_keyboard_layout,
        SystemKeyboardLayout::SpanishSpain
    );
    let exported: serde_json::Value =
        serde_json::from_str(&qmk::serialize(&imported).unwrap()).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(exported["layers"], saved["layers"]);
}
