use super::physical_id;
use crate::domain::devices::*;
use hidapi::{DeviceInfo, HidApi};
use std::collections::HashMap;

pub trait DeviceDiscoveryService {
    fn discover(&self) -> Result<Vec<DiscoveredDevice>, DiscoveryError>;
}

#[derive(Debug, thiserror::Error)]
#[error("No se pudieron buscar teclados: {0}")]
pub struct DiscoveryError(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoScenario {
    Confirmed,
    UsbMatch,
    Incomplete,
    Unknown,
    Disconnected,
}

impl DemoScenario {
    pub const ALL: [Self; 5] = [
        Self::UsbMatch,
        Self::Confirmed,
        Self::Incomplete,
        Self::Unknown,
        Self::Disconnected,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Confirmed => "Corne · confirmación simulada",
            Self::UsbMatch => "Corne · coincidencia USB simulada",
            Self::Incomplete => "Corne · datos incompletos",
            Self::Unknown => "Teclado desconocido",
            Self::Disconnected => "Sin teclado",
        }
    }
}

pub struct SimulatedDiscovery(pub DemoScenario);

impl DeviceDiscoveryService for SimulatedDiscovery {
    fn discover(&self) -> Result<Vec<DiscoveredDevice>, DiscoveryError> {
        if self.0 == DemoScenario::Disconnected {
            return Ok(vec![]);
        }
        let mut device = DiscoveredDevice {
            id: "demo-corne".into(),
            vendor_id: 0x4653,
            product_id: 1,
            manufacturer: Some("foostan".into()),
            product: Some("Corne".into()),
            serial: Some("SIMULATED-001".into()),
            physical_id: None,
            interfaces: vec![HidInterface {
                number: 0,
                usage_page: 1,
                usage_id: 6,
                path: None,
            }],
            bootloader_mode: None,
            simulated: true,
            protocol_identity: None,
        };
        match self.0 {
            DemoScenario::Confirmed => {
                device.protocol_identity = Some(ProtocolIdentity {
                    model_id: "crkbd/rev1".into(),
                    device_id: device.id.clone(),
                    protocol: "Adaptador de pruebas (no es un protocolo USB)".into(),
                    simulated: true,
                })
            }
            DemoScenario::Incomplete => {
                device.manufacturer = None;
                device.product = None;
            }
            DemoScenario::Unknown => {
                device.vendor_id = 0xffff;
                device.product_id = 0xffff;
                device.product = Some("Teclado de ejemplo".into());
                device.manufacturer = None;
            }
            _ => {}
        }
        Ok(vec![device])
    }
}

/// Enumeration-only HID discovery. It never opens a device handle or sends reports.
pub struct HidDiscovery;

impl DeviceDiscoveryService for HidDiscovery {
    fn discover(&self) -> Result<Vec<DiscoveredDevice>, DiscoveryError> {
        let api = HidApi::new()
            .map_err(|error| DiscoveryError(format!("No se pudo iniciar HID: {error}")))?;
        let devices = api
            .device_list()
            .enumerate()
            .filter_map(|(index, info)| hid_interface_record(index, info))
            .collect();
        Ok(group_hid_devices(devices)
            .into_iter()
            .filter(|device| {
                device.interfaces.iter().any(|interface| {
                    is_keyboard_collection(interface.usage_page, interface.usage_id)
                })
            })
            .collect())
    }
}

fn is_keyboard_collection(usage_page: u16, usage_id: u16) -> bool {
    usage_page == 0x01 && usage_id == 0x06
}

pub fn is_via_raw_hid_interface(usage_page: u16, usage_id: u16) -> bool {
    usage_page == 0xFF60 && usage_id == 0x61
}

fn hid_interface_record(index: usize, info: &DeviceInfo) -> Option<DiscoveredDevice> {
    if !is_keyboard_collection(info.usage_page(), info.usage())
        && !is_via_raw_hid_interface(info.usage_page(), info.usage())
    {
        return None;
    }
    discovered_hid_interface(HidDeviceRecord {
        index,
        vendor_id: info.vendor_id(),
        product_id: info.product_id(),
        manufacturer: info.manufacturer_string().map(str::to_owned),
        product: info.product_string().map(str::to_owned),
        serial: info.serial_number().map(str::to_owned),
        physical_id: physical_id::for_hid_path(info.path(), info.vendor_id(), info.product_id()),
        path: info.path().to_str().ok().map(str::to_owned),
        interface_number: info.interface_number(),
        usage_page: info.usage_page(),
        usage_id: info.usage(),
    })
}

