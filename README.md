# Keyforge

Configurador nativo de teclados en Rust + egui/eframe para Windows y Linux. Incluye exploración de layouts, catálogo QMK offline, identificación simulada, **editor local de teclas y capas**, **perfiles JSON**, intercambio de keymaps JSON con QMK Configurator y compilación local condicionada a tener QMK CLI preparado. Al iniciar, comprueba QMK y ofrece una guía según el sistema operativo; no instala herramientas por su cuenta. Funciona sin teclado ni servicios cloud; la primera compilación descarga dependencias.

## Ejecutar

Instala Rust estable. En Windows 10/11 se recomienda MSVC con Visual Studio Build Tools (C++ y Windows SDK); GNU necesita MinGW-w64.

```sh
cargo run --locked
```

En este equipo, Rust y MinGW están aislados en `.tools/` (ignorado por Git). Desde PowerShell en `C:\Users\yorye\Proyectos\keyforge`:

```powershell
.\dev.ps1
```

El script acepta también `check`, `test`, `build`, `clippy` y `fmt`. El ejecutable de desarrollo está en `target/debug/keyforge.exe`.

Arch Linux: `sudo pacman -S --needed base-devel rustup libxkbcommon libx11 libxcursor libxi libxrandr wayland mesa systemd-libs`, después `rustup default stable`. Debian/Ubuntu: `build-essential pkg-config libudev-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev libxkbcommon-dev libwayland-dev libegl1-mesa-dev`. Los diálogos usan XDG Desktop Portal (con el backend de tu escritorio y D-Bus); rfd utiliza Zenity como alternativa. La aplicación no instala estos componentes automáticamente. El renderizado utiliza OpenGL/glow.

## Editar un perfil

1. Arranca con un Corne vacío o pulsa **Cambiar teclado** y elige Corne 42, Corne 36 o Planck 48.
2. Pulsa una tecla y elige el tipo de comportamiento en el panel derecho.
3. Configura sus parámetros y pulsa **Asignar a esta tecla**.
4. Crea, duplica o renombra capas. Las nuevas empiezan transparentes; las duplicadas conservan las asignaciones.
5. Usa **Copiar / Pegar**, **Deshacer / Rehacer** y **Guardar perfil…**.

Los perfiles nuevos empiezan sin asignaciones: no se ha leído el mapa del teclado físico. Los borradores del panel solo se incorporan al perfil al pulsar **Asignar**. `TRNS` significa transparente y `—` significa sin acción. Un borde ámbar indica cambios respecto al último guardado. El número máximo es de 32 capas **locales**; no implica que el firmware admita ese número.

Comportamientos: letras A–Z, números, F1–F24, teclas habituales, modificadores izquierdo/derecho, combinaciones con modificadores, multimedia, capas momentáneas/alternables, mod-tap y layer-tap. GUI equivale a Windows/Super. En el panel derecho selecciona la distribución sobre la que vas a trabajar en el perfil: inglés (EE. UU. o Reino Unido), español (España o Latinoamérica), alemán QWERTZ o francés AZERTY. Para Español (España), la vista previa incluye `ñ`, puntuación, teclas ISO, Mayús y AltGr; puedes buscar en el selector por el símbolo de salida, como `@`, `Ñ` o `€`. Las teclas muertas se marcan, y al buscar una vocal acentuada el editor indica la secuencia de acento más vocal. El selector no cambia Windows/Linux ni los keycodes HID guardados. Las funciones duales se representan localmente; sus tiempos y compatibilidad real dependen de un futuro adaptador de firmware.

No se puede eliminar la última capa ni una capa referenciada desde otra. Cambiar una asignación después de deshacer abre una nueva rama del historial y descarta rehacer. El historial conserva hasta 100 operaciones durante la sesión.

Atajos sin un campo de texto activo: **Ctrl+Z**, **Ctrl+Y / Ctrl+Shift+Z**, **Ctrl+S**. Copiar y pegar asignaciones utiliza un portapapeles interno con botones; no modifica el portapapeles del sistema.

## Guardar y abrir

