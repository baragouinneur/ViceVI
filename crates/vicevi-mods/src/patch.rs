//! SHA-256-guarded structural patch engine (`text`, `xml`, `json`, `gxt`, `bytes`).

use crate::manifest::{ModPatch, PatchOp};
use crate::{ModError, ModResult};
use sha2::{Digest, Sha256};
use std::path::{Component, Path, PathBuf};
use vicevi_assets::metadata::gxt::TextTable;

/// Validate that a manifest/archive path is a strictly relative path with no traversal,
/// backslashes, drive prefixes, or absolute components.
pub(crate) fn safe_relative_path(rel: &str) -> ModResult<PathBuf> {
    if rel.is_empty() {
        return Err(ModError::SafetyRefusal("empty relative path is not allowed".into()));
    }
    if rel.contains('\\') || rel.contains('\0') {
        return Err(ModError::SafetyRefusal(format!(
            "invalid path separator or NUL in relative path '{rel}'"
        )));
    }
    // Reject Windows drive prefixes (e.g. `C:foo`) on every platform.
    let bytes = rel.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(ModError::SafetyRefusal(format!(
            "drive prefix not allowed in relative path '{rel}'"
        )));
    }
    let path = Path::new(rel);
    let mut normalized = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(part) => normalized.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ModError::SafetyRefusal(format!(
                    "path traversal or absolute path is not allowed: '{rel}'"
                )));
            }
        }
    }
    if normalized.as_os_str().is_empty() {
        return Err(ModError::SafetyRefusal(format!(
            "relative path resolves to empty: '{rel}'"
        )));
    }
    Ok(normalized)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
}

/// Apply a `ModPatch` (base SHA-256 guard, optional whole-file override, then ordered ops).
pub fn apply_patch(
    original_bytes: &[u8],
    patch: &ModPatch,
    package_root: Option<&Path>,
) -> ModResult<Vec<u8>> {
    if let Some(ref expected) = patch.base_sha256 {
        let actual = sha256_hex(original_bytes);
        if !actual.eq_ignore_ascii_case(expected.trim()) {
            return Err(ModError::Precondition(format!(
                "base_sha256 mismatch for '{}': expected {}, got {actual}",
                patch.path, expected
            )));
        }
    }

    let mut current = if let Some(ref rel_file) = patch.file {
        let root = package_root.ok_or_else(|| {
            ModError::Patch("patch specifies file replacement without package directory".into())
        })?;
        let safe_rel = safe_relative_path(rel_file)?;
        std::fs::read(root.join(safe_rel))?
    } else {
        original_bytes.to_vec()
    };

    for op in &patch.op {
        current = apply_op(&current, op, &patch.path)?;
    }

    Ok(current)
}

