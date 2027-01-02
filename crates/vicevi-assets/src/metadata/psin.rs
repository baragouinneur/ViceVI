//! Clean-room PSIN (PSO v122) binary-XML parser strictly following verified `docs/psin_format.md`.
//!
//! Parses `PSIN -> LSCH -> LENM -> LSNS -> LGID -> LRSC -> CHKS` IFF chain (BE section lengths),
//! `0xAA x 8` / `0xEE x 8` sentinels, `align16` block table, and `root_document` (`0xde396fe2`)
//! DOM tree. Unverified sections (`LSNS`, `LGID`, `LRSC`, `CHKS`) are surfaced explicitly;
//! binary re-serialization is refused when unverified sections exist (`SpecCoverage::Partial`).

use crate::{AssetError, AssetResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use vicevi_names::NameRegistry;

pub const ROOT_DOCUMENT_HASH: u32 = 0xDE39_6FE2;
const SENTINEL_AA: [u8; 8] = [0xAA; 8];
const SENTINEL_EE: [u8; 8] = [0xEE; 8];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PsinMember {
    pub name_hash: u32,
    pub offset: u32,
    pub type_code: u8,
    pub sub_type: u8,
    pub reference: u16,
    pub extra: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PsinStruct {
    pub name_hash: u32,
    pub signature: u32,
    pub size: u32,
    pub members: Vec<PsinMember>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PsinEnumValue {
    pub value: i64,
    pub name_hash: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PsinEnum {
    pub name_hash: u32,
    pub values: Vec<PsinEnumValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PsinDomNode {
    pub name_hash: u32,
    pub parent: u16,
    pub child: u16,
    pub sibling: u16,
    pub prev_sibling: u16,
    pub attr_start: u16,
    pub attr_count: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PsinDomAttr {
    pub name_hash: u32,
    pub value_hash: u32,
    pub raw_value: u32,
    pub attr_type: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PsinSectionSummary {
    pub tag: String,
    pub length: u32,
    pub verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PsinContainer {
    pub sections: Vec<PsinSectionSummary>,
    pub structs: Vec<PsinStruct>,
    pub enums: Vec<PsinEnum>,
    pub nodes: Vec<PsinDomNode>,
    pub attrs: Vec<PsinDomAttr>,
    pub vectors: Vec<[f32; 3]>,
    pub u64_hashes: Vec<u64>,
    pub has_unverified_sections: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PsinResolutionStats {
    pub total_hashes: usize,
    pub resolved_hashes: usize,
    pub auto_harvested_now: usize,
}

fn rd16(b: &[u8], o: usize) -> AssetResult<u16> {
    Ok(u16::from_le_bytes(
        b.get(o..o + 2)
            .ok_or_else(|| AssetError::InvalidFormat("PSIN truncated u16".into()))?
            .try_into()
            .unwrap(),
    ))
}

fn rd32(b: &[u8], o: usize) -> AssetResult<u32> {
    Ok(u32::from_le_bytes(
        b.get(o..o + 4)
            .ok_or_else(|| AssetError::InvalidFormat("PSIN truncated u32".into()))?
            .try_into()
            .unwrap(),
    ))
}

fn rd32_be(b: &[u8], o: usize) -> AssetResult<u32> {
    Ok(u32::from_be_bytes(
        b.get(o..o + 4)
            .ok_or_else(|| AssetError::InvalidFormat("PSIN truncated u32 BE".into()))?
            .try_into()
            .unwrap(),
    ))
}

fn rd64(b: &[u8], o: usize) -> AssetResult<u64> {
    Ok(u64::from_le_bytes(
        b.get(o..o + 8)
            .ok_or_else(|| AssetError::InvalidFormat("PSIN truncated u64".into()))?
            .try_into()
            .unwrap(),
    ))
}

#[inline]
fn align16(v: usize) -> usize {
    (v + 15) & !15
}

impl PsinContainer {
    pub fn parse(data: &[u8]) -> AssetResult<Self> {
        if data.len() < 8 || &data[0..4] != b"PSIN" {
            return Err(AssetError::InvalidFormat("missing PSIN magic".into()));
        }

        let mut cursor = 0usize;
        let mut sections = Vec::new();
        let mut psin_body: Option<&[u8]> = None;
        let mut structs = Vec::new();
        let mut enums = Vec::new();
        let mut has_unverified = false;

        while cursor + 8 <= data.len() {
            let tag_bytes = &data[cursor..cursor + 4];
            let tag = String::from_utf8_lossy(tag_bytes).to_string();
            let length = rd32_be(data, cursor + 4)? as usize;
            if length < 8 || cursor.checked_add(length).is_none_or(|e| e > data.len()) {
                return Err(AssetError::InvalidFormat(format!(
                    "PSIN section {tag} invalid length {length} at offset {cursor}"
                )));
            }
            let body = &data[cursor + 8..cursor + length];
            let verified = matches!(tag.as_str(), "PSIN" | "LSCH" | "LENM");
            if !verified {
                has_unverified = true;
            }
            sections.push(PsinSectionSummary {
                tag: tag.clone(),
                length: length as u32,
                verified,
            });
            match tag.as_str() {
                "PSIN" => psin_body = Some(body),
                "LSCH" => structs = parse_lsch(body)?,
                "LENM" => enums = parse_lenm(body)?,
                _ => {}
            }
            cursor += length;
        }

        let (nodes, attrs, vectors, u64_hashes) = if let Some(body) = psin_body {
            if structs.iter().any(|s| s.name_hash == ROOT_DOCUMENT_HASH) {
                parse_root_dom(body)?
            } else {
                (Vec::new(), Vec::new(), Vec::new(), Vec::new())
            }
        } else {
            (Vec::new(), Vec::new(), Vec::new(), Vec::new())
        };

        Ok(Self {
            sections,
            structs,
            enums,
            nodes,
            attrs,
            vectors,
            u64_hashes,
            has_unverified_sections: has_unverified,
        })
    }

    /// Collect all non-builtin 64-bit and 32-bit hashes referenced by this PSIN container.
    pub fn collect_hashes(&self) -> (HashSet<u64>, HashSet<u32>) {
        let mut h64 = HashSet::new();
        let mut hj = HashSet::new();
        for s in &self.structs {
            if s.name_hash != ROOT_DOCUMENT_HASH {
                hj.insert(s.name_hash);
            }
            for m in &s.members {
                hj.insert(m.name_hash);
            }
        }
        for e in &self.enums {
            hj.insert(e.name_hash);
            for v in &e.values {
                h64.insert(v.name_hash);
            }
        }
        for n in &self.nodes {
            if n.name_hash != ROOT_DOCUMENT_HASH {
                hj.insert(n.name_hash);
            }
        }
        for a in &self.attrs {
            hj.insert(a.name_hash);
            if a.attr_type == 0 {
                hj.insert(a.raw_value);
            } else if a.attr_type == 5 {
                if let Some(&h) = self.u64_hashes.get(a.raw_value as usize) {
                    h64.insert(h);
                }
            }
        }
        for &h in &self.u64_hashes {
            h64.insert(h);
        }
        (h64, hj)
    }

    /// Compute hash resolution coverage stats against an optional registry.
    pub fn resolution_stats(&self, names: Option<&NameRegistry>) -> PsinResolutionStats {
        let (h64, hj) = self.collect_hashes();
        let total_hashes = h64.len() + hj.len();
        let resolved_hashes = match names {
            Some(reg) => {
                h64.iter().filter(|h| reg.has_resolved_name64(**h)).count()
                    + hj.iter().filter(|h| reg.has_resolved_joaat(**h)).count()
            }
            None => 0,
        };
        PsinResolutionStats {
            total_hashes,
            resolved_hashes,
            auto_harvested_now: 0,
        }
    }

    /// Render the decoded DOM (or schema summary if non-DOM) to readable XML.
    pub fn to_xml(&self, names: Option<&NameRegistry>) -> String {
        const MAX_SCHEMA_ITEMS: usize = 256;
        let mut out = String::new();
        out.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
        if self.has_unverified_sections {
            let unv: Vec<&str> = self
                .sections
                .iter()
                .filter(|s| !s.verified)
                .map(|s| s.tag.as_str())
                .collect();
            out.push_str(&format!(
                "<!-- ViceVI read-only PSIN view (PARTIAL coverage; unverified sections: {}) -->\n",
                unv.join(", ")
            ));
        }

        if self.nodes.is_empty() {
            out.push_str(&format!(
                "<PsinContainer structs=\"{}\" enums=\"{}\">\n",
                self.structs.len(),
                self.enums.len()
            ));
            for s in self.structs.iter().take(MAX_SCHEMA_ITEMS) {
                let sname = resolve_hash(s.name_hash, names);
                if s.members.is_empty() {
                    out.push_str(&format!(
                        "  <Struct name=\"{sname}\" size=\"{}\" members=\"0\" signature=\"0x{:08x}\"/>\n",
                        s.size, s.signature
                    ));
                } else {
                    out.push_str(&format!(
                        "  <Struct name=\"{sname}\" size=\"{}\" members=\"{}\" signature=\"0x{:08x}\">\n",
                        s.size,
                        s.members.len(),
                        s.signature
                    ));
                    for m in s.members.iter().take(MAX_SCHEMA_ITEMS) {
                        let mname = resolve_hash(m.name_hash, names);
                        out.push_str(&format!(
                            "    <Member name=\"{mname}\" offset=\"0x{:x}\" type=\"{}\" subType=\"{}\"/>\n",
                            m.offset, m.type_code, m.sub_type
                        ));
                    }
                    if s.members.len() > MAX_SCHEMA_ITEMS {
                        out.push_str(&format!(
                            "    <!-- {} more members omitted -->\n",
                            s.members.len() - MAX_SCHEMA_ITEMS
                        ));
                    }
                    out.push_str("  </Struct>\n");
                }
            }
            if self.structs.len() > MAX_SCHEMA_ITEMS {
                out.push_str(&format!(
                    "  <!-- {} more structs omitted -->\n",
                    self.structs.len() - MAX_SCHEMA_ITEMS
                ));
            }
            for e in self.enums.iter().take(MAX_SCHEMA_ITEMS) {
                let ename = resolve_hash(e.name_hash, names);
                if e.values.is_empty() {
                    out.push_str(&format!("  <Enum name=\"{ename}\" values=\"0\"/>\n"));
                } else {
                    out.push_str(&format!(
                        "  <Enum name=\"{ename}\" values=\"{}\">\n",
                        e.values.len()
                    ));
                    for v in e.values.iter().take(MAX_SCHEMA_ITEMS) {
                        let vname = resolve_hash64(v.name_hash, names);
                        out.push_str(&format!(
                            "    <Value name=\"{vname}\" value=\"{}\"/>\n",
                            v.value
                        ));
                    }
                    if e.values.len() > MAX_SCHEMA_ITEMS {
                        out.push_str(&format!(
                            "    <!-- {} more values omitted -->\n",
                            e.values.len() - MAX_SCHEMA_ITEMS
                        ));
                    }
                    out.push_str("  </Enum>\n");
                }
            }
            if self.enums.len() > MAX_SCHEMA_ITEMS {
                out.push_str(&format!(
                    "  <!-- {} more enums omitted -->\n",
                    self.enums.len() - MAX_SCHEMA_ITEMS
                ));
            }
            out.push_str("</PsinContainer>\n");
            return out;
        }

        self.render_node(0, 0, names, &mut out);
        out
    }

    fn render_node(
        &self,
        idx: usize,
        depth: usize,
        names: Option<&NameRegistry>,
        out: &mut String,
    ) {
        if depth > 64 {
            out.push_str(&format!(
                "{}<!-- depth cap reached -->\n",
                "  ".repeat(depth)
            ));
            return;
        }
        let Some(node) = self.nodes.get(idx) else {
            return;
        };
        let indent = "  ".repeat(depth);
        let tag = resolve_hash(node.name_hash, names);
        out.push_str(&format!("{indent}<{tag}"));

        let a_start = node.attr_start as usize;
        let a_end = a_start
            .saturating_add(node.attr_count as usize)
            .min(self.attrs.len());
        for attr in &self.attrs[a_start..a_end] {
            let k = resolve_hash(attr.name_hash, names);
            let v = self.format_attr_value(attr, names);
            out.push_str(&format!(" {k}=\"{}\"", xml_escape(&v)));
        }

        if node.child == 0xFFFF {
            out.push_str("/>\n");
        } else {
            out.push_str(">\n");
            let mut cur = node.child;
            let mut guard = 0usize;
            while cur != 0xFFFF && guard < self.nodes.len() {
                self.render_node(cur as usize, depth + 1, names, out);
                cur = self
                    .nodes
                    .get(cur as usize)
                    .map(|n| n.sibling)
                    .unwrap_or(0xFFFF);
                guard += 1;
            }
            out.push_str(&format!("{indent}</{tag}>\n"));
        }
    }

    fn format_attr_value(&self, attr: &PsinDomAttr, names: Option<&NameRegistry>) -> String {
        match attr.attr_type {
            0 => resolve_hash(attr.raw_value, names),
            1 => self
                .vectors
                .get(attr.raw_value as usize)
                .map(|v| format!("{}, {}, {}", v[0], v[1], v[2]))
                .unwrap_or_else(|| format!("vec[{}]", attr.raw_value)),
            2 => format!("{}", f32::from_bits(attr.raw_value)),
            3 => format!("{}", attr.raw_value as i32),
            4 => {
                if attr.raw_value != 0 {
                    "true".into()
                } else {
                    "false".into()
                }
            }
            5 => self
                .u64_hashes
                .get(attr.raw_value as usize)
                .map(|&h| resolve_hash64(h, names))
                .unwrap_or_else(|| format!("hash64[{}]", attr.raw_value)),
            other => format!("type{other}:0x{:08x}", attr.raw_value),
        }
    }

    /// Build a minimal valid synthetic PSIN (PSO v122) DOM binary without unverified sections
    /// for unit and integration testing.
    pub fn build_synthetic_dom(
        root_name_hash: u32,
        attrs: &[(u32, u32, u8)], // (name_hash, raw_value, attr_type)
        vectors: &[[f32; 3]],
        u64_hashes: &[u64],
    ) -> Vec<u8> {
        // Block 0: root_document (80 bytes = 5 atArrays)
        // Block 1: attributes (16 * N)
        // Block 2: vectors (12 * V)
        // Block 3: u64_hashes (8 * H)
        // Block 4: nodes (16 * 1)
        let mut blk_headers = Vec::new();
        let mut blk_payloads: Vec<Vec<u8>> = Vec::new();

        let attr_bytes: Vec<u8> = attrs
            .iter()
            .flat_map(|&(nh, rv, at)| {
                let mut b = [0u8; 16];
                b[0..4].copy_from_slice(&nh.to_le_bytes());
                b[8..12].copy_from_slice(&rv.to_le_bytes());
                b[12] = at;
                b
            })
            .collect();
        let vec_bytes: Vec<u8> = vectors
            .iter()
            .flat_map(|v| {
                let mut b = [0u8; 12];
                b[0..4].copy_from_slice(&v[0].to_le_bytes());
                b[4..8].copy_from_slice(&v[1].to_le_bytes());
                b[8..12].copy_from_slice(&v[2].to_le_bytes());
                b
            })
            .collect();
        let hash_bytes: Vec<u8> = u64_hashes.iter().flat_map(|h| h.to_le_bytes()).collect();
        let mut node_bytes = [0u8; 16];
        node_bytes[0..4].copy_from_slice(&root_name_hash.to_le_bytes());
        node_bytes[4..6].copy_from_slice(&0xFFFFu16.to_le_bytes()); // parent
        node_bytes[6..8].copy_from_slice(&0xFFFFu16.to_le_bytes()); // child
        node_bytes[8..10].copy_from_slice(&0xFFFFu16.to_le_bytes()); // sibling
        node_bytes[10..12].copy_from_slice(&0xFFFFu16.to_le_bytes()); // prev_sibling
        node_bytes[12..14].copy_from_slice(&0u16.to_le_bytes()); // attr_start
        node_bytes[14] = attrs.len() as u8;

        let mut root_blk = vec![0u8; 80];
        let write_at_array = |buf: &mut [u8], off: usize, count: u32, block_1based: u64| {
            buf[off..off + 4].copy_from_slice(&count.to_le_bytes());
            if count > 0 {
                buf[off + 8..off + 16].copy_from_slice(&block_1based.to_le_bytes());
            }
        };
        write_at_array(&mut root_blk, 0x00, attrs.len() as u32, 2);
        write_at_array(&mut root_blk, 0x10, 0, 0);
        write_at_array(&mut root_blk, 0x20, vectors.len() as u32, 3);
        write_at_array(&mut root_blk, 0x30, u64_hashes.len() as u32, 4);
        write_at_array(&mut root_blk, 0x40, 1, 5);

        for (th, bytes) in [
            (ROOT_DOCUMENT_HASH, root_blk),
            (0x1111_1111u32, attr_bytes),
            (0x2222_2222u32, vec_bytes),
            (0x3333_3333u32, hash_bytes),
            (0x4444_4444u32, node_bytes.to_vec()),
        ] {
            blk_headers.push((th, bytes.len() as u32));
            blk_payloads.push(bytes);
        }

        // PSIN body: header table + alignment pad to file offset align16(8 + N*16) + aligned blocks.
        let mut psin_body = Vec::new();
        for (th, sz) in &blk_headers {
            psin_body.extend_from_slice(&th.to_le_bytes());
            psin_body.extend_from_slice(&sz.to_le_bytes());
            psin_body.extend_from_slice(&SENTINEL_AA);
        }
        let data_start = align16(8 + blk_headers.len() * 16) - 8;
        psin_body.resize(data_start, 0);
        for payload in blk_payloads {
            let start = psin_body.len();
            psin_body.extend_from_slice(&payload);
            let next_start = align16(8 + start + payload.len()) - 8;
            psin_body.resize(next_start, 0);
        }

        // LSCH section declaring root_document (0xDE396FE2) with 0 members.
        let mut lsch_body = vec![0u8; 32];
        lsch_body[0..4].copy_from_slice(&ROOT_DOCUMENT_HASH.to_le_bytes());
        lsch_body[0x10..0x18].copy_from_slice(&SENTINEL_AA);
        lsch_body[0x18..0x1C].copy_from_slice(&80u32.to_le_bytes());

        let mut out = Vec::new();
        let emit_sec = |buf: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]| {
            buf.extend_from_slice(tag);
            buf.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
            buf.extend_from_slice(body);
        };
        emit_sec(&mut out, b"PSIN", &psin_body);
        emit_sec(&mut out, b"LSCH", &lsch_body);
        out
    }
}

fn parse_lsch(body: &[u8]) -> AssetResult<Vec<PsinStruct>> {
    let mut headers = Vec::new();
    let mut off = 0usize;
    while off + 32 <= body.len() {
        if body[off + 0x10..off + 0x18] != SENTINEL_AA {
            break;
        }
        let name_hash = rd32(body, off)?;
        let signature = rd32(body, off + 4)?;
        let size = rd32(body, off + 0x18)?;
        let member_count = rd16(body, off + 0x1E)? as usize;
        headers.push((name_hash, signature, size, member_count));
        off += 32;
    }

    let mut structs = Vec::with_capacity(headers.len());
    for (name_hash, signature, size, mcount) in headers {
        let need = mcount
            .checked_mul(16)
            .ok_or_else(|| AssetError::InvalidFormat("LSCH member count overflow".into()))?;
        if need > body.len().saturating_sub(off) {
            return Err(AssetError::InvalidFormat(
                "LSCH member table truncated".into(),
            ));
        }
        let mut members = Vec::with_capacity(mcount);
        for _ in 0..mcount {
            members.push(PsinMember {
                name_hash: rd32(body, off)?,
                offset: rd32(body, off + 4)?,
                type_code: body[off + 8],
                sub_type: body[off + 9],
                reference: rd16(body, off + 10)?,
                extra: rd32(body, off + 12)?,
            });
            off += 16;
        }
        structs.push(PsinStruct {
            name_hash,
            signature,
            size,
            members,
        });
    }
    Ok(structs)
}

fn parse_lenm(body: &[u8]) -> AssetResult<Vec<PsinEnum>> {
    let mut headers = Vec::new();
    let mut off = 0usize;
    while off + 24 <= body.len() {
        if body[off + 0x08..off + 0x10] != SENTINEL_EE {
            break;
        }
        let name_hash = rd32(body, off)?;
        let value_count = rd32(body, off + 0x10)? as usize;
        headers.push((name_hash, value_count));
        off += 24;
    }
    let mut enums = Vec::with_capacity(headers.len());
    for (name_hash, vcount) in headers {
        let need = vcount
            .checked_mul(16)
            .ok_or_else(|| AssetError::InvalidFormat("LENM value count overflow".into()))?;
        if need > body.len().saturating_sub(off) {
            return Err(AssetError::InvalidFormat(
                "LENM value table truncated".into(),
            ));
        }
        let mut values = Vec::with_capacity(vcount);
        for _ in 0..vcount {
            values.push(PsinEnumValue {
                value: rd64(body, off)? as i64,
                name_hash: rd64(body, off + 8)?,
            });
            off += 16;
        }
        enums.push(PsinEnum { name_hash, values });
    }
    Ok(enums)
}

type PsinRootDomTuple = (Vec<PsinDomNode>, Vec<PsinDomAttr>, Vec<[f32; 3]>, Vec<u64>);

fn parse_root_dom(body: &[u8]) -> AssetResult<PsinRootDomTuple> {
    let mut blk_headers = Vec::new();
    let mut off = 0usize;
    while off + 16 <= body.len() {
        if body[off + 8..off + 16] != SENTINEL_AA {
            break;
        }
        blk_headers.push((rd32(body, off)?, rd32(body, off + 4)? as usize));
        off += 16;
    }
    if blk_headers.is_empty() {
        return Ok((Vec::new(), Vec::new(), Vec::new(), Vec::new()));
    }

    // Per docs/psin_format.md: file-offset 16-aligned blocks (PSIN body starts at file offset 8).
    let mut cursor = align16(8 + blk_headers.len() * 16) - 8;
    let mut blocks: Vec<(u32, &[u8])> = Vec::with_capacity(blk_headers.len());
    for (th, size) in blk_headers {
        let end = cursor
            .checked_add(size)
            .ok_or_else(|| AssetError::InvalidFormat("PSIN block overflow".into()))?;
        let slice = body
            .get(cursor..end)
            .ok_or_else(|| AssetError::InvalidFormat("PSIN block out of bounds".into()))?;
        blocks.push((th, slice));
        cursor = align16(8 + end) - 8;
    }

    let Some((_, root)) = blocks.iter().find(|(th, _)| *th == ROOT_DOCUMENT_HASH) else {
        return Ok((Vec::new(), Vec::new(), Vec::new(), Vec::new()));
    };
    if root.len() < 80 {
        return Err(AssetError::InvalidFormat(
            "PSIN root_document shorter than 80 bytes".into(),
        ));
    }

    let read_pool = |pool_off: usize| -> AssetResult<(u32, &[u8])> {
        let count = rd32(root, pool_off)?;
        if count == 0 {
            return Ok((0, &[]));
        }
        let pref = rd64(root, pool_off + 8)?;
        let blk_1based = (pref & 0xFFF) as usize;
        if blk_1based == 0 || blk_1based > blocks.len() {
            return Err(AssetError::InvalidFormat(format!(
                "invalid PSIN pool_ref block index {blk_1based}"
            )));
        }
        let byte_off = (pref >> 20) as usize;
        let blk = blocks[blk_1based - 1].1;
        let slice = blk.get(byte_off..).ok_or_else(|| {
            AssetError::InvalidFormat("PSIN pool_ref offset out of bounds".into())
        })?;
        Ok((count, slice))
    };

    let (attr_n, attr_buf) = read_pool(0x00)?;
    let (vec_n, vec_buf) = read_pool(0x20)?;
    let (hash_n, hash_buf) = read_pool(0x30)?;
    let (node_n, node_buf) = read_pool(0x40)?;

    let attr_bytes = (attr_n as usize)
        .checked_mul(16)
        .ok_or_else(|| AssetError::InvalidFormat("PSIN attr count overflow".into()))?;
    if attr_bytes > attr_buf.len() {
        return Err(AssetError::InvalidFormat("PSIN attr pool truncated".into()));
    }
    let mut attrs = Vec::with_capacity(attr_n as usize);
    for i in 0..attr_n as usize {
        let o = i * 16;
        attrs.push(PsinDomAttr {
            name_hash: rd32(attr_buf, o)?,
            value_hash: rd32(attr_buf, o + 4)?,
            raw_value: rd32(attr_buf, o + 8)?,
            attr_type: attr_buf[o + 12],
        });
    }

    let vec_bytes = (vec_n as usize)
        .checked_mul(12)
        .ok_or_else(|| AssetError::InvalidFormat("PSIN vector count overflow".into()))?;
    if vec_bytes > vec_buf.len() {
        return Err(AssetError::InvalidFormat(
            "PSIN vector pool truncated".into(),
        ));
    }
    let mut vectors = Vec::with_capacity(vec_n as usize);
    for i in 0..vec_n as usize {
        let o = i * 12;
        vectors.push([
            f32::from_bits(rd32(vec_buf, o)?),
            f32::from_bits(rd32(vec_buf, o + 4)?),
            f32::from_bits(rd32(vec_buf, o + 8)?),
        ]);
    }

    let hash_bytes = (hash_n as usize)
        .checked_mul(8)
        .ok_or_else(|| AssetError::InvalidFormat("PSIN hash count overflow".into()))?;
    if hash_bytes > hash_buf.len() {
        return Err(AssetError::InvalidFormat("PSIN hash pool truncated".into()));
    }
    let mut u64_hashes = Vec::with_capacity(hash_n as usize);
    for i in 0..hash_n as usize {
        u64_hashes.push(rd64(hash_buf, i * 8)?);
    }

    let node_bytes = (node_n as usize)
        .checked_mul(16)
        .ok_or_else(|| AssetError::InvalidFormat("PSIN node count overflow".into()))?;
    if node_bytes > node_buf.len() {
        return Err(AssetError::InvalidFormat("PSIN node pool truncated".into()));
    }
    let mut nodes = Vec::with_capacity(node_n as usize);
    for i in 0..node_n as usize {
        let o = i * 16;
        nodes.push(PsinDomNode {
            name_hash: rd32(node_buf, o)?,
            parent: rd16(node_buf, o + 4)?,
            child: rd16(node_buf, o + 6)?,
            sibling: rd16(node_buf, o + 8)?,
            prev_sibling: rd16(node_buf, o + 10)?,
            attr_start: rd16(node_buf, o + 12)?,
            attr_count: node_buf[o + 14],
        });
    }

    Ok((nodes, attrs, vectors, u64_hashes))
}

fn resolve_hash(hash: u32, names: Option<&NameRegistry>) -> String {
    if hash == ROOT_DOCUMENT_HASH {
        return "root_document".into();
    }
    names
        .and_then(|r| r.resolve_hash_only(hash))
        .map(str::to_string)
        .unwrap_or_else(|| format!("hash_{hash:08x}"))
}

fn resolve_hash64(hash: u64, names: Option<&NameRegistry>) -> String {
    names
        .and_then(|r| r.resolve_hash64_only(hash))
        .map(str::to_string)
        .unwrap_or_else(|| format!("0x{hash:016x}"))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use vicevi_rpf9::{joaat, name64};

    #[test]
    fn hostile_counts_rejected_before_alloc() {
        let mut lsch = vec![0u8; 32];
        lsch[0x10..0x18].copy_from_slice(&SENTINEL_AA);
        lsch[0x1E..0x20].copy_from_slice(&u16::MAX.to_le_bytes());
        assert!(parse_lsch(&lsch).is_err());

        let mut lenm = vec![0u8; 24];
        lenm[0x08..0x10].copy_from_slice(&SENTINEL_EE);
        lenm[0x10..0x14].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_lenm(&lenm).is_err());
    }

    #[test]
    fn collect_hashes_stats_hash64_and_schema_view() {
        let h_root = joaat(b"DemoRoot");
        let h_attr = joaat(b"targetRef");
        let h_val64 = name64("vehicles/vice_gt");
        let bin = PsinContainer::build_synthetic_dom(h_root, &[(h_attr, 0, 5)], &[], &[h_val64]);
        let psin = PsinContainer::parse(&bin).unwrap();
        let (s64, sj) = psin.collect_hashes();
        assert!(s64.contains(&h_val64));
        assert!(sj.contains(&h_root));
        assert!(sj.contains(&h_attr));
        let st_before = psin.resolution_stats(None);
        assert_eq!(st_before.total_hashes, 3);
        assert_eq!(st_before.resolved_hashes, 0);

        let mut names = NameRegistry::new();
        names.insert_harvested_name("DemoRoot");
        names.insert_harvested_name("targetRef");
        names.insert_harvested_name("vehicles/vice_gt");
        let st_after = psin.resolution_stats(Some(&names));
        assert_eq!(st_after.resolved_hashes, 3);
        let xml = psin.to_xml(Some(&names));
        assert!(xml.contains("<DemoRoot"));
        assert!(xml.contains("targetRef=\"vehicles/vice_gt\""));

        // Non-DOM schema view renders members and enum values.
        let schema = PsinContainer {
            sections: vec![],
            structs: vec![PsinStruct {
                name_hash: ROOT_DOCUMENT_HASH,
                signature: 0x1234,
                size: 16,
                members: vec![PsinMember {
                    name_hash: h_attr,
                    offset: 4,
                    type_code: 2,
                    sub_type: 0,
                    reference: 0,
                    extra: 0,
                }],
            }],
            enums: vec![PsinEnum {
                name_hash: h_root,
                values: vec![PsinEnumValue {
                    value: 7,
                    name_hash: h_val64,
                }],
            }],
            nodes: vec![],
            attrs: vec![],
            vectors: vec![],
            u64_hashes: vec![],
            has_unverified_sections: false,
        };
        let s_xml = schema.to_xml(Some(&names));
        assert!(s_xml.contains("name=\"root_document\""));
        assert!(s_xml.contains("<Member name=\"targetRef\""));
        assert!(s_xml.contains("<Enum name=\"DemoRoot\""));
        assert!(s_xml.contains("<Value name=\"vehicles/vice_gt\" value=\"7\"/>"));
    }
}
