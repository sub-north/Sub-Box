use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{ErrorKind, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use reqwest::blocking::Client;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use tempfile::NamedTempFile;
use zip::ZipArchive;

const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;
const MAX_MEMBER: u64 = 192 * 1024 * 1024;
// The DLSS 5 NR archive exceeds the normal limits. Archive URL, size and
// SHA-256 were verified by streaming download; member paths/pins come from
// VODKA's GPL-3.0-or-later launcher catalog (see PROVENANCE.md pass 4).
const NR_ARCHIVE_SIZE: u64 = 745_405_590;
const NR_MAX_MEMBER: u64 = 276_162_560;
const MAX_SCAN_FILES: usize = 5000;
const SHADER_PACK_ID: &str = "shader-pack";
const LATEWARP_ID: &str = "dlss-latewarp";
const BCPACK_ID: &str = "bcpack";
const PUSH_FPS_ID: &str = "pushfps-native";
const LATEWARP_NAME: &str = "nvngx_latewarp.dll";
const LATEWARP_OTA_ROOT: &str = r"C:\ProgramData\NVIDIA\NGX\models\latewarp";

const NR_ARCHIVE: Source = Source::Archive {
    url: "https://github.com/ShyVortex/dlss-unlocked/releases/download/NR-v0.10.11/dlss-unlocked-standalone-NR-v0.10.11.zip",
    pin: Some("ccdaeed76f8a1cf4247909b11635b79aa23a727012a7baf867c8b4796f7488e4"),
};

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct ComponentLink {
    key: &'static str,
    label: &'static str,
    url: &'static str,
}

const LINKS_AGILITY: &[ComponentLink] = &[ComponentLink {
    key: "source-agility",
    label: "NuGet package",
    url: "https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.d3d12/1.620.2/microsoft.direct3d.d3d12.1.620.2.nupkg",
}];
const LINKS_SDL: &[ComponentLink] = &[ComponentLink {
    key: "source-sdl",
    label: "SDL repository",
    url: "https://github.com/libsdl-org/SDL",
}];
const LINKS_DLSS: &[ComponentLink] = &[ComponentLink {
    key: "source-dlss",
    label: "DLSS release",
    url: "https://github.com/NVIDIA/DLSS/releases/tag/v310.9.16",
}];
const LINKS_DLSS_INT8: &[ComponentLink] = &[ComponentLink {
    key: "source-dlss-int8",
    label: "Release repository",
    url: "https://github.com/sdli1995/dlssg_for_sm86",
}];
const LINKS_FSR: &[ComponentLink] = &[ComponentLink {
    key: "source-fsr",
    label: "FidelityFX release",
    url: "https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/releases/tag/v2.4.0",
}];
const LINKS_XESS: &[ComponentLink] = &[ComponentLink {
    key: "source-xess",
    label: "XeSS repository",
    url: "https://github.com/intel/xess",
}];
const LINKS_STREAMLINE: &[ComponentLink] = &[ComponentLink {
    key: "source-streamline",
    label: "Streamline repository",
    url: "https://github.com/NVIDIA-RTX/Streamline",
}];
const LINKS_MFG: &[ComponentLink] = &[ComponentLink {
    key: "source-mfg",
    label: "MFG-Unlocker repository",
    url: "https://github.com/dashdogy/MFG-Unlocker",
}];
const LINKS_NR: &[ComponentLink] = &[ComponentLink {
    key: "dlss-nr-release",
    label: "Release page",
    url: "https://github.com/ShyVortex/dlss-unlocked/releases/tag/NR-v0.10.11",
}];
const LINKS_PUSHFPS: &[ComponentLink] = &[
    ComponentLink {
        key: "pushfps-release",
        label: "PushFPS Native 1.3.0 release",
        url: "https://github.com/DosukaSOL/PushFPS-Native/releases/tag/v1.3.0",
    },
    ComponentLink {
        key: "pushfps-repo",
        label: "PushFPS Native repository (GPL-3.0)",
        url: "https://github.com/DosukaSOL/PushFPS-Native",
    },
];

const LINKS_LATEWARP: &[ComponentLink] = &[
    ComponentLink {
        key: "latewarp-release",
        label: "Pinned 310.7 release",
        url: "https://github.com/skuza-oss/vodka-runtimes/releases/tag/latewarp-310.7",
    },
    ComponentLink {
        key: "nvidia-reflex2",
        label: "NVIDIA Reflex 2 guide",
        url: "https://www.nvidia.com/en-us/geforce/news/reflex-2-the-finals-pc-latency-optimization-guide/",
    },
    ComponentLink {
        key: "reflex2-framewarp",
        label: "Extraction instructions",
        url: "https://github.com/chasmlol/reflex2-framewarp-reshade",
    },
    ComponentLink {
        key: "depotdownloader",
        label: "DepotDownloader",
        url: "https://github.com/SteamRE/DepotDownloader",
    },
];

struct Member {
    name: &'static str,
    in_archive: &'static str,
    sha256: &'static str,
}

impl Member {
    const fn new(name: &'static str, in_archive: &'static str, sha256: &'static str) -> Self {
        Self {
            name,
            in_archive,
            sha256,
        }
    }
}

#[derive(Clone, Copy)]
enum Source {
    Archive {
        url: &'static str,
        pin: Option<&'static str>,
    },
    Files {
        base: &'static str,
    },
}

struct Package {
    id: &'static str,
    title: &'static str,
    detail: &'static str,
    folder: &'static str,
    source: Source,
    members: &'static [Member],
}

const PACKAGES: &[Package] = &[
    Package {
        id: "agility",
        title: "Direct3D 12 Agility SDK 1.620.2",
        detail: "Microsoft’s Direct3D 12 runtime and licences.",
        folder: "D3D12",
        source: Source::Archive {
            url: "https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.d3d12/1.620.2/microsoft.direct3d.d3d12.1.620.2.nupkg",
            pin: Some("70489669c2bbeaf318b62d72b0ac3e753d521387bfc848c9763791c4e920bfcc"),
        },
        members: &[
            Member::new(
                "D3D12Core.dll",
                "build/native/bin/x64/D3D12Core.dll",
                "70A6D47D335B4A15180544C01A35B84474522A369DC582D85FE057313A3AEAA0",
            ),
            Member::new(
                "LICENSE.txt",
                "LICENSE.txt",
                "c30b054818f141f016901bbb6260069bed3bdb0ee30bbad52f389258ec1a50af",
            ),
            Member::new(
                "LICENSE-CODE.txt",
                "LICENSE-CODE.txt",
                "903df5512f7d02609fed0c780a9b704f5a3eeb6e4d84ebe42a29845c81899a3c",
            ),
        ],
    },
    Package {
        id: "sdl",
        title: "SDL3 3.4.20",
        detail: "Window and controller support.",
        folder: "",
        source: Source::Archive {
            url: "https://github.com/libsdl-org/SDL/releases/download/release-3.4.20/SDL3-3.4.20-win32-x64.zip",
            pin: Some("368bed8b24e44ad9ea372990814f2343fcfb9e468abb7f8f4a3bc146c7304752"),
        },
        members: &[
            Member::new(
                "SDL3.dll",
                "SDL3.dll",
                "66844F10251CC1C10619ED5D8E4E3224F564900EE6D69BA87D63DE782ADDAE40",
            ),
            Member::new(
                "LICENSE.txt",
                "LICENSE.txt",
                "1c040b8271b37e5076359f8fd54240e371114112924d2df81ef87c7d6a1dfdfd",
            ),
        ],
    },
    Package {
        id: "dlss",
        title: "NVIDIA DLSS 310.9.16",
        detail: "DLSS upscaling for GeForce RTX (nvngx_dlss.dll + NVIDIA licence).",
        folder: "dlss",
        source: Source::Files {
            base: "https://github.com/NVIDIA/DLSS/raw/9981c6350dc58c0ce21f024fd65e31e851c31689",
        },
        members: &[
            Member::new(
                "nvngx_dlss.dll",
                "lib/Windows_x86_64/rel/nvngx_dlss.dll",
                "d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e",
            ),
            Member::new(
                "LICENSE.txt",
                "LICENSE.txt",
                "d4216e39ebef5f9b50a6712ebb37beeb5379862a67733a9999c651f21592aaf0",
            ),
        ],
    },
    Package {
        id: "dlss-rr",
        title: "NVIDIA DLSS Ray Reconstruction 310.9.16",
        detail: "DLSS Ray Reconstruction denoiser (nvngx_dlssd.dll) for GeForce RTX.",
        folder: "dlss",
        source: Source::Files {
            base: "https://github.com/NVIDIA/DLSS/raw/9981c6350dc58c0ce21f024fd65e31e851c31689",
        },
        members: &[
            Member::new(
                "nvngx_dlssd.dll",
                "lib/Windows_x86_64/rel/nvngx_dlssd.dll",
                "b49435ae346f227feafe7bbe937d88277ea0ee7323975ec06488f377fdb46cee",
            ),
            Member::new(
                "LICENSE.txt",
                "LICENSE.txt",
                "d4216e39ebef5f9b50a6712ebb37beeb5379862a67733a9999c651f21592aaf0",
            ),
        ],
    },
    Package {
        id: "dlss-int8",
        title: "DLSS INT8 Accelerator 0.4.3-bugfix2",
        detail: "Hardware INT8 Tensor Core acceleration for DLSS SR & Ray Reconstruction on GeForce RTX 20/30 (sdli1995/dlssg_for_sm86).",
        folder: "dlss-int8",
        source: Source::Archive {
            url: "https://github.com/sdli1995/dlssg_for_sm86/releases/download/0.4.3-bugfix2/dlssg-release-0.4.3-bugfix2-x64.zip",
            pin: Some("032735c063d372d52961ca4583d449fa2f800be74d5d6373da3ee9b574bc0860"),
        },
        members: &[
            // Use a private name so Windows only loads the DLL when requested.
            Member::new(
                "dlssg_sm86.dll",
                "version.dll",
                "898190fe1521027cd6b3a2a881a2558a993be7dbf9c94ec90c6128e36f634a56",
            ),
            Member::new(
                "dlssg_sm86/backend/sm86_backend.dll",
                "dlssg_sm86/backend/sm86_backend.dll",
                "2e73ff16db16cf75bd9aecfdbe918520c112db4595572602bab0be311e472fdb",
            ),
            Member::new(
                "dlssg_sm86/kernels/fg_kernels.dll",
                "dlssg_sm86/kernels/fg_kernels.dll",
                "1b98a185873edefbfac0fbc2874b1da85289b84c963d340f87c7cc5e7eaff7b3",
            ),
            Member::new(
                "dlssg_sm86/runtime/nvngx_dlssg.dll",
                "dlssg_sm86/runtime/nvngx_dlssg.dll",
                "cadee1aa6db3907babdc3285da2aebc4553d92b89c38ba3eae8abd8bba1bea72",
            ),
            Member::new(
                "dlssg_sm86/sr/nvngx_dlss.dll",
                "dlssg_sm86/sr/nvngx_dlss.dll",
                "858ccff96360c3098db9264cd6f13d04a027e09b6ce7ad5bbc297570e824b4f2",
            ),
            Member::new(
                "dlssg_sm86/sr/sr_kernels.dll",
                "dlssg_sm86/sr/sr_kernels.dll",
                "da77fb2ee39137145545511b68a179c85942b32615ddc615dcc4807a9c48801c",
            ),
            Member::new(
                "dlssg_sm86/rr/nvngx_dlssd.dll",
                "dlssg_sm86/rr/nvngx_dlssd.dll",
                "8be37e0da7a04852a84e45315f7d231ca59a3c3c71f6b4ea9680e883966b3cbf",
            ),
            Member::new(
                "dlssg_sm86/rr/rr_kernels.dll",
                "dlssg_sm86/rr/rr_kernels.dll",
                "66450c1e516c8341323adb95eb4b872b8165ee6bec0edc0c7919368c94d4cc7a",
            ),
            Member::new(
                "THIRD_PARTY_NOTICES.txt",
                "THIRD_PARTY_NOTICES.txt",
                "4963071aad4988b4b2323a35eb36ae0fbb23faba3d50be03cf0d85313f5206b9",
            ),
        ],
    },
    Package {
        id: "dlss-nr",
        title: "DLSS 5 Neural Rendering 310.9.16 (Experimental)",
        detail: "Experimental neural rendering for DLSS. Installs the NVIDIA-signed model (RTX 50) and the hash-pinned openNR compatibility backend (RTX 20/30/40). Requires NVIDIA driver 610.88 or newer on native Windows.",
        folder: "",
        source: NR_ARCHIVE,
        members: &[
            Member::new(
                "dlss/nvngx_dlssnr.dll",
                "OptiScaler/streamline/nvngx_dlssnr.dll",
                "2bc19bc09a7b89dd44f73e2ac0108fcc586e2154bdd0830f242f4f040e28789f",
            ),
            Member::new(
                "dlss-nr-compat/nvngx_dlssnr.dll",
                "nvngx_dlssnr.dll",
                "cdfa6c1ec784867182164c7836f324f087b5c9f374d0c9fe46f54999feabf3ed",
            ),
        ],
    },
    Package {
        id: "fsr",
        title: "AMD FidelityFX 2.4.0",
        detail: "FSR upscaling and universal 2× frame generation for any Direct3D 12 GPU.",
        folder: "fsr",
        source: Source::Files {
            base: "https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/raw/7539ae8b6568ad29ed78a353404351daf3b5cca7/Kits/FidelityFX",
        },
        members: &[
            Member::new(
                "amd_fidelityfx_loader_dx12.dll",
                "signedbin/amd_fidelityfx_loader_dx12.dll",
                "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb",
            ),
            Member::new(
                "amd_fidelityfx_upscaler_dx12.dll",
                "signedbin/amd_fidelityfx_upscaler_dx12.dll",
                "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace",
            ),
            Member::new(
                "amd_fidelityfx_framegeneration_dx12.dll",
                "signedbin/amd_fidelityfx_framegeneration_dx12.dll",
                "e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6",
            ),
            Member::new(
                "LICENSE.md",
                "docs/license.md",
                "32357259b965d6a8001e9e508ba60eda6034027c5923a7d226ffbaff813c2bfb",
            ),
        ],
    },
    Package {
        id: "xess",
        title: "Intel XeSS 3.0.2",
        detail: "XeSS Super Resolution and Frame Generation + XeLL (2× on NVIDIA/AMD, 2×–4× on Intel Arc).",
        folder: "xess",
        source: Source::Archive {
            url: "https://github.com/intel/xess/releases/download/v3.0.2/XeSS_SDK_3.0.2.zip",
            pin: Some("88b8a373f30e33f3558a77a93e634f11b8132fc3047ea1a8edeead32b8471990"),
        },
        members: &[
            Member::new(
                "libxess.dll",
                "bin/libxess.dll",
                "251659dd84a3e84de67c886a4186e01f3eca49b00641906fe38bb6b807e5d5b7",
            ),
            Member::new(
                "libxess_fg.dll",
                "bin/libxess_fg.dll",
                "ec5e0c65e075570c6ede72618bb666d0be0c2e10b2ea9762c0fe8cb8e375ab27",
            ),
            Member::new(
                "libxell.dll",
                "bin/libxell.dll",
                "d2030dcd694fda8f2ec7e044b13e6db8f0b56d4ba9113a5efad334e3f3ded8c7",
            ),
            Member::new(
                "LICENSE.txt",
                "LICENSE.txt",
                "784be42c39a4a4d03cf85d88e15e59d75828fca773ce45b8dbfffbd7eaf208df",
            ),
        ],
    },
    Package {
        id: "streamline",
        title: "NVIDIA Streamline 2.14.16",
        detail: "Native DLSS frame generation and Reflex (RTX 40/50 native; RTX 20/30 with MFG-Unlocker), with Streamline licences and notices.",
        folder: "streamline",
        source: Source::Archive {
            url: "https://github.com/NVIDIA-RTX/Streamline/releases/download/v2.14.16/streamline-sdk-v2.14.16.zip",
            pin: Some("32041e51db0cab709a271b72a352281b690c2abbd669a827809401a5dd23956b"),
        },
        // Member pins come from the archive verified against the release pin above.
        members: &[
            Member::new(
                "sl.interposer.dll",
                "bin/x64/sl.interposer.dll",
                "b1d7395aebd7b9722841d64dcf7433680020b6a8e421f851c16d5ba0c2182edf",
            ),
            Member::new(
                "sl.common.dll",
                "bin/x64/sl.common.dll",
                "38eea3b4209afc455636ea372b5933d65fcc13becec6c84d101dcfc4d8648f75",
            ),
            Member::new(
                "sl.dlss_g.dll",
                "bin/x64/sl.dlss_g.dll",
                "3ed9538df724993bea8a050195a6a78b9c8c8a566d5b05ade477aab3c390e90f",
            ),
            Member::new(
                "sl.reflex.dll",
                "bin/x64/sl.reflex.dll",
                "443577e869352436ff7ec8f4d9c90418d3e95368436ce219261e0f4f07a38122",
            ),
            Member::new(
                "sl.pcl.dll",
                "bin/x64/sl.pcl.dll",
                "5698c38e722318681f215c9fe68e45b9bedd51378acc699d8eee26e961e57770",
            ),
            Member::new(
                "nvngx_dlssg.dll",
                "bin/x64/nvngx_dlssg.dll",
                "8d59d49b36410dd6b62fef2503a5871d347415bd85d943fa0848563a95dd50c7",
            ),
            Member::new(
                "license.txt",
                "license.txt",
                "7b6f23e7d6f3ad6292f9308d2b42cdc3d82ae4e9b2abb55f230279d83bedd43d",
            ),
            Member::new(
                "3rd-party-licenses.md",
                "3rd-party-licenses.md",
                "cb251639994465f31d2178c16acedf1ff4f9cef1c370a09782ed36d4c86c1dca",
            ),
            Member::new(
                "nvngx_dlss.license.txt",
                "bin/x64/nvngx_dlss.license.txt",
                "3027f23ca5a46dd9cb8183fbd522983a86f64d7daac5982912bf9f214671f294",
            ),
            Member::new(
                "reflex.license.txt",
                "bin/x64/reflex.license.txt",
                "ebf83c07fb3b2939908c3795d887afde3161c89a28ba391724efc784ce1bdabe",
            ),
        ],
    },
    Package {
        id: "mfg",
        title: "Universal MFG-Unlocker 1.7.3",
        detail: "Unlocks native Streamline DLSS Frame Generation (2×–4×) on GeForce RTX 20/30/40 series (dashdogy/MFG-Unlocker).",
        folder: "mfg",
        source: Source::Archive {
            url: "https://github.com/dashdogy/MFG-Unlocker/releases/download/v1.7.3/MFGUnlocker-v1.7.3.zip",
            pin: Some("004a22747fd00aa0ea906b5d9a6f2f7ef35578631b7f3849da73cba811cd1222"),
        },
        members: &[Member::new(
            "MFGUnlocker.dll",
            "MFGUnlocker.dll",
            "ae31d1d40ad47c017e7a61c94b40ee828475ebc544bf4a84711c70b7fa46db7c",
        )],
    },
    Package {
        id: LATEWARP_ID,
        title: "NVIDIA Reflex 2 Frame Warp 310.7",
        detail: "Reduces camera input latency on RTX cards (optional).",
        folder: "dlss",
        source: Source::Files {
            base: "https://github.com/skuza-oss/vodka-runtimes/releases/download/latewarp-310.7",
        },
        members: &[Member::new(
            "nvngx_latewarp.dll",
            "nvngx_latewarp.dll",
            "4cd075c1602458f731480db39c8c84965fb15c36e77c5ecc3304a6c199a893d2",
        )],
    },
    Package {
        id: PUSH_FPS_ID,
        title: "PushFPS Native 1.3.0",
        detail: "Frame generation, native HDR and live settings layer (dxgi.dll).",
        folder: "",
        source: Source::Files {
            base: "https://github.com/DosukaSOL/PushFPS-Native/releases/download/v1.3.0",
        },
        members: &[Member::new(
            "dxgi.dll",
            "pushfps-native-dxgi.dll",
            "DA0A395D06C056BB497D61862728A8EC0DFB938ECB0545FB8C98E26158D11251",
        )],
    },

];

struct Meta {
    category: &'static str,
    action: &'static str,
    optional: bool,
    licence: &'static str,
    redistribution: &'static str,
    links: &'static [ComponentLink],
    note: Option<&'static str>,
    location: Option<&'static str>,
}

const fn meta_base(category: &'static str, action: &'static str) -> Meta {
    Meta {
        category,
        action,
        optional: false,
        licence: "",
        redistribution: "",
        links: &[],
        note: None,
        location: None,
    }
}

fn meta_for(id: &str) -> Meta {
    match id {
        "agility" => Meta {
            licence: "Microsoft proprietary (Agility SDK licence)",
            redistribution: "Official vendor download; not bundled",
            links: LINKS_AGILITY,
            ..meta_base("core", "download")
        },
        "sdl" => Meta {
            licence: "zlib (SDL3)",
            redistribution: "Official release download; not bundled",
            links: LINKS_SDL,
            ..meta_base("core", "download")
        },
        "dlss" => Meta {
            licence: "NVIDIA RTX SDK licence (proprietary)",
            redistribution: "Official NVIDIA download; not bundled",
            links: LINKS_DLSS,
            ..meta_base("graphics", "download")
        },
        "dlss-rr" => Meta {
            licence: "NVIDIA RTX SDK licence (proprietary)",
            redistribution: "Official NVIDIA download; not bundled",
            links: LINKS_DLSS,
            ..meta_base("graphics", "download")
        },
        "dlss-int8" => Meta {
            licence: "Third-party project (licence not verified)",
            redistribution: "Official release download; not bundled",
            links: LINKS_DLSS_INT8,
            ..meta_base("graphics", "download")
        },
        "dlss-nr" => Meta {
            optional: true,
            licence: "Third-party community archive (NVIDIA DLLs inside)",
            redistribution: "Third-party release archive; not bundled",
            links: LINKS_NR,
            note: Some("Experimental third-party community archive (745 MB) — not an NVIDIA download. Requires NVIDIA driver 610.88 or newer on native Windows. Sub-Box downloads it from the linked release only when you press Install."),
            location: Some("dlss\\ + dlss-nr-compat\\"),
            ..meta_base("graphics", "download")
        },
        "fsr" => Meta {
            licence: "AMD FidelityFX licence",
            redistribution: "Official AMD download; not bundled",
            links: LINKS_FSR,
            ..meta_base("graphics", "download")
        },
        "xess" => Meta {
            licence: "Intel XeSS SDK licence (proprietary)",
            redistribution: "Official Intel download; not bundled",
            links: LINKS_XESS,
            ..meta_base("graphics", "download")
        },
        "streamline" => Meta {
            licence: "NVIDIA Streamline licence (proprietary)",
            redistribution: "Official NVIDIA download; not bundled",
            links: LINKS_STREAMLINE,
            ..meta_base("framegen", "download")
        },
        "mfg" => Meta {
            licence: "Third-party mod (licence not verified)",
            redistribution: "Official release download; not bundled",
            links: LINKS_MFG,
            ..meta_base("framegen", "download")
        },
        LATEWARP_ID => Meta {
            optional: true,
            licence: "NVIDIA proprietary — not redistributable",
            redistribution: "On-demand from pinned third-party mirror only; never bundled in repos/builds",
            links: LINKS_LATEWARP,
            note: Some("Optional/experimental Reflex 2 Frame Warp runtime, pinned to 310.7 per upstream Tequila 0.3.0. Install on demand from the pinned third-party mirror, or keep using a manual copy: place nvngx_latewarp.dll in dlss\\ or streamline\\ (or let the NVIDIA driver provide it via NGX); manual drop-in/import still works. Frame Warp stays off until enabled in runtime settings."),
            location: Some("dlss\\ or streamline\\"),
            ..meta_base("framegen", "download")
        },
        SHADER_PACK_ID => Meta {
            licence: "Local build output (Subzki/VODKA GPL-3.0-or-later shaders)",
            redistribution: "Local import only; never bundled",
            note: Some("Sub-Box never bundles or downloads shader binaries; only files named in shipped-shaders.txt are copied from a pack you choose, and existing files are never deleted."),
            location: Some("shader-replace\\"),
            ..meta_base("shaders", "local")
        },
        BCPACK_ID => Meta {
            optional: true,
            licence: "Runtime build data — redistribution exception unresolved",
            redistribution: "Runtime-side only; not in the launcher repo",
            note: Some("Compiled into Subzki runtime builds. Upstream flags the table's GPL licence exception as unresolved, so Sub-Box does not host or copy bcpack-tables.bin."),
            location: Some("runtime .exe"),
            ..meta_base("shaders", "info")
        },
        PUSH_FPS_ID => Meta {
            licence: "GNU GPL-3.0 (PushFPS Native)",
            redistribution: "Official GitHub release download; not bundled in the launcher source",
            links: LINKS_PUSHFPS,
            note: Some("Native PushFPS layer included in all builds and the launcher: frame generation, native HDR and a live Ctrl+Shift+N settings menu (dxgi.dll beside the runtime exe). Single-player without anti-cheat only."),
            location: Some("dxgi.dll beside the runtime exe"),
            ..meta_base("framegen", "download")
        },
        _ => meta_base("core", "download"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Debug)]
enum State {
    Verified,
    Installed,
    Missing,
    Detected,
    Bundled,
    Partial,
}

/// Dependency safety metadata modeled after XSEmu v0.7.8 policy.
///
/// Security invariant: Sub-Box never downloads or executes remote/community
/// repair scripts (PowerShell, batch, or unsigned installers). All package
/// downloads are hash-pinned and strictly validated against SHA-256 digests.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageSafetyMeta {
    pub terms_key: &'static str,
    pub broken_versions: &'static [&'static str],
    pub superseded_versions: &'static [&'static str],
    pub clear_on_version_change: bool,
}

