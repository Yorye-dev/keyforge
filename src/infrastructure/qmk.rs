use crate::domain::{
    keymap::{Behavior, KeyCode, Layer, MAX_LAYERS, Media, Modifier, NamedKey, Profile},
    layout::Layout,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

const MAX_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum QmkError {
    #[error("No se pudo acceder al keymap QMK: {0}")]
    Io(#[from] std::io::Error),
    #[error("El archivo no es un keymap JSON de QMK válido: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Keymap QMK no compatible: {0}")]
    Invalid(String),
    #[error("El keymap QMK supera el límite de 8 MiB.")]
    TooLarge,
}

#[derive(Debug, Deserialize)]
struct QmkKeymap {
    #[serde(default)]
    version: Option<u32>,
    keyboard: String,
    keymap: String,
    layout: String,
    layers: Vec<Vec<String>>,
}

#[derive(Debug, Serialize)]
struct QmkExport<'a> {
    version: u32,
    notes: &'a str,
    keyboard: String,
    keymap: &'static str,
    layout: String,
    layers: Vec<Vec<String>>,
}

/// Importa un keymap del formato JSON del QMK Configurator sobre un perfil y
/// conserva su geometría, identidad de teclas y distribución del sistema.
pub fn parse(json: &str, template: &Profile) -> Result<Profile, QmkError> {
    if json.len() as u64 > MAX_BYTES {
        return Err(QmkError::TooLarge);
    }
    template
        .validate()
        .map_err(|error| QmkError::Invalid(format!("el perfil base no es válido: {error}")))?;
    let imported: QmkKeymap = serde_json::from_str(json)?;
    if imported.version.is_some_and(|version| version != 1) {
        return Err(QmkError::Invalid(
            "la versión del formato debe ser 1".into(),
        ));
    }
    if imported.keyboard.trim().is_empty() || imported.keymap.trim().is_empty() {
        return Err(QmkError::Invalid(
            "faltan los campos keyboard o keymap".into(),
        ));
    }
    let (expected_keyboard, expected_layout) = qmk_identity(&template.layout)?;
    if imported.keyboard != expected_keyboard || imported.layout != expected_layout {
        return Err(QmkError::Invalid(format!(
            "el archivo indica «{} / {}», que no coincide con el perfil actual «{} / {}». Abre o crea primero el perfil del teclado y variante correctos.",
            imported.keyboard, imported.layout, expected_keyboard, expected_layout
        )));
    }
    if imported.layers.is_empty() || imported.layers.len() > MAX_LAYERS {
        return Err(QmkError::Invalid(format!(
            "debe contener entre 1 y {MAX_LAYERS} capas"
        )));
    }

    let imported_layer_count = imported.layers.len();
    let layout_keys = template.layout.keys.clone();
    let mut profile = template.clone();
    profile.layers = imported
        .layers
        .into_iter()
        .enumerate()
        .map(|(layer_index, keycodes)| {
            if keycodes.len() != profile.layout.keys.len() {
                return Err(QmkError::Invalid(format!(
                    "la capa {} tiene {} keycodes; el layout necesita {}",
                    layer_index,
                    keycodes.len(),
                    profile.layout.keys.len()
                )));
            }
            let mut bindings = std::collections::BTreeMap::new();
            for (key, code) in layout_keys.iter().zip(keycodes) {
                let behavior = parse_behavior(&code, imported_layer_count).map_err(|error| {
                    QmkError::Invalid(format!(
                        "capa {} · tecla {} · {}: {error}",
                        layer_index, key.id, code
                    ))
                })?;
                bindings.insert(key.id.clone(), behavior);
            }
            Ok(Layer {
                id: layer_index as u32,
                name: if layer_index == 0 {
                    "Base".into()
                } else {
                    format!("Capa {layer_index}")
                },
                bindings,
            })
        })
        .collect::<Result<_, QmkError>>()?;

    // Resolve numeric QMK layer references to the imported profile's stable IDs.
    // Imported IDs are the layer positions, so no additional rewriting is needed.
    profile.validate().map_err(|error| {
        QmkError::Invalid(format!(
            "las capas contienen referencias no válidas: {error}"
        ))
    })?;
    Ok(profile)
}

/// Serializa el subconjunto de comportamientos del perfil que tiene una
/// representación equivalente en un keymap JSON de QMK Configurator.
pub fn serialize(profile: &Profile) -> Result<String, QmkError> {
    profile
        .validate()
        .map_err(|error| QmkError::Invalid(format!("el perfil no es válido: {error}")))?;
    let (keyboard, layout) = qmk_identity(&profile.layout)?;
    let mut layers = Vec::with_capacity(profile.layers.len());
    for (layer_index, layer) in profile.layers.iter().enumerate() {
        let mut keycodes = Vec::with_capacity(profile.layout.keys.len());
        for key in &profile.layout.keys {
            let behavior = layer
                .bindings
                .get(&key.id)
                .expect("el perfil validado contiene todas las teclas");
            let keycode = behavior_to_qmk(behavior, &profile.layers).map_err(|error| {
                QmkError::Invalid(format!("capa {} · tecla {}: {error}", layer_index, key.id))
            })?;
            keycodes.push(keycode);
        }
        layers.push(keycodes);
    }
    let document = QmkExport {
        version: 1,
        notes: &profile.name,
        keyboard,
        keymap: "keyforge",
        layout,
        layers,
    };
    Ok(format!("{}\n", serde_json::to_string_pretty(&document)?))
}

pub fn load(path: &Path, template: &Profile) -> Result<Profile, QmkError> {
    let mut json = String::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut json)?;
    parse(&json, template)
}

