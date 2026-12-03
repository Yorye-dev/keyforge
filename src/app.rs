use crate::{
    domain::{devices::*, keymap::Profile, layout::Layout},
    infrastructure::layouts,
    services::{
        QmkMetadataRepository,
        capabilities::{DeviceCapabilitiesService, FirmwareCompatibilityService},
        discovery::DemoScenario,
        editor::KeymapEditor,
        file_jobs::{FileJob, FileOutcome, FileRequest},
        session::DiscoverySession,
    },
    ui::{editor::EditorPanel, keyboard},
};
use eframe::egui;
use std::path::PathBuf;

enum Transition {
    Layout(Box<Layout>, Option<String>),
    OpenProfile,
    ImportQmkKeymap,
    OpenLibraryProfile(String),
    OpenLayout,
    Exit,
}

pub struct KeyboardApp {
    editor: Option<KeymapEditor>,
    editor_panel: EditorPanel,
    selected: Option<String>,
    zoom: f32,
    pan: egui::Vec2,
    discovery: DiscoverySession,
    selected_model: Option<String>,
    show_models: bool,
    job: Option<FileJob>,
    busy_message: String,
    pending: Option<Transition>,
    closing: bool,
    error: Option<String>,
    file_path: Option<PathBuf>,
    status: String,
    library_ref: Option<(String, String)>,
    show_library: bool,
    library_archived: bool,
    library_items: Vec<crate::infrastructure::profile_library::LibraryItem>,
    library_selection: Option<String>,
    library_name: String,
    qmk_compile_output: Option<(bool, String)>,
    show_qmk_compile_output: bool,
}

