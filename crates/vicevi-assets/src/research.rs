//! Strictly read-only Research / Experimental binary dissectors for ViceVI.
//! Never writes or repacks unverified formats (`read_only` is always `true`).

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResearchField {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResearchSection {
    pub title: String,
    pub summary: String,
    pub fields: Vec<ResearchField>,
    pub hex_sample: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResearchReport {
    pub format_id: String,
    pub confidence: String,
    pub read_only: bool,
    pub byte_len: usize,
    pub magic_hex: String,
    pub entropy: f64,
    pub warnings: Vec<String>,
    pub sections: Vec<ResearchSection>,
    pub raw_strings: Vec<String>,
}

fn rd16(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
fn rd32(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
fn rd32_be(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
fn rd64(b: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?))
}

fn hex_sample(bytes: &[u8], max_bytes: usize) -> String {
    bytes
        .iter()
        .take(max_bytes)
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn shannon_entropy(data: &[u8]) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    let mut counts = [0usize; 256];
    for &b in data {
        counts[b as usize] += 1;
    }
    let len = data.len() as f64;
    let mut h = 0.0f64;
    for c in counts {
        if c > 0 {
            let p = c as f64 / len;
            h -= p * p.log2();
        }
    }
    h
}

fn extract_ascii_strings(data: &[u8], max_count: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut run = Vec::with_capacity(64);
    let scan = &data[..data.len().min(256 * 1024)];

    for &b in scan.iter().chain(std::iter::once(&0u8)) {
        if (0x20..=0x7E).contains(&b) {
            if run.len() < 120 {
                run.push(b);
            }
        } else {
            if run.len() >= 4 {
                if let Ok(s) = std::str::from_utf8(&run) {
                    let trimmed = s.trim();
                    if trimmed.len() >= 4 && seen.insert(trimmed.to_string()) {
                        out.push(trimmed.to_string());
                        if out.len() >= max_count {
                            break;
                        }
                    }
                }
            }
            run.clear();
        }
    }
    out
}

fn field(label: impl Into<String>, value: impl Into<String>) -> ResearchField {
    ResearchField {
        label: label.into(),
        value: value.into(),
    }
}

/// Produce a strictly read-only diagnostic report for any decoded RAGE 9 asset payload.
pub fn inspect_research(kind: &str, data: &[u8], virtual_size: usize) -> ResearchReport {
    let magic_hex = hex_sample(data, 16);
    let entropy = (shannon_entropy(data) * 100.0).round() / 100.0;
    let raw_strings = extract_ascii_strings(data, 32);
    let mut warnings = vec![
        "Read-only diagnostic view: writing or repacking unverified formats is disabled."
            .to_string(),
    ];
    let mut sections = Vec::new();

    let (format_id, confidence) = if data.starts_with(b"PSIN") || kind == "metadata_psin" {
        dissect_psin(data, &mut sections, &mut warnings);
        ("PSIN (PSO v122)", "partial")
    } else if data.starts_with(b"KB2") || kind == "video_bk2" {
        dissect_bk2(data, &mut sections, &mut warnings);
        ("BK2 (Bink 2 Video)", "research")
    } else if data.starts_with(b"SGD5") || kind == "shader" || kind == "shader_sgd5" {
        dissect_sgd5(data, &mut sections, &mut warnings);
        ("SGD5 (Shader Group)", "research")
    } else if kind == "script" || kind == "script_zscript" || data.starts_with(b"RSC7") {
        dissect_zscript(data, virtual_size, &mut sections, &mut warnings);
        ("zscript (Script Container)", "research")
    } else if data.starts_with(b"ADAT") || data.starts_with(b"TADA") || kind == "audio_awc" {
        dissect_awc(data, &mut sections, &mut warnings);
        ("AWC (Audio Wave Container)", "partial")
    } else if kind == "drawable"
        || kind == "drawable_dict"
        || kind == "model_drawable"
        || kind == "model_drawable_dict"
    {
        dissect_drawable(
            data,
            virtual_size,
            kind.contains("dict"),
            &mut sections,
            &mut warnings,
        );
        ("RAGE 9 Drawable (.zdr/.zdd)", "partial")
    } else if kind == "collision" {
        dissect_collision(data, virtual_size, &mut sections, &mut warnings);
        ("RAGE 9 Collision Bounds (.zbn/.zbd)", "partial")
    } else {
        dissect_generic(data, &mut sections);
        ("Generic Binary", "unverified")
    };

    ResearchReport {
        format_id: format_id.to_string(),
        confidence: confidence.to_string(),
        read_only: true,
        byte_len: data.len(),
        magic_hex,
        entropy,
        warnings,
        sections,
        raw_strings,
    }
}

fn dissect_psin(data: &[u8], sections: &mut Vec<ResearchSection>, warnings: &mut Vec<String>) {
    let mut off = 0usize;
    let mut idx = 0usize;
    while off + 8 <= data.len() && idx < 32 {
        let tag_bytes = &data[off..off + 4];
        let tag = String::from_utf8_lossy(tag_bytes).into_owned();
        let len_be = rd32_be(data, off + 4).unwrap_or(0) as usize;
        if len_be < 8
            || !tag_bytes
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b' ')
        {
            warnings.push(format!(
                "IFF chain ended or hit non-tag bytes at offset 0x{off:X}."
            ));
            break;
        }
        let end = off.saturating_add(len_be).min(data.len());
        let body = &data[(off + 8).min(end)..end];
        let status = match tag.as_str() {
            "PSIN" | "LSCH" | "LENM" => "verified",
            "LSNS" | "LGID" | "LRSC" | "CHKS" => "unverified_read_only",
            _ => "unknown_chunk",
        };
        if status != "verified" {
            warnings.push(format!(
                "Chunk '{tag}' is {status}; PSIN binary write stays disabled."
            ));
        }
        sections.push(ResearchSection {
            title: format!("IFF Chunk {tag}"),
            summary: format!("offset 0x{off:X}, length {len_be} B ({status})"),
            fields: vec![
                field("FourCC", tag),
                field("Offset", format!("0x{off:X}")),
                field("Length (BE)", format!("{len_be} bytes")),
                field("Status", status),
                field(
                    "Truncated",
                    if off.saturating_add(len_be) > data.len() {
                        "yes"
                    } else {
                        "no"
                    },
                ),
            ],
            hex_sample: Some(hex_sample(body, 128)),
        });
        // PSIN root header wraps nested chunks directly at +8 in PSO containers.
        if off == 0 && tag_bytes == b"PSIN" {
            off += 8;
        } else {
            off = off.saturating_add(len_be);
        }
        idx += 1;
    }
    if sections.is_empty() {
        dissect_generic(data, sections);
    }
}

fn dissect_bk2(data: &[u8], sections: &mut Vec<ResearchSection>, warnings: &mut Vec<String>) {
    let sig = String::from_utf8_lossy(data.get(0..4).unwrap_or(&[])).into_owned();
    let file_size = rd32(data, 4).unwrap_or(0);
    let frames = rd32(data, 8).unwrap_or(0);
    let largest_frame = rd32(data, 12).unwrap_or(0);
    let width = rd32(data, 20).unwrap_or(0);
    let height = rd32(data, 24).unwrap_or(0);
    let fps_num = rd32(data, 28).unwrap_or(0);
    let fps_den = rd32(data, 32).unwrap_or(0);
    let flags = rd32(data, 36).unwrap_or(0);
    let audio_tracks = rd32(data, 40).unwrap_or(0);
    let fps = if fps_den > 0 {
        format!(
            "{:.3} ({fps_num}/{fps_den})",
            fps_num as f64 / fps_den as f64
        )
    } else {
        "n/a".into()
    };
    if !data.starts_with(b"KB2") {
        warnings.push("Missing 'KB2' Bink 2 magic signature.".into());
    }
    sections.push(ResearchSection {
        title: "Bink 2 Header".into(),
        summary: format!("{width}x{height}, {frames} frames, {audio_tracks} audio track(s)"),
        fields: vec![
            field("Signature", sig),
            field(
                "Declared Size",
                format!("{} bytes", file_size.saturating_add(8)),
            ),
            field("Frames", frames.to_string()),
            field("Largest Frame", format!("{largest_frame} bytes")),
            field("Resolution", format!("{width} x {height}")),
            field("Frame Rate", fps),
            field("Video Flags", format!("0x{flags:08X}")),
            field("Audio Tracks", audio_tracks.to_string()),
        ],
        hex_sample: Some(hex_sample(data, 128)),
    });
}

fn dissect_sgd5(data: &[u8], sections: &mut Vec<ResearchSection>, warnings: &mut Vec<String>) {
    let magic = String::from_utf8_lossy(data.get(0..4).unwrap_or(&[])).into_owned();
    let v1 = rd32(data, 4).unwrap_or(0);
    let v2 = rd32(data, 8).unwrap_or(0);
    let v3 = rd32(data, 12).unwrap_or(0);
    let v4 = rd32(data, 16).unwrap_or(0);
    let v5 = rd32(data, 20).unwrap_or(0);
    warnings.push("SGD5 shader group layout is exploratory and strictly read-only.".into());
    sections.push(ResearchSection {
        title: "SGD5 Header".into(),
        summary: format!("{} bytes total", data.len()),
        fields: vec![
            field("Magic", magic),
            field("Word +0x04", format!("0x{v1:08X} ({v1})")),
            field("Word +0x08", format!("0x{v2:08X} ({v2})")),
            field("Word +0x0C", format!("0x{v3:08X} ({v3})")),
            field("Word +0x10", format!("0x{v4:08X} ({v4})")),
            field("Word +0x14", format!("0x{v5:08X} ({v5})")),
        ],
        hex_sample: Some(hex_sample(data, 128)),
    });
}

fn dissect_zscript(
    data: &[u8],
    virtual_size: usize,
    sections: &mut Vec<ResearchSection>,
    warnings: &mut Vec<String>,
) {
    let magic = String::from_utf8_lossy(data.get(0..4).unwrap_or(&[])).into_owned();
    let code_hint = rd32(data, 0x10).unwrap_or(0);
    let globals_hint = rd32(data, 0x18).unwrap_or(0);
    let natives_hint = rd32(data, 0x20).unwrap_or(0);
    warnings.push(
        "zscript bytecode layout is exploratory; decompilation/repacking is not enabled.".into(),
    );
    sections.push(ResearchSection {
        title: "Script Header Hints".into(),
        summary: format!("virtual={virtual_size} B, total={} B", data.len()),
        fields: vec![
            field("Magic / Prefix", magic),
            field("Virtual Size", format!("{virtual_size} bytes")),
            field("Total Size", format!("{} bytes", data.len())),
            field("Field +0x10", format!("0x{code_hint:08X} ({code_hint})")),
            field(
                "Field +0x18",
                format!("0x{globals_hint:08X} ({globals_hint})"),
            ),
            field(
                "Field +0x20",
                format!("0x{natives_hint:08X} ({natives_hint})"),
            ),
        ],
        hex_sample: Some(hex_sample(data, 128)),
    });
}

fn dissect_awc(data: &[u8], sections: &mut Vec<ResearchSection>, warnings: &mut Vec<String>) {
    let endian = if data.starts_with(b"TADA") {
        "big-endian (TADA)"
    } else if data.starts_with(b"ADAT") {
        "little-endian (ADAT)"
    } else {
        warnings.push("Unrecognized AWC magic (expected ADAT or TADA).".into());
        "unknown"
    };
    let flags = rd32(data, 4).unwrap_or(0);
    let stream_count = rd32(data, 8).unwrap_or(0);
    let header_end = rd32(data, 12).unwrap_or(0);
    sections.push(ResearchSection {
        title: "AWC Header".into(),
        summary: format!("{endian}, {stream_count} stream(s), header_end=0x{header_end:X}"),
        fields: vec![
            field("Endianness", endian),
            field("Flags", format!("0x{flags:08X}")),
            field("Streams", stream_count.to_string()),
            field("Header End", format!("0x{header_end:X}")),
        ],
        hex_sample: Some(hex_sample(data, 64)),
    });

    if data.starts_with(b"ADAT") {
        match crate::audio::AwcContainer::parse(data.to_vec()) {
            Ok(awc) => {
                for st in awc.streams.iter().take(16) {
                    let codec_label = match st.codec {
                        0x00 => "PCM16 (0x00)",
                        0x02 => "Fourier IR (0x02 — research)",
                        0x05 => "XMA2 (0x05 — research)",
                        0x0B => "Opus (0x0B)",
                        _ => "Unknown codec",
                    };
                    if matches!(st.codec, 0x02 | 0x05) {
                        warnings.push(format!(
                            "Stream #{} uses {codec_label}; raw format tag shown read-only.",
                            st.index
                        ));
                    }
                    let fmt_hex = st
                        .tags
                        .iter()
                        .find(|t| t.tag_type == 0x76 || t.tag_type == 0x48)
                        .and_then(|t| {
                            let s = t.offset as usize;
                            let e = s.saturating_add(t.size as usize).min(data.len());
                            data.get(s..e).map(|sl| hex_sample(sl, 96))
                        });
                    sections.push(ResearchSection {
                        title: format!("Stream #{} (ID 0x{:08X})", st.index, st.id),
                        summary: format!(
                            "{codec_label}, {} Hz, {} samples, {} tags",
                            st.sample_rate,
                            st.samples,
                            st.tags.len()
                        ),
                        fields: vec![
                            field("Codec", format!("{codec_label} (0x{:02X})", st.codec)),
                            field("Sample Rate", format!("{} Hz", st.sample_rate)),
                            field("Samples", st.samples.to_string()),
                            field("Loop Start", st.loop_start.to_string()),
                            field(
                                "Tags",
                                st.tags
                                    .iter()
                                    .map(|t| format!("0x{:02X}({}B)", t.tag_type, t.size))
                                    .collect::<Vec<_>>()
                                    .join(", "),
                            ),
                        ],
                        hex_sample: fmt_hex,
                    });
                }
            }
            Err(e) => warnings.push(format!("AWC container parse error: {e}")),
        }
    }
}

fn dissect_drawable(
    data: &[u8],
    virtual_size: usize,
    is_dict: bool,
    sections: &mut Vec<ResearchSection>,
    warnings: &mut Vec<String>,
) {
    let vsize = if virtual_size > 0 && virtual_size <= data.len() {
        virtual_size
    } else {
        data.len()
    };
    let virt = &data[..vsize];
    let mut fields = vec![
        field(
            "Kind",
            if is_dict {
                "Drawable Dictionary (.zdd)"
            } else {
                "Single Drawable (.zdr)"
            },
        ),
        field("Virtual Size", format!("{vsize} bytes")),
        field(
            "Physical Size",
            format!("{} bytes", data.len().saturating_sub(vsize)),
        ),
    ];
    let mut base_off = 0usize;
    if is_dict && virt.len() >= 0x40 {
        let values_ptr = rd64(virt, 0x30).unwrap_or(0);
        let count = rd16(virt, 0x38).unwrap_or(0);
        fields.push(field("Dict Values Ptr", format!("0x{values_ptr:016X}")));
        fields.push(field("Dict Count", count.to_string()));
        if let Some(arr_off) = values_ptr.checked_sub(0x5000_0000).map(|v| v as usize) {
            if let Some(first_ptr) = rd64(virt, arr_off) {
                if let Some(first_off) = first_ptr.checked_sub(0x5000_0000).map(|v| v as usize) {
                    base_off = first_off;
                }
            }
        }
    }

    let shader_group_ptr = rd64(virt, base_off + 0x10).unwrap_or(0);
    fields.push(field(
        "Shader Group Ptr (+0x10)",
        format!("0x{shader_group_ptr:016X}"),
    ));
    sections.push(ResearchSection {
        title: "Drawable Header & Shader Group".into(),
        summary: format!("base_off=0x{base_off:X}, shader_group=0x{shader_group_ptr:X}"),
        fields,
        hex_sample: Some(hex_sample(virt.get(base_off..).unwrap_or(&[]), 128)),
    });

    for (lod_idx, ptr_off) in [0x50usize, 0x58, 0x60, 0x68].into_iter().enumerate() {
        let ptr = rd64(virt, base_off + ptr_off).unwrap_or(0);
        if ptr == 0 {
            sections.push(ResearchSection {
                title: format!("LOD{lod_idx} Group (+0x{ptr_off:02X})"),
                summary: "absent (null pointer)".into(),
                fields: vec![field("Pointer", "0x0")],
                hex_sample: None,
            });
            continue;
        }
        let mut lfields = vec![field("Pointer", format!("0x{ptr:016X}"))];
        let mut summary = format!("ptr 0x{ptr:016X}");
        if let Some(lo) = ptr.checked_sub(0x5000_0000).map(|v| v as usize) {
            if lo + 12 <= virt.len() {
                let models_ptr = rd64(virt, lo).unwrap_or(0);
                let model_count = rd16(virt, lo + 8).unwrap_or(0) as usize;
                lfields.push(field("Models Ptr", format!("0x{models_ptr:016X}")));
                lfields.push(field("Model Count", model_count.to_string()));
                let mut total_geoms = 0usize;
                let mut strides = Vec::new();
                if let Some(mo_arr) = models_ptr.checked_sub(0x5000_0000).map(|v| v as usize) {
                    for mi in 0..model_count.min(32) {
                        if let Some(m_ptr) = rd64(virt, mo_arr + mi * 8) {
                            if let Some(mo) = m_ptr.checked_sub(0x5000_0000).map(|v| v as usize) {
                                let g_ptr_arr = rd64(virt, mo + 0x08).unwrap_or(0);
                                let g_cnt = rd16(virt, mo + 0x10).unwrap_or(0) as usize;
                                total_geoms += g_cnt;
                                if let Some(ga) =
                                    g_ptr_arr.checked_sub(0x5000_0000).map(|v| v as usize)
                                {
                                    for gi in 0..g_cnt.min(16) {
                                        if let Some(gp) = rd64(virt, ga + gi * 8) {
                                            if let Some(go) =
                                                gp.checked_sub(0x5000_0000).map(|v| v as usize)
                                            {
                                                if let Some(vbp) = rd64(virt, go + 0x08) {
                                                    if let Some(vbo) = vbp
                                                        .checked_sub(0x5000_0000)
                                                        .map(|v| v as usize)
                                                    {
                                                        if let Some(stride) = rd16(virt, vbo + 0x08)
                                                        {
                                                            strides.push(format!("{stride}B"));
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                lfields.push(field("Total Geometries", total_geoms.to_string()));
                if !strides.is_empty() {
                    lfields.push(field("Vertex Strides", strides.join(", ")));
                }
                summary = format!("{model_count} model(s), {total_geoms} geom(s)");
            } else {
                warnings.push(format!(
                    "LOD{lod_idx} pointer 0x{ptr:X} out of virtual block bounds."
                ));
            }
        }
        sections.push(ResearchSection {
            title: format!("LOD{lod_idx} Group (+0x{ptr_off:02X})"),
            summary,
            fields: lfields,
            hex_sample: None,
        });
    }
}

fn dissect_collision(
    data: &[u8],
    virtual_size: usize,
    sections: &mut Vec<ResearchSection>,
    warnings: &mut Vec<String>,
) {
    let vsize = if virtual_size > 0 && virtual_size <= data.len() {
        virtual_size
    } else {
        data.len()
    };
    let virt = &data[..vsize];
    let raw_type = virt.get(0x10).copied().unwrap_or(0xFF);
    let radius = virt
        .get(0x14..0x18)
        .and_then(|s| s.try_into().ok())
        .map(f32::from_le_bytes)
        .unwrap_or(0.0);
    let margin = virt
        .get(0x2C..0x30)
        .and_then(|s| s.try_into().ok())
        .map(f32::from_le_bytes)
        .unwrap_or(0.0);
    let child_count = rd16(virt, 0x98).unwrap_or(0);
    let ptr_70 = rd64(virt, 0x70).unwrap_or(0);
    let ptr_78 = rd64(virt, 0x78).unwrap_or(0);
    let ptr_88 = rd64(virt, 0x88).unwrap_or(0);
    let flags = virt.get(0x11).copied().unwrap_or(0);

    warnings.push(
        "Collision bounds (.zbn/.zbd) are read-only; unverified retail body records degrade to AABB wireframe."
            .into(),
    );
    sections.push(ResearchSection {
        title: "phBound Header".into(),
        summary: format!(
            "type=0x{raw_type:02X}, flags=0x{flags:02X}, radius={radius:.3}, children={child_count}"
        ),
        fields: vec![
            field("Virtual Size", format!("{vsize} bytes")),
            field(
                "Physical Size",
                format!("{} bytes", data.len().saturating_sub(vsize)),
            ),
            field("Type Byte (+0x10)", format!("0x{raw_type:02X}")),
            field("Flags (+0x11)", format!("0x{flags:02X}")),
            field("Radius (+0x14)", format!("{radius:.4}")),
            field("Margin (+0x2C)", format!("{margin:.4}")),
            field("Bounds Ptr (+0x70)", format!("0x{ptr_70:016X}")),
            field("Matrices Ptr (+0x78)", format!("0x{ptr_78:016X}")),
            field("AABBs Ptr (+0x88)", format!("0x{ptr_88:016X}")),
            field("Count (+0x98)", child_count.to_string()),
        ],
        hex_sample: Some(hex_sample(virt, 160)),
    });
}

fn dissect_generic(data: &[u8], sections: &mut Vec<ResearchSection>) {
    let q = data.len() / 4;
    let mut fields = vec![
        field("Size", format!("{} bytes", data.len())),
        field(
            "Overall Entropy",
            format!("{:.3} bits/byte", shannon_entropy(data)),
        ),
    ];
    if q > 0 {
        for i in 0..4 {
            let start = i * q;
            let end = if i == 3 { data.len() } else { (i + 1) * q };
            fields.push(field(
                format!("Quadrant {} Entropy", i + 1),
                format!("{:.3} bits/byte", shannon_entropy(&data[start..end])),
            ));
        }
    }
    sections.push(ResearchSection {
        title: "Binary Profile".into(),
        summary: format!("{} bytes, 4-quadrant entropy", data.len()),
        fields,
        hex_sample: Some(hex_sample(data, 256)),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::AwcContainer;
    use crate::model::drawable::build_synthetic_zdr;

    #[test]
    fn research_dissects_psin_bk2_sgd5_awc_zdr_and_generic() {
        // PSIN
        let mut psin = Vec::new();
        psin.extend_from_slice(b"PSIN");
        psin.extend_from_slice(&24u32.to_be_bytes());
        psin.extend_from_slice(b"LSNS");
        psin.extend_from_slice(&16u32.to_be_bytes());
        psin.extend_from_slice(&[0xAB; 8]);
        let r_psin = inspect_research("metadata_psin", &psin, 0);
        assert!(r_psin.read_only);
        assert!(r_psin.format_id.contains("PSIN"));
        assert!(r_psin.sections.iter().any(|s| s.title.contains("LSNS")));

        // BK2
        let mut bk2 = vec![0u8; 48];
        bk2[0..4].copy_from_slice(b"KB2j");
        bk2[4..8].copy_from_slice(&1000u32.to_le_bytes());
        bk2[8..12].copy_from_slice(&120u32.to_le_bytes());
        bk2[20..24].copy_from_slice(&1920u32.to_le_bytes());
        bk2[24..28].copy_from_slice(&1080u32.to_le_bytes());
        bk2[28..32].copy_from_slice(&60u32.to_le_bytes());
        bk2[32..36].copy_from_slice(&1u32.to_le_bytes());
        bk2[40..44].copy_from_slice(&2u32.to_le_bytes());
        let r_bk2 = inspect_research("video_bk2", &bk2, 0);
        assert!(r_bk2.format_id.contains("BK2"));
        assert!(r_bk2.sections[0].summary.contains("1920x1080"));

        // SGD5
        let mut sgd = vec![0u8; 32];
        sgd[0..4].copy_from_slice(b"SGD5");
        let r_sgd = inspect_research("shader", &sgd, 0);
        assert!(r_sgd.format_id.contains("SGD5"));

        // AWC (valid container)
        let pcm = vec![0i16; 256];
        let awc_bytes = AwcContainer::build_synthetic_pcm(1, 48000, &pcm);
        let r_awc = inspect_research("audio_awc", &awc_bytes, 0);
        assert!(r_awc.format_id.contains("AWC"));
        assert!(r_awc.sections.len() >= 2);

        // ZDR
        let (virt, phys) = build_synthetic_zdr("demo_prop");
        let vsize = virt.len();
        let mut zdr_bytes = virt;
        zdr_bytes.extend_from_slice(&phys);
        let r_zdr = inspect_research("drawable", &zdr_bytes, vsize);
        assert!(r_zdr.format_id.contains("Drawable"));
        assert!(r_zdr.sections.iter().any(|s| s.title.contains("LOD0")));

        // Generic fallback with ASCII string
        let mut gen = b"NOISE\x00\x01hello_vicevi_string\x00\xFF".to_vec();
        gen.resize(64, 0x42);
        let r_gen = inspect_research("unknown", &gen, 0);
        assert_eq!(r_gen.format_id, "Generic Binary");
        assert!(r_gen.read_only);
        assert!(r_gen
            .raw_strings
            .iter()
            .any(|s| s.contains("hello_vicevi_string")));
    }
}
