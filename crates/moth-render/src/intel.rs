// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows driver workaround for #53, shared by desktop and headless rendering.
use wgpu::{AdapterInfo, Backend, DeviceType};

pub(super) fn avoid_vulkan(info: &AdapterInfo) -> bool {
    // Gen 9–11 PCI families, including Broxton's outlier. See storytold/filmcraft#2139.
    info.backend == Backend::Vulkan
        && info.vendor == 0x8086
        && info.device_type == DeviceType::IntegratedGpu
        && (info.device == 0x0a84
            || matches!(
                info.device >> 8,
                0x19 | 0x1a | 0x31 | 0x3e | 0x45 | 0x4e | 0x59 | 0x5a | 0x87 | 0x8a | 0x9b
            ))
}

pub(super) fn same_dx12_gpu(selected: &AdapterInfo, candidate: &AdapterInfo) -> bool {
    candidate.backend == Backend::Dx12
        && candidate.vendor == selected.vendor
        && candidate.device == selected.device
        && candidate.device_type == selected.device_type
        && (selected.device_pci_bus_id.is_empty()
            || candidate.device_pci_bus_id.is_empty()
            || candidate.device_pci_bus_id == selected.device_pci_bus_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uhd620() -> AdapterInfo {
        AdapterInfo {
            name: "Intel UHD Graphics 620".into(),
            vendor: 0x8086,
            device: 0x5917,
            device_type: DeviceType::IntegratedGpu,
            backend: Backend::Vulkan,
            driver: "31.0.101.2141".into(),
            device_pci_bus_id: String::new(),
            driver_info: String::new(),
            subgroup_min_size: 8,
            subgroup_max_size: 32,
            transient_saves_memory: None,
            limit_bucket: None,
        }
    }

    #[test]
    fn only_legacy_integrated_intel_vulkan_is_affected() {
        let mut info = uhd620();
        for id in [
            0x5917, 0x3ea0, 0x1916, 0x1a84, 0x0a84, 0x3184, 0x4571, 0x4e61, 0x5a52, 0x87c0, 0x8a5a,
            0x9b41,
        ] {
            info.device = id;
            assert!(avoid_vulkan(&info), "{id:#x}");
        }
        for id in [0x0a16, 0x1616, 0x9a49, 0x4680, 0x7d55, 0x56a0] {
            info.device = id;
            assert!(!avoid_vulkan(&info), "{id:#x}");
        }
        assert!(!avoid_vulkan(&AdapterInfo {
            vendor: 0x10de,
            ..uhd620()
        }));
        assert!(!avoid_vulkan(&AdapterInfo {
            device_type: DeviceType::DiscreteGpu,
            ..uhd620()
        }));
        assert!(!avoid_vulkan(&AdapterInfo {
            backend: Backend::Dx12,
            ..uhd620()
        }));
    }

    #[test]
    fn match_the_same_gpu_even_when_vulkan_omits_the_bus_id() {
        let mut selected = uhd620();
        let mut dx = AdapterInfo {
            backend: Backend::Dx12,
            device_pci_bus_id: "0000:00:02.0".into(),
            ..uhd620()
        };
        assert!(!same_dx12_gpu(&selected, &selected));
        assert!(same_dx12_gpu(&selected, &dx));
        selected.device_pci_bus_id = "0000:01:00.0".into();
        assert!(!same_dx12_gpu(&selected, &dx));
        dx.device = 0x3e91;
        assert!(!same_dx12_gpu(&uhd620(), &dx));
    }
}
