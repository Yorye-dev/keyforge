use super::physical_id;
use hidapi::{HidApi, HidDevice};
use std::ffi::CString;

pub const RAW_HID_USAGE_PAGE: u16 = 0xFF60;
pub const RAW_HID_USAGE: u16 = 0x61;
const GET_PROTOCOL_VERSION: u8 = 0x01;
const DYNAMIC_KEYMAP_GET_LAYER_COUNT: u8 = 0x11;
const PROTOCOL_BETA: u16 = 8;
const REPORT_LEN_WITH_ID: usize = 33;
const PROBE_TIMEOUT_MS: i32 = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViaProbeInfo {
    pub protocol_version: u16,
    pub layer_count: Option<u8>,
    pub layer_count_error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ViaProbeTarget {
    pub device_label: String,
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub serial: Option<String>,
    pub physical_id: Option<String>,
}

pub trait ViaTransport {
    fn exchange(
        &mut self,
        request: &[u8; REPORT_LEN_WITH_ID],
        timeout_ms: i32,
    ) -> Result<Vec<u8>, String>;
}

pub fn probe_hid_target(target: &ViaProbeTarget) -> Result<ViaProbeInfo, String> {
    let path = CString::new(target.path.as_bytes())
        .map_err(|_| "La ruta HID del teclado no es válida.".to_owned())?;
    let api = HidApi::new().map_err(|error| format!("No se pudo iniciar HID: {error}"))?;
    let device = api.open_path(&path).map_err(|_| {
        "No se pudo abrir la interfaz seleccionada. Vuelve a buscar el teclado.".to_owned()
    })?;
    let info = device
        .get_device_info()
        .map_err(|_| "No se pudo verificar la interfaz abierta.".to_owned())?;
    if info.usage_page() != RAW_HID_USAGE_PAGE || info.usage() != RAW_HID_USAGE {
        return Err("La interfaz seleccionada ya no anuncia el canal Raw HID de VIA.".into());
    }
    if info.vendor_id() != target.vendor_id || info.product_id() != target.product_id {
        return Err(
            "La interfaz cambió desde la última búsqueda. Vuelve a buscar el teclado.".into(),
        );
    }
    if let Some(serial) = target
        .serial
        .as_deref()
        .map(str::trim)
        .filter(|serial| !serial.is_empty())
        && info.serial_number() != Some(serial)
    {
        return Err("El teclado cambió desde la última búsqueda. Vuelve a buscarlo.".into());
    }
    if let Some(expected_physical_id) = &target.physical_id
        && physical_id::for_hid_path(info.path(), info.vendor_id(), info.product_id()).as_ref()
            != Some(expected_physical_id)
    {
        return Err("No se pudo verificar que siga conectada la misma interfaz.".into());
    }

    let mut transport = HidViaTransport(&device);
    probe_capabilities(&mut transport)
}

pub fn probe_protocol_version(transport: &mut impl ViaTransport) -> Result<u16, String> {
    let mut request = [0; REPORT_LEN_WITH_ID];
    // HID report ID 0, followed by VIA's read-only GET_PROTOCOL_VERSION command.
    request[1] = GET_PROTOCOL_VERSION;
    let response = transport.exchange(&request, PROBE_TIMEOUT_MS)?;
    parse_protocol_version_response(&response)
}

fn probe_capabilities(transport: &mut impl ViaTransport) -> Result<ViaProbeInfo, String> {
    let protocol_version = probe_protocol_version(transport)?;
    if protocol_version < PROTOCOL_BETA {
        return Ok(ViaProbeInfo {
            protocol_version,
            layer_count: None,
            layer_count_error: None,
        });
    }

    match probe_layer_count(transport) {
        Ok(layer_count) => Ok(ViaProbeInfo {
            protocol_version,
            layer_count: Some(layer_count),
            layer_count_error: None,
        }),
        Err(error) => Ok(ViaProbeInfo {
            protocol_version,
            layer_count: None,
            layer_count_error: Some(error),
        }),
    }
}

fn probe_layer_count(transport: &mut impl ViaTransport) -> Result<u8, String> {
    let mut request = [0; REPORT_LEN_WITH_ID];
    request[1] = DYNAMIC_KEYMAP_GET_LAYER_COUNT;
    let response = transport.exchange(&request, PROBE_TIMEOUT_MS)?;
    if response.len() < 2 || response[0] != DYNAMIC_KEYMAP_GET_LAYER_COUNT {
        return Err("La interfaz VIA no devolvió un número de capas válido.".into());
    }
    if response[1] == 0 {
        return Err("La interfaz VIA indicó cero capas dinámicas.".into());
    }
    Ok(response[1])
}

fn parse_protocol_version_response(response: &[u8]) -> Result<u16, String> {
    if response.len() < 3 || response[0] != GET_PROTOCOL_VERSION {
        return Err("La interfaz no devolvió una respuesta VIA válida.".into());
    }
    let version = u16::from_be_bytes([response[1], response[2]]);
    if version == 0 {
        return Err("La interfaz VIA devolvió una versión no compatible.".into());
    }
    Ok(version)
}

struct HidViaTransport<'a>(&'a HidDevice);

impl ViaTransport for HidViaTransport<'_> {
    fn exchange(
        &mut self,
        request: &[u8; REPORT_LEN_WITH_ID],
        timeout_ms: i32,
    ) -> Result<Vec<u8>, String> {
        let written = self
            .0
            .write(request)
            .map_err(|_| "No se pudo enviar la consulta VIA.".to_owned())?;
        if written != request.len() {
            return Err("La consulta VIA quedó incompleta.".into());
        }
        let mut response = [0; REPORT_LEN_WITH_ID];
        let read = self
            .0
            .read_timeout(&mut response, timeout_ms)
            .map_err(|_| "No se recibió respuesta a la consulta VIA.".to_owned())?;
        Ok(response[..read].to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockTransport {
        response: Vec<u8>,
        request_seen: bool,
    }

    impl ViaTransport for MockTransport {
        fn exchange(
            &mut self,
            request: &[u8; REPORT_LEN_WITH_ID],
            timeout_ms: i32,
        ) -> Result<Vec<u8>, String> {
            self.request_seen = true;
            assert_eq!(request[0], 0);
            assert_eq!(request[1], GET_PROTOCOL_VERSION);
            assert!(request[2..].iter().all(|byte| *byte == 0));
            assert_eq!(timeout_ms, PROBE_TIMEOUT_MS);
            Ok(self.response.clone())
        }
    }

    #[test]
    fn sends_only_the_documented_read_only_version_command() {
        let mut transport = MockTransport {
            response: vec![GET_PROTOCOL_VERSION, 0, 13],
            request_seen: false,
        };

        assert_eq!(probe_protocol_version(&mut transport).unwrap(), 13);
        assert!(transport.request_seen);
    }

    #[test]
    fn rejects_empty_short_and_unrelated_responses() {
        for response in [vec![], vec![GET_PROTOCOL_VERSION, 0], vec![0x05, 0, 13]] {
            let mut transport = MockTransport {
                response,
                request_seen: false,
            };
            assert!(probe_protocol_version(&mut transport).is_err());
        }
    }

    #[test]
    fn rejects_zero_protocol_version() {
        let mut transport = MockTransport {
            response: vec![GET_PROTOCOL_VERSION, 0, 0],
            request_seen: false,
        };
        assert!(probe_protocol_version(&mut transport).is_err());
    }
}