struct HidDeviceRecord {
    index: usize,
    vendor_id: u16,
    product_id: u16,
    manufacturer: Option<String>,
    product: Option<String>,
    serial: Option<String>,
    physical_id: Option<String>,
    path: Option<String>,
    interface_number: i32,
    usage_page: u16,
    usage_id: u16,
}

fn discovered_hid_interface(record: HidDeviceRecord) -> Option<DiscoveredDevice> {
    if !is_keyboard_collection(record.usage_page, record.usage_id)
        && !is_via_raw_hid_interface(record.usage_page, record.usage_id)
    {
        return None;
    }
    Some(DiscoveredDevice {
        id: format!(
            "hid-{}-{:04x}-{:04x}-{}",
            record.index, record.vendor_id, record.product_id, record.interface_number
        ),
        vendor_id: record.vendor_id,
        product_id: record.product_id,
        manufacturer: record.manufacturer,
        product: record.product,
        serial: record.serial,
        physical_id: record.physical_id,
        interfaces: vec![HidInterface {
            number: record.interface_number,
            usage_page: record.usage_page,
            usage_id: record.usage_id,
            path: record.path,
        }],
        bootloader_mode: None,
        simulated: false,
        protocol_identity: None,
    })
}

fn group_hid_devices(devices: Vec<DiscoveredDevice>) -> Vec<DiscoveredDevice> {
    let mut grouped: Vec<DiscoveredDevice> = Vec::new();
    let mut serial_groups: HashMap<(u16, u16, String), usize> = HashMap::new();
    let mut physical_groups: HashMap<(u16, u16, String), usize> = HashMap::new();
    for mut device in devices {
        let serial = device
            .serial
            .as_deref()
            .map(str::trim)
            .filter(|serial| !serial.is_empty())
            .map(str::to_owned);
        let serial_key = serial.map(|serial| (device.vendor_id, device.product_id, serial));
        let physical_key = device
            .physical_id
            .as_ref()
            .map(|id| (device.vendor_id, device.product_id, id.clone()));
        let physical_group = physical_key
            .as_ref()
            .and_then(|key| physical_groups.get(key))
            .copied();
        let serial_group = serial_key
            .as_ref()
            .and_then(|key| serial_groups.get(key))
            .copied()
            .filter(
                |&index| match (&grouped[index].physical_id, &device.physical_id) {
                    (Some(existing), Some(incoming)) => existing == incoming,
                    _ => true,
                },
            );
        let Some(group_index) = physical_group.or(serial_group) else {
            let group_index = grouped.len();
            grouped.push(device);
            if let Some(key) = serial_key {
                serial_groups.insert(key, group_index);
            }
            if let Some(key) = physical_key {
                physical_groups.insert(key, group_index);
            }
            continue;
        };
        let group = &mut grouped[group_index];
        if group.manufacturer.is_none() {
            group.manufacturer = device.manufacturer.take();
        }
        if group.product.is_none() {
            group.product = device.product.take();
        }
        if group.physical_id.is_none() {
            group.physical_id = device.physical_id.clone();
        }
        if let Some(key) = serial_key {
            serial_groups.insert(key, group_index);
        }
        if let Some(key) = physical_key {
            physical_groups.insert(key, group_index);
        }
        for interface in device.interfaces {
            let already_present = group.interfaces.iter().any(|existing| {
                existing.number == interface.number
                    && existing.usage_page == interface.usage_page
                    && existing.usage_id == interface.usage_id
            });
            if !already_present {
                group.interfaces.push(interface);
            }
        }
    }
    grouped
}

#[cfg(test)]
mod hid_tests {
    use super::*;

    #[test]
    fn only_standard_hid_keyboard_collections_are_listed() {
        assert!(is_keyboard_collection(0x01, 0x06));
        assert!(!is_keyboard_collection(0x01, 0x02));
        assert!(!is_keyboard_collection(0xff31, 0x0074));
        assert!(is_via_raw_hid_interface(0xff60, 0x61));
        assert!(!is_via_raw_hid_interface(0xff31, 0x61));
    }

    #[test]
    fn real_hid_records_never_claim_protocol_confirmation() {
        let device = discovered_hid_interface(HidDeviceRecord {
            index: 2,
            vendor_id: 0x4653,
            product_id: 1,
            manufacturer: Some("foostan".into()),
            product: Some("Corne".into()),
            serial: Some("test-serial".into()),
            physical_id: None,
            path: None,
            interface_number: 1,
            usage_page: 0x01,
            usage_id: 0x06,
        })
        .unwrap();
        assert!(!device.simulated);
        assert!(device.protocol_identity.is_none());
        assert_eq!(device.vendor_id, 0x4653);
        assert_eq!(device.interfaces[0].number, 1);
        assert_eq!(device.interfaces[0].usage_id, 0x06);
    }

