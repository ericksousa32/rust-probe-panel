//! Structure of the sidebar navigation tree.

/// Navigable panel section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Summary,
    Cpu,
    Memory,
    Board,
    Storage,
    Gpu,
    Network,
    Os,
    Sensors,
    Benchmarks,
    Stress,
}

impl Section {
    pub fn label(self) -> &'static str {
        match self {
            Section::Summary => "Summary",
            Section::Cpu => "CPU",
            Section::Memory => "Memory",
            Section::Board => "Motherboard/BIOS",
            Section::Storage => "Storage",
            Section::Gpu => "GPU",
            Section::Network => "Network",
            Section::Os => "OS/Kernel",
            Section::Sensors => "Sensors",
            Section::Benchmarks => "Benchmarks",
            Section::Stress => "Stress",
        }
    }

    /// Synonyms accepted by the search besides the label.
    pub fn keywords(self) -> &'static [&'static str] {
        match self {
            Section::Summary => &["overview", "dashboard"],
            Section::Cpu => &["processor", "cores", "threads"],
            Section::Memory => &["ram", "dimm", "swap"],
            Section::Board => &["mainboard", "bios", "uefi", "dmi", "smbios"],
            Section::Storage => &["disk", "drive", "ssd", "nvme", "sata"],
            Section::Gpu => &["graphics", "video card", "display adapter"],
            Section::Network => &["ethernet", "wi-fi", "wifi", "nic"],
            Section::Os => &["system", "kernel", "distro", "linux"],
            Section::Sensors => &["temperature", "fan", "voltage", "hwmon"],
            Section::Benchmarks => &["performance", "bench"],
            Section::Stress => &["stability", "load", "burn-in"],
        }
    }
}

/// Tree group. Groups without a title show their sections at the root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NavGroup {
    pub title: Option<&'static str>,
    pub sections: &'static [Section],
}

/// Full tree, in display order.
pub const TREE: &[NavGroup] = &[
    NavGroup {
        title: None,
        sections: &[Section::Summary],
    },
    NavGroup {
        title: Some("Hardware"),
        sections: &[
            Section::Cpu,
            Section::Memory,
            Section::Board,
            Section::Storage,
            Section::Gpu,
            Section::Network,
        ],
    },
    NavGroup {
        title: Some("Software"),
        sections: &[Section::Os],
    },
    NavGroup {
        title: Some("Monitoring"),
        sections: &[Section::Sensors],
    },
    NavGroup {
        title: Some("Tests"),
        sections: &[Section::Benchmarks, Section::Stress],
    },
];