**Biblioteca local** permite guardar, abrir, duplicar y renombrar perfiles, y archivarlos para restaurarlos después. La biblioteca está en `%APPDATA%\Keyforge` en Windows y en `$XDG_DATA_HOME/keyforge` o `~/.local/share/keyforge` en Linux. Si otra ventana modificó un perfil desde que lo abriste, Keyforge detecta el conflicto y evita sobrescribirlo. **Exportar JSON…** crea un archivo portable; **Abrir perfil** lo valida antes de reemplazar el trabajo actual. Cada perfil incluye nombre, layout completo, capas, comportamientos y la distribución de entrada elegida para las vistas previas.

Los cambios sin guardar provocan un aviso al cerrar, abrir otro perfil o cambiar de layout. Puedes guardar, descartar o cancelar. Si cancelas el diálogo o falla la operación, el trabajo sigue en memoria. No hay autoguardado ni recuperación después de un cierre forzado. Guardar un perfil no lo aplica al teclado.

La escritura utiliza un archivo temporal en el mismo directorio y reemplazo atómico; se valida antes de tocar el archivo destino. Los diálogos y el acceso al disco se ejecutan en un worker. La edición queda temporalmente deshabilitada para evitar que cambie el perfil mientras se guarda.

**Importar QMK…** y **Exportar QMK…** intercambian keymaps JSON con QMK Configurator; no son los perfiles JSON de Keyforge ni archivos `keymap.c`. El perfil debe usar un layout del catálogo QMK, y al importar el `keyboard` y `layout` del archivo deben coincidir con el perfil abierto. Se convierten teclas HID, aliases QMK habituales (incluidos los `ES_*` del mapa español), modificadores, combinaciones, capas momentáneas/alternables, mod-tap, layer-tap y multimedia. Una expresión QMK desconocida se rechaza con la capa y tecla afectadas para no perder asignaciones. La importación conserva la geometría y la distribución de entrada del perfil; QMK JSON no guarda los nombres locales de capa, así que se generan nombres `Base`, `Capa 1`, etc.

**Preparar QMK…** comprueba `qmk --version` y ejecuta `qmk doctor -n` para informar del estado sin aplicar reparaciones. En Windows busca QMK MSYS en `C:\QMK_MSYS` además del `PATH`; en Linux revisa el `PATH`. Si no encuentra la CLI, presenta enlaces a la instalación oficial de QMK MSYS o a la guía de Linux. La instalación y cualquier cambio en el sistema quedan bajo control del usuario.