impl Default for KeyboardApp {
    fn default() -> Self {
        Self::new()
    }
}
impl KeyboardApp {
    pub fn new() -> Self {
        let discovery = DiscoverySession::default();
        let first = discovery.catalog.as_ref().and_then(|c| c.models().first());
        let selected_model = first.map(|m| m.id.clone());
        let result = first
            .and_then(|m| m.layouts.first())
            .cloned()
            .ok_or_else(|| "No se pudo cargar el catálogo. Puedes abrir un perfil o layout.".into())
            .and_then(|layout| {
                Profile::blank(layout)
                    .and_then(KeymapEditor::new)
                    .map_err(|e| e.to_string())
            });
        let error = result.as_ref().err().cloned();
        Self {
            editor: result.ok(),
            editor_panel: EditorPanel::default(),
            selected: None,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            discovery,
            selected_model,
            show_models: false,
            job: None,
            busy_message: String::new(),
            pending: None,
            closing: false,
            error,
            file_path: None,
            status: "Perfil nuevo: todas las teclas empiezan sin asignación.".into(),
            library_ref: None,
            show_library: false,
            library_archived: false,
            library_items: Vec::new(),
            library_selection: None,
            library_name: String::new(),
            qmk_compile_output: None,
            show_qmk_compile_output: false,
        }
    }
    fn dirty(&self) -> bool {
        self.editor.as_ref().is_some_and(KeymapEditor::dirty)
    }
    fn reset_view(&mut self) {
        self.selected = None;
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
        self.editor_panel.invalidate();
    }
    fn start(&mut self, request: FileRequest) {
        self.busy_message = match &request {
            FileRequest::ImportQmkKeymap(_) => "Selecciona un JSON de QMK Configurator…".into(),
            FileRequest::ExportQmkKeymap(_) => "Exportando keymap QMK…".into(),
            FileRequest::CompileQmkKeymap(_) => {
                "Compilando firmware con QMK CLI. Puede tardar unos minutos…".into()
            }
            FileRequest::OpenProfile => "Selecciona un perfil de Keyforge…".into(),
            FileRequest::OpenLayout => "Selecciona un layout…".into(),
            FileRequest::SaveProfile(_) => "Guarda el perfil de Keyforge…".into(),
            _ => "Procesando…".into(),
        };
        match FileJob::start(request) {
            Ok(job) => {
                self.job = Some(job);
                self.error = None;
            }
            Err(error) => {
                self.busy_message.clear();
                self.error = Some(error);
            }
        }
    }
    fn save(&mut self) {
        if let Some(editor) = &self.editor {
            if let Some((id, revision)) = &self.library_ref {
                self.start(FileRequest::UpdateLibraryProfile {
                    id: id.clone(),
                    revision: revision.clone(),
                    profile: Box::new(editor.profile().clone()),
                });
            } else {
                self.start(FileRequest::SaveProfile(Box::new(editor.profile().clone())));
            }
        }
    }
    fn export_profile(&mut self) {
        if let Some(editor) = &self.editor {
            self.start(FileRequest::SaveProfile(Box::new(editor.profile().clone())));
        }
    }
    fn save_to_library(&mut self, as_copy: bool) {
        if self.job.is_some() {
            return;
        }
        let Some(editor) = &self.editor else {
            return;
        };
        let profile = Box::new(editor.profile().clone());
        if !as_copy && let Some((id, revision)) = &self.library_ref {
            self.start(FileRequest::UpdateLibraryProfile {
                id: id.clone(),
                revision: revision.clone(),
                profile,
            });
        } else {
            self.start(FileRequest::CreateLibraryProfile(profile));
        }
    }
    fn refresh_library(&mut self) {
        if self.job.is_none() {
            self.start(FileRequest::ListLibrary {
                archived: self.library_archived,
            });
        }
    }
    fn open_library(&mut self) {
        self.show_library = true;
        self.library_archived = false;
        self.library_selection = None;
        self.library_name.clear();
        self.refresh_library();
    }
    fn request(&mut self, action: Transition, ctx: &egui::Context) {
        if self.dirty() {
            self.pending = Some(action);
        } else {
            self.execute(action, ctx);
        }
    }
    fn execute(&mut self, action: Transition, ctx: &egui::Context) {
        match action {
            Transition::Layout(layout, model) => {
                match Profile::blank(*layout).and_then(KeymapEditor::new) {
                    Ok(editor) => {
                        self.editor = Some(editor);
                        self.selected_model = model;
                        self.file_path = None;
                        self.library_ref = None;
                        self.error = None;
                        self.reset_view();
                        self.status = "Perfil nuevo: asigna las teclas antes de guardarlo.".into();
                    }
                    Err(error) => self.error = Some(error.to_string()),
                }
            }
            Transition::OpenProfile => self.start(FileRequest::OpenProfile),
            Transition::ImportQmkKeymap => {
                if let Some(editor) = &self.editor {
                    self.start(FileRequest::ImportQmkKeymap(Box::new(
                        editor.profile().clone(),
                    )));
                }
            }
            Transition::OpenLibraryProfile(id) => self.start(FileRequest::OpenLibraryProfile(id)),
            Transition::OpenLayout => self.start(FileRequest::OpenLayout),
            Transition::Exit => {
                self.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
    fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else {
            return;
        };
        let Some(result) = job.poll() else {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            return;
        };
        self.job = None;
        self.busy_message.clear();
        match result {
            Ok(FileOutcome::Saved(path)) => {
                if let Some(editor) = &mut self.editor {
                    editor.mark_saved();
                }
                self.status =
                    "Perfil guardado en el ordenador. No se ha enviado al teclado.".into();
                self.file_path = Some(path);
                if let Some(action) = self.pending.take() {
                    self.execute(action, ctx);
                }
            }
            Ok(FileOutcome::Profile(profile, path)) => match KeymapEditor::new(*profile) {
                Ok(editor) => {
                    self.editor = Some(editor);
                    self.selected_model = None;
                    self.file_path = Some(path);
                    self.library_ref = None;
                    self.reset_view();
                    self.error = None;
                    self.status = "Perfil local abierto y validado.".into();
                }
                Err(error) => self.error = Some(error.to_string()),
            },
            Ok(FileOutcome::QmkImported(profile, path)) => match KeymapEditor::new(*profile) {
                Ok(editor) => {
                    self.editor = Some(editor);
                    self.file_path = None;
                    self.library_ref = None;
                    self.reset_view();
                    self.error = None;
                    self.status = format!(
                        "Keymap QMK importado desde {}. Se conserva la geometría del perfil actual.",
                        path.file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("archivo JSON")
                    );
                }
                Err(error) => self.error = Some(error.to_string()),
            },
            Ok(FileOutcome::QmkSaved(path)) => {
                self.status = format!(
                    "Keymap JSON exportado a {}. No se ha compilado ni flasheado firmware.",
                    path.display()
                );
            }
            Ok(FileOutcome::QmkCompiled { success, output }) => {
                self.qmk_compile_output = Some((success, output));
                self.show_qmk_compile_output = true;
                if success {
                    self.error = None;
                    self.status = "Compilación QMK completada. Consulta la salida para ver el archivo generado.".into();
                } else {
                    self.error = Some(
                        "La compilación QMK terminó con errores. Revisa la salida de compilación."
                            .into(),
                    );
                }
            }
            Ok(FileOutcome::Layout(layout)) => {
                self.execute(Transition::Layout(Box::new(layout), None), ctx)
            }
            Ok(FileOutcome::Cancelled) => {
                self.status = "Operación cancelada; tu trabajo sigue disponible.".into();
            }
            Ok(FileOutcome::LibraryItems(items)) => {
                self.library_items = items;
                if self
                    .library_selection
                    .as_ref()
                    .is_some_and(|id| !self.library_items.iter().any(|item| &item.id == id))
                {
                    self.library_selection = None;
                }
                if let Some(item) = self
                    .library_items
                    .iter()
                    .find(|item| self.library_selection.as_ref() == Some(&item.id))
                {
                    self.library_name = item.name.clone();
                }
                self.error = None;
            }
            Ok(FileOutcome::LibrarySaved(item)) => {
                self.library_ref = Some((item.id.clone(), item.revision.clone()));
                self.file_path = None;
                if let Some(editor) = &mut self.editor {
                    editor.mark_saved();
                }
                self.status = format!("Perfil «{}» guardado en la biblioteca local.", item.name);
                self.library_selection = Some(item.id.clone());
                if let Some(action) = self.pending.take() {
                    self.execute(action, ctx);
                } else if self.show_library {
                    self.refresh_library();
                }
            }
            Ok(FileOutcome::LibraryOpened(profile, item)) => match KeymapEditor::new(*profile) {
                Ok(editor) => {
                    self.editor = Some(editor);
                    self.library_ref = Some((item.id, item.revision));
                    self.selected_model = None;
                    self.file_path = None;
                    self.reset_view();
                    self.error = None;
                    self.status = "Perfil abierto desde la biblioteca local.".into();
                    self.show_library = false;
                }
                Err(error) => self.error = Some(error.to_string()),
            },
            Ok(FileOutcome::LibraryDuplicated(item)) => {
                self.status = format!("Se creó la copia «{}».", item.name);
                self.library_selection = Some(item.id);
                if self.show_library {
                    self.refresh_library();
                }
            }
            Ok(FileOutcome::LibraryRenamed(item)) => {
                if self
                    .library_ref
                    .as_ref()
                    .is_some_and(|(id, _)| id == &item.id)
                {
                    if let Some(editor) = &mut self.editor
                        && !editor.dirty()
                    {
                        let _ = editor.rename_profile(item.name.clone());
                        editor.mark_saved();
                    }
                    self.library_ref = Some((item.id.clone(), item.revision.clone()));
                }
                self.status = format!("Perfil renombrado a «{}».", item.name);
                self.library_name = item.name;
                if self.show_library {
                    self.refresh_library();
                }
            }
            Ok(FileOutcome::LibraryArchived(item)) => {
                if self
                    .library_ref
                    .as_ref()
                    .is_some_and(|(id, _)| id == &item.id)
                {
                    self.library_ref = None;
                }
                self.library_selection = None;
                self.status = format!("Perfil «{}» archivado. Puedes restaurarlo.", item.name);
                if self.show_library {
                    self.refresh_library();
                }
            }
            Ok(FileOutcome::LibraryRestored(item)) => {
                self.library_selection = Some(item.id);
                self.status = format!("Perfil «{}» restaurado.", item.name);
                if self.show_library {
                    self.refresh_library();
                }
            }
            Err(error) => {
                self.error = Some(format!(
                    "{error} Tu trabajo sigue disponible; puedes elegir otro archivo."
                ))
            }
        }
    }
    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.job.is_some() || self.pending.is_some() || ctx.egui_wants_keyboard_input() {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::S)) {
            self.save();
            return;
        }
        if let Some(editor) = &mut self.editor {
            if ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::Z)
                    || i.consume_key(egui::Modifiers::CTRL, egui::Key::Y)
            }) {
                editor.redo();
                self.editor_panel.invalidate();
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Z)) {
                editor.undo();
                self.editor_panel.invalidate();
            }
        }
    }
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.heading("KEYFORGE");
            ui.separator();
            if ui.button("Abrir perfil").clicked() {
                self.request(Transition::OpenProfile, ui.ctx());
            }
            if ui.button("Biblioteca local").clicked() {
                self.open_library();
            }
            if ui
                .add_enabled(
                    self.editor.is_some(),
                    egui::Button::new(if self.library_ref.is_some() {
                        "Guardar cambios"
                    } else {
                        "Guardar perfil…"
                    }),
                )
                .clicked()
            {
                self.save();
            }
            if ui
                .add_enabled(self.editor.is_some(), egui::Button::new("Exportar JSON…"))
                .clicked()
            {
                self.export_profile();
            }
            if ui
                .add_enabled(self.editor.is_some(), egui::Button::new("Importar QMK…"))
                .clicked()
            {
                self.request(Transition::ImportQmkKeymap, ui.ctx());
            }
            if ui
                .add_enabled(self.editor.is_some(), egui::Button::new("Exportar QMK…"))
                .clicked()
                && let Some(editor) = &self.editor
            {
                self.start(FileRequest::ExportQmkKeymap(Box::new(
                    editor.profile().clone(),
                )));
            }
            if ui
                .add_enabled(self.editor.is_some(), egui::Button::new("Compilar QMK…"))
                .on_hover_text(
                    "Usa QMK CLI y la toolchain local ya configurada. Compila firmware, pero no lo flashea.",
                )
                .clicked()
                && let Some(editor) = &self.editor
            {
                self.start(FileRequest::CompileQmkKeymap(Box::new(
                    editor.profile().clone(),
                )));
            }
            if ui.button("Cambiar teclado").clicked() {
                self.show_models = true;
            }
            if let Some(editor) = &mut self.editor {
                if ui
                    .add_enabled(editor.can_undo(), egui::Button::new("Deshacer"))
                    .clicked()
                {
                    editor.undo();
                    self.editor_panel.invalidate();
                }
                if ui
                    .add_enabled(editor.can_redo(), egui::Button::new("Rehacer"))
                    .clicked()
                {
                    editor.redo();
                    self.editor_panel.invalidate();
                }
            }
            ui.separator();
            ui.colored_label(egui::Color32::LIGHT_GREEN, "EDICIÓN LOCAL");
            if self.dirty() {
                ui.colored_label(egui::Color32::YELLOW, "* Cambios sin guardar");
            }
        });
    }
    fn device_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Tu teclado");
        if let Some(editor) = &self.editor {
            ui.strong(&editor.profile().layout.name);
            ui.label(format!("{} teclas", editor.profile().layout.keys.len()));
            ui.label(&editor.profile().name);
        }
        ui.label("Puedes editar sin conectar ni identificar un dispositivo.");
        ui.separator();
        ui.collapsing("Demostración de detección", |ui| {
            ui.label("Sin conexión USB real");
            let old = self.discovery.scenario;
            egui::ComboBox::from_id_salt("demo_scenario")
                .selected_text(self.discovery.scenario.label())
                .show_ui(ui, |ui| {
                    for scenario in DemoScenario::ALL {
                        ui.selectable_value(
                            &mut self.discovery.scenario,
                            scenario,
                            scenario.label(),
                        );
                    }
                });
            if old != self.discovery.scenario {
                self.discovery.refresh();
                self.selected_model = None;
            }
            if let Some(identity) = &self.discovery.identification {
                ui.strong(match identity.state {
                    IdentificationState::Confirmed => "Confirmado en el simulador",
                    IdentificationState::HighConfidence => "Coincidencia USB de alta confianza",
                    IdentificationState::Probable => "Modelo por confirmar",
                    IdentificationState::Unknown => "Teclado sin identificar",
                });
                ui.label(&identity.explanation);
            } else {
                ui.label("Sin dispositivo. La edición local sigue disponible.");
            }
        });
        ui.collapsing("Funciones disponibles", |ui| {
            for assessment in DeviceCapabilitiesService::assess(
                self.discovery.model(self.selected_model.as_deref()),
            )
            .0
            {
                ui.strong(assessment.capability.label());
                ui.label(assessment.state.label())
                    .on_hover_text(assessment.explanation);
                ui.add_space(4.0);
            }
        });
        ui.collapsing("Información avanzada", |ui| {
            if let Some(device) = &self.discovery.device {
                ui.monospace(format!(
                    "USB {:04X}:{:04X}",
                    device.vendor_id, device.product_id
                ));
                ui.label(format!(
                    "Serie: {}",
                    device.serial.as_deref().unwrap_or("Sin datos")
                ));
            }
            if let Some(model) = self.discovery.model(self.selected_model.as_deref()) {
                ui.label("Ficha seleccionada; hardware sin verificar.");
                ui.label(format!("QMK: {}", model.qmk_target));
                ui.label(format!(
                    "Placa: {}",
                    model.development_board.as_deref().unwrap_or("Sin datos")
                ));
                ui.label(format!(
                    "Procesador: {}",
                    model.processor.as_deref().unwrap_or("Sin confirmar")
                ));
                ui.label(format!(
                    "Bootloader: {}",
                    model.bootloader.as_deref().unwrap_or("Sin confirmar")
                ));
                for source in &model.source_urls {
                    ui.hyperlink_to("Fuente QMK", source);
                }
            }
            if ui.button("Abrir layout JSON…").clicked() {
                self.request(Transition::OpenLayout, ui.ctx());
            }
            if ui.button("Ejemplo de dos IPS").clicked() {
                match layouts::demo() {
                    Ok(layout) => {
                        self.request(Transition::Layout(Box::new(layout), None), ui.ctx())
                    }
                    Err(error) => self.error = Some(error.to_string()),
                }
            }
            ui.label(FirmwareCompatibilityService::flash_block_reason(
                self.discovery.identification.as_ref(),
            ));
        });
        ui.separator();
        ui.small("Las asignaciones son locales y no cambian el teclado conectado. Las pantallas dibujadas son ilustrativas.");
        if let Some(error) = &self.discovery.error {
            ui.colored_label(egui::Color32::LIGHT_RED, error);
        }
    }
    fn gallery(&mut self, ctx: &egui::Context) {
        if !self.show_models {
            return;
        }
        let mut open = true;
        let mut choice = None;
        egui::Window::new("Elige la forma de tu teclado")
            .open(&mut open)
            .resizable(true)
            .default_width(740.0)
            .show(ctx, |ui| {
                ui.label("Se creará un perfil vacío. La elección no confirma el modelo conectado.");
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(catalog) = &self.discovery.catalog {
                            for model in catalog.models() {
                                for layout in &model.layouts {
                                    egui::Frame::group(ui.style()).show(ui, |ui| {
                                        ui.vertical(|ui| {
                                            ui.set_width(210.0);
                                            ui.strong(&layout.name);
                                            keyboard::thumbnail(ui, layout);
                                            if ui.button("Crear perfil").clicked() {
                                                choice = Some((layout.clone(), model.id.clone()));
                                            }
                                        });
                                    });
                                }
                            }
                        }
                    });
                });
            });
        self.show_models = open;
        if let Some((layout, id)) = choice {
            self.show_models = false;
            self.request(Transition::Layout(Box::new(layout), Some(id)), ctx);
        }
    }
    fn profile_library(&mut self, ctx: &egui::Context) {
        if !self.show_library {
            return;
        }
        let mut open = true;
        let items = self.library_items.clone();
        let selected = self
            .library_selection
            .as_ref()
            .and_then(|id| items.iter().find(|item| &item.id == id))
            .cloned();
        let busy = self.job.is_some();
        egui::Window::new("Biblioteca local de perfiles")
            .open(&mut open)
            .resizable(true)
            .default_width(560.0)
            .show(ctx, |ui| {
                ui.label("Tus perfiles se guardan en la carpeta local de datos de Keyforge.");
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !busy && self.editor.is_some(),
                            egui::Button::new("Guardar perfil actual"),
                        )
                        .clicked()
                    {
                        self.save_to_library(false);
                    }
                    if ui
                        .add_enabled(
                            !busy && self.editor.is_some(),
                            egui::Button::new("Guardar copia nueva"),
                        )
                        .clicked()
                    {
                        self.save_to_library(true);
                    }
                });
                ui.small("Abrir y guardar aquí no aplica cambios al teclado conectado.");
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(!self.library_archived, "Perfiles")
                        .clicked()
                        && self.library_archived
                    {
                        self.library_archived = false;
                        self.library_selection = None;
                        self.refresh_library();
                    }
                    if ui
                        .selectable_label(self.library_archived, "Archivados")
                        .clicked()
                        && !self.library_archived
                    {
                        self.library_archived = true;
                        self.library_selection = None;
                        self.refresh_library();
                    }
                    if ui
                        .add_enabled(!busy, egui::Button::new("Actualizar lista"))
                        .clicked()
                    {
                        self.refresh_library();
                    }
                });
                if items.is_empty() {
                    ui.label(if self.library_archived {
                        "No hay perfiles archivados."
                    } else {
                        "La biblioteca está vacía. Guarda aquí tu perfil actual para empezar."
                    });
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(240.0)
                        .show(ui, |ui| {
                            for item in &items {
                                let title = format!("{}  ·  {}", item.name, item.layout_name);
                                if ui
                                    .selectable_label(
                                        self.library_selection.as_ref() == Some(&item.id),
                                        title,
                                    )
                                    .clicked()
                                {
                                    self.library_selection = Some(item.id.clone());
                                    self.library_name = item.name.clone();
                                }
                            }
                        });
                }
                if let Some(item) = selected {
                    ui.separator();
                    ui.label(format!("Teclado: {}", item.layout_name));
                    if !self.library_archived {
                        ui.horizontal(|ui| {
                            ui.label("Nombre");
                            ui.text_edit_singleline(&mut self.library_name);
                            if ui
                                .add_enabled(!busy, egui::Button::new("Renombrar"))
                                .clicked()
                            {
                                self.start(FileRequest::RenameLibraryProfile {
                                    id: item.id.clone(),
                                    revision: item.revision.clone(),
                                    name: self.library_name.clone(),
                                });
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        if !self.library_archived
                            && ui
                                .add_enabled(!busy, egui::Button::new("Abrir perfil"))
                                .clicked()
                        {
                            self.request(Transition::OpenLibraryProfile(item.id.clone()), ctx);
                        }
                        if !self.library_archived
                            && ui
                                .add_enabled(!busy, egui::Button::new("Duplicar"))
                                .clicked()
                        {
                            self.start(FileRequest::DuplicateLibraryProfile(item.id.clone()));
                        }
                        if self.library_archived {
                            if ui
                                .add_enabled(!busy, egui::Button::new("Restaurar"))
                                .clicked()
                            {
                                self.start(FileRequest::RestoreLibraryProfile(item.id.clone()));
                            }
                        } else if ui
                            .add_enabled(!busy, egui::Button::new("Archivar"))
                            .clicked()
                        {
                            self.start(FileRequest::ArchiveLibraryProfile {
                                id: item.id.clone(),
                                revision: item.revision.clone(),
                            });
                        }
                    });
                }
            });
        self.show_library = open;
    }
    fn confirm_pending(&mut self, ctx: &egui::Context) {
        if self.pending.is_none() || self.job.is_some() {
            return;
        }
        let mut decision = 0;
        egui::Window::new("Cambios sin guardar")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label("Guarda tu perfil antes de continuar para conservar los cambios.");
                ui.horizontal(|ui| {
                    if ui.button("Guardar y continuar…").clicked() {
                        decision = 1;
                    }
                    if ui.button("Descartar y continuar").clicked() {
                        decision = 2;
                    }
                    if ui.button("Cancelar").clicked() {
                        decision = 3;
                    }
                });
                if let Some(error) = &self.error {
                    ui.colored_label(egui::Color32::LIGHT_RED, error);
                }
            });
        match decision {
            1 => self.save(),
            2 => {
                if let Some(action) = self.pending.take() {
                    self.execute(action, ctx);
                }
            }
            3 => self.pending = None,
            _ => {}
        }
    }
    fn qmk_compile_window(&mut self, ctx: &egui::Context) {
        if !self.show_qmk_compile_output {
            return;
        }
        let mut open = true;
        let mut close = false;
        egui::Window::new("Salida de compilación QMK")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([760.0, 500.0])
            .show(ctx, |ui| {
                if let Some((success, output)) = &self.qmk_compile_output {
                    ui.colored_label(
                        if *success {
                            egui::Color32::LIGHT_GREEN
                        } else {
                            egui::Color32::LIGHT_RED
                        },
                        if *success {
                            "Compilación completada"
                        } else {
                            "QMK devolvió errores"
                        },
                    );
                    ui.separator();
                    egui::ScrollArea::both().max_height(400.0).show(ui, |ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(output).monospace())
                                .selectable(true),
                        );
                    });
                }
                if ui.button("Cerrar").clicked() {
                    close = true;
                }
            });
        if close || !open {
            self.show_qmk_compile_output = false;
            self.qmk_compile_output = None;
        }
    }
}
impl eframe::App for KeyboardApp {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.poll(&ctx);
        if !self.closing && ctx.input(|i| i.viewport().close_requested()) {
            if self.job.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else if self.dirty() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.pending = Some(Transition::Exit);
            }
        }
        self.shortcuts(&ctx);
        let enabled = self.job.is_none() && self.pending.is_none();
        egui::Panel::top("header").show(root, |ui| {
            ui.add_enabled_ui(enabled, |ui| self.toolbar(ui));
        });
        egui::Panel::bottom("status").show(root, |ui| {
            if self.job.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(&self.busy_message);
                });
            } else if let Some(error) = &self.error {
                ui.colored_label(egui::Color32::LIGHT_RED, error);
            } else {
                ui.label(&self.status);
            }
            if let Some(path) = &self.file_path {
                ui.small(path.display().to_string());
            }
        });
        egui::Panel::left("device")
            .default_size(225.0)
            .resizable(true)
            .show(root, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_enabled_ui(enabled, |ui| self.device_panel(ui));
                });
            });
        egui::Panel::right("editor")
            .default_size(275.0)
            .resizable(true)
            .show(root, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_enabled_ui(enabled, |ui| {
                        if let Some(editor) = &mut self.editor
                            && let Some(error) =
                                self.editor_panel.show(ui, editor, self.selected.as_deref())
                        {
                            self.error = Some(error);
                        }
                    });
                });
            });
        egui::CentralPanel::default().show(root, |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if let Some(editor) = &self.editor {
                        ui.heading(&editor.layer().name);
                        ui.separator();
                        ui.small(format!(
                            "Distribución del perfil: {}",
                            editor.profile().system_keyboard_layout.label()
                        ));
                    }
                    ui.add(egui::Slider::new(&mut self.zoom, 0.5..=3.0).text("Zoom"));
                    if ui.button("Centrar").clicked() {
                        self.zoom = 1.0;
                        self.pan = egui::Vec2::ZERO;
                    }
                });
                ui.label("Pulsa una tecla para asignarla · arrastra para desplazar");
                ui.small("TRNS: transparente · — Sin acción · borde ámbar: cambio sin guardar");
                if let Some(editor) = &self.editor {
                    let changed = editor.changed_keys();
                    let keys = editor
                        .layer()
                        .bindings
                        .iter()
                        .map(|(id, behavior)| {
                            (
                                id.clone(),
                                keyboard::KeyDisplay {
                                    label: behavior.label_for_layout(
                                        &editor.profile().layers,
                                        editor.profile().system_keyboard_layout,
                                    ),
                                    output_hint: editor
                                        .profile()
                                        .system_keyboard_layout
                                        .output_hint(behavior),
                                    changed: changed.contains(id),
                                },
                            )
                        })
                        .collect();
                    keyboard::draw(
                        ui,
                        &editor.profile().layout,
                        self.zoom,
                        &mut self.pan,
                        &mut self.selected,
                        &keys,
                    );
                }
            });
        });
        if enabled {
            self.gallery(&ctx);
            self.profile_library(&ctx);
        }
        self.confirm_pending(&ctx);
        self.qmk_compile_window(&ctx);
    }
}
