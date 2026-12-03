use keyforge::{
    domain::keymap::{Profile, SystemKeyboardLayout},
    infrastructure::{
        layouts,
        profile_library::{LibraryError, ProfileLibrary},
    },
};

fn profile(name: &str) -> Profile {
    let mut profile = Profile::blank(layouts::demo().unwrap()).unwrap();
    profile.name = name.into();
    profile.system_keyboard_layout = SystemKeyboardLayout::SpanishSpain;
    profile
}

#[test]
fn library_create_duplicate_rename_archive_and_restore() {
    let directory = tempfile::tempdir().unwrap();
    let library = ProfileLibrary::new(directory.path());

    let created = library.create(&profile("Trabajo")).unwrap();
    assert_eq!(library.list(false).unwrap(), vec![created.clone()]);
    let (loaded, loaded_item) = library.load(&created.id).unwrap();
    assert_eq!(loaded.name, "Trabajo");
    assert_eq!(
        loaded.system_keyboard_layout,
        SystemKeyboardLayout::SpanishSpain
    );
    assert_eq!(loaded_item.revision, created.revision);

    let duplicate = library.duplicate(&created.id).unwrap();
    assert_eq!(duplicate.name, "Trabajo (copia)");
    assert_ne!(duplicate.id, created.id);

    let renamed = library
        .rename(&created.id, &created.revision, "Oficina")
        .unwrap();
    assert_eq!(renamed.name, "Oficina");
    let archived = library.archive(&renamed.id, &renamed.revision).unwrap();
    assert!(
        library
            .list(false)
            .unwrap()
            .iter()
            .all(|item| item.id != archived.id)
    );
    assert_eq!(library.list(true).unwrap(), vec![archived.clone()]);

    let restored = library.restore(&archived.id).unwrap();
    assert_eq!(restored.id, archived.id);
    assert_eq!(library.list(false).unwrap().len(), 2);
    assert!(library.list(true).unwrap().is_empty());
}

#[test]
fn library_rejects_stale_updates_and_path_traversal() {
    let directory = tempfile::tempdir().unwrap();
    let library = ProfileLibrary::new(directory.path());
    let original = library.create(&profile("Original")).unwrap();

    let mut current = profile("Actualizado");
    let updated = library
        .update(&original.id, &original.revision, &current)
        .unwrap();
    assert_ne!(updated.revision, original.revision);

    current.name = "Escritura antigua".into();
    assert!(matches!(
        library.update(&original.id, &original.revision, &current),
        Err(LibraryError::Conflict)
    ));
    assert_eq!(library.load(&original.id).unwrap().0.name, "Actualizado");
    assert!(matches!(
        library.load("../../outside"),
        Err(LibraryError::InvalidId)
    ));
}

#[test]
fn malformed_library_entries_are_reported_instead_of_hidden() {
    let directory = tempfile::tempdir().unwrap();
    let library = ProfileLibrary::new(directory.path());
    library.create(&profile("Válido")).unwrap();
    let malformed = directory.path().join("profiles").join("deadbeef.json");
    std::fs::write(malformed, "{no-json").unwrap();

    assert!(library.list(false).is_err());
}
