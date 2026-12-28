use serde::{Deserialize, Serialize};

/// Target GTA VI platform build profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlatformKind {
    XboxSeries,
    Ps5,
    PcFuture,
    SyntheticDemo,
}

impl PlatformKind {
    pub fn display_name(self) -> &'static str {
        match self {
            PlatformKind::XboxSeries => "Xbox Series X|S",
            PlatformKind::Ps5 => "PlayStation 5",
            PlatformKind::PcFuture => "PC (Upcoming)",
            PlatformKind::SyntheticDemo => "Synthetic Demo",
        }
    }
}

/// GPU texture tiling strategy per platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TilingKind {
    /// AMD RDNA2 / Gfx10 4 KiB S swizzle (Xbox Series dictionary mode 5, store modes 1..=3).
    Gfx10_4K,
    /// AMD RDNA2 / Gfx10 64 KiB S swizzle (Xbox Series store mode 0).
    Gfx10_64K,
    /// PS5 variant (placeholder until verified against real PS5 builds).
    Ps5Unverified,
    /// Linear (upcoming PC / synthetic).
    Linear,
}

/// Verified Xbox Series extension table for entry types 0x00..=0x12 (FORMAT.md).
pub const XBOX_SERIES_EXT_LOW: [&str; 19] = [
    "rpf", "zmf", "zdr", "zft", "zdd", "ztd", "zbn", "zbd", "zpd", "zbs", "zsd", "zmt", "zsc",
    "zcs", "zdatb", "zbdr", "zbdd", "zbft", "zvert",
];

/// Verified Xbox Series extension table for entry types 0x40..=0x73 (FORMAT.md).
/// Empty string means no entries / extension not mapped in row 0.
pub const XBOX_SERIES_EXT_HIGH: [&str; 52] = [
    "mrf",      // 64
    "cut",      // 65
    "gfx",      // 66
    "zcd",      // 67
    "zld",      // 68
    "zpmd",     // 69
    "zpm",      // 70
    "zed",      // 71
    "zpt",      // 72
    "zmap",     // 73
    "ztyp",     // 74
    "zch",      // 75
    "zldb",     // 76
    "zjd",      // 77
    "zad",      // 78
    "znv",      // 79
    "znvs",     // 80
    "zpl",      // 81
    "znd",      // 82
    "zvr",      // 83
    "zwr",      // 84
    "znh",      // 85
    "zfd",      // 86
    "zas",      // 87
    "zsm",      // 88
    "zscript",  // 89
    "zascript", // 90
    "zsma",     // 91
    "iasf",     // 92
    "zfc",      // 93
    "zlfc",     // 94
    "zcg",      // 95
    "zasd",     // 96
    "rdb",      // 97
    "zfbs",     // 98
    "zcps",     // 99
    "zsp",      // 100
    "ztsl",     // 101
    "zmmd",     // 102
    "zfid",     // 103
    "zmsk",     // 104
    "zhdat",    // 105
    "znmd",     // 106
    "zsmm",     // 107
    "zascd",    // 108
    "zrd",      // 109
    "zsmam",    // 110
    "zldbmt",   // 111
    "znmd",     // 112
    "zkit",     // 113
    "zcgc",     // 114
    "zcov",     // 115
];

/// Entry types that never carry a JOAAT-32 column (looked up by 64-bit Murmur3 only).
/// Verified across all 1,255,039 Xbox Series 1.0.2.1 entries (FORMAT.md).
pub const NO_JOAAT_TYPES: [u8; 15] = [
    0,   // rpf
    2,   // zdr
    3,   // zft
    4,   // zdd
    5,   // ztd
    6,   // zbn
    15,  // zbdr
    16,  // zbdd
    17,  // zbft
    18,  // zvert
    73,  // zmap
    79,  // znv
    88,  // zsm
    100, // zsp
    108, // zascd
];

/// Platform-specific metadata decoupling container logic from Xbox Series, PS5, or future PC.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformProfile {
    pub kind: PlatformKind,
    /// Expected header word at +0x18 (0x7A00 for Xbox Series, where high byte is `'z'`).
    pub archive_platform_tag: u16,
    /// Executable filename searched for runtime key extraction.
    pub executable_name: String,
    /// Default dictionary tiling mode.
    pub default_dict_tiling: TilingKind,
}