pub fn save(path: &Path, profile: &Profile) -> Result<(), QmkError> {
    let data = serialize(profile)?;
    if data.len() as u64 > MAX_BYTES {
        return Err(QmkError::TooLarge);
    }
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(data.as_bytes())?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn qmk_identity(layout: &Layout) -> Result<(String, String), QmkError> {
    let Some((keyboard, macro_name)) = layout.id.rsplit_once('/') else {
        return Err(QmkError::Invalid(
            "este layout no incluye un target y macro QMK. Crea el perfil desde un teclado del catálogo QMK.".into(),
        ));
    };
    let valid_target = !keyboard.is_empty()
        && keyboard
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'/'));
    let valid_macro = !macro_name.is_empty()
        && macro_name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
    if !valid_target || !valid_macro || layout.variant != macro_name {
        return Err(QmkError::Invalid(
            "la identidad QMK del layout no es válida o no coincide con su variante".into(),
        ));
    }
    Ok((keyboard.into(), macro_name.into()))
}

fn behavior_to_qmk(behavior: &Behavior, layers: &[Layer]) -> Result<String, String> {
    match behavior {
        Behavior::None => Ok("KC_NO".into()),
        Behavior::Transparent => Ok("KC_TRNS".into()),
        Behavior::Key { key } => key_to_qmk(*key),
        Behavior::Modifier { modifier } => Ok(modifier_keycode(*modifier).into()),
        Behavior::Modified { key, modifiers } => {
            let mut result = key_to_qmk(*key)?;
            for modifier in modifiers {
                result = format!("{}({result})", modifier_wrapper(*modifier));
            }
            Ok(result)
        }
        Behavior::Momentary { layer } => Ok(format!("MO({})", layer_position(*layer, layers)?)),
        Behavior::Toggle { layer } => Ok(format!("TG({})", layer_position(*layer, layers)?)),
        Behavior::ModTap { key, modifier } => Ok(format!(
            "MT({}, {})",
            modifier_macro(*modifier),
            key_to_qmk(*key)?
        )),
        Behavior::LayerTap { key, layer } => {
            let position = layer_position(*layer, layers)?;
            if position > 15 {
                return Err("LT de QMK solo admite las capas 0–15".into());
            }
            Ok(format!("LT({position}, {})", key_to_qmk(*key)?))
        }
        Behavior::Media { action } => Ok(match action {
            Media::PlayPause => "KC_MPLY",
            Media::Next => "KC_MNXT",
            Media::Previous => "KC_MPRV",
            Media::Stop => "KC_MSTP",
            Media::Mute => "KC_MUTE",
            Media::VolumeUp => "KC_VOLU",
            Media::VolumeDown => "KC_VOLD",
        }
        .into()),
    }
}

fn layer_position(id: u32, layers: &[Layer]) -> Result<usize, String> {
    layers
        .iter()
        .position(|layer| layer.id == id)
        .ok_or_else(|| format!("la capa de destino {id} no existe"))
}