pub fn safety_meta(id: &str) -> PackageSafetyMeta {
    match id {
        "agility" => PackageSafetyMeta {
            terms_key: "microsoft-agility-sdk",
            broken_versions: &[],
            superseded_versions: &[],
            clear_on_version_change: true,
        },
        "dlss" => PackageSafetyMeta {
            terms_key: "nvidia-ngx-dlss",
            broken_versions: &[],
            superseded_versions: &[],
            clear_on_version_change: false,
        },
        "dlss-latewarp" => PackageSafetyMeta {
            terms_key: "nvidia-latewarp-mirror-override-2026-12-17",
            broken_versions: &[],
            superseded_versions: &[],
            clear_on_version_change: false,
        },
        "pushfps-native" => PackageSafetyMeta {
            terms_key: "pushfps-native-gpl3",
            broken_versions: &[],
            superseded_versions: &["1.0.0", "1.1.0", "1.2.0"],
            clear_on_version_change: false,
        },
        SHADER_PACK_ID => PackageSafetyMeta {
            terms_key: "subzki-shader-replace-gpl3",
            broken_versions: &[],
            superseded_versions: &[],
            clear_on_version_change: true,
        },
        _ => PackageSafetyMeta {
            terms_key: "upstream-package-terms",
            broken_versions: &[],
            superseded_versions: &[],
            clear_on_version_change: false,
        },
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    id: &'static str,
    title: &'static str,
    detail: &'static str,
    category: &'static str,
    folder: &'static str,
    status: State,
    missing: Vec<String>,
    mismatched: Vec<String>,
    action: &'static str,
    optional: bool,
    licence: &'static str,
    redistribution: &'static str,
    links: &'static [ComponentLink],
    note: Option<&'static str>,
    location: String,
    path: String,
    found_path: Option<String>,
    found_sha256: Option<String>,
    present: Option<usize>,
    total: Option<usize>,
    foreign: Option<usize>,
    fingerprint: Option<String>,
    safety: PackageSafetyMeta,
}

#[derive(Clone, Serialize)]
struct Progress<'a> {
    id: &'static str,
    message: &'a str,
    bytes: u64,
    total: Option<u64>,
}

