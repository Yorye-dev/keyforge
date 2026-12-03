use crate::{
    domain::{devices::DiscoveredDevice, keymap::Profile, layout::Layout},
    infrastructure::{
        layouts,
        profile_library::{LibraryItem, ProfileLibrary},
        profiles, qmk,
    },
    services::discovery::{DeviceDiscoveryService, HidDiscovery},
    services::via::{self, ViaProbeInfo, ViaProbeTarget},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::mpsc,
    thread,
};

pub enum FileRequest {
    OpenProfile,
    SaveProfile(Box<Profile>),
    ImportQmkKeymap(Box<Profile>),
    ExportQmkKeymap(Box<Profile>),
    CompileQmkKeymap(Box<Profile>),
    CheckQmkTools,
    DiscoverHid,
    ProbeVia(ViaProbeTarget),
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
    QmkCompiled {
        success: bool,
        output: String,
    },
    QmkToolsChecked(QmkToolsCheck),
    HidDevices(Vec<DiscoveredDevice>),
    ViaProbed {
        target: ViaProbeTarget,
        result: Result<ViaProbeInfo, String>,
    },
    Cancelled,
    LibraryItems(Vec<LibraryItem>),
    LibrarySaved(LibraryItem),
    LibraryOpened(Box<Profile>, LibraryItem),
    LibraryDuplicated(LibraryItem),
    LibraryRenamed(LibraryItem),
    LibraryArchived(LibraryItem),
    LibraryRestored(LibraryItem),
}

#[derive(Debug)]
pub struct QmkToolsCheck {
    pub cli_available: bool,
    pub doctor_success: bool,
    pub version: String,
    pub details: String,
}

#[derive(Clone, Debug)]
enum QmkLauncher {
    Path,
    WindowsMsys(PathBuf),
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
        FileRequest::CompileQmkKeymap(profile) => compile_qmk_keymap(&profile),
        FileRequest::CheckQmkTools => Ok(FileOutcome::QmkToolsChecked(check_qmk_tools())),
        FileRequest::DiscoverHid => HidDiscovery
            .discover()
            .map(FileOutcome::HidDevices)
            .map_err(|error| error.to_string()),
        FileRequest::ProbeVia(target) => {
            let result = via::probe_hid_target(&target);
            Ok(FileOutcome::ViaProbed { target, result })
        }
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

fn compile_qmk_keymap(profile: &Profile) -> Result<FileOutcome, String> {
    let json = qmk::serialize(profile).map_err(|error| error.to_string())?;
    let temporary_dir = tempfile::tempdir()
        .map_err(|error| format!("No se pudo preparar el JSON temporal para QMK: {error}"))?;
    let json_path = temporary_dir.path().join("keyforge-keymap.json");
    fs::write(&json_path, json)
        .map_err(|error| format!("No se pudo escribir el JSON temporal para QMK: {error}"))?;

    let launcher = detect_qmk_launcher().map_err(|error| {
        format!("No se encontró QMK CLI. Abre «Preparar QMK» para ver los pasos: {error}")
    })?;
    let result = run_qmk(&launcher, &["compile"], Some(&json_path))
        .map_err(|error| format!("No se pudo iniciar QMK CLI: {error}"))?;

    let stdout = String::from_utf8_lossy(&result.stdout);
    let stderr = String::from_utf8_lossy(&result.stderr);
    let mut output = String::new();
    if let Some(code) = result.status.code() {
        output.push_str(&format!("Código de salida: {code}\n\n"));
    }
    if !stdout.is_empty() {
        output.push_str(&stdout);
    }
    if !stderr.is_empty() {
        if !output.ends_with('\n') {
            output.push('\n');
        }
        output.push_str("\nSalida de error:\n");
        output.push_str(&stderr);
    }
    if output.is_empty() {
        output = "QMK terminó sin mostrar salida.".into();
    }
    const MAX_OUTPUT_CHARS: usize = 80_000;
    if output.chars().count() > MAX_OUTPUT_CHARS {
        output = output.chars().take(MAX_OUTPUT_CHARS).collect::<String>();
        output.push_str("\n\n[Salida truncada por longitud.]");
    }
    Ok(FileOutcome::QmkCompiled {
        success: result.status.success(),
        output,
    })
}

fn check_qmk_tools() -> QmkToolsCheck {
    let launcher = match detect_qmk_launcher() {
        Ok(launcher) => launcher,
        Err(details) => {
            return QmkToolsCheck {
                cli_available: false,
                doctor_success: false,
                version: String::new(),
                details,
            };
        }
    };
    let version = run_qmk(&launcher, &["--version"], None)
        .ok()
        .map(|output| combined_output(&output))
        .unwrap_or_else(|| "QMK CLI encontrada, pero no se pudo leer su versión.".into());
    let doctor = run_qmk(&launcher, &["doctor", "-n"], None);
    match doctor {
        Ok(output) => QmkToolsCheck {
            cli_available: true,
            doctor_success: output.status.success(),
            version,
            details: combined_output(&output),
        },
        Err(error) => QmkToolsCheck {
            cli_available: true,
            doctor_success: false,
            version,
            details: format!("No se pudo ejecutar el diagnóstico de QMK: {error}"),
        },
    }
}

fn detect_qmk_launcher() -> Result<QmkLauncher, String> {
    if let Ok(output) = Command::new("qmk").arg("--version").output()
        && output.status.success()
    {
        return Ok(QmkLauncher::Path);
    }

    if cfg!(windows) {
        let mut roots = Vec::new();
        if let Some(root) = std::env::var_os("QMK_MSYS") {
            roots.push(PathBuf::from(root));
        }
        roots.push(PathBuf::from(r"C:\QMK_MSYS"));
        for root in roots {
            let bash = root.join("usr").join("bin").join("bash.exe");
            if !bash.is_file() {
                continue;
            }
            if let Ok(output) = Command::new(&bash)
                .args(["--login", "-c", "qmk --version"])
                .output()
                && output.status.success()
            {
                return Ok(QmkLauncher::WindowsMsys(bash));
            }
        }
        Err("Revisé el PATH y la ubicación habitual de QMK MSYS (C:\\QMK_MSYS).".into())
    } else {
        Err("Revisé el PATH del sistema.".into())
    }
}

fn run_qmk(
    launcher: &QmkLauncher,
    args: &[&str],
    configurator_json: Option<&Path>,
) -> std::io::Result<Output> {
    match launcher {
        QmkLauncher::Path => {
            let mut command = Command::new("qmk");
            command.args(args);
            if let Some(path) = configurator_json {
                command.arg(path);
            }
            command.output()
        }
        QmkLauncher::WindowsMsys(bash) => {
            let mut command = Command::new(bash);
            command.args(["--login", "-c"]);
            if configurator_json.is_some() {
                command.arg(r#"qmk "$@" "$(cygpath -u "$KEYFORGE_QMK_INPUT_JSON")""#);
                command.arg("keyforge-qmk");
                command.args(args);
                if let Some(path) = configurator_json {
                    command.env("KEYFORGE_QMK_INPUT_JSON", path);
                }
            } else {
                command.arg("qmk \"$@\"");
                command.arg("keyforge-qmk");
                command.args(args);
            }
            command.output()
        }
    }
}

fn combined_output(output: &Output) -> String {
    let mut result = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.is_empty() {
        if !result.is_empty() && !result.ends_with('\n') {
            result.push('\n');
        }
        result.push_str(&stderr);
    }
    if result.trim().is_empty() {
        format!(
            "QMK terminó con código {:?} y no mostró salida.",
            output.status.code()
        )
    } else {
        result
    }
}