fn key_to_qmk(key: KeyCode) -> Result<String, String> {
    let code = match key {
        KeyCode::Letter(letter) if letter.is_ascii_uppercase() => format!("KC_{letter}"),
        KeyCode::Digit(digit) if digit <= 9 => format!("KC_{digit}"),
        KeyCode::Function(number) if (1..=24).contains(&number) => format!("KC_F{number}"),
        KeyCode::Named(named) => match named {
            NamedKey::Enter => "KC_ENT",
            NamedKey::Escape => "KC_ESC",
            NamedKey::Backspace => "KC_BSPC",
            NamedKey::Tab => "KC_TAB",
            NamedKey::Space => "KC_SPC",
            NamedKey::Minus => "KC_MINS",
            NamedKey::Equal => "KC_EQL",
            NamedKey::LeftBracket => "KC_LBRC",
            NamedKey::RightBracket => "KC_RBRC",
            NamedKey::Backslash => "KC_BSLS",
            NamedKey::NonUsHash => "KC_NUHS",
            NamedKey::NonUsBackslash => "KC_NUBS",
            NamedKey::Semicolon => "KC_SCLN",
            NamedKey::Quote => "KC_QUOT",
            NamedKey::Grave => "KC_GRV",
            NamedKey::Comma => "KC_COMM",
            NamedKey::Period => "KC_DOT",
            NamedKey::Slash => "KC_SLSH",
            NamedKey::CapsLock => "KC_CAPS",
            NamedKey::PrintScreen => "KC_PSCR",
            NamedKey::ScrollLock => "KC_SCRL",
            NamedKey::Pause => "KC_PAUS",
            NamedKey::Insert => "KC_INS",
            NamedKey::Home => "KC_HOME",
            NamedKey::PageUp => "KC_PGUP",
            NamedKey::Delete => "KC_DEL",
            NamedKey::End => "KC_END",
            NamedKey::PageDown => "KC_PGDN",
            NamedKey::Right => "KC_RGHT",
            NamedKey::Left => "KC_LEFT",
            NamedKey::Down => "KC_DOWN",
            NamedKey::Up => "KC_UP",
        }
        .into(),
        _ => return Err(format!("la tecla {} no tiene keycode QMK", key.label())),
    };
    Ok(code)
}

fn modifier_keycode(modifier: Modifier) -> &'static str {
    match modifier {
        Modifier::LeftCtrl => "KC_LCTL",
        Modifier::LeftShift => "KC_LSFT",
        Modifier::LeftAlt => "KC_LALT",
        Modifier::LeftGui => "KC_LGUI",
        Modifier::RightCtrl => "KC_RCTL",
        Modifier::RightShift => "KC_RSFT",
        Modifier::RightAlt => "KC_RALT",
        Modifier::RightGui => "KC_RGUI",
    }
}

fn modifier_macro(modifier: Modifier) -> &'static str {
    match modifier {
        Modifier::LeftCtrl => "MOD_LCTL",
        Modifier::LeftShift => "MOD_LSFT",
        Modifier::LeftAlt => "MOD_LALT",
        Modifier::LeftGui => "MOD_LGUI",
        Modifier::RightCtrl => "MOD_RCTL",
        Modifier::RightShift => "MOD_RSFT",
        Modifier::RightAlt => "MOD_RALT",
        Modifier::RightGui => "MOD_RGUI",
    }
}

fn modifier_wrapper(modifier: Modifier) -> &'static str {
    match modifier {
        Modifier::LeftCtrl => "LCTL",
        Modifier::LeftShift => "LSFT",
        Modifier::LeftAlt => "LALT",
        Modifier::LeftGui => "LGUI",
        Modifier::RightCtrl => "RCTL",
        Modifier::RightShift => "RSFT",
        Modifier::RightAlt => "RALT",
        Modifier::RightGui => "RGUI",
    }
}

