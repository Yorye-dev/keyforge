use std::ffi::CStr;

/// Returns a physical-device key from the operating system without opening a HID handle.
pub fn for_hid_path(path: &CStr, _vendor_id: u16, _product_id: u16) -> Option<String> {
    #[cfg(windows)]
    {
        windows::container_id(path)
    }
    #[cfg(target_os = "linux")]
    {
        linux::usb_device_id(path, _vendor_id, _product_id)
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::path::Path;

    pub fn usb_device_id(path: &CStr, vendor_id: u16, product_id: u16) -> Option<String> {
        super::usb_device_id_from_hidraw_path(
            path,
            Path::new("/sys/class/hidraw"),
            vendor_id,
            product_id,
        )
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::mem::size_of;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Devices::{
        DeviceAndDriverInstallation::{
            DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
            SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
            SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW, SetupDiGetDevicePropertyW,
            SetupDiOpenDeviceInterfaceW,
        },
        HumanInterfaceDevice::GUID_DEVINTERFACE_HID,
        Properties::{DEVPKEY_Device_ContainerId, DEVPROP_TYPE_GUID},
    };
    use windows_sys::core::GUID;

    struct DeviceInfoSet(isize);

    impl Drop for DeviceInfoSet {
        fn drop(&mut self) {
            unsafe {
                SetupDiDestroyDeviceInfoList(self.0);
            }
        }
    }

    pub fn container_id(path: &CStr) -> Option<String> {
        let path: Vec<u16> = path
            .to_str()
            .ok()?
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SetupAPI reads the PnP container property for the HID interface. It does not open
        // the keyboard or send reports.
        let device_info_set = unsafe {
            SetupDiGetClassDevsW(
                &GUID_DEVINTERFACE_HID,
                null(),
                null_mut(),
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            )
        };
        if device_info_set == -1 {
            return None;
        }
        let device_info_set = DeviceInfoSet(device_info_set);

        (|| unsafe {
            let mut interface_data = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiOpenDeviceInterfaceW(device_info_set.0, path.as_ptr(), 0, &mut interface_data)
                == 0
            {
                return None;
            }

            let mut required_size = 0;
            SetupDiGetDeviceInterfaceDetailW(
                device_info_set.0,
                &interface_data,
                null_mut(),
                0,
                &mut required_size,
                null_mut(),
            );
            if required_size < size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 {
                return None;
            }

            let word_count = (required_size as usize).div_ceil(size_of::<usize>());
            let mut detail_buffer = vec![0usize; word_count];
            let detail = detail_buffer
                .as_mut_ptr()
                .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;

            let mut device_data = SP_DEVINFO_DATA {
                cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiGetDeviceInterfaceDetailW(
                device_info_set.0,
                &interface_data,
                detail,
                required_size,
                null_mut(),
                &mut device_data,
            ) == 0
            {
                return None;
            }

            let mut container_id = GUID::default();
            let mut property_type = 0;
            if SetupDiGetDevicePropertyW(
                device_info_set.0,
                &device_data,
                &DEVPKEY_Device_ContainerId,
                &mut property_type,
                (&mut container_id as *mut GUID).cast(),
                size_of::<GUID>() as u32,
                null_mut(),
                0,
            ) == 0
                || property_type != DEVPROP_TYPE_GUID
            {
                return None;
            }
            Some(format!(
                "windows-container:{:08x}{:04x}{:04x}{}",
                container_id.data1,
                container_id.data2,
                container_id.data3,
                container_id
                    .data4
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>()
            ))
        })()
    }
}

#[cfg(any(target_os = "linux", test))]
fn usb_device_id_from_hidraw_path(
    path: &CStr,
    sysfs_root: &std::path::Path,
    vendor_id: u16,
    product_id: u16,
) -> Option<String> {
    let node_name = std::path::Path::new(path.to_str().ok()?)
        .file_name()?
        .to_str()?;
    if !node_name.starts_with("hidraw") || node_name.len() <= "hidraw".len() {
        return None;
    }
    let sysfs_device = sysfs_root.join(node_name).join("device");
    let device_path = std::fs::canonicalize(sysfs_device).ok()?;
    usb_device_id_from_sysfs_path(&device_path, vendor_id, product_id)
}

#[cfg(any(target_os = "linux", test))]
fn usb_device_id_from_sysfs_path(
    device_path: &std::path::Path,
    vendor_id: u16,
    product_id: u16,
) -> Option<String> {
    for ancestor in device_path.ancestors() {
        let (Ok(vendor), Ok(product)) = (
            std::fs::read_to_string(ancestor.join("idVendor")),
            std::fs::read_to_string(ancestor.join("idProduct")),
        ) else {
            continue;
        };
        return match (
            u16::from_str_radix(vendor.trim(), 16).ok(),
            u16::from_str_radix(product.trim(), 16).ok(),
        ) {
            (Some(found_vendor), Some(found_product))
                if found_vendor == vendor_id && found_product == product_id =>
            {
                Some(format!("linux-usb:{}", ancestor.display()))
            }
            _ => None,
        };
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn sysfs_identity_resolves_usb_parent_for_multiple_hid_interfaces() {
        let directory = tempfile::tempdir().unwrap();
        let usb = directory.path().join("devices/usb1/1-2");
        fs::create_dir_all(&usb).unwrap();
        fs::write(usb.join("idVendor"), "4653\n").unwrap();
        fs::write(usb.join("idProduct"), "0001\n").unwrap();
        let first = usb.join("interface-0/hidraw-0");
        let second = usb.join("interface-1/hidraw-1");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();

        assert_eq!(
            usb_device_id_from_sysfs_path(&first, 0x4653, 0x0001),
            usb_device_id_from_sysfs_path(&second, 0x4653, 0x0001)
        );
    }

    #[test]
    fn hidraw_path_resolves_through_sysfs_device_link() {
        let directory = tempfile::tempdir().unwrap();
        let usb = directory.path().join("devices/usb1/1-2");
        let interface = usb.join("interface-0/hidraw-node");
        fs::create_dir_all(&interface).unwrap();
        fs::write(usb.join("idVendor"), "4653\n").unwrap();
        fs::write(usb.join("idProduct"), "0001\n").unwrap();
        let sysfs_root = directory.path().join("sys/class/hidraw");
        let hidraw_device = sysfs_root.join("hidraw7/device");
        fs::create_dir_all(hidraw_device.parent().unwrap()).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&interface, &hidraw_device).unwrap();
        #[cfg(windows)]
        fs::create_dir_all(&hidraw_device).unwrap();
        #[cfg(windows)]
        fs::write(hidraw_device.join("idVendor"), "4653\n").unwrap();
        #[cfg(windows)]
        fs::write(hidraw_device.join("idProduct"), "0001\n").unwrap();

        let hidraw_path = std::ffi::CString::new("/dev/hidraw7").unwrap();
        assert!(
            usb_device_id_from_hidraw_path(&hidraw_path, &sysfs_root, 0x4653, 0x0001).is_some()
        );
    }

    #[test]
    fn sysfs_identity_rejects_a_mismatched_vendor_or_product() {
        let directory = tempfile::tempdir().unwrap();
        let usb = directory.path().join("devices/usb1/1-2");
        fs::create_dir_all(&usb).unwrap();
        fs::write(usb.join("idVendor"), "4653\n").unwrap();
        fs::write(usb.join("idProduct"), "0001\n").unwrap();

        assert!(usb_device_id_from_sysfs_path(&usb, 0x1234, 0x0001).is_none());
    }

    #[test]
    fn sysfs_identity_does_not_fall_through_to_a_parent_usb_device() {
        let directory = tempfile::tempdir().unwrap();
        let parent_usb = directory.path().join("devices/usb1/1-1");
        let child_usb = parent_usb.join("1-1.2");
        fs::create_dir_all(&child_usb).unwrap();
        fs::write(parent_usb.join("idVendor"), "4653\n").unwrap();
        fs::write(parent_usb.join("idProduct"), "0001\n").unwrap();
        fs::write(child_usb.join("idVendor"), "1234\n").unwrap();
        fs::write(child_usb.join("idProduct"), "5678\n").unwrap();

        assert!(usb_device_id_from_sysfs_path(&child_usb, 0x4653, 0x0001).is_none());
    }
}