**Compilar QMK…** serializa el perfil actual como un JSON temporal y ejecuta `qmk compile <archivo.json>` usando la instalación local de QMK CLI. En Windows puede invocar QMK MSYS mediante su shell si está en la ubicación habitual. Requiere CLI y herramientas de compilación configuradas; Keyforge no las instala ni solicita privilegios. La salida de QMK se muestra en una ventana (hasta 80.000 caracteres; se avisa si se trunca) y la carpeta temporal del JSON se elimina al terminar. La compilación no conecta ni flashea el teclado; revisa la salida de QMK para localizar el firmware generado. QMK permite compilar exports del Configurator desde un directorio cualquiera ([comando oficial](https://docs.qmk.fm/cli_commands)).

## Catálogo y detección

Catálogo local de Corne rev1 y Planck rev6 normalizado desde una revisión fija oficial de QMK, con fuentes en `catalog/qmk.json`. No es un catálogo completo ni un importador general de QMK.

**Teclados conectados** enumera al iniciar las interfaces HID que se anuncian como teclado, actualiza la lista automáticamente cada tres segundos y permite volver a buscarlas en cualquier momento. La enumeración consulta descriptores y no abre dispositivos ni envía informes. Cuando el mismo dispositivo anuncia también la interfaz Raw HID estándar de VIA, aparece **Comprobar VIA y capas (solo consulta)**: al pulsarlo, Keyforge abre esa interfaz concreta y consulta la versión del protocolo y, desde la versión 8, el número de capas dinámicas. Una respuesta confirma que la interfaz respondió a VIA y puede informar esa capacidad, pero no identifica el modelo ni descarga o modifica el keymap. Cruza VID/PID y nombres con el catálogo, pero una coincidencia USB no confirma el firmware; las interfaces desconocidas se muestran como tales y la edición local sigue disponible. Las interfaces con el mismo VID, PID y número de serie se agrupan. Si falta el serial, Windows usa el identificador de contenedor PnP y Linux la ruta USB de sysfs para agrupar interfaces de la misma unidad; si el sistema no ofrece esa identidad, las interfaces permanecen separadas. Así se evita confundir dos teclados idénticos. El filtrado no detecta modos bootloader ni dispositivos que expongan únicamente una colección propietaria distinta de teclado estándar y Raw HID VIA.

Si una entrada tiene variantes del catálogo, sus botones **Configurar con…** crean un perfil vacío con esa geometría. Para un teclado desconocido puedes abrir **Explorar layouts…** y elegir una forma del catálogo. La selección sirve para configurar el keymap; no verifica que sea el modelo físico. Al crear un perfil nuevo se conserva la distribución de entrada elegida en el perfil anterior, incluida Español (España) y AltGr.

En **Demostración de detección** se pueden probar coincidencia USB, confirmación simulada, datos incompletos, teclado desconocido y desconexión. La selección visual de un modelo no confirma el dispositivo ni autoriza una actualización.

Las capacidades distinguen comprobado, según metadatos, no disponible y desconocido. La edición de teclas/capas y la compilación local asistida por QMK CLI están disponibles; la generación depende de que el usuario haya preparado la instalación local. Flasheo y acceso físico siguen deshabilitados. OLED/iluminación en el catálogo son información de firmware, no detección de hardware. El ejemplo IPS de **Información avanzada** tiene resolución desconocida y pantallas ilustrativas.

## Arquitectura

```text
src/app.rs                     coordinación, navegación y cambios sin guardar
src/domain/layout.rs           geometría y validación del layout
src/domain/keymap.rs           comportamientos, capas y perfil versionado
src/domain/devices.rs          metadatos, evidencias y capacidades
src/services/editor.rs         operaciones transaccionales, historial y portapapeles
src/services/file_jobs.rs      diálogos y acceso a archivos en worker
src/services/                  identificación, descubrimiento HID/simulado y capacidades
src/infrastructure/profiles.rs importación validada y escritura atómica
src/infrastructure/qmk.rs     intercambio JSON con QMK Configurator
src/infrastructure/profile_library.rs biblioteca local, archivo y control de revisiones
src/infrastructure/layouts.rs  carga JSON con límite de tamaño
src/infrastructure/catalog.rs  catálogo QMK offline
src/ui/editor.rs               formulario de comportamientos y capas
src/ui/keyboard.rs             dibujo genérico con asignaciones y cambios
tests/                         layouts, identificación, editor y persistencia
```

El dominio no depende de egui ni USB. El renderizador recibe etiquetas y cambios, sin conocer protocolos. La identificación no condiciona las operaciones locales. Consulta `docs/architecture.md` para decisiones y contratos futuros.

## Formatos

Layout v1: `matrix` es [filas, columnas] con índices desde cero. `geometry` usa unidades de tecla, x/y de esquina superior izquierda y rotación horaria sobre el centro. Cada variante física es un layout independiente. Máximo 1024 teclas, 16 pantallas y 2 MiB por archivo de layout.

Perfil v1: `schema_version`, `name`, `layout`, `system_keyboard_layout` y `layers`. La distribución de entrada del sistema es opcional al leer perfiles v1 antiguos y, si falta, se toma inglés (EE. UU.). Cada capa tiene un ID estable, nombre y un mapa de asignaciones indexado por IDs lógicos de tecla. Debe incluir exactamente las teclas del layout y todos los destinos de capa deben existir. Máximo 8 MiB, 32 capas y 48 caracteres en nombres. Se rechazan versiones desconocidas, campos desconocidos y datos semánticamente inválidos. El historial, selección activa y portapapeles no se serializan.

## Verificación

```sh
cargo fmt --check
cargo check --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Las pruebas cubren geometría, layouts, catálogo, identificación y desconexión, clasificación y mapeo HID con registros simulados, referencias de capas, rollback, historial, portapapeles, perfiles guardados, vista previa por distribución del sistema, intercambio QMK y rechazo de expresiones no compatibles, biblioteca, archivado reversible y conflictos entre revisiones. Revisión manual anterior de asignación, duplicado, aviso al cerrar y guardado desde el diálogo nativo en Windows.

## Siguientes fases

Lectura/escritura del keymap VIA con vista previa, copia de seguridad y verificación, además de adaptadores para Vial y ZMK. Después, flasheo QMK guiado con selección explícita de dispositivo y mecanismo de recuperación, y composición/exportación IPS. Las consultas VIA actuales son de solo lectura: muestran versión y número de capas, pero no leen ni escriben el mapa, no flashean firmware ni transmiten imágenes.