fn progress(app: &AppHandle, package: &Package, message: &str, bytes: u64, total: Option<u64>) {
    let _ = app.emit(
        "runtime-progress",
        Progress {
            id: package.id,
            message,
            bytes,
            total,
        },
    );
}

fn hash_limit(source: impl Read, limit: u64) -> Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut source.take(limit + 1), &mut hash).and_then(|bytes| {
        if bytes > limit {
            Err(std::io::Error::other("File exceeds the size limit"))
        } else {
            Ok(bytes)
        }
    })?;
    Ok(format!("{:x}", hash.finalize()))
}

fn hash(source: impl Read) -> Result<String> {
    hash_limit(source, MAX_DOWNLOAD)
}

fn verify(actual: &str, expected: &str, file: &str) -> Result<()> {
    ensure!(
        actual.eq_ignore_ascii_case(expected),
        "SHA-256 mismatch for {file}. Expected {expected}, received {actual}"
    );
    Ok(())
}

fn download_limit(package: &Package) -> u64 {
    if package.id == "dlss-nr" {
        NR_ARCHIVE_SIZE
    } else {
        MAX_DOWNLOAD
    }
}

fn member_limit(package: &Package) -> u64 {
    if package.id == "dlss-nr" {
        NR_MAX_MEMBER
    } else {
        MAX_MEMBER
    }
}

fn base_status(
    package: &Package,
    meta: &Meta,
    folder: &'static str,
    location: String,
    path: String,
) -> Status {
    Status {
        id: package.id,
        title: package.title,
        detail: package.detail,
        category: meta.category,
        folder,
        status: State::Missing,
        missing: Vec::new(),
        mismatched: Vec::new(),
        action: meta.action,
        optional: meta.optional,
        licence: meta.licence,
        redistribution: meta.redistribution,
        links: meta.links,
        note: meta.note,
        location,
        path,
        found_path: None,
        found_sha256: None,
        present: None,
        total: None,
        foreign: None,
        fingerprint: None,
        safety: safety_meta(package.id),
    }
}

fn status(root: &Path, package: &Package) -> Status {
    let meta = meta_for(package.id);
    let location = meta
        .location
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if package.folder.is_empty() {
                ".\\".to_owned()
            } else {
                format!("{}\\", package.folder)
            }
        });
    let dir = root.join(package.folder);
    let mut status = base_status(
        package,
        &meta,
        package.folder,
        location,
        dir.to_string_lossy().into_owned(),
    );
    for member in package.members {
        let file = dir.join(member.name);
        if !file.is_file() {
            status.missing.push(member.name.to_owned());
        } else if !File::open(&file)
            .ok()
            .and_then(|file| hash(file).ok())
            .is_some_and(|actual| actual.eq_ignore_ascii_case(member.sha256))
        {
            status.mismatched.push(member.name.to_owned());
        }
    }
    status.status = if !status.missing.is_empty() {
        State::Missing
    } else if !status.mismatched.is_empty() {
        State::Installed
    } else {
        State::Verified
    };
    status
}

fn missing_status(package: &Package) -> Status {
    let meta = meta_for(package.id);
    let location = meta
        .location
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if package.folder.is_empty() {
                ".\\".to_owned()
            } else {
                format!("{}\\", package.folder)
            }
        });
    let mut status = base_status(package, &meta, package.folder, location, String::new());
    status.missing = package
        .members
        .iter()
        .map(|member| member.name.to_owned())
        .collect();
    status
}

fn check_latewarp_path(path: &Path) -> Option<PathBuf> {
    if path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(LATEWARP_NAME))
    {
        return path.is_file().then(|| path.to_path_buf());
    }
    let candidate = path.join(LATEWARP_NAME);
    candidate.is_file().then_some(candidate)
}

fn find_latewarp_tree(dir: &Path, depth: usize) -> Option<PathBuf> {
    if let Some(found) = check_latewarp_path(dir) {
        return Some(found);
    }
    if depth == 0 {
        return None;
    }
    let entries = fs::read_dir(dir).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect();
    dirs.sort();
    dirs.into_iter()
        .find_map(|sub| find_latewarp_tree(&sub, depth - 1))
}

