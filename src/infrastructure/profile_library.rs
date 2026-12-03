use crate::{
    domain::keymap::{EditError, Profile},
    infrastructure::profiles,
};
use std::{
    collections::hash_map::DefaultHasher,
    fs::{self, File, OpenOptions},
    hash::{Hash, Hasher},
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const PROFILES_DIR: &str = "profiles";
const ARCHIVED_DIR: &str = "archived";
const LOCKS_DIR: &str = "locks";
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryItem {
    pub id: String,
    pub name: String,
    pub layout_name: String,
    /// Opaque revision token used to reject stale writes in another app window.
    pub revision: String,
}

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("No se pudo acceder a la biblioteca local: {0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Profile(#[from] profiles::ProfileError),
    #[error(transparent)]
    Invalid(#[from] EditError),
    #[error("El identificador del perfil no es válido.")]
    InvalidId,
    #[error("El perfil ya cambió en otra ventana. Ábrelo de nuevo o guarda una copia.")]
    Conflict,
    #[error("El perfil está siendo modificado en otra ventana. Inténtalo de nuevo.")]
    Busy,
    #[error("No se encontró el perfil en la biblioteca.")]
    NotFound,
    #[error("Ya existe un perfil con ese identificador.")]
    AlreadyExists,
}

#[derive(Debug, Clone)]
pub struct ProfileLibrary {
    root: PathBuf,
}

impl ProfileLibrary {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn in_user_data_dir() -> Result<Self, LibraryError> {
        user_data_dir().map(Self::new)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn create(&self, profile: &Profile) -> Result<LibraryItem, LibraryError> {
        profile.validate()?;
        self.ensure_dirs()?;
        for _ in 0..8 {
            let id = new_id();
            let _lock = match self.lock(&id) {
                Ok(lock) => lock,
                Err(LibraryError::Busy) => continue,
                Err(error) => return Err(error),
            };
            let path = self.profile_path(&id, false)?;
            if path.exists() {
                continue;
            }
            match profiles::save(&path, profile) {
                Ok(()) => return self.item(&id, false),
                Err(profiles::ProfileError::Io(error))
                    if error.kind() == std::io::ErrorKind::AlreadyExists =>
                {
                    continue;
                }
                Err(error) => return Err(error.into()),
            }
        }
        Err(LibraryError::AlreadyExists)
    }

    pub fn load(&self, id: &str) -> Result<(Profile, LibraryItem), LibraryError> {
        let path = self.profile_path(id, false)?;
        let (profile, revision) = load_revision(&path)?;
        let item = item_from(id, revision, &profile);
        Ok((profile, item))
    }

    pub fn list(&self, archived: bool) -> Result<Vec<LibraryItem>, LibraryError> {
        self.ensure_dirs()?;
        let directory = if archived {
            self.root.join(ARCHIVED_DIR)
        } else {
            self.root.join(PROFILES_DIR)
        };
        let mut items = Vec::new();
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let id = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or(LibraryError::InvalidId)?;
            validate_id(id)?;
            let (profile, revision) = load_revision(&path)?;
            items.push(item_from(id, revision, &profile));
        }
        items.sort_by(|left, right| {
            left.name
                .to_lowercase()
                .cmp(&right.name.to_lowercase())
                .then_with(|| left.id.cmp(&right.id))
        });
        Ok(items)
    }

    pub fn update(
        &self,
        id: &str,
        expected_revision: &str,
        profile: &Profile,
    ) -> Result<LibraryItem, LibraryError> {
        profile.validate()?;
        let _lock = self.lock(id)?;
        let path = self.profile_path(id, false)?;
        let (_, actual_revision) = load_revision(&path)?;
        if actual_revision != expected_revision {
            return Err(LibraryError::Conflict);
        }
        profiles::save(&path, profile)?;
        self.item(id, false)
    }

    pub fn duplicate(&self, id: &str) -> Result<LibraryItem, LibraryError> {
        let (mut profile, _) = self.load(id)?;
        profile.name = format!("{} (copia)", profile.name)
            .chars()
            .take(48)
            .collect();
        self.create(&profile)
    }

    pub fn rename(
        &self,
        id: &str,
        expected_revision: &str,
        name: &str,
    ) -> Result<LibraryItem, LibraryError> {
        let _lock = self.lock(id)?;
        let path = self.profile_path(id, false)?;
        let (mut profile, actual_revision) = load_revision(&path)?;
        if actual_revision != expected_revision {
            return Err(LibraryError::Conflict);
        }
        profile.name = name.trim().to_owned();
        profile.validate()?;
        profiles::save(&path, &profile)?;
        self.item(id, false)
    }

    pub fn archive(&self, id: &str, expected_revision: &str) -> Result<LibraryItem, LibraryError> {
        let _lock = self.lock(id)?;
        let source = self.profile_path(id, false)?;
        let (_, actual_revision) = load_revision(&source)?;
        if actual_revision != expected_revision {
            return Err(LibraryError::Conflict);
        }
        let destination = self.profile_path(id, true)?;
        if destination.exists() {
            return Err(LibraryError::AlreadyExists);
        }
        fs::rename(source, &destination)?;
        self.item(id, true)
    }

    pub fn restore(&self, id: &str) -> Result<LibraryItem, LibraryError> {
        let _lock = self.lock(id)?;
        let source = self.profile_path(id, true)?;
        let destination = self.profile_path(id, false)?;
        if destination.exists() {
            return Err(LibraryError::AlreadyExists);
        }
        load_revision(&source)?;
        fs::rename(source, &destination)?;
        self.item(id, false)
    }

    fn item(&self, id: &str, archived: bool) -> Result<LibraryItem, LibraryError> {
        let path = self.profile_path(id, archived)?;
        let (profile, revision) = load_revision(&path)?;
        Ok(item_from(id, revision, &profile))
    }

    fn ensure_dirs(&self) -> Result<(), LibraryError> {
        fs::create_dir_all(self.root.join(PROFILES_DIR))?;
        fs::create_dir_all(self.root.join(ARCHIVED_DIR))?;
        fs::create_dir_all(self.root.join(LOCKS_DIR))?;
        Ok(())
    }

    fn profile_path(&self, id: &str, archived: bool) -> Result<PathBuf, LibraryError> {
        validate_id(id)?;
        Ok(self
            .root
            .join(if archived { ARCHIVED_DIR } else { PROFILES_DIR })
            .join(format!("{id}.json")))
    }

    fn lock(&self, id: &str) -> Result<File, LibraryError> {
        validate_id(id)?;
        self.ensure_dirs()?;
        let lock_path = self.root.join(LOCKS_DIR).join(format!("{id}.lock"));
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock_path)?;
        match file.try_lock() {
            Ok(()) => Ok(file),
            Err(std::fs::TryLockError::WouldBlock) => Err(LibraryError::Busy),
            Err(std::fs::TryLockError::Error(error)) => Err(LibraryError::Io(error)),
        }
    }
}

fn item_from(id: &str, revision: String, profile: &Profile) -> LibraryItem {
    LibraryItem {
        id: id.into(),
        name: profile.name.clone(),
        layout_name: profile.layout.name.clone(),
        revision,
    }
}

fn load_revision(path: &Path) -> Result<(Profile, String), LibraryError> {
    let mut bytes = Vec::new();
    let file = File::open(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            LibraryError::NotFound
        } else {
            LibraryError::Io(error)
        }
    })?;
    file.take(8 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    let json = std::str::from_utf8(&bytes).map_err(|error| {
        LibraryError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, error))
    })?;
    let profile = profiles::parse(json)?;
    Ok((profile, revision(&bytes)))
}

fn revision(bytes: &[u8]) -> String {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn validate_id(id: &str) -> Result<(), LibraryError> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    {
        return Err(LibraryError::InvalidId);
    }
    Ok(())
}

fn new_id() -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let sequence = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    format!("{timestamp:x}-{:x}-{sequence:x}", std::process::id())
}

fn user_data_dir() -> Result<PathBuf, LibraryError> {
    #[cfg(windows)]
    {
        if let Some(app_data) = std::env::var_os("APPDATA") {
            return Ok(PathBuf::from(app_data).join("Keyforge"));
        }
        if let Some(user_profile) = std::env::var_os("USERPROFILE") {
            return Ok(PathBuf::from(user_profile)
                .join("AppData")
                .join("Roaming")
                .join("Keyforge"));
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(data_home) = std::env::var_os("XDG_DATA_HOME") {
            return Ok(PathBuf::from(data_home).join("keyforge"));
        }
        if let Some(home) = std::env::var_os("HOME") {
            return Ok(PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("keyforge"));
        }
    }
    Err(LibraryError::Io(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "no se pudo determinar la carpeta de datos del usuario",
    )))
}
