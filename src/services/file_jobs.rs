use crate::{
    domain::{keymap::Profile, layout::Layout},
    infrastructure::{
        layouts,
        profile_library::{LibraryItem, ProfileLibrary},
        profiles, qmk,
    },
};
use std::{path::PathBuf, sync::mpsc, thread};

pub enum FileRequest {
    OpenProfile,
    SaveProfile(Box<Profile>),
    ImportQmkKeymap(Box<Profile>),
    ExportQmkKeymap(Box<Profile>),
    OpenLayout,
    ListLibrary {
        archived: bool,
    },
    CreateLibraryProfile(Box<Profile>),
    UpdateLibraryProfile {
        id: String,
        revision: String,
        profile: Box<Profile>,
    },
    OpenLibraryProfile(String),
    DuplicateLibraryProfile(String),
    RenameLibraryProfile {
        id: String,
        revision: String,
        name: String,
    },
    ArchiveLibraryProfile {
        id: String,
        revision: String,
    },
    RestoreLibraryProfile(String),
}
pub enum FileOutcome {
    Profile(Box<Profile>, PathBuf),
    Layout(Layout),
    Saved(PathBuf),
    QmkImported(Box<Profile>, PathBuf),
    QmkSaved(PathBuf),
    Cancelled,
    LibraryItems(Vec<LibraryItem>),
    LibrarySaved(LibraryItem),
    LibraryOpened(Box<Profile>, LibraryItem),
    LibraryDuplicated(LibraryItem),
    LibraryRenamed(LibraryItem),
    LibraryArchived(LibraryItem),
    LibraryRestored(LibraryItem),
}
pub struct FileJob {
    receiver: mpsc::Receiver<Result<FileOutcome, String>>,
}
impl FileJob {
    pub fn start(request: FileRequest) -> Result<Self, String> {
        let (sender, receiver) = mpsc::channel();
        thread::Builder::new()
            .name("profile-files".into())
            .spawn(move || {
                let result = run(request);
                let _ = sender.send(result);
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { receiver })
    }
    pub fn poll(&self) -> Option<Result<FileOutcome, String>> {
        match self.receiver.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                "La operación de archivo se interrumpió. Tu perfil sigue en memoria.".into(),
            )),
        }
    }
}
fn run(request: FileRequest) -> Result<FileOutcome, String> {
    let dialog = rfd::FileDialog::new().add_filter("JSON", &["json"]);
    match request {
        FileRequest::OpenProfile => {
            match dialog.set_title("Abrir perfil de Keyforge").pick_file() {
                Some(path) => profiles::load(&path)
                    .map(|p| FileOutcome::Profile(Box::new(p), path))
                    .map_err(|e| e.to_string()),
                None => Ok(FileOutcome::Cancelled),
            }
        }
        FileRequest::OpenLayout => match dialog.set_title("Abrir layout de Keyforge").pick_file() {
            Some(path) => layouts::load(&path)
                .map(FileOutcome::Layout)
                .map_err(|e| e.to_string()),
            None => Ok(FileOutcome::Cancelled),
        },
        FileRequest::SaveProfile(profile) => match dialog
            .set_title("Guardar perfil local")
            .set_file_name("perfil-keyforge.json")
            .save_file()
        {
            Some(mut path) => {
                if path.extension().is_none() {
                    path.set_extension("json");
                }
                profiles::save(&path, &profile).map_err(|e| e.to_string())?;
                Ok(FileOutcome::Saved(path))
            }
            None => Ok(FileOutcome::Cancelled),
        },
        FileRequest::ImportQmkKeymap(template) => {
            match dialog.set_title("Importar keymap JSON de QMK").pick_file() {
                Some(path) => qmk::load(&path, &template)
                    .map(|profile| FileOutcome::QmkImported(Box::new(profile), path))
                    .map_err(|error| error.to_string()),
                None => Ok(FileOutcome::Cancelled),
            }
        }
        FileRequest::ExportQmkKeymap(profile) => match dialog
            .set_title("Exportar keymap para QMK Configurator")
            .set_file_name("keyforge-qmk.json")
            .save_file()
        {
            Some(mut path) => {
                if path.extension().is_none() {
                    path.set_extension("json");
                }
                qmk::save(&path, &profile).map_err(|error| error.to_string())?;
                Ok(FileOutcome::QmkSaved(path))
            }
            None => Ok(FileOutcome::Cancelled),
        },
        FileRequest::ListLibrary { archived } => {
            let library = ProfileLibrary::in_user_data_dir().map_err(|e| e.to_string())?;
            library
                .list(archived)
                .map(FileOutcome::LibraryItems)
                .map_err(|e| e.to_string())
        }
        FileRequest::CreateLibraryProfile(profile) => {
            let library = ProfileLibrary::in_user_data_dir().map_err(|e| e.to_string())?;
            library
                .create(&profile)
                .map(FileOutcome::LibrarySaved)
                .map_err(|e| e.to_string())
        }
        FileRequest::UpdateLibraryProfile {
            id,
            revision,
            profile,
        } => {
            let library = ProfileLibrary::in_user_data_dir().map_err(|e| e.to_string())?;
            library
                .update(&id, &revision, &profile)
                .map(FileOutcome::LibrarySaved)
                .map_err(|e| e.to_string())
        }
        FileRequest::OpenLibraryProfile(id) => {
            let library = ProfileLibrary::in_user_data_dir().map_err(|e| e.to_string())?;
            library
                .load(&id)
                .map(|(profile, item)| FileOutcome::LibraryOpened(Box::new(profile), item))
                .map_err(|e| e.to_string())
        }
        FileRequest::DuplicateLibraryProfile(id) => {
            let library = ProfileLibrary::in_user_data_dir().map_err(|e| e.to_string())?;
            library
                .duplicate(&id)
                .map(FileOutcome::LibraryDuplicated)
                .map_err(|e| e.to_string())
        }
        FileRequest::RenameLibraryProfile { id, revision, name } => {
            let library = ProfileLibrary::in_user_data_dir().map_err(|e| e.to_string())?;
            library
                .rename(&id, &revision, &name)
                .map(FileOutcome::LibraryRenamed)
                .map_err(|e| e.to_string())
        }
        FileRequest::ArchiveLibraryProfile { id, revision } => {
            let library = ProfileLibrary::in_user_data_dir().map_err(|e| e.to_string())?;
            library
                .archive(&id, &revision)
                .map(FileOutcome::LibraryArchived)
                .map_err(|e| e.to_string())
        }
        FileRequest::RestoreLibraryProfile(id) => {
            let library = ProfileLibrary::in_user_data_dir().map_err(|e| e.to_string())?;
            library
                .restore(&id)
                .map(FileOutcome::LibraryRestored)
                .map_err(|e| e.to_string())
        }
    }
}