fn find_latewarp(root: &Path, env_paths: &[PathBuf], ota_root: Option<&Path>) -> Option<PathBuf> {
    for path in env_paths {
        if let Some(found) = check_latewarp_path(path) {
            return Some(found);
        }
    }
    for path in [root.to_path_buf(), root.join("dlss"), root.join("streamline")] {
        if let Some(found) = check_latewarp_path(&path) {
            return Some(found);
        }
    }
    ota_root.and_then(|ota| find_latewarp_tree(ota, 3))
}

fn detect_latewarp(root: &Path) -> Option<PathBuf> {
    let env_paths: Vec<PathBuf> = ["LARP_LATEWARP_PATH", "LARP_DLSS_PATH", "LARP_STREAMLINE_DIR"]
        .iter()
        .filter_map(|key| std::env::var_os(key))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .collect();
    let ota = match std::env::var_os("ProgramData").filter(|value| !value.is_empty()) {
        Some(program_data) => PathBuf::from(program_data)
            .join("NVIDIA")
            .join("NGX")
            .join("models")
            .join("latewarp"),
        None => PathBuf::from(LATEWARP_OTA_ROOT),
    };
    find_latewarp(root, &env_paths, Some(&ota))
}

fn latewarp_status(root: Option<&Path>) -> Status {
    let package = lookup(LATEWARP_ID).expect("latewarp package");
    let meta = meta_for(LATEWARP_ID);
    let mut status = base_status(
        package,
        &meta,
        package.folder,
        meta.location.unwrap_or("dlss\\").to_owned(),
        root.map(|root| root.join(package.folder).to_string_lossy().into_owned())
            .unwrap_or_default(),
    );
    if let Some(root) = root {
        let installed = root.join(package.folder).join(LATEWARP_NAME);
        if installed.is_file() {
            let actual = File::open(&installed).ok().and_then(|file| hash(file).ok());
            status.found_sha256 = actual.clone();
            status.found_path = Some(installed.to_string_lossy().into_owned());
            if let Some(path) = installed.parent() {
                status.path = path.to_string_lossy().into_owned();
            }
            if actual.as_deref().is_some_and(|actual| {
                actual.eq_ignore_ascii_case(package.members[0].sha256)
            }) {
                status.status = State::Verified;
            } else {
                status.status = State::Installed;
                status.mismatched.push(LATEWARP_NAME.to_owned());
            }
            return status;
        }
        if let Some(found) = detect_latewarp(root) {
            status.status = State::Detected;
            if let Some(path) = found.parent() {
                status.path = path.to_string_lossy().into_owned();
            }
            status.found_sha256 = File::open(&found).ok().and_then(|file| hash(file).ok());
            status.found_path = Some(found.to_string_lossy().into_owned());
            return status;
        }
    }
    status.missing.push(LATEWARP_NAME.to_owned());
    status
}

fn shader_pack_status(root: Option<&Path>, override_dir: Option<&Path>) -> Status {
    let meta = meta_for(SHADER_PACK_ID);
    let total = crate::pcsetup::SHIPPED_SHADERS.len();
    let all_missing: Vec<String> = crate::pcsetup::SHIPPED_SHADERS
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let (dir, present, missing, foreign, state, fingerprint) = if let Some(root) = root {
        let dir = shader_pack_dir(root, override_dir);
        let audit = crate::pcsetup::audit_shader_replace(&dir);
        let foreign = audit.foreign_files.len();
        let present = if audit.is_source_tree { 0 } else { audit.vodka_files };
        let missing: Vec<String> = if audit.is_source_tree {
            all_missing
        } else {
            audit.missing_files.iter().map(|name| (*name).to_owned()).collect()
        };
        let state = if audit.is_source_tree {
            State::Partial
        } else if present == total && foreign == 0 {
            State::Verified
        } else if present == 0 && foreign == 0 {
            State::Missing
        } else {
            State::Partial
        };
        let fingerprint = if dir.is_dir() {
            crate::cache::fingerprint_dir(&dir).ok()
        } else {
            None
        };
        (Some(dir), present, missing, foreign, state, fingerprint)
    } else {
        (None, 0, all_missing, 0, State::Missing, None)
    };
    let mut status = base_status(
        &Package {
            id: SHADER_PACK_ID,
            title: "Subzki Shader Pack (shader-replace)",
            detail: "Built shader replacements the runtime expects (195 shipped file names). Import a complete built pack from a local runtime or shader-replace folder; only shipped names are copied, and partial/older packs are reported honestly.",
            folder: "shader-replace",
            source: Source::Files { base: "" },
            members: &[],
        },
        &meta,
        "shader-replace",
        meta.location.unwrap_or("shader-replace\\").to_owned(),
        dir.as_ref()
            .map(|dir| dir.to_string_lossy().into_owned())
            .unwrap_or_default(),
    );
    status.status = state;
    status.missing = missing;
    status.present = Some(present);
    status.total = Some(total);
    status.foreign = Some(foreign);
    status.fingerprint = fingerprint;
    status
}

fn bcpack_status(root: Option<&Path>) -> Status {
    let meta = meta_for(BCPACK_ID);
    let mut status = base_status(
        &Package {
            id: BCPACK_ID,
            title: "BCPack Texture Tables",
            detail: "BCPack texture decoding tables used for console texture packing are compiled into the Subzki runtime (larp-formats). No separate bcpack-tables.bin needs to be installed; an external file next to the executable is not required by Subzki builds.",
            folder: "",
            source: Source::Files { base: "" },
            members: &[],
        },
        &meta,
        "",
        meta.location.unwrap_or("runtime .exe").to_owned(),
        root.map(|root| root.to_string_lossy().into_owned())
            .unwrap_or_default(),
    );
    status.status = if root.is_some() {
        State::Bundled
    } else {
        State::Missing
    };
    status
}

pub fn shader_pack_dir(root: &Path, override_dir: Option<&Path>) -> PathBuf {
    crate::util::shader_replace_dir_or_default(root, override_dir)
}

pub fn list(root: Option<&Path>, shader_replace: Option<&Path>) -> Vec<Status> {
    let mut items: Vec<Status> = PACKAGES
        .iter()
        .filter(|package| package.id != LATEWARP_ID)
        .map(|package| match root {
            Some(root) => status(root, package),
            None => missing_status(package),
        })
        .collect();
    items.push(latewarp_status(root));
    items.push(shader_pack_status(root, shader_replace));
    items.push(bcpack_status(root));
    items
}

fn download(
    app: &AppHandle,
    client: &Client,
    package: &Package,
    dir: &Path,
    url: &str,
    name: &str,
    limit: u64,
) -> Result<NamedTempFile> {
    let mut response = client
        .get(url)
        .send()
        .with_context(|| format!("Downloading {name}"))?
        .error_for_status()
        .with_context(|| format!("Downloading {name}"))?;
    let total = response.content_length();
    ensure!(
        total.is_none_or(|bytes| bytes <= limit),
        "{name} exceeds the download size limit"
    );
    let mut file = NamedTempFile::new_in(dir)?;
    let mut buffer = vec![0u8; 128 * 1024];
    let mut bytes = 0;
    let mut last = Instant::now();
    progress(app, package, name, 0, total);
    loop {
        let read = response.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        bytes += read as u64;
        ensure!(bytes <= limit, "{name} exceeds the download size limit");
        file.write_all(&buffer[..read])?;
        if last.elapsed() >= Duration::from_millis(100) {
            progress(app, package, name, bytes, total);
            last = Instant::now();
        }
    }
    progress(app, package, name, bytes, total);
    file.seek(SeekFrom::Start(0))?;
    Ok(file)
}

fn stage_limited(
    mut source: impl Read,
    parent: &Path,
    member: &Member,
    limit: u64,
) -> Result<NamedTempFile> {
    // Stage on the runtime filesystem so persisting into a subdirectory is atomic.
    let mut output = NamedTempFile::new_in(parent)?;
    let bytes = std::io::copy(&mut source.by_ref().take(limit + 1), &mut output)?;
    ensure!(bytes <= limit, "{} exceeds the file size limit", member.name);
    output.seek(SeekFrom::Start(0))?;
    verify(&hash_limit(&mut output, limit)?, member.sha256, member.name)?;
    output.as_file().sync_all()?;
    Ok(output)
}

#[cfg(test)]
fn stage(source: impl Read, parent: &Path, member: &Member) -> Result<NamedTempFile> {
    stage_limited(source, parent, member, MAX_MEMBER)
}

type Staged<'a> = Vec<(&'a Member, NamedTempFile)>;

fn extract<'a>(
    mut archive: impl Read + Seek,
    parent: &Path,
    members: &'a [Member],
    pin: Option<&str>,
    archive_limit: u64,
    member_limit: u64,
) -> Result<Staged<'a>> {
    if let Some(pin) = pin {
        verify(
            &hash_limit(&mut archive, archive_limit)?,
            pin,
            "the runtime archive",
        )?;
        archive.seek(SeekFrom::Start(0))?;
    }
    let mut archive = ZipArchive::new(archive).context("Opening the runtime archive")?;
    members
        .iter()
        .map(|member| {
            let entry = archive
                .by_name(member.in_archive)
                .with_context(|| format!("Finding {} in the runtime archive", member.in_archive))?;
            Ok((member, stage_limited(entry, parent, member, member_limit)?))
        })
        .collect()
}

fn commit(dir: &Path, staged: Staged<'_>) -> Result<()> {
    for (member, file) in staged {
        let destination = dir.join(member.name);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        file.persist(&destination)
            .with_context(|| format!("Installing {}", destination.display()))?;
    }
    Ok(())
}

fn lookup(id: &str) -> Result<&'static Package> {
    PACKAGES
        .iter()
        .find(|package| package.id == id)
        .context("Unknown runtime package")
}

fn install_one(
    app: &AppHandle,
    client: &Client,
    root: &Path,
    package: &Package,
    current: &Status,
) -> Result<()> {
    let dir = root.join(package.folder);
    fs::create_dir_all(&dir)?;
    let archive_limit = download_limit(package);
    let member_limit = member_limit(package);
    let staged = match package.source {
        Source::Archive { url, pin } => {
            let file = download(
                app,
                client,
                package,
                &dir,
                url,
                "Downloading official archive",
                archive_limit,
            )?;
            progress(app, package, "Verifying archive files", 0, None);
            extract(file, &dir, package.members, pin, archive_limit, member_limit)?
        }
        Source::Files { base } => {
            let mut staged = Vec::new();
            for member in package.members.iter().filter(|member| {
                current.missing.contains(&member.name.to_owned())
                    || current.mismatched.contains(&member.name.to_owned())
            }) {
                let source = if member.in_archive.is_empty() {
                    member.name
                } else {
                    member.in_archive
                };
                let file = download(
                    app,
                    client,
                    package,
                    &dir,
                    &format!("{base}/{source}"),
                    member.name,
                    archive_limit,
                )?;
                staged.push((member, stage_limited(file, &dir, member, member_limit)?));
            }
            staged
        }
    };
    progress(app, package, "Installing verified files", 0, None);
    commit(&dir, staged)
}