fn parse_behavior(expression: &str, layer_count: usize) -> Result<Behavior, String> {
    let expression = expression.trim();
    if let Some((name, body)) = parse_call(expression)? {
        let arguments = split_arguments(body)?;
        match name {
            "MO" | "TG" => {
                expect_arguments(name, &arguments, 1)?;
                let layer = parse_layer(arguments[0], layer_count, 31)?;
                return Ok(if name == "MO" {
                    Behavior::Momentary { layer }
                } else {
                    Behavior::Toggle { layer }
                });
            }
            "LT" => {
                expect_arguments(name, &arguments, 2)?;
                let layer = parse_layer(arguments[0], layer_count, 15)?;
                let key = parse_tap_key(arguments[1])?;
                return Ok(Behavior::LayerTap { key, layer });
            }
            "MT" => {
                expect_arguments(name, &arguments, 2)?;
                let modifier = parse_single_modifier(arguments[0])?;
                let key = parse_tap_key(arguments[1])?;
                return Ok(Behavior::ModTap { key, modifier });
            }
            "LCTL_T" | "CTL_T" | "LSFT_T" | "SFT_T" | "LALT_T" | "ALT_T" | "LGUI_T" | "GUI_T"
            | "RCTL_T" | "RSFT_T" | "RALT_T" | "RGUI_T" => {
                expect_arguments(name, &arguments, 1)?;
                let modifier = match name {
                    "LCTL_T" | "CTL_T" => Modifier::LeftCtrl,
                    "LSFT_T" | "SFT_T" => Modifier::LeftShift,
                    "LALT_T" | "ALT_T" => Modifier::LeftAlt,
                    "LGUI_T" | "GUI_T" => Modifier::LeftGui,
                    "RCTL_T" => Modifier::RightCtrl,
                    "RSFT_T" => Modifier::RightShift,
                    "RALT_T" => Modifier::RightAlt,
                    "RGUI_T" => Modifier::RightGui,
                    _ => unreachable!(),
                };
                return Ok(Behavior::ModTap {
                    key: parse_tap_key(arguments[0])?,
                    modifier,
                });
            }
            _ => {}
        }

        if let Some(modifiers) = wrapper_modifiers(name) {
            expect_arguments(name, &arguments, 1)?;
            return match parse_behavior(arguments[0], layer_count)? {
                Behavior::Key { key } => {
                    let mut set = std::collections::BTreeSet::new();
                    set.extend(modifiers);
                    Ok(Behavior::Modified {
                        key,
                        modifiers: set,
                    })
                }
                Behavior::Modified {
                    key,
                    modifiers: mut current,
                } => {
                    current.extend(modifiers);
                    Ok(Behavior::Modified {
                        key,
                        modifiers: current,
                    })
                }
                _ => Err(format!(
                    "el modificador {name}() debe envolver una tecla simple"
                )),
            };
        }
        return Err(format!("la expresión «{name}(…)» no está soportada"));
    }
    parse_basic_keycode(expression)
}

fn parse_call(expression: &str) -> Result<Option<(&str, &str)>, String> {
    let Some(open) = expression.find('(') else {
        return Ok(None);
    };
    if !expression.ends_with(')') || open == 0 {
        return Err("expresión QMK con paréntesis incompletos".into());
    }
    let name = expression[..open].trim();
    if name.is_empty()
        || name
            .bytes()
            .any(|byte| !byte.is_ascii_alphanumeric() && byte != b'_')
    {
        return Err("nombre de expresión QMK no válido".into());
    }
    Ok(Some((name, &expression[open + 1..expression.len() - 1])))
}

fn split_arguments(body: &str) -> Result<Vec<&str>, String> {
    if body.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut arguments = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (index, character) in body.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| "paréntesis QMK no balanceados".to_owned())?;
            }
            ',' if depth == 0 => {
                arguments.push(body[start..index].trim());
                start = index + character.len_utf8();
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err("paréntesis QMK no balanceados".into());
    }
    arguments.push(body[start..].trim());
    if arguments.iter().any(|argument| argument.is_empty()) {
        return Err("argumento QMK vacío".into());
    }
    Ok(arguments)
}

fn expect_arguments(name: &str, arguments: &[&str], count: usize) -> Result<(), String> {
    if arguments.len() == count {
        Ok(())
    } else {
        Err(format!("{name}() necesita {count} argumento(s)"))
    }
}

fn parse_layer(expression: &str, layer_count: usize, max: usize) -> Result<u32, String> {
    let layer = expression
        .trim()
        .parse::<usize>()
        .map_err(|_| format!("índice de capa «{expression}» no válido"))?;
    if layer > max || layer >= layer_count {
        return Err(format!(
            "la capa {layer} no existe o supera el límite de esta acción"
        ));
    }
    Ok(layer as u32)
}

fn parse_tap_key(expression: &str) -> Result<KeyCode, String> {
    match parse_basic_keycode(expression.trim())? {
        Behavior::Key { key } => Ok(key),
        _ => Err("MT/LT necesita una tecla simple como segundo argumento".into()),
    }
}