impl PlatformProfile {
    pub fn xbox_series() -> Self {
        Self {
            kind: PlatformKind::XboxSeries,
            archive_platform_tag: 0x7A00,
            executable_name: "game_scarlett_master.exe".to_string(),
            default_dict_tiling: TilingKind::Gfx10_4K,
        }
    }

    pub fn ps5() -> Self {
        Self {
            kind: PlatformKind::Ps5,
            archive_platform_tag: 0x7000, // 'p' << 8
            executable_name: "eboot.bin".to_string(),
            default_dict_tiling: TilingKind::Ps5Unverified,
        }
    }

    pub fn pc_future() -> Self {
        Self {
            kind: PlatformKind::PcFuture,
            archive_platform_tag: 0x7A00,
            executable_name: "GTA6.exe".to_string(),
            default_dict_tiling: TilingKind::Linear,
        }
    }

    pub fn synthetic_demo() -> Self {
        Self {
            kind: PlatformKind::SyntheticDemo,
            archive_platform_tag: 0x7A00,
            executable_name: "game_scarlett_master.exe".to_string(),
            default_dict_tiling: TilingKind::Gfx10_4K,
        }
    }

    pub fn for_kind(kind: PlatformKind) -> Self {
        match kind {
            PlatformKind::XboxSeries => Self::xbox_series(),
            PlatformKind::Ps5 => Self::ps5(),
            PlatformKind::PcFuture => Self::pc_future(),
            PlatformKind::SyntheticDemo => Self::synthetic_demo(),
        }
    }

    /// Resolve a numeric RPF9 entry type byte to its extension without a leading dot.
    /// Returns `None` for untyped (`0xFF`) or unrecognized type numbers.
    pub fn extension_for_type(&self, type_id: u8) -> Option<&'static str> {
        if type_id == 0xFF {
            return None;
        }
        if (type_id as usize) < XBOX_SERIES_EXT_LOW.len() {
            return Some(XBOX_SERIES_EXT_LOW[type_id as usize]);
        }
        if (0x40..=0x73).contains(&type_id) {
            return Some(XBOX_SERIES_EXT_HIGH[(type_id - 0x40) as usize]);
        }
        None
    }

    /// Reverse-lookup an extension (with or without leading dot, case-insensitive) to a type id.
    /// Also accepts row-1 (`i` prefix) and row-2 (`#` prefix) aliases per FORMAT.md.
    pub fn type_for_extension(&self, ext: &str) -> Option<u8> {
        let e = ext.trim_start_matches('.').to_ascii_lowercase();
        if e.is_empty() {
            return None;
        }
        let normalized = if let Some(rest) = e.strip_prefix('i') {
            format!("z{rest}")
        } else if let Some(rest) = e.strip_prefix('#') {
            format!("z{rest}")
        } else {
            e.clone()
        };

        for (idx, candidate) in XBOX_SERIES_EXT_LOW.iter().enumerate() {
            if *candidate == e || *candidate == normalized {
                return Some(idx as u8);
            }
        }
        for (idx, candidate) in XBOX_SERIES_EXT_HIGH.iter().enumerate() {
            if *candidate == e || *candidate == normalized {
                return Some(0x40 + idx as u8);
            }
        }
        None
    }

    /// Whether an entry of this type omits the JOAAT-32 column.
    pub fn omits_joaat(&self, type_id: u8) -> bool {
        NO_JOAAT_TYPES.contains(&type_id)
    }

    /// Whether the given header tag (`+0x18`) matches this platform.
    pub fn matches_archive_tag(&self, tag: u16) -> bool {
        tag == self.archive_platform_tag
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_round_trip() {
        let p = PlatformProfile::xbox_series();
        assert_eq!(p.extension_for_type(0), Some("rpf"));
        assert_eq!(p.extension_for_type(2), Some("zdr"));
        assert_eq!(p.extension_for_type(5), Some("ztd"));
        assert_eq!(p.extension_for_type(11), Some("zmt"));
        assert_eq!(p.extension_for_type(73), Some("zmap"));
        assert_eq!(p.extension_for_type(111), Some("zldbmt"));
        assert_eq!(p.extension_for_type(115), Some("zcov"));
        assert_eq!(p.extension_for_type(0xFF), None);

        assert_eq!(p.type_for_extension("ztd"), Some(5));
        assert_eq!(p.type_for_extension(".#td"), Some(5));
        assert_eq!(p.type_for_extension("itd"), Some(5));
        assert_eq!(p.type_for_extension("zmap"), Some(73));
        assert_eq!(p.type_for_extension("xml"), None);
    }
}