pub fn install(app: &AppHandle, root: &Path, id: Option<&str>) -> Result<()> {
    let client = Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(900))
        .user_agent("LARP Launcher/0.1")
        .build()?;
    if let Some(id) = id {
        let package = lookup(id)?;
        let current = status(root, package);
        if current.status != State::Verified {
            install_one(app, &client, root, package, &current)?;
        }
        return Ok(());
    }
    let mut errors = Vec::new();
    for package in PACKAGES {
        let meta = meta_for(package.id);
        if meta.optional || meta.action != "download" {
            continue;
        }
        let current = status(root, package);
        if current.status == State::Verified {
            continue;
        }
        if let Err(error) = install_one(app, &client, root, package, &current) {
            errors.push(format!("{}: {error:#}", package.title));
        }
    }
    ensure!(errors.is_empty(), "{}", errors.join("\n"));
    Ok(())
}

fn member_basename(name: &str) -> String {
    name.rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .to_ascii_lowercase()
}

fn is_candidate_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".dll") || lower.ends_with(".txt") || lower.ends_with(".md")
}

fn skip_scan_dir(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        ".git"
            | "target"
            | "node_modules"
            | "webview"
            | "cache"
            | "logs"
            | "saves"
            | "shader-replace"
            | "game"
            | "movies"
            | "rpf"
    )
}

fn collect_candidate_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> Result<()> {
    if out.len() >= MAX_SCAN_FILES {
        return Ok(());
    }
    let entries = fs::read_dir(dir).with_context(|| format!("Reading {}", dir.display()))?;
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if out.len() >= MAX_SCAN_FILES {
            break;
        }
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        let file_type = metadata.file_type();
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            if depth > 0 {
                let skip = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(skip_scan_dir);
                if !skip {
                    let _ = collect_candidate_files(&path, depth - 1, out);
                }
            }
        } else if file_type.is_file()
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(is_candidate_name)
        {
            out.push(path);
        }
    }
    Ok(())
}

fn is_zip_file(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase());
    if matches!(ext.as_deref(), Some("zip") | Some("nupkg")) {
        return true;
    }
    let mut magic = [0u8; 4];
    File::open(path)
        .and_then(|mut file| file.read_exact(&mut magic))
        .is_ok_and(|_| magic == *b"PK\x03\x04")
}

fn hash_file_limit(path: &Path, limit: u64) -> Result<String> {
    let mut file = File::open(path).with_context(|| format!("Opening {}", path.display()))?;
    hash_limit(&mut file, limit)
}

fn mismatch_note(
    package: &Package,
    display: &str,
    actual: &str,
    explicit_member: Option<&Member>,
) -> Option<String> {
    let member = explicit_member.or_else(|| {
        let base = member_basename(display);
        package
            .members
            .iter()
            .find(|member| member_basename(member.name) == base)
    })?;
    Some(format!(
        "{display}: SHA-256 {actual} is a different version/file than the pinned {} ({}).",
        member.name, member.sha256
    ))
}

fn import_zip_entries<'a>(
    archive_path: &Path,
    package: &'a Package,
    dir: &Path,
    archive_limit: u64,
    member_limit: u64,
    staged: &mut Staged<'a>,
    matched_members: &mut HashSet<String>,
    different: &mut Vec<String>,
) -> Result<usize> {
    let file = File::open(archive_path)?;
    let mut archive =
        ZipArchive::new(file).with_context(|| format!("Opening {}", archive_path.display()))?;
    let count = archive.len().min(MAX_SCAN_FILES);
    let mut matched = 0;
    for index in 0..count {
        let (name, actual) = {
            let Ok(mut entry) = archive.by_index(index) else {
                continue;
            };
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().to_string();
            if !is_candidate_name(&name) || entry.size() > archive_limit {
                continue;
            }
            let Ok(actual) = hash_limit(&mut entry, archive_limit) else {
                continue;
            };
            (name, actual)
        };
        if let Some(member) = package
            .members
            .iter()
            .find(|member| actual.eq_ignore_ascii_case(member.sha256))
        {
            if matched_members.insert(member.name.to_ascii_lowercase()) {
                let mut entry = archive.by_index(index)?;
                let temp = stage_limited(&mut entry, dir, member, member_limit)?;
                staged.push((member, temp));
            }
            matched += 1;
        } else if name.to_ascii_lowercase().ends_with(".dll") {
            if let Some(note) = mismatch_note(
                package,
                &format!("{}!{name}", archive_path.display()),
                &actual,
                None,
            ) && !different.contains(&note)
            {
                different.push(note);
            }
        }
    }
    Ok(matched)
}