fn parse_single_modifier(expression: &str) -> Result<Modifier, String> {
    let mut modifiers = expression.split('|').map(str::trim);
    let modifier = modifiers
        .next()
        .filter(|_| modifiers.next().is_none())
        .and_then(qmk_modifier);
    modifier.ok_or_else(|| "MT() necesita un único MOD_* compatible".into())
}

fn parse_basic_keycode(expression: &str) -> Result<Behavior, String> {
    let expression = expression.trim();
    if let Some(alias) = qmk_keycode_alias(expression) {
        return Ok(alias);
    }
    let key = match expression {
        "KC_NO" | "XXXXXXX" => return Ok(Behavior::None),
        "KC_TRNS" | "KC_TRANSPARENT" | "_______" => return Ok(Behavior::Transparent),
        "KC_ENT" | "KC_ENTER" | "KC_RETURN" => KeyCode::Named(NamedKey::Enter),
        "KC_ESC" | "KC_ESCAPE" => KeyCode::Named(NamedKey::Escape),
        "KC_BSPC" | "KC_BSPACE" | "KC_BACKSPACE" => KeyCode::Named(NamedKey::Backspace),
        "KC_TAB" => KeyCode::Named(NamedKey::Tab),
        "KC_SPC" | "KC_SPACE" => KeyCode::Named(NamedKey::Space),
        "KC_MINS" | "KC_MINUS" => KeyCode::Named(NamedKey::Minus),
        "KC_EQL" | "KC_EQUAL" => KeyCode::Named(NamedKey::Equal),
        "KC_LBRC" | "KC_LEFT_BRACKET" => KeyCode::Named(NamedKey::LeftBracket),
        "KC_RBRC" | "KC_RIGHT_BRACKET" => KeyCode::Named(NamedKey::RightBracket),
        "KC_BSLS" | "KC_BACKSLASH" => KeyCode::Named(NamedKey::Backslash),
        "KC_NUHS" => KeyCode::Named(NamedKey::NonUsHash),
        "KC_NUBS" => KeyCode::Named(NamedKey::NonUsBackslash),
        "KC_SCLN" | "KC_SEMICOLON" => KeyCode::Named(NamedKey::Semicolon),
        "KC_QUOT" | "KC_QUOTE" => KeyCode::Named(NamedKey::Quote),
        "KC_GRV" | "KC_GRAVE" => KeyCode::Named(NamedKey::Grave),
        "KC_COMM" | "KC_COMMA" => KeyCode::Named(NamedKey::Comma),
        "KC_DOT" | "KC_PERIOD" => KeyCode::Named(NamedKey::Period),
        "KC_SLSH" | "KC_SLASH" => KeyCode::Named(NamedKey::Slash),
        "KC_CAPS" => KeyCode::Named(NamedKey::CapsLock),
        "KC_PSCR" => KeyCode::Named(NamedKey::PrintScreen),
        "KC_SCRL" => KeyCode::Named(NamedKey::ScrollLock),
        "KC_PAUS" => KeyCode::Named(NamedKey::Pause),
        "KC_INS" => KeyCode::Named(NamedKey::Insert),
        "KC_HOME" => KeyCode::Named(NamedKey::Home),
        "KC_PGUP" => KeyCode::Named(NamedKey::PageUp),
        "KC_DEL" => KeyCode::Named(NamedKey::Delete),
        "KC_END" => KeyCode::Named(NamedKey::End),
        "KC_PGDN" => KeyCode::Named(NamedKey::PageDown),
        "KC_RGHT" => KeyCode::Named(NamedKey::Right),
        "KC_LEFT" => KeyCode::Named(NamedKey::Left),
        "KC_DOWN" => KeyCode::Named(NamedKey::Down),
        "KC_UP" => KeyCode::Named(NamedKey::Up),
        "KC_LCTL" | "KC_LEFT_CTRL" => {
            return Ok(Behavior::Modifier {
                modifier: Modifier::LeftCtrl,
            });
        }
        "KC_LSFT" | "KC_LEFT_SHIFT" => {
            return Ok(Behavior::Modifier {
                modifier: Modifier::LeftShift,
            });
        }
        "KC_LALT" | "KC_LEFT_ALT" => {
            return Ok(Behavior::Modifier {
                modifier: Modifier::LeftAlt,
            });
        }
        "KC_LGUI" | "KC_LEFT_GUI" => {
            return Ok(Behavior::Modifier {
                modifier: Modifier::LeftGui,
            });
        }
        "KC_RCTL" | "KC_RIGHT_CTRL" => {
            return Ok(Behavior::Modifier {
                modifier: Modifier::RightCtrl,
            });
        }
        "KC_RSFT" | "KC_RIGHT_SHIFT" => {
            return Ok(Behavior::Modifier {
                modifier: Modifier::RightShift,
            });
        }
        "KC_RALT" | "KC_RIGHT_ALT" | "KC_ALGR" => {
            return Ok(Behavior::Modifier {
                modifier: Modifier::RightAlt,
            });
        }
        "KC_RGUI" | "KC_RIGHT_GUI" => {
            return Ok(Behavior::Modifier {
                modifier: Modifier::RightGui,
            });
        }
        "KC_MPLY" => {
            return Ok(Behavior::Media {
                action: Media::PlayPause,
            });
        }
        "KC_MNXT" => {
            return Ok(Behavior::Media {
                action: Media::Next,
            });
        }
        "KC_MPRV" => {
            return Ok(Behavior::Media {
                action: Media::Previous,
            });
        }
        "KC_MSTP" => {
            return Ok(Behavior::Media {
                action: Media::Stop,
            });
        }
        "KC_MUTE" => {
            return Ok(Behavior::Media {
                action: Media::Mute,
            });
        }
        "KC_VOLU" => {
            return Ok(Behavior::Media {
                action: Media::VolumeUp,
            });
        }
        "KC_VOLD" => {
            return Ok(Behavior::Media {
                action: Media::VolumeDown,
            });
        }
        _ => {
            if let Some(suffix) = expression.strip_prefix("KC_") {
                if suffix.len() == 1 {
                    let character = suffix.as_bytes()[0] as char;
                    if character.is_ascii_uppercase() {
                        KeyCode::Letter(character)
                    } else if character.is_ascii_digit() {
                        KeyCode::Digit(character as u8 - b'0')
                    } else {
                        return Err(format!("keycode «{expression}» no compatible"));
                    }
                } else if let Some(number) = suffix.strip_prefix('F') {
                    match number.parse::<u8>() {
                        Ok(number @ 1..=24) => KeyCode::Function(number),
                        _ => return Err(format!("keycode «{expression}» no compatible")),
                    }
                } else {
                    return Err(format!("keycode «{expression}» no compatible"));
                }
            } else {
                return Err(format!("keycode «{expression}» no compatible"));
            }
        }
    };
    Ok(Behavior::Key { key })
}