    #[test]
    fn vendor_hid_interfaces_are_not_mislabeled_as_keyboards() {
        let device = discovered_hid_interface(HidDeviceRecord {
            index: 0,
            vendor_id: 0x4653,
            product_id: 1,
            manufacturer: None,
            product: None,
            serial: None,
            physical_id: None,
            path: None,
            interface_number: 0,
            usage_page: 0xff31,
            usage_id: 0x0074,
        });
        assert!(device.is_none());
    }

    #[test]
    fn interfaces_with_matching_serial_and_usb_ids_are_grouped() {
        let group = group_hid_devices(vec![
            keyboard_record(0, Some("shared"), 0),
            keyboard_record(1, Some("shared"), 1),
        ]);
        assert_eq!(group.len(), 1);
        assert_eq!(group[0].interfaces.len(), 2);
        assert_eq!(group[0].serial.as_deref(), Some("shared"));
    }

    #[test]
    fn interfaces_without_serial_are_kept_separate() {
        let group = group_hid_devices(vec![
            keyboard_record(0, None, 0),
            keyboard_record(1, None, 1),
        ]);
        assert_eq!(group.len(), 2);
    }

    #[test]
    fn interfaces_without_serial_but_with_matching_physical_id_are_grouped() {
        let group = group_hid_devices(vec![
            keyboard_record_with_physical_id(0, None, Some("usb:port-1"), 0),
            keyboard_record_with_physical_id(1, None, Some("usb:port-1"), 1),
        ]);
        assert_eq!(group.len(), 1);
        assert_eq!(group[0].interfaces.len(), 2);
    }

    #[test]
    fn serialless_keyboards_at_different_physical_ids_remain_separate() {
        let group = group_hid_devices(vec![
            keyboard_record_with_physical_id(0, None, Some("usb:port-1"), 0),
            keyboard_record_with_physical_id(1, None, Some("usb:port-2"), 1),
        ]);
        assert_eq!(group.len(), 2);
    }

    #[test]
    fn matching_physical_id_does_not_merge_different_usb_products() {
        let mut second = keyboard_record_with_physical_id(1, None, Some("usb:port-1"), 1);
        second.product_id = 2;
        let group = group_hid_devices(vec![
            keyboard_record_with_physical_id(0, None, Some("usb:port-1"), 0),
            second,
        ]);
        assert_eq!(group.len(), 2);
    }

    #[test]
    fn duplicate_serials_do_not_merge_when_physical_ids_conflict() {
        let group = group_hid_devices(vec![
            keyboard_record_with_physical_id(0, Some("duplicate"), Some("usb:port-1"), 0),
            keyboard_record_with_physical_id(1, Some("duplicate"), Some("usb:port-2"), 1),
        ]);
        assert_eq!(group.len(), 2);
    }

    #[test]
    fn via_raw_interface_is_joined_to_its_keyboard_without_becoming_a_keyboard() {
        let mut raw = keyboard_record_with_physical_id(1, None, Some("usb:port-1"), 2);
        raw.interfaces[0].usage_page = 0xff60;
        raw.interfaces[0].usage_id = 0x61;
        raw.interfaces[0].path = Some("hidraw-path".into());
        let group = group_hid_devices(vec![
            keyboard_record_with_physical_id(0, None, Some("usb:port-1"), 0),
            raw,
        ]);
        assert_eq!(group.len(), 1);
        assert_eq!(group[0].interfaces.len(), 2);
        assert!(group[0].interfaces.iter().any(|interface| {
            is_via_raw_hid_interface(interface.usage_page, interface.usage_id)
                && interface.path.as_deref() == Some("hidraw-path")
        }));
        assert!(
            group[0].interfaces.iter().any(|interface| {
                is_keyboard_collection(interface.usage_page, interface.usage_id)
            })
        );
    }

    fn keyboard_record(
        index: usize,
        serial: Option<&str>,
        interface_number: i32,
    ) -> DiscoveredDevice {
        keyboard_record_with_physical_id(index, serial, None, interface_number)
    }

    fn keyboard_record_with_physical_id(
        index: usize,
        serial: Option<&str>,
        physical_id: Option<&str>,
        interface_number: i32,
    ) -> DiscoveredDevice {
        discovered_hid_interface(HidDeviceRecord {
            index,
            vendor_id: 0x4653,
            product_id: 1,
            manufacturer: Some("foostan".into()),
            product: Some("Corne".into()),
            serial: serial.map(str::to_owned),
            physical_id: physical_id.map(str::to_owned),
            path: None,
            interface_number,
            usage_page: 0x01,
            usage_id: 0x06,
        })
        .unwrap()
    }
}