fn import_directory<'a>(
    source_dir: &Path,
    package: &'a Package,
    dir: &Path,
    archive_limit: u64,
    member_limit: u64,
    staged: &mut Staged<'a>,
    matched_members: &mut HashSet<String>,
    different: &mut Vec<String>,
) -> Result<usize> {
    let mut candidates = Vec::new();
    collect_candidate_files(source_dir, 6, &mut candidates)?;
    let mut matched = 0;
    for path in candidates {
        let size = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(u64::MAX);
        if size > archive_limit {
            continue;
        }
        let Ok(actual) = hash_file_limit(&path, archive_limit) else {
            continue;
        };
        if let Some(member) = package
            .members
            .iter()
            .find(|member| actual.eq_ignore_ascii_case(member.sha256))
        {
            if matched_members.insert(member.name.to_ascii_lowercase()) {
                let mut source = File::open(&path)?;
                let temp = stage_limited(&mut source, dir, member, member_limit)?;
                staged.push((member, temp));
            }
            matched += 1;
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
        {
            if let Some(note) =
                mismatch_note(package, &path.to_string_lossy(), &actual, None)
                && !different.contains(&note)
            {
                different.push(note);
            }
        }
    }
    Ok(matched)
}

fn import_package(
    root: &Path,
    id: &str,
    files: &[PathBuf],
    on_progress: &dyn Fn(&str),
) -> Result<()> {
    let package = lookup(id)?;
    let meta = meta_for(package.id);
    ensure!(
        meta.action == "download",
        "{} is not an importable runtime package",
        package.title
    );
    let dir = root.join(package.folder);
    ensure!(
        !files.is_empty(),
        "Choose at least one runtime file, folder or ZIP"
    );
    fs::create_dir_all(&dir)?;
    let archive_limit = download_limit(package);
    let member_limit = member_limit(package);
    let mut staged: Staged = Vec::new();
    let mut matched_members: HashSet<String> = HashSet::new();
    let mut different: Vec<String> = Vec::new();
    for file in files {
        let display = file
            .file_name()
            .context("Missing file name")?
            .to_string_lossy()
            .into_owned();
        on_progress(&format!("Scanning {display}"));
        if file.is_dir() {
            let matched = import_directory(
                file,
                package,
                &dir,
                archive_limit,
                member_limit,
                &mut staged,
                &mut matched_members,
                &mut different,
            )?;
            if matched == 0 && different.is_empty() {
                different.push(format!("No matching runtime files found in {}.", file.display()));
            }
        } else if file.is_file() && is_zip_file(file) {
            let actual = hash_file_limit(file, archive_limit)?;
            let pinned_archive = match package.source {
                Source::Archive { pin: Some(pin), .. } if actual.eq_ignore_ascii_case(pin) => {
                    Some(true)
                }
                _ => None,
            };
            let mut extracted = false;
            if pinned_archive == Some(true) {
                let source = File::open(file)?;
                let items = extract(
                    source,
                    &dir,
                    package.members,
                    None,
                    archive_limit,
                    member_limit,
                )
                .with_context(|| format!("Extracting verified archive {display}"))?;
                for (member, staged_file) in items {
                    if matched_members.insert(member.name.to_ascii_lowercase()) {
                        staged.push((member, staged_file));
                    }
                }
                extracted = true;
            } else if matches!(package.source, Source::Archive { pin: None, .. }) {
                let source = File::open(file)?;
                if let Ok(items) = extract(
                    source,
                    &dir,
                    package.members,
                    None,
                    archive_limit,
                    member_limit,
                ) {
                    for (member, staged_file) in items {
                        if matched_members.insert(member.name.to_ascii_lowercase()) {
                            staged.push((member, staged_file));
                        }
                    }
                    extracted = true;
                }
            }
            if !extracted {
                let matched = import_zip_entries(
                    file,
                    package,
                    &dir,
                    archive_limit,
                    member_limit,
                    &mut staged,
                    &mut matched_members,
                    &mut different,
                )?;
                if matched == 0 && different.is_empty() {
                    different.push(format!(
                        "The archive {display} does not contain verified files for {}.",
                        package.title
                    ));
                }
            }
        } else if file.is_file() {
            let actual = hash_file_limit(file, archive_limit)?;
            if let Some(member) = package
                .members
                .iter()
                .find(|member| actual.eq_ignore_ascii_case(member.sha256))
            {
                if matched_members.insert(member.name.to_ascii_lowercase()) {
                    let mut source = File::open(file)?;
                    let temp = stage_limited(&mut source, &dir, member, member_limit)?;
                    staged.push((member, temp));
                }
            } else if let Some(note) = mismatch_note(package, &display, &actual, None) {
                different.push(note);
            } else {
                different.push(format!("SHA-256 mismatch: {display} does not match a file for {}.", package.title));
            }
        } else {
            bail!("{} is not a readable file, folder or ZIP", file.display());
        }
    }
    ensure!(
        !staged.is_empty(),
        "{}",
        if different.is_empty() {
            format!("No verified files for {} were found in the selection.", package.title)
        } else {
            format!("Nothing imported for {}. {}", package.title, different.join(" "))
        }
    );
    on_progress("Installing verified files");
    commit(&dir, staged)
}

pub fn import(app: &AppHandle, root: &Path, id: &str, files: &[PathBuf]) -> Result<()> {
    let package = lookup(id)?;
    import_package(root, id, files, &|message| {
        progress(app, package, message, 0, None);
    })
}

/* ============================================================================
 * Existing-install scanner
 * ========================================================================== */

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanRoot {
    label: String,
    path: String,
    files_scanned: usize,
    kind: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanMatch {
    member: String,
    path: String,
    root: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScannedOtherVersion {
    package_id: &'static str,
    file_name: String,
    path: String,
    sha256: String,
    note: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScannedPackage {
    id: &'static str,
    title: &'static str,
    matched: Vec<ScanMatch>,
    matched_count: usize,
    member_count: usize,
    missing: Vec<String>,
    other_versions: Vec<ScannedOtherVersion>,
    roots: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanReport {
    roots: Vec<ScanRoot>,
    packages: Vec<ScannedPackage>,
}

fn default_scan_specs() -> Vec<(String, PathBuf, usize)> {
    let mut specs = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
    {
        specs.push(("VODKA".to_owned(), local.join("VODKA"), 2));
        for base in ["victory", "VIctory"] {
            specs.push((
                format!("{base} FSR"),
                local.join(base).join("amd-fidelityfx"),
                2,
            ));
            specs.push((
                format!("{base} NVIDIA"),
                local.join(base).join("nvidia-sdk"),
                5,
            ));
        }
    }
    if let Some(profile) = std::env::var_os("USERPROFILE")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
    {
        let larp_zip = profile
            .join("Downloads")
            .join("larp-v1.3.1-rc.2-windows-FULL.zip");
        if larp_zip.is_file() {
            specs.push(("Downloads larp ZIP".to_owned(), larp_zip, 0));
        }
    }
    // The local workspace (when launched from a dev checkout or copied build)
    // holds build/runner SDK folders that mirror Xiaohu and validation runtimes.
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.extend(cwd.ancestors().map(PathBuf::from));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        candidates.extend(parent.ancestors().map(PathBuf::from));
    }
    let workspace = candidates.into_iter().find(|dir| {
        dir.join("staging")
            .join("team")
            .join("validation")
            .join("runtime")
            .is_dir()
            || dir.join("Builds").join("Testing").is_dir()
    });
    if let Some(workspace) = workspace {
        let validation = workspace
            .join("staging")
            .join("team")
            .join("validation")
            .join("runtime");
        if validation.is_dir() {
            specs.push(("Workspace validation".to_owned(), validation, 5));
        }
        let subsystem = workspace
            .join("Source")
            .join("Subsystem")
            .join("nvidia-sdk");
        if subsystem.is_dir() {
            specs.push(("Subsystem NVIDIA".to_owned(), subsystem, 5));
        }
        let testing = workspace.join("Builds").join("Testing");
        if let Ok(entries) = fs::read_dir(&testing) {
            let mut builds: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
            builds.sort();
            for build in builds {
                let runtime = build.join("runtime");
                if runtime.is_dir() {
                    let label = build
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("Testing build");
                    specs.push((format!("Build {label}"), runtime, 5));
                }
            }
        }
    }
    specs
}

pub fn scan_sources(extra_paths: &[PathBuf]) -> ScanReport {
    let mut specs: Vec<(String, PathBuf, usize)> = default_scan_specs()
        .into_iter()
        .filter(|(_, path, _)| path.is_dir())
        .collect();
    for path in extra_paths {
        if !path.exists() {
            continue;
        }
        let label = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .map(|name| format!("Selected: {name}"))
            .unwrap_or_else(|| "Selected".to_owned());
        specs.push((label, path.clone(), 5));
    }
    scan_specs(specs)
}

fn scan_specs(specs: Vec<(String, PathBuf, usize)>) -> ScanReport {
    let mut seen_roots: HashSet<String> = HashSet::new();
    let mut root_reports: Vec<ScanRoot> = Vec::new();
    let mut hash_map: HashMap<String, Vec<(&'static Package, &'static Member)>> = HashMap::new();
    for package in PACKAGES {
        for member in package.members {
            hash_map
                .entry(member.sha256.to_ascii_lowercase())
                .or_default()
                .push((package, member));
        }
    }
    let mut top_members: HashMap<String, Vec<(&'static Package, &'static Member)>> = HashMap::new();
    for package in PACKAGES {
        for member in package.members {
            if !member.name.contains('/') && member.name.to_ascii_lowercase().ends_with(".dll") {
                top_members
                    .entry(member_basename(member.name))
                    .or_default()
                    .push((package, member));
            }
        }
    }

    let mut matched_by_pkg: HashMap<&'static str, Vec<ScanMatch>> = HashMap::new();
    let mut other_by_pkg: HashMap<&'static str, Vec<ScannedOtherVersion>> = HashMap::new();
    let mut record_file =
        |actual: &str,
         display_path: &str,
         file_name: &str,
         root_label: &str,
         other_by_pkg: &mut HashMap<&'static str, Vec<ScannedOtherVersion>>| {
            if let Some(candidates) = hash_map.get(actual) {
                for (package, member) in candidates {
                    matched_by_pkg
                        .entry(package.id)
                        .or_default()
                        .push(ScanMatch {
                            member: member.name.to_owned(),
                            path: display_path.to_owned(),
                            root: root_label.to_owned(),
                        });
                }
            } else {
                let base = member_basename(file_name);
                if let Some(candidates) = top_members.get(&base) {
                    for (package, member) in candidates {
                        let note = format!(
                            "{}: SHA-256 {} is a different version than the pinned {} ({}); not used by this package.",
                            file_name, actual, member.name, package.title
                        );
                        let entries = other_by_pkg.entry(package.id).or_default();
                        if !entries
                            .iter()
                            .any(|entry| entry.path == display_path && entry.sha256 == actual)
                        {
                            entries.push(ScannedOtherVersion {
                                package_id: package.id,
                                file_name: file_name.to_owned(),
                                path: display_path.to_owned(),
                                sha256: actual.to_owned(),
                                note,
                            });
                        }
                    }
                }
            }
        };

    for (label, path, depth) in specs {
        let canonical_key = fs::canonicalize(&path)
            .unwrap_or_else(|_| path.clone())
            .to_string_lossy()
            .to_ascii_lowercase();
        if !seen_roots.insert(canonical_key) {
            continue;
        }
        let mut files_scanned = 0usize;
        if path.is_dir() {
            let mut candidates = Vec::new();
            if collect_candidate_files(&path, depth, &mut candidates).is_err() {
                continue;
            }
            for file in candidates {
                let file_name = file
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("")
                    .to_owned();
                let size = fs::metadata(&file).map(|meta| meta.len()).unwrap_or(u64::MAX);
                if size > NR_MAX_MEMBER {
                    continue;
                }
                let Ok(actual) = hash_file_limit(&file, NR_MAX_MEMBER) else {
                    continue;
                };
                files_scanned += 1;
                let actual_lower = actual.to_ascii_lowercase();
                record_file(
                    &actual_lower,
                    &file.to_string_lossy(),
                    &file_name,
                    &label,
                    &mut other_by_pkg,
                );
            }
            root_reports.push(ScanRoot {
                label,
                path: path.to_string_lossy().into_owned(),
                files_scanned,
                kind: "folder",
            });
        } else if path.is_file() && is_zip_file(&path) {
            let Ok(file) = File::open(&path) else {
                continue;
            };
            let Ok(mut archive) = ZipArchive::new(file) else {
                continue;
            };
            let count = archive.len().min(MAX_SCAN_FILES);
            for index in 0..count {
                let (name, actual) = {
                    let Ok(mut entry) = archive.by_index(index) else {
                        continue;
                    };
                    if entry.is_dir() {
                        continue;
                    }
                    let name = entry.name().to_string();
                    if !is_candidate_name(&name) || entry.size() > NR_MAX_MEMBER {
                        continue;
                    }
                    let Ok(actual) = hash_limit(&mut entry, NR_MAX_MEMBER) else {
                        continue;
                    };
                    (name, actual)
                };
                files_scanned += 1;
                let actual_lower = actual.to_ascii_lowercase();
                let file_name = name
                    .rsplit('/')
                    .next()
                    .unwrap_or(&name)
                    .to_owned();
                record_file(
                    &actual_lower,
                    &format!("{}!{name}", path.display()),
                    &file_name,
                    &label,
                    &mut other_by_pkg,
                );
            }
            root_reports.push(ScanRoot {
                label,
                path: path.to_string_lossy().into_owned(),
                files_scanned,
                kind: "zip",
            });
        }
    }

    let mut packages = Vec::new();
    for package in PACKAGES {
        let mut matched = matched_by_pkg.remove(package.id).unwrap_or_default();
        let mut seen_members: HashSet<String> = HashSet::new();
        matched.retain(|entry| seen_members.insert(entry.member.to_ascii_lowercase()));
        matched.sort_by(|a, b| a.member.cmp(&b.member));
        let missing: Vec<String> = package
            .members
            .iter()
            .filter(|member| !seen_members.contains(&member.name.to_ascii_lowercase()))
            .map(|member| member.name.to_owned())
            .collect();
        let mut roots: Vec<String> = matched.iter().map(|entry| entry.root.clone()).collect();
        roots.sort();
        roots.dedup();
        let matched_count = matched.len();
        let other_versions = other_by_pkg.remove(package.id).unwrap_or_default();
        packages.push(ScannedPackage {
            id: package.id,
            title: package.title,
            matched,
            matched_count,
            member_count: package.members.len(),
            missing,
            other_versions,
            roots,
        });
    }
    ScanReport {
        roots: root_reports,
        packages,
    }
}

/* ============================================================================
 * Shader pack import
 * ========================================================================== */

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShaderPackImport {
    pub imported: usize,
    pub already_present: usize,
    pub skipped_foreign: usize,
    pub present: usize,
    pub total: usize,
    pub foreign: usize,
    pub missing: usize,
    pub dir: String,
}

fn dir_has_shipped_shader(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let path = entry.path();
        path.is_file()
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    crate::pcsetup::SHIPPED_SHADERS
                        .binary_search(&name.to_ascii_lowercase().as_str())
                        .is_ok()
                })
    })
}

pub fn shader_pack_source(source_dir: &Path) -> Result<PathBuf> {
    ensure!(
        source_dir.is_dir(),
        "Choose a folder containing a built shader-replace pack"
    );
    if dir_has_shipped_shader(source_dir) {
        return Ok(source_dir.to_path_buf());
    }
    let nested = source_dir.join("shader-replace");
    if nested.is_dir() && dir_has_shipped_shader(&nested) {
        return Ok(nested);
    }
    bail!(
        "No Subzki shipped shader files were found in {}. Choose a built shader-replace folder or a runtime folder that contains one.",
        source_dir.display()
    )
}