fn qmk_keycode_alias(expression: &str) -> Option<Behavior> {
    let (key, modifier) = match expression {
        "KC_TILD" | "KC_TILDE" => (KeyCode::Named(NamedKey::Grave), Some(Modifier::LeftShift)),
        "KC_EXLM" | "KC_EXCLAIM" => (KeyCode::Digit(1), Some(Modifier::LeftShift)),
        "KC_AT" => (KeyCode::Digit(2), Some(Modifier::LeftShift)),
        "KC_HASH" => (KeyCode::Digit(3), Some(Modifier::LeftShift)),
        "KC_DLR" | "KC_DOLLAR" => (KeyCode::Digit(4), Some(Modifier::LeftShift)),
        "KC_PERC" | "KC_PERCENT" => (KeyCode::Digit(5), Some(Modifier::LeftShift)),
        "KC_CIRC" | "KC_CIRCUMFLEX" => (KeyCode::Digit(6), Some(Modifier::LeftShift)),
        "KC_AMPR" | "KC_AMPERSAND" => (KeyCode::Digit(7), Some(Modifier::LeftShift)),
        "KC_ASTR" | "KC_ASTERISK" => (KeyCode::Digit(8), Some(Modifier::LeftShift)),
        "KC_LPRN" | "KC_LEFT_PAREN" => (KeyCode::Digit(9), Some(Modifier::LeftShift)),
        "KC_RPRN" | "KC_RIGHT_PAREN" => (KeyCode::Digit(0), Some(Modifier::LeftShift)),
        "KC_UNDS" | "KC_UNDERSCORE" => (KeyCode::Named(NamedKey::Minus), Some(Modifier::LeftShift)),
        "KC_PLUS" => (KeyCode::Named(NamedKey::Equal), Some(Modifier::LeftShift)),
        "KC_LCBR" | "KC_LEFT_CURLY_BRACE" => (
            KeyCode::Named(NamedKey::LeftBracket),
            Some(Modifier::LeftShift),
        ),
        "KC_RCBR" | "KC_RIGHT_CURLY_BRACE" => (
            KeyCode::Named(NamedKey::RightBracket),
            Some(Modifier::LeftShift),
        ),
        "KC_PIPE" => (
            KeyCode::Named(NamedKey::Backslash),
            Some(Modifier::LeftShift),
        ),
        "KC_COLN" | "KC_COLON" => (
            KeyCode::Named(NamedKey::Semicolon),
            Some(Modifier::LeftShift),
        ),
        "KC_DQUO" | "KC_DOUBLE_QUOTE" | "KC_DQT" => {
            (KeyCode::Named(NamedKey::Quote), Some(Modifier::LeftShift))
        }
        "KC_LABK" | "KC_LT" | "KC_LEFT_ANGLE_BRACKET" => {
            (KeyCode::Named(NamedKey::Comma), Some(Modifier::LeftShift))
        }
        "KC_RABK" | "KC_GT" | "KC_RIGHT_ANGLE_BRACKET" => {
            (KeyCode::Named(NamedKey::Period), Some(Modifier::LeftShift))
        }
        "KC_QUES" | "KC_QUESTION" => (KeyCode::Named(NamedKey::Slash), Some(Modifier::LeftShift)),
        "ES_MORD" => (KeyCode::Named(NamedKey::Grave), None),
        "ES_QUOT" => (KeyCode::Named(NamedKey::Minus), None),
        "ES_IEXL" => (KeyCode::Named(NamedKey::Equal), None),
        "ES_GRV" => (KeyCode::Named(NamedKey::LeftBracket), None),
        "ES_PLUS" => (KeyCode::Named(NamedKey::RightBracket), None),
        "ES_NTIL" => (KeyCode::Named(NamedKey::Semicolon), None),
        "ES_ACUT" => (KeyCode::Named(NamedKey::Quote), None),
        "ES_CCED" => (KeyCode::Named(NamedKey::NonUsHash), None),
        "ES_LABK" => (KeyCode::Named(NamedKey::NonUsBackslash), None),
        "ES_COMM" => (KeyCode::Named(NamedKey::Comma), None),
        "ES_DOT" => (KeyCode::Named(NamedKey::Period), None),
        "ES_MINS" => (KeyCode::Named(NamedKey::Slash), None),
        "ES_FORD" => (KeyCode::Named(NamedKey::Grave), Some(Modifier::LeftShift)),
        "ES_EXLM" => (KeyCode::Digit(1), Some(Modifier::LeftShift)),
        "ES_DQUO" => (KeyCode::Digit(2), Some(Modifier::LeftShift)),
        "ES_BULT" => (KeyCode::Digit(3), Some(Modifier::LeftShift)),
        "ES_DLR" => (KeyCode::Digit(4), Some(Modifier::LeftShift)),
        "ES_PERC" => (KeyCode::Digit(5), Some(Modifier::LeftShift)),
        "ES_AMPR" => (KeyCode::Digit(6), Some(Modifier::LeftShift)),
        "ES_SLSH" => (KeyCode::Digit(7), Some(Modifier::LeftShift)),
        "ES_LPRN" => (KeyCode::Digit(8), Some(Modifier::LeftShift)),
        "ES_RPRN" => (KeyCode::Digit(9), Some(Modifier::LeftShift)),
        "ES_EQL" => (KeyCode::Digit(0), Some(Modifier::LeftShift)),
        "ES_QUES" => (KeyCode::Named(NamedKey::Minus), Some(Modifier::LeftShift)),
        "ES_IQUE" => (KeyCode::Named(NamedKey::Equal), Some(Modifier::LeftShift)),
        "ES_CIRC" => (
            KeyCode::Named(NamedKey::LeftBracket),
            Some(Modifier::LeftShift),
        ),
        "ES_ASTR" => (
            KeyCode::Named(NamedKey::RightBracket),
            Some(Modifier::LeftShift),
        ),
        "ES_DIAE" => (KeyCode::Named(NamedKey::Quote), Some(Modifier::LeftShift)),
        "ES_RABK" => (
            KeyCode::Named(NamedKey::NonUsBackslash),
            Some(Modifier::LeftShift),
        ),
        "ES_SCLN" => (KeyCode::Named(NamedKey::Comma), Some(Modifier::LeftShift)),
        "ES_COLN" => (KeyCode::Named(NamedKey::Period), Some(Modifier::LeftShift)),
        "ES_UNDS" => (KeyCode::Named(NamedKey::Slash), Some(Modifier::LeftShift)),
        "ES_BSLS" => (KeyCode::Named(NamedKey::Grave), Some(Modifier::RightAlt)),
        "ES_PIPE" => (KeyCode::Digit(1), Some(Modifier::RightAlt)),
        "ES_AT" => (KeyCode::Digit(2), Some(Modifier::RightAlt)),
        "ES_HASH" => (KeyCode::Digit(3), Some(Modifier::RightAlt)),
        "ES_TILD" => (KeyCode::Digit(4), Some(Modifier::RightAlt)),
        "ES_EURO" => (KeyCode::Digit(5), Some(Modifier::RightAlt)),
        "ES_NOT" => (KeyCode::Digit(6), Some(Modifier::RightAlt)),
        "ES_LBRC" => (
            KeyCode::Named(NamedKey::LeftBracket),
            Some(Modifier::RightAlt),
        ),
        "ES_RBRC" => (
            KeyCode::Named(NamedKey::RightBracket),
            Some(Modifier::RightAlt),
        ),
        "ES_LCBR" => (KeyCode::Named(NamedKey::Quote), Some(Modifier::RightAlt)),
        "ES_RCBR" => (
            KeyCode::Named(NamedKey::NonUsHash),
            Some(Modifier::RightAlt),
        ),
        _ => {
            let suffix = expression.strip_prefix("ES_")?;
            if suffix.len() == 1 {
                let character = suffix.as_bytes()[0] as char;
                if character.is_ascii_uppercase() {
                    return Some(Behavior::Key {
                        key: KeyCode::Letter(character),
                    });
                }
                if character.is_ascii_digit() {
                    return Some(Behavior::Key {
                        key: KeyCode::Digit(character as u8 - b'0'),
                    });
                }
            }
            return None;
        }
    };
    Some(match modifier {
        Some(modifier) => Behavior::Modified {
            key,
            modifiers: [modifier].into_iter().collect(),
        },
        None => Behavior::Key { key },
    })
}