/// Apply a single structural `PatchOp` cleanly to `payload`.
pub fn apply_op(payload: &[u8], op: &PatchOp, target_path: &str) -> ModResult<Vec<u8>> {
    match op {
        PatchOp::Text { find, replace, count } => {
            let text = std::str::from_utf8(payload)
                .map_err(|_| ModError::Patch(format!("{target_path}: payload is not UTF-8")))?;
            let found = text.matches(find.as_str()).count();
            if found != *count {
                return Err(ModError::Precondition(format!(
                    "{target_path}: text op expected {count} match(es) of {:?}, found {found}",
                    find
                )));
            }
            Ok(text.replace(find.as_str(), replace.as_str()).into_bytes())
        }
        PatchOp::Xml {
            path,
            attr,
            value,
            expect,
        } => {
            let text = std::str::from_utf8(payload)
                .map_err(|_| ModError::Patch(format!("{target_path}: XML payload is not UTF-8")))?;
            let updated = apply_xml_path_patch(text, path, attr.as_deref(), value, expect.as_deref())?;
            Ok(updated.into_bytes())
        }
        PatchOp::Json {
            path,
            value,
            expect,
        } => {
            let mut doc: serde_json::Value = serde_json::from_slice(payload)
                .map_err(|e| ModError::Patch(format!("{target_path}: invalid JSON: {e}")))?;
            apply_json_path_patch(&mut doc, path, value.clone(), expect.as_ref())?;
            serde_json::to_vec_pretty(&doc)
                .map_err(|e| ModError::Patch(format!("JSON serialize failed: {e}")))
        }
        PatchOp::Gxt { key, value, expect } => {
            let mut tbl = TextTable::parse(payload)
                .map_err(|e| ModError::Patch(format!("{target_path}: invalid 0DRP text table: {e}")))?;
            if let Some(exp) = expect {
                let target_hash = if let Some(hx) = key.strip_prefix("0x").or_else(|| key.strip_prefix("0X")) {
                    u32::from_str_radix(hx, 16).unwrap_or_else(|_| vicevi_rpf9::joaat(key.as_bytes()))
                } else {
                    vicevi_rpf9::joaat(key.as_bytes())
                };
                if let Some(existing) = tbl.entries.iter().find(|e| e.hash == target_hash) {
                    if &existing.text != exp {
                        return Err(ModError::Precondition(format!(
                            "{target_path}: GXT key '{key}' expected {:?}, found {:?}",
                            exp, existing.text
                        )));
                    }
                }
            }
            tbl.set_label(key, value.clone());
            tbl.to_bytes()
                .map_err(|e| ModError::Patch(format!("{target_path}: GXT rebuild failed: {e}")))
        }
        PatchOp::Bytes {
            offset,
            expect,
            data,
        } => {
            let exp_bytes = hex::decode(clean_hex(expect))
                .map_err(|e| ModError::Patch(format!("invalid expect hex: {e}")))?;
            let new_bytes = hex::decode(clean_hex(data))
                .map_err(|e| ModError::Patch(format!("invalid data hex: {e}")))?;
            let end = offset
                .checked_add(exp_bytes.len())
                .ok_or_else(|| ModError::Patch("bytes patch offset overflow".into()))?;
            if payload.get(*offset..end) != Some(exp_bytes.as_slice()) {
                return Err(ModError::Precondition(format!(
                    "{target_path}: bytes at 0x{offset:X} did not match expected pattern"
                )));
            }
            let mut out = Vec::with_capacity(payload.len() - exp_bytes.len() + new_bytes.len());
            out.extend_from_slice(&payload[..*offset]);
            out.extend_from_slice(&new_bytes);
            out.extend_from_slice(&payload[end..]);
            Ok(out)
        }
    }
}

