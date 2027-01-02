//! Verified-only RAGE 9 asset decoders, previewers, exporters, and safe re-encoders.
//! Undocumented formats never guess binary layouts — they return `SpecCoverage::UnverifiedRaw`.

pub mod audio;
pub mod metadata;
pub mod model;
pub mod raw;
pub mod research;
pub mod texture;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AssetError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid format: {0}")]
    InvalidFormat(String),
    #[error("unsupported or unverified format: {0}")]
    Unverified(String),
    #[error("codec error: {0}")]
    Codec(String),
    #[error("XML error: {0}")]
    Xml(String),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsafe write refused: {0}")]
    WriteRefused(String),
}

pub type AssetResult<T> = Result<T, AssetError>;

/// High-level asset category used by indexing, search filters, and preview dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Archive,
    TextureDict,
    TextureStore,
    Drawable,
    DrawableDict,
    Fragment,
    MetadataPsin,
    MetadataRbf0,
    TextTable,
    XmlText,
    AudioAwc,
    VideoBk2,
    Script,
    Shader,
    Collision,
    MapData,
    Unknown,
}

impl AssetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::TextureDict => "texture_dict",
            Self::TextureStore => "texture_store",
            Self::Drawable => "drawable",
            Self::DrawableDict => "drawable_dict",
            Self::Fragment => "fragment",
            Self::MetadataPsin => "metadata_psin",
            Self::MetadataRbf0 => "metadata_rbf0",
            Self::TextTable => "text_table",
            Self::XmlText => "xml_text",
            Self::AudioAwc => "audio_awc",
            Self::VideoBk2 => "video_bk2",
            Self::Script => "script",
            Self::Shader => "shader",
            Self::Collision => "collision",
            Self::MapData => "map_data",
            Self::Unknown => "unknown",
        }
    }
}

/// Explicit specification confidence grade surfaced in the UI badge and API responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpecCoverage {
    Verified,
    Partial,
    UnverifiedRaw,
}

impl SpecCoverage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Partial => "partial",
            Self::UnverifiedRaw => "unverified_raw",
        }
    }
}

/// Classify an entry from its type id, resolved extension, and optional first bytes.
pub fn classify_asset(
    type_id: u8,
    ext: Option<&str>,
    head: Option<&[u8]>,
) -> (AssetKind, SpecCoverage) {
    if let Some(h) = head {
        if h.len() >= 4 {
            if &h[0..4] == b"9FPR" {
                return (AssetKind::Archive, SpecCoverage::Verified);
            }
            if &h[0..4] == b"RDS5" || &h[0..4] == b"ETPF" {
                return (AssetKind::TextureStore, SpecCoverage::Verified);
            }
            if &h[0..4] == b"ADAT" {
                return (AssetKind::AudioAwc, SpecCoverage::Verified);
            }
            if &h[0..4] == b"PSIN" {
                return (AssetKind::MetadataPsin, SpecCoverage::Partial);
            }
            if &h[0..4] == b"RBF0" {
                return (AssetKind::MetadataRbf0, SpecCoverage::Verified);
            }
            if &h[0..4] == b"KB2\0" || h.starts_with(b"KB2") {
                return (AssetKind::VideoBk2, SpecCoverage::UnverifiedRaw);
            }
            if h.len() >= 0x15 && &h[0x10..0x14] == b"0DRP" {
                if type_id == 111 {
                    return (AssetKind::TextTable, SpecCoverage::Verified);
                }
                return (AssetKind::MetadataPsin, SpecCoverage::Partial);
            }
            if (&h[0..4] == b"<?xm" || h.starts_with(b"<") || h.starts_with(b"{"))
                && std::str::from_utf8(h).is_ok()
            {
                return (AssetKind::XmlText, SpecCoverage::Verified);
            }
        }
    }

    match type_id {
        0 => (AssetKind::Archive, SpecCoverage::Verified),
        2 => (AssetKind::Drawable, SpecCoverage::Partial),
        3 => (AssetKind::Fragment, SpecCoverage::Partial),
        4 => (AssetKind::DrawableDict, SpecCoverage::Partial),
        5 => (AssetKind::TextureDict, SpecCoverage::Verified),
        6 | 7 => (AssetKind::Collision, SpecCoverage::Partial),
        11 => (AssetKind::MetadataPsin, SpecCoverage::Partial),
        73 | 74 => (AssetKind::MapData, SpecCoverage::UnverifiedRaw),
        89 => (AssetKind::Script, SpecCoverage::UnverifiedRaw),
        111 => (AssetKind::TextTable, SpecCoverage::Verified),
        _ => match ext.map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("rpf") => (AssetKind::Archive, SpecCoverage::Verified),
            Some("ttpf") | Some("etpf") => (AssetKind::TextureStore, SpecCoverage::Verified),
            Some("ztd") => (AssetKind::TextureDict, SpecCoverage::Verified),
            Some("zdr") => (AssetKind::Drawable, SpecCoverage::Partial),
            Some("zdd") => (AssetKind::DrawableDict, SpecCoverage::Partial),
            Some("zft") => (AssetKind::Fragment, SpecCoverage::Partial),
            Some("zbn") | Some("zbd") => (AssetKind::Collision, SpecCoverage::Partial),
            Some("awc") => (AssetKind::AudioAwc, SpecCoverage::Verified),
            Some("xml") | Some("meta") | Some("json") | Some("txt") | Some("cfg") => {
                (AssetKind::XmlText, SpecCoverage::Verified)
            }
            Some("bk2") => (AssetKind::VideoBk2, SpecCoverage::UnverifiedRaw),
            _ => (AssetKind::Unknown, SpecCoverage::UnverifiedRaw),
        },
    }
}

/// Unified preview envelope returned across CLI and Tauri IPC.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetPreview {
    pub kind: AssetKind,
    pub coverage: SpecCoverage,
    pub editable: bool,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<String>>,
    pub payload: PreviewPayload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PreviewPayload {
    Text {
        language: String,
        content: String,
        line_count: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        psin_stats: Option<metadata::psin::PsinResolutionStats>,
    },
    TextTable {
        entries: Vec<metadata::gxt::TextTableEntry>,
        groups: u32,
        string_pages: u32,
    },
    Textures {
        textures: Vec<TexturePreviewItem>,
        #[serde(default)]
        total_textures: usize,
        #[serde(default)]
        offset: usize,
        #[serde(default)]
        bcpack_missing: bool,
    },
    Model {
        summary: model::glb::ModelSummary,
        glb_base64: String,
    },
    Audio {
        streams: Vec<audio::awc::AwcStreamSummary>,
    },
    Raw {
        info: raw::RawInspection,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TexturePreviewItem {
    pub name: String,
    pub hash_hex: String,
    pub width: u32,
    pub height: u32,
    pub mips: u32,
    pub dxgi: u32,
    pub format_name: String,
    pub tile_mode: u32,
    pub png_base64: Option<String>,
    pub note: Option<String>,
}

/// Simple base64 encoder (avoids extra dependency).
pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}