fn wrapper_modifiers(name: &str) -> Option<Vec<Modifier>> {
    Some(match name {
        "C" | "CTRL" | "LCTL" => vec![Modifier::LeftCtrl],
        "S" | "SHIFT" | "LSFT" => vec![Modifier::LeftShift],
        "A" | "ALT" | "LALT" => vec![Modifier::LeftAlt],
        "G" | "GUI" | "LGUI" => vec![Modifier::LeftGui],
        "RCTL" => vec![Modifier::RightCtrl],
        "RSFT" => vec![Modifier::RightShift],
        "RALT" | "ALGR" => vec![Modifier::RightAlt],
        "RGUI" => vec![Modifier::RightGui],
        "LCS" => vec![Modifier::LeftCtrl, Modifier::LeftShift],
        "LCA" => vec![Modifier::LeftCtrl, Modifier::LeftAlt],
        "LCG" => vec![Modifier::LeftCtrl, Modifier::LeftGui],
        "LSA" => vec![Modifier::LeftShift, Modifier::LeftAlt],
        "LSG" => vec![Modifier::LeftShift, Modifier::LeftGui],
        "LAG" => vec![Modifier::LeftAlt, Modifier::LeftGui],
        "LCSG" => vec![Modifier::LeftCtrl, Modifier::LeftShift, Modifier::LeftGui],
        "LCAG" => vec![Modifier::LeftCtrl, Modifier::LeftAlt, Modifier::LeftGui],
        "MEH" => vec![Modifier::LeftCtrl, Modifier::LeftShift, Modifier::LeftAlt],
        "HYPR" => vec![
            Modifier::LeftCtrl,
            Modifier::LeftShift,
            Modifier::LeftAlt,
            Modifier::LeftGui,
        ],
        _ => return None,
    })
}

fn qmk_modifier(expression: &str) -> Option<Modifier> {
    Some(match expression.trim() {
        "MOD_LCTL" => Modifier::LeftCtrl,
        "MOD_LSFT" => Modifier::LeftShift,
        "MOD_LALT" => Modifier::LeftAlt,
        "MOD_LGUI" => Modifier::LeftGui,
        "MOD_RCTL" => Modifier::RightCtrl,
        "MOD_RSFT" => Modifier::RightShift,
        "MOD_RALT" => Modifier::RightAlt,
        "MOD_RGUI" => Modifier::RightGui,
        _ => return None,
    })
}