pub fn import_shader_pack(source_dir: &Path, dest_dir: &Path) -> Result<ShaderPackImport> {
    let source = shader_pack_source(source_dir)?;
    fs::create_dir_all(dest_dir)?;
    let mut entries: Vec<PathBuf> = fs::read_dir(&source)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect();
    entries.sort();
    let mut imported = 0usize;
    let mut already_present = 0usize;
    let mut skipped_foreign = 0usize;
    for path in entries {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if crate::pcsetup::SHIPPED_SHADERS
            .binary_search(&lower.as_str())
            .is_err()
        {
            skipped_foreign += 1;
            continue;
        }
        let destination = dest_dir.join(&lower);
        if destination.exists() {
            already_present += 1;
            continue;
        }
        let mut input = File::open(&path).with_context(|| format!("Opening {}", path.display()))?;
        let mut temp = NamedTempFile::new_in(dest_dir)?;
        let bytes = std::io::copy(&mut (&mut input).take(MAX_MEMBER + 1), &mut temp)?;
        ensure!(
            bytes <= MAX_MEMBER,
            "{} exceeds the shader import size limit",
            path.display()
        );
        temp.as_file().sync_all()?;
        match temp.persist_noclobber(&destination) {
            Ok(_) => imported += 1,
            Err(error) if error.error.kind() == ErrorKind::AlreadyExists => already_present += 1,
            Err(error) => return Err(error.error).with_context(|| {
                format!("Copying {} into {}", name, dest_dir.display())
            }),
        }
    }
    let audit = crate::pcsetup::audit_shader_replace(dest_dir);
    let total = crate::pcsetup::SHIPPED_SHADERS.len();
    Ok(ShaderPackImport {
        imported,
        already_present,
        skipped_foreign,
        present: audit.vodka_files,
        total,
        foreign: audit.foreign_files.len(),
        missing: audit.missing_files.len(),
        dir: dest_dir.to_string_lossy().into_owned(),
    })
}

/// Resolves an allowlisted runtime/component link URL directly from the
/// canonical package metadata in `runtimes.rs` so URLs are never duplicated.
pub fn link_url(key: &str) -> Option<&'static str> {
    let ids = PACKAGES
        .iter()
        .map(|package| package.id)
        .chain([LATEWARP_ID, SHADER_PACK_ID, BCPACK_ID]);
    for id in ids {
        let meta = meta_for(id);
        if let Some(link) = meta.links.iter().find(|link| link.key == key) {
            return Some(link.url);
        }
    }
    None
}

