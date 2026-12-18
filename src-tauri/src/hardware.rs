use serde::Serialize;

/// Information about a single non-software DXGI adapter (adapted from VODKA `a6351662`).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterInfo {
    pub index: u32,
    pub name: String,
    pub vendor_id: u32,
    pub vendor: &'static str,
    pub vram_bytes: usize,
    pub driver_version: Option<String>,
    pub nvidia_version: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    pub gpu: Option<String>,
    pub vram_bytes: Option<usize>,
    pub logical_cores: usize,
    pub os: String,
    pub adapters: Vec<AdapterInfo>,
}

fn vendor_name(vendor_id: u32) -> &'static str {
    match vendor_id {
        0x10de => "NVIDIA",
        0x1002 => "AMD",
        0x8086 => "Intel",
        _ => "Other",
    }
}

#[cfg(windows)]
fn format_umd_version(umd: u64) -> (String, (u32, u32)) {
    let a = ((umd >> 48) & 0xFFFF) as u32;
    let b = ((umd >> 32) & 0xFFFF) as u32;
    let c = ((umd >> 16) & 0xFFFF) as u32;
    let d = (umd & 0xFFFF) as u32;
    let raw = format!("{a}.{b}.{c}.{d}");
    let nv = ((c % 10) * 100 + d / 100, d % 100);
    (raw, nv)
}

#[cfg(windows)]
pub fn detect() -> Hardware {
    use windows::{
        Wdk::System::SystemServices::RtlGetVersion,
        Win32::{
            Graphics::Dxgi::{
                CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
                DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1,
                IDXGIFactory6,
            },
            System::SystemInformation::OSVERSIONINFOW,
        },
        core::Interface,
    };

    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    let mut adapters = Vec::new();
    // DXGI fills the adapter descriptors and ntdll fills the sized version structure.
    unsafe {
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            let preferred = factory.cast::<IDXGIFactory6>().ok();
            let mut enum_index = 0u32;
            while let Ok(adapter) = preferred.as_ref().map_or_else(
                || factory.EnumAdapters1(enum_index),
                |factory6| {
                    factory6.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                        enum_index,
                        DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
                    )
                },
            ) {
                enum_index += 1;
                let Ok(desc) = adapter.GetDesc1() else {
                    continue;
                };
                if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                    continue;
                }
                let name = String::from_utf16_lossy(&desc.Description)
                    .trim_end_matches('\0')
                    .to_owned();
                let (driver_version, nvidia_version) = match adapter.CheckInterfaceSupport(&IDXGIDevice::IID) {
                    Ok(umd) => {
                        let (raw, (major, minor)) = format_umd_version(umd as u64);
                        let nv = (desc.VendorId == 0x10de).then(|| format!("{major}.{minor:02}"));
                        (Some(raw), nv)
                    }
                    Err(_) => (None, None),
                };
                adapters.push(AdapterInfo {
                    index: adapters.len() as u32,
                    name,
                    vendor_id: desc.VendorId,
                    vendor: vendor_name(desc.VendorId),
                    vram_bytes: desc.DedicatedVideoMemory,
                    driver_version,
                    nvidia_version,
                });
            }
        }
    }
    let os = if unsafe { RtlGetVersion(&mut version) }.is_ok() {
        let name = if version.dwBuildNumber >= 22000 {
            "Windows 11"
        } else {
            "Windows"
        };
        format!(
            "{name} · {}.{}.{}",
            version.dwMajorVersion, version.dwMinorVersion, version.dwBuildNumber
        )
    } else {
        "Windows".into()
    };
    let primary = adapters.first();
    Hardware {
        gpu: primary.map(|a| a.name.clone()),
        vram_bytes: primary.map(|a| a.vram_bytes),
        logical_cores: std::thread::available_parallelism().map_or(1, usize::from),
        os,
        adapters,
    }
}

#[cfg(not(windows))]
pub fn detect() -> Hardware {
    Hardware {
        gpu: None,
        vram_bytes: None,
        logical_cores: std::thread::available_parallelism().map_or(1, usize::from),
        os: std::env::consts::OS.to_owned(),
        adapters: Vec::new(),
    }
}
