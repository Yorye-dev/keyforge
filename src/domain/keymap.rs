use super::layout::Layout;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_LAYERS: usize = 32;

/// Input layout used to preview what the selected keycodes produce in the OS.
/// It does not change keyboard geometry or the keycodes stored in a profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemKeyboardLayout {
    #[default]
    Us,
    UsInternational,
    Uk,
    SpanishSpain,
    SpanishLatinAmerica,
    German,
    French,
}

impl SystemKeyboardLayout {
    pub const ALL: [Self; 7] = [
        Self::Us,
        Self::UsInternational,
        Self::Uk,
        Self::SpanishSpain,
        Self::SpanishLatinAmerica,
        Self::German,
        Self::French,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Us => "Inglés (EE. UU.)",
            Self::UsInternational => "Inglés (EE. UU. internacional)",
            Self::Uk => "Inglés (Reino Unido)",
            Self::SpanishSpain => "Español (España)",
            Self::SpanishLatinAmerica => "Español (Latinoamérica)",
            Self::German => "Alemán (QWERTZ)",
            Self::French => "Francés (AZERTY)",
        }
    }

    pub fn uses_altgr(self) -> bool {
        matches!(
            self,
            Self::SpanishSpain | Self::SpanishLatinAmerica | Self::German | Self::French
        )
    }

    /// Shows known output for common letter/number keycodes and supported
    /// layout-specific modifiers. Other punctuation stays keycode-labelled.
    pub fn output_for(self, key: KeyCode, shifted: bool) -> Option<String> {
        self.output_for_state(key, shifted, false)
    }

    /// Returns the printable output for a key under the selected modifier
    /// state, where right Alt represents AltGr on layouts that use it.
    pub fn output_for_state(self, key: KeyCode, shifted: bool, altgr: bool) -> Option<String> {
        if altgr {
            if shifted {
                return None;
            }
            return self.altgr_output(key);
        }
        match key {
            KeyCode::Letter('M') if self == Self::French => {
                Some(if shifted { "?" } else { "," }.into())
            }
            KeyCode::Letter(letter) => {
                let mut output = match (self, letter) {
                    (Self::German, 'Y') => 'z',
                    (Self::German, 'Z') => 'y',
                    (Self::French, 'Q') => 'a',
                    (Self::French, 'W') => 'z',
                    (Self::French, 'A') => 'q',
                    (Self::French, 'Z') => 'w',
                    (_, value) => value.to_ascii_lowercase(),
                };
                if shifted {
                    output = output.to_ascii_uppercase();
                }
                Some(output.to_string())
            }
            KeyCode::Digit(digit) => {
                let position = if digit == 0 {
                    9
                } else {
                    usize::from(digit - 1)
                };
                let output = match (self, shifted) {
                    (Self::French, false) => "&é\"'(-è_çà".chars().nth(position),
                    (Self::French, true) => "1234567890".chars().nth(position),
                    (Self::SpanishSpain, true) => "!\"·$%&/()=".chars().nth(position),
                    (Self::SpanishLatinAmerica, true) => "!\"#$%&/()=".chars().nth(position),
                    (Self::German, true) => "!\"§$%&/()=".chars().nth(position),
                    (Self::Uk, true) => "!\"£$%^&*()".chars().nth(position),
                    (Self::Us | Self::UsInternational, true) => "!@#$%^&*()".chars().nth(position),
                    (_, false) => char::from_digit(u32::from(digit), 10),
                }?;
                Some(output.to_string())
            }
            KeyCode::Function(_) | KeyCode::Named(_) => None,
        }
    }

    fn altgr_output(self, key: KeyCode) -> Option<String> {
        let output = match (self, key) {
            (Self::SpanishSpain, KeyCode::Digit(1)) => "|",
            (Self::SpanishSpain, KeyCode::Digit(2)) => "@",
            (Self::SpanishSpain, KeyCode::Digit(3)) => "#",
            (Self::SpanishSpain, KeyCode::Digit(4)) => "~",
            (Self::SpanishSpain, KeyCode::Digit(5) | KeyCode::Letter('E')) => "€",
            (Self::SpanishSpain, KeyCode::Digit(6)) => "¬",
            _ => return None,
        };
        Some(output.into())
    }

    pub fn output_label_for(self, key: KeyCode, shifted: bool, altgr: bool) -> Option<String> {
        let output = self.output_for_state(key, shifted, altgr)?;
        if self == Self::SpanishSpain && altgr && key == KeyCode::Digit(4) {
            Some(format!("{output} (tecla muerta)"))
        } else {
            Some(output)
        }
    }

    pub fn output_hint(self, behavior: &Behavior) -> Option<String> {
        match behavior {
            Behavior::Key { key } => self
                .output_label_for(*key, false, false)
                .map(|value| format!("{} → {value}", key.label())),
            Behavior::Modified { key, modifiers } => {
                let shifted = modifiers.contains(&Modifier::LeftShift)
                    || modifiers.contains(&Modifier::RightShift);
                let altgr = modifiers.contains(&Modifier::RightAlt);
                if modifiers.iter().any(|modifier| {
                    !matches!(
                        modifier,
                        Modifier::LeftShift | Modifier::RightShift | Modifier::RightAlt
                    )
                }) {
                    return None;
                }
                let output = self.output_label_for(*key, shifted, altgr)?;
                let mut modifiers = Vec::new();
                if shifted {
                    modifiers.push("Mayús");
                }
                if altgr {
                    modifiers.push("AltGr");
                }
                let combo = if modifiers.is_empty() {
                    key.label()
                } else {
                    format!("{} + {}", modifiers.join(" + "), key.label())
                };
                Some(format!("{combo} → {output}"))
            }
            Behavior::Modifier {
                modifier: Modifier::RightAlt,
            } if self.uses_altgr() => Some("AltGr: capa de símbolos de la distribución".into()),
            Behavior::ModTap { key, .. } | Behavior::LayerTap { key, .. } => self
                .output_label_for(*key, false, false)
                .map(|value| format!("Al tocar: {} → {value}", key.label())),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NamedKey {
    Enter,
    Escape,
    Backspace,
    Tab,
    Space,
    Minus,
    Equal,
    LeftBracket,
    RightBracket,
    Backslash,
    Semicolon,
    Quote,
    Grave,
    Comma,
    Period,
    Slash,
    CapsLock,
    PrintScreen,
    ScrollLock,
    Pause,
    Insert,
    Home,
    PageUp,
    Delete,
    End,
    PageDown,
    Right,
    Left,
    Down,
    Up,
}
impl NamedKey {
    pub const ALL: [Self; 30] = [
        Self::Enter,
        Self::Escape,
        Self::Backspace,
        Self::Tab,
        Self::Space,
        Self::Minus,
        Self::Equal,
        Self::LeftBracket,
        Self::RightBracket,
        Self::Backslash,
        Self::Semicolon,
        Self::Quote,
        Self::Grave,
        Self::Comma,
        Self::Period,
        Self::Slash,
        Self::CapsLock,
        Self::PrintScreen,
        Self::ScrollLock,
        Self::Pause,
        Self::Insert,
        Self::Home,
        Self::PageUp,
        Self::Delete,
        Self::End,
        Self::PageDown,
        Self::Right,
        Self::Left,
        Self::Down,
        Self::Up,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Enter => "Enter",
            Self::Escape => "Esc",
            Self::Backspace => "Borrar",
            Self::Tab => "Tab",
            Self::Space => "Espacio",
            Self::Minus => "-",
            Self::Equal => "=",
            Self::LeftBracket => "[",
            Self::RightBracket => "]",
            Self::Backslash => "\\",
            Self::Semicolon => ";",
            Self::Quote => "'",
            Self::Grave => "`",
            Self::Comma => ",",
            Self::Period => ".",
            Self::Slash => "/",
            Self::CapsLock => "Bloq Mayús",
            Self::PrintScreen => "Impr Pant",
            Self::ScrollLock => "Bloq Despl",
            Self::Pause => "Pausa",
            Self::Insert => "Insert",
            Self::Home => "Inicio",
            Self::PageUp => "Re Pág",
            Self::Delete => "Supr",
            Self::End => "Fin",
            Self::PageDown => "Av Pág",
            Self::Right => "→",
            Self::Left => "←",
            Self::Down => "↓",
            Self::Up => "↑",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyCode {
    Letter(char),
    Digit(u8),
    Function(u8),
    Named(NamedKey),
}
impl KeyCode {
    pub fn valid(self) -> bool {
        match self {
            Self::Letter(c) => c.is_ascii_uppercase(),
            Self::Digit(n) => n <= 9,
            Self::Function(n) => (1..=24).contains(&n),
            Self::Named(_) => true,
        }
    }
    pub fn label(self) -> String {
        match self {
            Self::Letter(c) => c.to_string(),
            Self::Digit(n) => n.to_string(),
            Self::Function(n) => format!("F{n}"),
            Self::Named(k) => k.label().into(),
        }
    }
    pub fn palette() -> Vec<Self> {
        ('A'..='Z')
            .map(Self::Letter)
            .chain((0..=9).map(Self::Digit))
            .chain((1..=24).map(Self::Function))
            .chain(NamedKey::ALL.map(Self::Named))
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Modifier {
    LeftCtrl,
    LeftShift,
    LeftAlt,
    LeftGui,
    RightCtrl,
    RightShift,
    RightAlt,
    RightGui,
}
impl Modifier {
    pub const ALL: [Self; 8] = [
        Self::LeftCtrl,
        Self::LeftShift,
        Self::LeftAlt,
        Self::LeftGui,
        Self::RightCtrl,
        Self::RightShift,
        Self::RightAlt,
        Self::RightGui,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::LeftCtrl => "Ctrl",
            Self::LeftShift => "Shift",
            Self::LeftAlt => "Alt",
            Self::LeftGui => "GUI",
            Self::RightCtrl => "Ctrl der.",
            Self::RightShift => "Shift der.",
            Self::RightAlt => "Alt der.",
            Self::RightGui => "GUI der.",
        }
    }

    pub fn label_for_layout(self, layout: SystemKeyboardLayout) -> &'static str {
        if self == Self::RightAlt && layout.uses_altgr() {
            "AltGr (Alt der.)"
        } else {
            self.label()
        }
    }

    pub fn short_label_for_layout(self, layout: SystemKeyboardLayout) -> &'static str {
        if self == Self::RightAlt && layout.uses_altgr() {
            "AltGr"
        } else {
            self.label()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Media {
    PlayPause,
    Next,
    Previous,
    Stop,
    Mute,
    VolumeUp,
    VolumeDown,
}
impl Media {
    pub const ALL: [Self; 7] = [
        Self::PlayPause,
        Self::Next,
        Self::Previous,
        Self::Stop,
        Self::Mute,
        Self::VolumeUp,
        Self::VolumeDown,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::PlayPause => "Reproducir / pausar",
            Self::Next => "Siguiente",
            Self::Previous => "Anterior",
            Self::Stop => "Detener",
            Self::Mute => "Silencio",
            Self::VolumeUp => "Volumen +",
            Self::VolumeDown => "Volumen −",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum Behavior {
    None,
    Transparent,
    Key {
        key: KeyCode,
    },
    Modifier {
        modifier: Modifier,
    },
    Modified {
        key: KeyCode,
        modifiers: BTreeSet<Modifier>,
    },
    Momentary {
        layer: u32,
    },
    Toggle {
        layer: u32,
    },
    ModTap {
        key: KeyCode,
        modifier: Modifier,
    },
    LayerTap {
        key: KeyCode,
        layer: u32,
    },
    Media {
        action: Media,
    },
}
impl Behavior {
    pub fn target_layer(&self) -> Option<u32> {
        match self {
            Self::Momentary { layer } | Self::Toggle { layer } | Self::LayerTap { layer, .. } => {
                Some(*layer)
            }
            _ => None,
        }
    }
    pub fn valid(&self) -> bool {
        match self {
            Self::Key { key } | Self::ModTap { key, .. } | Self::LayerTap { key, .. } => {
                key.valid()
            }
            Self::Modified { key, modifiers } => key.valid() && !modifiers.is_empty(),
            _ => true,
        }
    }
    pub fn label(&self, layers: &[Layer]) -> String {
        self.label_for_layout(layers, SystemKeyboardLayout::Us)
    }

    pub fn label_for_layout(
        &self,
        layers: &[Layer],
        system_layout: SystemKeyboardLayout,
    ) -> String {
        let layer_name = |id: &u32| {
            layers
                .iter()
                .find(|l| l.id == *id)
                .map_or("?".into(), |l| l.name.clone())
        };
        match self {
            Self::None => "—".into(),
            Self::Transparent => "TRNS".into(),
            Self::Key { key } => key.label(),
            Self::Modifier { modifier } => modifier.label_for_layout(system_layout).into(),
            Self::Modified { key, modifiers } => format!(
                "{}+{}",
                modifiers
                    .iter()
                    .map(|m| m.short_label_for_layout(system_layout))
                    .collect::<Vec<_>>()
                    .join("+"),
                key.label()
            ),
            Self::Momentary { layer } => format!("MO\n{}", layer_name(layer)),
            Self::Toggle { layer } => format!("TG\n{}", layer_name(layer)),
            Self::ModTap { key, modifier } => format!(
                "{} / {}",
                key.label(),
                modifier.label_for_layout(system_layout)
            ),
            Self::LayerTap { key, layer } => format!("{} / {}", key.label(), layer_name(layer)),
            Self::Media { action } => action.label().into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub id: u32,
    pub name: String,
    pub bindings: BTreeMap<String, Behavior>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub schema_version: u32,
    pub name: String,
    pub layout: Layout,
    #[serde(default)]
    pub system_keyboard_layout: SystemKeyboardLayout,
    pub layers: Vec<Layer>,
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct EditError(pub String);

pub fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 48 && !name.chars().any(char::is_control)
}

impl Profile {
    pub fn blank(layout: Layout) -> Result<Self, EditError> {
        let bindings = layout
            .keys
            .iter()
            .map(|k| (k.id.clone(), Behavior::None))
            .collect();
        let profile = Self {
            schema_version: 1,
            name: format!("Mi {}", layout.name).chars().take(48).collect(),
            layout,
            system_keyboard_layout: SystemKeyboardLayout::default(),
            layers: vec![Layer {
                id: 0,
                name: "Base".into(),
                bindings,
            }],
        };
        profile.validate()?;
        Ok(profile)
    }
    pub fn validate(&self) -> Result<(), EditError> {
        let fail = |message: &str| Err(EditError(message.into()));
        if self.schema_version != 1 {
            return fail("Versión de perfil no compatible.");
        }
        if !valid_name(&self.name) {
            return fail("El nombre del perfil debe tener entre 1 y 48 caracteres.");
        }
        self.layout
            .validate()
            .map_err(|e| EditError(e.to_string()))?;
        if self.layers.is_empty() || self.layers.len() > MAX_LAYERS {
            return fail("El perfil necesita entre 1 y 32 capas locales.");
        }
        let ids: BTreeSet<_> = self.layers.iter().map(|l| l.id).collect();
        if ids.len() != self.layers.len() {
            return fail("Hay identificadores de capa repetidos.");
        }
        let keys: BTreeSet<_> = self.layout.keys.iter().map(|k| &k.id).collect();
        for layer in &self.layers {
            if !valid_name(&layer.name) {
                return fail("El nombre de cada capa debe tener entre 1 y 48 caracteres.");
            }
            if layer.bindings.keys().collect::<BTreeSet<_>>() != keys {
                return fail("Cada capa debe contener exactamente las teclas del layout.");
            }
            for behavior in layer.bindings.values() {
                if !behavior.valid() {
                    return fail("Asignación de tecla no válida.");
                }
                if behavior.target_layer().is_some_and(|id| !ids.contains(&id)) {
                    return fail("Una tecla hace referencia a una capa que no existe.");
                }
            }
        }
        Ok(())
    }
}