#[cfg(test)]
pub fn link_keys() -> Vec<&'static str> {
    let mut keys = Vec::new();
    let ids = PACKAGES
        .iter()
        .map(|package| package.id)
        .chain([LATEWARP_ID, SHADER_PACK_ID, BCPACK_ID]);
    for id in ids {
        let meta = meta_for(id);
        keys.extend(meta.links.iter().map(|link| link.key));
    }
    keys.sort_unstable();
    keys.dedup();
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_creates_nested_runtime_directories() {
        let temp = tempfile::tempdir().unwrap();
        let member = Member::new(
            "dlssg_sm86/backend/sample.dll",
            "",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        );
        let staged = stage(&b"abc"[..], temp.path(), &member).unwrap();
        commit(temp.path(), vec![(&member, staged)]).unwrap();
        assert_eq!(
            fs::read(temp.path().join(member.name)).unwrap().as_slice(),
            b"abc"
        );
    }

    #[test]
    fn invalid_runtime_file_never_replaces_an_installed_file() {
        let temp = tempfile::tempdir().unwrap();
        let old = temp.path().join("sample.dll");
        fs::write(&old, "original").unwrap();
        let member = Member::new(
            "sample.dll",
            "",
            "d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e",
        );
        assert!(stage("modified".as_bytes(), temp.path(), &member).is_err());
        assert_eq!(fs::read_to_string(old).unwrap(), "original");
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    }

    #[test]
    fn catalog_exposes_components_and_metadata() {
        let items = list(None, None);
        let ids: Vec<&str> = items.iter().map(|item| item.id).collect();
        assert_eq!(
            items
                .iter()
                .filter(|item| item.action == "download" && !item.optional)
                .count(),
            10
        );
        for id in ["dlss-nr", "dlss-latewarp", "shader-pack", "bcpack"] {
            assert!(ids.contains(&id), "{id}");
        }
        let package = lookup(LATEWARP_ID).unwrap();
        assert_eq!(package.title, "NVIDIA Reflex 2 Frame Warp 310.7");
        assert_eq!(package.folder, "dlss");
        assert_eq!(package.members.len(), 1);
        let member = &package.members[0];
        assert_eq!(member.name, "nvngx_latewarp.dll");
        assert_eq!(member.in_archive, "nvngx_latewarp.dll");
        assert_eq!(
            member.sha256,
            "4cd075c1602458f731480db39c8c84965fb15c36e77c5ecc3304a6c199a893d2"
        );
        assert!(matches!(
            package.source,
            Source::Files { base }
                if base == "https://github.com/skuza-oss/vodka-runtimes/releases/download/latewarp-310.7"
        ));
        let latewarp = items.iter().find(|item| item.id == "dlss-latewarp").unwrap();
        assert_eq!(latewarp.action, "download");
        assert!(latewarp.optional);
        assert_eq!(latewarp.links.len(), 4);
        assert!(latewarp.links.iter().any(|link| {
            link.key == "latewarp-release"
                && link.url == "https://github.com/skuza-oss/vodka-runtimes/releases/tag/latewarp-310.7"
        }));
        assert!(latewarp.licence.contains("not redistributable"));
        assert!(latewarp.redistribution.contains("On-demand"));
        assert!(latewarp.redistribution.contains("never bundled"));
        let note = latewarp.note.unwrap();
        assert!(note.contains("Tequila 0.3.0"), "{note}");
        assert!(note.contains("manual"), "{note}");
        assert_eq!(
            items.iter().filter(|item| item.id == LATEWARP_ID).count(),
            1
        );
        let bcpack = items.iter().find(|item| item.id == "bcpack").unwrap();
        assert_eq!(bcpack.action, "info");
        assert!(bcpack.note.unwrap().contains("unresolved"));
        let shader = items.iter().find(|item| item.id == "shader-pack").unwrap();
        assert_eq!(shader.action, "local");
        assert_eq!(shader.total, Some(195));
        let nr = PACKAGES.iter().find(|package| package.id == "dlss-nr").unwrap();
        assert_eq!(download_limit(nr), NR_ARCHIVE_SIZE);
        assert_eq!(member_limit(nr), NR_MAX_MEMBER);
        assert_eq!(nr.members.len(), 2);
        // Every locked package carries a licence and redistribution label.
        for package in PACKAGES {
            let meta = meta_for(package.id);
            assert!(!meta.licence.is_empty(), "{}", package.id);
            assert!(!meta.redistribution.is_empty(), "{}", package.id);
        }
    }

    #[test]
    fn package_license_members_match_vodka_script_pins() {
        let agility = lookup("agility").unwrap();
        assert!(agility.members.iter().any(|member| member.name == "LICENSE-CODE.txt"));
        let dlss = lookup("dlss").unwrap();
        assert!(dlss.members.iter().any(|member| member.name == "LICENSE.txt"));
        let fsr = lookup("fsr").unwrap();
        assert!(fsr.members.iter().any(|member| member.name == "LICENSE.md"));
        let streamline = lookup("streamline").unwrap();
        assert_eq!(streamline.members.len(), 10);
        for name in [
            "license.txt",
            "3rd-party-licenses.md",
            "nvngx_dlss.license.txt",
            "reflex.license.txt",
        ] {
            assert!(streamline.members.iter().any(|member| member.name == name), "{name}");
        }
    }

    #[test]
    fn shader_pack_status_reports_partial_and_complete() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("shader-replace");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(crate::pcsetup::SHIPPED_SHADERS[0]), b"shader").unwrap();
        fs::write(dir.join(".shader-pack-version"), b"foreign").unwrap();
        let partial = shader_pack_status(Some(temp.path()), None);
        assert_eq!(partial.status, State::Partial);
        assert_eq!(partial.present, Some(1));
        assert_eq!(partial.total, Some(195));
        assert_eq!(partial.foreign, Some(1));
        assert_eq!(partial.missing.len(), 194);
        assert!(partial.fingerprint.is_some());

        fs::remove_file(dir.join(".shader-pack-version")).unwrap();
        for name in crate::pcsetup::SHIPPED_SHADERS.iter().skip(1) {
            fs::write(dir.join(name), b"shader").unwrap();
        }
        let complete = shader_pack_status(Some(temp.path()), None);
        assert_eq!(complete.status, State::Verified);
        assert_eq!(complete.present, Some(195));
        assert_eq!(complete.foreign, Some(0));
        assert!(complete.missing.is_empty());
    }

    #[test]
    fn shader_pack_import_copies_only_shipped_names_and_preserves_files() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source-pack");
        let dest = temp.path().join("shader-replace");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&dest).unwrap();
        let names = &crate::pcsetup::SHIPPED_SHADERS[..3];
        for name in names {
            fs::write(source.join(name), format!("new-{name}")).unwrap();
        }
        fs::write(source.join("foreign.dxil"), b"foreign").unwrap();
        fs::write(source.join(".shader-pack-version"), b"1").unwrap();
        fs::write(dest.join(names[0]), b"original").unwrap();
        fs::write(dest.join("keep-extra.dxil"), b"keep").unwrap();

        let report = import_shader_pack(&source, &dest).unwrap();
        assert_eq!(report.imported, 2);
        assert_eq!(report.already_present, 1);
        assert_eq!(report.skipped_foreign, 2);
        assert_eq!(report.present, 3);
        assert_eq!(report.foreign, 1);
        assert_eq!(report.missing, 192);
        assert_eq!(fs::read(dest.join(names[0])).unwrap(), b"original");
        assert!(dest.join(names[1]).is_file());
        assert!(dest.join(names[2]).is_file());
        assert!(!dest.join("foreign.dxil").exists());
        assert!(dest.join("keep-extra.dxil").is_file());
        assert!(source.join("foreign.dxil").is_file());

        // A runtime root containing shader-replace/ is accepted too.
        let runtime_root = temp.path().join("runtime");
        fs::create_dir_all(runtime_root.join("shader-replace")).unwrap();
        for name in crate::pcsetup::SHIPPED_SHADERS {
            fs::write(runtime_root.join("shader-replace").join(name), b"built").unwrap();
        }
        let full_dest = temp.path().join("full");
        let report = import_shader_pack(&runtime_root, &full_dest).unwrap();
        assert_eq!(report.imported, 195);
        assert_eq!(report.present, 195);
        assert_eq!(report.missing, 0);
    }

    #[test]
    fn latewarp_detection_matches_runtime_search_and_reports_hash() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("runtime");
        fs::create_dir_all(root.join("dlss")).unwrap();
        fs::write(root.join("dlss").join(LATEWARP_NAME), b"latewarp-bytes").unwrap();
        let found = find_latewarp(&root, &[], None).unwrap();
        assert_eq!(found, root.join("dlss").join(LATEWARP_NAME));
        assert!(find_latewarp(&temp.path().join("empty"), &[], None).is_none());

        let env_dir = temp.path().join("env-dir");
        fs::create_dir_all(&env_dir).unwrap();
        fs::write(env_dir.join(LATEWARP_NAME), b"latewarp-env").unwrap();
        assert_eq!(
            find_latewarp(&root, &[env_dir.clone()], None).unwrap(),
            env_dir.join(LATEWARP_NAME)
        );
        assert_eq!(
            find_latewarp(&root, &[env_dir.join(LATEWARP_NAME)], None).unwrap(),
            env_dir.join(LATEWARP_NAME)
        );

        let ota = temp.path().join("ota");
        let nested = ota.join("a").join("b").join("c");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join(LATEWARP_NAME), b"ota-bytes").unwrap();
        let empty_root = temp.path().join("no-runtime");
        fs::create_dir_all(&empty_root).unwrap();
        assert_eq!(
            find_latewarp(&empty_root, &[], Some(&ota)).unwrap(),
            nested.join(LATEWARP_NAME)
        );
    }

    #[test]
    fn latewarp_list_reports_optional_pinned_download_missing() {
        let temp = tempfile::tempdir().unwrap();
        let status = latewarp_status(Some(temp.path()));
        assert_eq!(status.status, State::Missing);
        assert_eq!(status.action, "download");
        assert!(status.optional);
        assert_eq!(status.id, LATEWARP_ID);
        assert_eq!(status.missing, vec![LATEWARP_NAME.to_owned()]);
        assert!(status.found_path.is_none());
        let items = list(Some(temp.path()), None);
        assert_eq!(
            items.iter().filter(|item| item.id == LATEWARP_ID).count(),
            1
        );
        assert_eq!(
            items
                .iter()
                .filter(|item| item.action == "download" && !item.optional)
                .count(),
            10
        );
    }

    #[test]
    fn latewarp_status_detects_other_locations_and_flags_dlss_mismatch() {
        let temp = tempfile::tempdir().unwrap();
        let detected_root = temp.path().join("detected");
        fs::create_dir_all(detected_root.join("streamline")).unwrap();
        fs::write(
            detected_root.join("streamline").join(LATEWARP_NAME),
            b"latewarp-streamline",
        )
        .unwrap();
        let detected = latewarp_status(Some(&detected_root));
        assert_eq!(detected.status, State::Detected);
        assert!(detected.optional);
        assert_eq!(detected.action, "download");
        assert!(
            detected
                .found_path
                .as_deref()
                .is_some_and(|path| path.ends_with(LATEWARP_NAME))
        );

        let mismatch_root = temp.path().join("mismatch");
        fs::create_dir_all(mismatch_root.join("dlss")).unwrap();
        fs::write(
            mismatch_root.join("dlss").join(LATEWARP_NAME),
            b"not-the-pinned-dll",
        )
        .unwrap();
        let mismatch = latewarp_status(Some(&mismatch_root));
        assert_eq!(mismatch.status, State::Installed);
        assert_eq!(mismatch.mismatched, vec![LATEWARP_NAME.to_owned()]);
        assert!(mismatch.missing.is_empty());
        assert!(mismatch.found_sha256.is_some());
    }

    #[test]
    fn nr_status_requires_both_files_and_bcpack_is_runtime_bundled() {
        let temp = tempfile::tempdir().unwrap();
        let items = list(Some(temp.path()), None);
        let nr = items.iter().find(|item| item.id == "dlss-nr").unwrap();
        assert_eq!(nr.status, State::Missing);
        assert_eq!(nr.missing.len(), 2);
        assert!(nr.missing.iter().any(|name| name == "dlss/nvngx_dlssnr.dll"));
        assert!(
            nr.missing
                .iter()
                .any(|name| name == "dlss-nr-compat/nvngx_dlssnr.dll")
        );
        let bcpack = items.iter().find(|item| item.id == "bcpack").unwrap();
        assert_eq!(bcpack.status, State::Bundled);
        assert_eq!(bcpack.action, "info");
        let no_root = list(None, None);
        let bcpack = no_root.iter().find(|item| item.id == "bcpack").unwrap();
        assert_eq!(bcpack.status, State::Missing);
    }

    #[test]
    fn scan_reports_other_versions_and_import_accepts_folders_and_zip() {
        let temp = tempfile::tempdir().unwrap();
        let scan_dir = temp.path().join("scan");
        fs::create_dir_all(scan_dir.join("D3D12")).unwrap();
        fs::write(scan_dir.join("SDL3.dll"), b"newer-sdl").unwrap();
        fs::write(scan_dir.join("D3D12").join("D3D12Core.dll"), b"older-agility").unwrap();
        let report = scan_specs(vec![("test".to_owned(), scan_dir.clone(), 5)]);
        assert_eq!(report.roots.len(), 1);
        assert_eq!(report.roots[0].files_scanned, 2);
        let sdl = report.packages.iter().find(|pkg| pkg.id == "sdl").unwrap();
        assert_eq!(sdl.matched_count, 0);
        assert!(!sdl.other_versions.is_empty());
        let agility = report.packages.iter().find(|pkg| pkg.id == "agility").unwrap();
        assert!(!agility.other_versions.is_empty());

        // Backend folder/ZIP import must fail with an honest "different version"
        // message instead of a bare hash mismatch; matching logic itself uses pins.
        let temp2 = tempfile::tempdir().unwrap();
        let root = temp2.path().join("runtime");
        fs::create_dir_all(&root).unwrap();
        let err = import_package(&root, "sdl", &[scan_dir.join("SDL3.dll")], &|_| {})
            .unwrap_err();
        let text = format!("{err:#}");
        assert!(text.contains("different version"), "{text}");
        assert!(text.contains("SDL3.dll"), "{text}");
    }

    #[test]
    fn validation_runtime_pack_is_complete_when_workspace_fixture_exists() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let validation = manifest_dir.join("../../../validation/runtime");
        if !validation.is_dir() {
            return;
        }
        let items = list(Some(&validation), None);
        let shader = items.iter().find(|item| item.id == "shader-pack").unwrap();
        assert_eq!(shader.status, State::Verified);
        assert_eq!(shader.present, Some(195));
        assert_eq!(shader.foreign, Some(0));
        let latewarp = items.iter().find(|item| item.id == LATEWARP_ID).unwrap();
        assert_eq!(latewarp.status, State::Verified, "validation runtime should verify pinned latewarp");
        assert_eq!(
            latewarp.found_sha256.as_deref(),
            Some("4cd075c1602458f731480db39c8c84965fb15c36e77c5ecc3304a6c199a893d2")
        );
        assert!(
            latewarp
                .found_path
                .as_deref()
                .is_some_and(|path| path.ends_with(LATEWARP_NAME))
        );
        let report = scan_specs(vec![("validation".to_owned(), validation.clone(), 5)]);
        let dlss = report.packages.iter().find(|pkg| pkg.id == "dlss").unwrap();
        let dlss_rr = report.packages.iter().find(|pkg| pkg.id == "dlss-rr").unwrap();
        assert!(dlss.matched_count >= 1, "validation runtime should match DLSS");
        assert!(dlss_rr.matched_count >= 1, "validation runtime should match DLSS RR");
        let latewarp_scan = report
            .packages
            .iter()
            .find(|pkg| pkg.id == LATEWARP_ID)
            .unwrap();
        assert_eq!(latewarp_scan.matched_count, 1);
        assert!(report.packages.iter().all(|pkg| pkg.member_count >= 1));

        let source = validation.join("dlss").join(LATEWARP_NAME);
        let temp = tempfile::tempdir().unwrap();
        import_package(temp.path(), LATEWARP_ID, &[source], &|_| {}).unwrap();
        let imported = status(temp.path(), lookup(LATEWARP_ID).unwrap());
        assert_eq!(imported.status, State::Verified);
        assert!(temp.path().join("dlss").join(LATEWARP_NAME).is_file());
        let row = list(Some(temp.path()), None)
            .into_iter()
            .find(|item| item.id == LATEWARP_ID)
            .unwrap();
        assert_eq!(row.status, State::Verified);
        assert!(row.mismatched.is_empty());
    }

    #[test]
    fn default_sources_detect_local_vodka_and_victory_when_present() {
        let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
            return;
        };
        let has_vodka = local.join("VODKA").is_dir();
        let has_victory_fsr = local.join("victory").join("amd-fidelityfx").is_dir();
        if !has_vodka && !has_victory_fsr {
            return;
        }
        let report = scan_sources(&[]);
        if has_vodka {
            let sdl = report.packages.iter().find(|pkg| pkg.id == "sdl").unwrap();
            assert_eq!(sdl.matched_count, sdl.member_count, "VODKA SDL3 + licence should match");
            assert!(sdl.roots.iter().any(|root| root == "VODKA"));
            let mfg = report.packages.iter().find(|pkg| pkg.id == "mfg").unwrap();
            assert_eq!(mfg.matched_count, mfg.member_count);
            let agility = report.packages.iter().find(|pkg| pkg.id == "agility").unwrap();
            assert!(agility.matched_count >= 2);
            let streamline = report.packages.iter().find(|pkg| pkg.id == "streamline").unwrap();
            assert!(streamline.matched_count >= 6);
            let dlss = report.packages.iter().find(|pkg| pkg.id == "dlss").unwrap();
            assert!(dlss.matched_count >= 1);
        }
        if has_victory_fsr {
            let fsr = report.packages.iter().find(|pkg| pkg.id == "fsr").unwrap();
            assert!(fsr.matched_count >= 3, "victory FSR files should match");
        }
    }

    #[test]
    fn local_vodka_shader_pack_is_reported_partial_when_present() {
        let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
            return;
        };
        let vodka = local.join("VODKA");
        if !vodka.join("shader-replace").is_dir() {
            return;
        }
        let status = shader_pack_status(Some(&vodka), None);
        assert_eq!(status.status, State::Partial);
        assert_eq!(status.present, Some(163));
        assert_eq!(status.total, Some(195));
        assert_eq!(status.missing.len(), 32);
        assert_eq!(status.foreign, Some(0));
    }

    #[test]
    fn real_fsr_folder_and_zip_import_verify_when_fixtures_exist() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let folder = manifest.join(
            "../../../../../Builds/Testing/Xiaohu-v1.9.14/runtime/amd-sdk/FidelityFX/bin",
        );
        if folder.is_dir() {
            let temp = tempfile::tempdir().unwrap();
            import_package(temp.path(), "fsr", &[folder], &|_| {}).unwrap();
            let fsr = lookup("fsr").unwrap();
            let current = status(temp.path(), fsr);
            assert_eq!(current.status, State::Verified, "{:?} {:?}", current.missing, current.mismatched);
            assert!(temp.path().join("fsr").join("LICENSE.md").is_file());
        }
        let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
            return;
        };
        let zip = profile.join("Downloads").join("larp-v1.3.1-rc.2-windows-FULL.zip");
        if zip.is_file() {
            let temp = tempfile::tempdir().unwrap();
            import_package(temp.path(), "fsr", &[zip], &|_| {}).unwrap();
            let fsr = lookup("fsr").unwrap();
            let current = status(temp.path(), fsr);
            assert_eq!(current.missing, vec!["LICENSE.md".to_owned()]);
            assert!(current.mismatched.is_empty());
            assert!(temp.path().join("fsr").join("amd_fidelityfx_loader_dx12.dll").is_file());
        }
    }
}
