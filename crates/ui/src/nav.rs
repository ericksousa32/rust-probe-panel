//! Estrutura da árvore de navegação lateral.

/// Seção navegável do painel.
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
            Section::Summary => "Resumo",
            Section::Cpu => "CPU",
            Section::Memory => "Memória",
            Section::Board => "Placa-mãe/BIOS",
            Section::Storage => "Armazenamento",
            Section::Gpu => "GPU",
            Section::Network => "Rede",
            Section::Os => "SO/Kernel",
            Section::Sensors => "Sensores",
            Section::Benchmarks => "Benchmarks",
            Section::Stress => "Estresse",
        }
    }

    /// Sinônimos aceitos pela busca além do rótulo.
    pub fn keywords(self) -> &'static [&'static str] {
        match self {
            Section::Summary => &["visão geral", "overview"],
            Section::Cpu => &["processador", "núcleos", "cores"],
            Section::Memory => &["ram", "dimm", "swap"],
            Section::Board => &["placa mãe", "motherboard", "bios", "dmi", "smbios"],
            Section::Storage => &["disco", "ssd", "nvme", "sata"],
            Section::Gpu => &["vídeo", "placa de vídeo", "graphics"],
            Section::Network => &["network", "ethernet", "wi-fi", "wifi"],
            Section::Os => &["sistema", "kernel", "distro", "linux"],
            Section::Sensors => &["temperatura", "ventoinha", "tensão", "hwmon"],
            Section::Benchmarks => &["desempenho", "bench"],
            Section::Stress => &["stress", "estabilidade", "carga"],
        }
    }
}

/// Grupo da árvore. Grupos sem título exibem as seções na raiz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NavGroup {
    pub title: Option<&'static str>,
    pub sections: &'static [Section],
}

/// Árvore completa, na ordem de exibição.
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
        title: Some("Monitoramento"),
        sections: &[Section::Sensors],
    },
    NavGroup {
        title: Some("Testes"),
        sections: &[Section::Benchmarks, Section::Stress],
    },
];