fn clean_hex(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Surgical path-based XML updater preserving surrounding formatting and comments.
/// Path syntax: `Root/Items/Item[1]/Speed` (0-based sibling index optional).
fn apply_xml_path_patch(
    xml: &str,
    path: &str,
    attr: Option<&str>,
    value: &str,
    expect: Option<&str>,
) -> ModResult<String> {
    let steps: Vec<(&str, Option<usize>)> = path
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|seg| {
            if let Some(br) = seg.find('[') {
                let name = &seg[..br];
                let idx_str = seg[br + 1..].trim_end_matches(']');
                (name, idx_str.parse::<usize>().ok())
            } else {
                (seg, None)
            }
        })
        .collect();
    if steps.is_empty() {
        return Err(ModError::Patch("empty XML patch path".into()));
    }

    // Minimal XML tag walker locating the unique matching element span.
    let mut stack: Vec<String> = Vec::new();
    let mut sibling_counts: Vec<std::collections::HashMap<String, usize>> = vec![Default::default()];
    let mut matches: Vec<(usize, usize, bool)> = Vec::new(); // (tag_start, tag_end, is_self_closing)

    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if xml[i..].starts_with("<!--") {
            if let Some(end) = xml[i..].find("-->") {
                i += end + 3;
                continue;
            }
            break;
        }
        if xml[i..].starts_with("<?") {
            if let Some(end) = xml[i..].find("?>") {
                i += end + 2;
                continue;
            }
            break;
        }
        let Some(rel_gt) = find_tag_end(&xml[i..]) else {
            break;
        };
        let tag_end = i + rel_gt + 1;
        let inner = &xml[i + 1..tag_end - 1];
        if let Some(end_name) = inner.strip_prefix('/') {
            let _ = end_name;
            stack.pop();
            if sibling_counts.len() > 1 {
                sibling_counts.pop();
            }
            i = tag_end;
            continue;
        }

        let self_close = inner.trim_end().ends_with('/');
        let name_end = inner
            .find(|c: char| c.is_whitespace() || c == '/')
            .unwrap_or(inner.len());
        let tag_name = inner[..name_end].to_string();

        let count_map = sibling_counts.last_mut().unwrap();
        let sib_idx = *count_map.get(&tag_name).unwrap_or(&0);
        count_map.insert(tag_name.clone(), sib_idx + 1);

        // Compare stack + current tag against `steps`.
        if stack.len() + 1 == steps.len() {
            let mut ok = true;
            for (d, (want_name, _)) in steps[..steps.len() - 1].iter().enumerate() {
                if stack[d] != *want_name {
                    ok = false;
                    break;
                }
            }
            let (last_name, last_idx) = steps.last().unwrap();
            if ok && tag_name == *last_name && last_idx.is_none_or(|want| want == sib_idx) {
                matches.push((i, tag_end, self_close));
            }
        }

        if !self_close {
            stack.push(tag_name);
            sibling_counts.push(Default::default());
        }
        i = tag_end;
    }

    if matches.len() != 1 {
        return Err(ModError::Precondition(format!(
            "XML path '{path}' matched {} element(s); expected exactly 1",
            matches.len()
        )));
    }
    let (tag_start, tag_end, self_close) = matches[0];
    if let Some(attr_name) = attr {
        let open_tag = &xml[tag_start..tag_end];
        let pat = format!("{attr_name}=\"");
        let Some(pos) = open_tag.find(&pat) else {
            return Err(ModError::Precondition(format!(
                "attribute '{attr_name}' missing on XML path '{path}'"
            )));
        };
        let v_start = tag_start + pos + pat.len();
        let Some(rel_end) = xml[v_start..tag_end].find('"') else {
            return Err(ModError::Patch("unterminated XML attribute".into()));
        };
        let v_end = v_start + rel_end;
        let current = &xml[v_start..v_end];
        if let Some(exp) = expect {
            if current != exp {
                return Err(ModError::Precondition(format!(
                    "XML {path}@{attr_name} expected {:?}, found {:?}",
                    exp, current
                )));
            }
        }
        let mut out = String::with_capacity(xml.len() + value.len());
        out.push_str(&xml[..v_start]);
        out.push_str(value);
        out.push_str(&xml[v_end..]);
        Ok(out)
    } else {
        if self_close {
            return Err(ModError::Precondition(format!(
                "XML path '{path}' is self-closing; cannot replace inner text"
            )));
        }
        let Some(rel_close) = xml[tag_end..].find("</") else {
            return Err(ModError::Patch("missing closing XML tag".into()));
        };
        let text_end = tag_end + rel_close;
        let current = &xml[tag_end..text_end];
        if let Some(exp) = expect {
            if current != exp {
                return Err(ModError::Precondition(format!(
                    "XML {path} text expected {:?}, found {:?}",
                    exp, current
                )));
            }
        }
        let mut out = String::with_capacity(xml.len() + value.len());
        out.push_str(&xml[..tag_end]);
        out.push_str(value);
        out.push_str(&xml[text_end..]);
        Ok(out)
    }
}

fn find_tag_end(s: &str) -> Option<usize> {
    let mut in_quote: Option<char> = None;
    for (idx, ch) in s.char_indices() {
        match in_quote {
            Some(q) if ch == q => in_quote = None,
            Some(_) => {}
            None if ch == '"' || ch == '\'' => in_quote = Some(ch),
            None if ch == '>' => return Some(idx),
            None => {}
        }
    }
    None
}

fn apply_json_path_patch(
    doc: &mut serde_json::Value,
    path: &str,
    new_value: serde_json::Value,
    expect: Option<&serde_json::Value>,
) -> ModResult<()> {
    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return Err(ModError::Patch("empty JSON patch path".into()));
    }
    let mut cur = doc;
    for seg in &parts[..parts.len() - 1] {
        cur = if let Ok(idx) = seg.parse::<usize>() {
            cur.get_mut(idx)
        } else {
            cur.get_mut(*seg)
        }
        .ok_or_else(|| ModError::Precondition(format!("JSON path segment '{seg}' not found")))?;
    }
    let last = parts.last().unwrap();
    let slot = if let Ok(idx) = last.parse::<usize>() {
        cur.get_mut(idx)
    } else {
        cur.get_mut(*last)
    }
    .ok_or_else(|| ModError::Precondition(format!("JSON target '{last}' not found")))?;

    if let Some(exp) = expect {
        if slot != exp {
            return Err(ModError::Precondition(format!(
                "JSON {path} expected {exp}, found {slot}"
            )));
        }
    }
    *slot = new_value;
    Ok(())
}
