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
        return Err(ModError::SafetyRefusal(
            "empty relative path is not allowed".into(),
        ));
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

/// Parse an archive specification that may target nested `.rpf` containers separated by `::`
/// (e.g., `common.rpf::levels/nested.rpf`).
/// Validates every segment via `safe_relative_path` and enforces `nested_depth <= max_depth`.
pub fn parse_archive_chain(spec: &str, max_depth: usize) -> ModResult<Vec<String>> {
    if spec.is_empty() {
        return Err(ModError::SafetyRefusal(
            "empty archive specification is not allowed".into(),
        ));
    }
    let parts: Vec<String> = spec.split("::").map(str::to_string).collect();
    if parts.iter().any(|p| p.is_empty()) {
        return Err(ModError::SafetyRefusal(format!(
            "empty segment in archive chain '{spec}'"
        )));
    }
    let nested_depth = parts.len().saturating_sub(1);
    if nested_depth > max_depth {
        return Err(ModError::SafetyRefusal(format!(
            "archive chain '{spec}' nesting depth {nested_depth} exceeds maximum {max_depth}"
        )));
    }
    for part in &parts {
        safe_relative_path(part)?;
    }
    Ok(parts)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex::encode(h.finalize())
}

/// Stream a file's contents in 64 KiB chunks into SHA-256 (`O(1)` RAM).
pub fn sha256_file(path: &Path) -> ModResult<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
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
        PatchOp::Text {
            find,
            replace,
            count,
        } => {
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
            let updated =
                apply_xml_path_patch(text, path, attr.as_deref(), value, expect.as_deref())?;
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
            let mut tbl = TextTable::parse(payload).map_err(|e| {
                ModError::Patch(format!("{target_path}: invalid 0DRP text table: {e}"))
            })?;
            if let Some(exp) = expect {
                let target_hash =
                    if let Some(hx) = key.strip_prefix("0x").or_else(|| key.strip_prefix("0X")) {
                        u32::from_str_radix(hx, 16)
                            .unwrap_or_else(|_| vicevi_rpf9::joaat(key.as_bytes()))
                    } else {
                        vicevi_rpf9::joaat(key.as_bytes())
                    };
                match tbl.entries.iter().find(|e| e.hash == target_hash) {
                    Some(existing) if &existing.text != exp => {
                        return Err(ModError::Precondition(format!(
                            "{target_path}: GXT key '{key}' expected {:?}, found {:?}",
                            exp, existing.text
                        )));
                    }
                    None => {
                        return Err(ModError::Precondition(format!(
                            "{target_path}: GXT key '{key}' expected {:?}, but key is missing",
                            exp
                        )));
                    }
                    Some(_) => {}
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

fn parse_xml_steps(path: &str) -> ModResult<Vec<(&str, Option<usize>)>> {
    let mut steps = Vec::new();
    for seg in path.split('/').filter(|s| !s.is_empty()) {
        if let Some(br) = seg.find('[') {
            let name = &seg[..br];
            if name.is_empty() {
                return Err(ModError::Patch(format!(
                    "invalid XML patch path segment '{seg}'"
                )));
            }
            let Some(rest) = seg[br + 1..].strip_suffix(']') else {
                return Err(ModError::Patch(format!(
                    "unclosed bracket in XML patch path segment '{seg}'"
                )));
            };
            let idx = rest.parse::<usize>().map_err(|_| {
                ModError::Patch(format!(
                    "invalid sibling index '{rest}' in XML path '{path}'"
                ))
            })?;
            steps.push((name, Some(idx)));
        } else {
            steps.push((seg, None));
        }
    }
    if steps.is_empty() {
        return Err(ModError::Patch("empty XML patch path".into()));
    }
    Ok(steps)
}

fn xml_stack_matches(stack: &[(String, usize)], steps: &[(&str, Option<usize>)]) -> bool {
    if stack.len() != steps.len() {
        return false;
    }
    stack
        .iter()
        .zip(steps.iter())
        .all(|((name, sib_idx), (want_name, want_idx))| {
            name == *want_name && want_idx.is_none_or(|w| w == *sib_idx)
        })
}

/// Structured path-based XML updater built on `quick-xml`.
/// Supports full ancestor sibling indexing (`Root/Items/Item[1]/fMass`), exact QName attribute
/// matching, proper XML escaping, and preserves comments, PIs, declarations, CDATA, and DOCTYPE.
fn apply_xml_path_patch(
    xml: &str,
    path: &str,
    attr: Option<&str>,
    value: &str,
    expect: Option<&str>,
) -> ModResult<String> {
    use quick_xml::events::{BytesText, Event};
    use quick_xml::{Reader, Writer};
    use std::collections::HashMap;
    use std::io::Cursor;

    let steps = parse_xml_steps(path)?;
    let mut reader = Reader::from_str(xml);
    let mut writer = Writer::new(Cursor::new(Vec::new()));
    let mut buf = Vec::new();

    let mut stack: Vec<(String, usize)> = Vec::new();
    let mut sibling_counts: Vec<HashMap<String, usize>> = vec![HashMap::new()];
    let mut match_count = 0usize;
    let mut in_text_target_depth: Option<usize> = None;
    let mut captured_text = String::new();

    loop {
        let ev = reader
            .read_event_into(&mut buf)
            .map_err(|e| ModError::Patch(format!("XML parse error: {e}")))?;
        match ev {
            Event::Eof => break,
            Event::Start(e) => {
                if in_text_target_depth.is_some() {
                    return Err(ModError::Precondition(format!(
                        "XML path '{path}' contains nested child elements; cannot replace inner text"
                    )));
                }
                let name = e.name().as_ref().to_string();
                let count_map = sibling_counts.last_mut().unwrap();
                let sib_idx = *count_map.get(&name).unwrap_or(&0);
                count_map.insert(name.clone(), sib_idx + 1);
                stack.push((name.clone(), sib_idx));
                sibling_counts.push(HashMap::new());

                if xml_stack_matches(&stack, &steps) {
                    match_count += 1;
                    if let Some(attr_name) = attr {
                        let updated = rewrite_start_attr(&e, attr_name, value, expect, path)?;
                        writer
                            .write_event(Event::Start(updated))
                            .map_err(|er| ModError::Patch(format!("XML write error: {er}")))?;
                    } else {
                        in_text_target_depth = Some(stack.len());
                        captured_text.clear();
                        writer
                            .write_event(Event::Start(e.into_owned()))
                            .map_err(|er| ModError::Patch(format!("XML write error: {er}")))?;
                    }
                } else {
                    writer
                        .write_event(Event::Start(e.into_owned()))
                        .map_err(|er| ModError::Patch(format!("XML write error: {er}")))?;
                }
            }
            Event::Empty(e) => {
                if in_text_target_depth.is_some() {
                    return Err(ModError::Precondition(format!(
                        "XML path '{path}' contains nested child elements; cannot replace inner text"
                    )));
                }
                let name = e.name().as_ref().to_string();
                let count_map = sibling_counts.last_mut().unwrap();
                let sib_idx = *count_map.get(&name).unwrap_or(&0);
                count_map.insert(name.clone(), sib_idx + 1);
                stack.push((name, sib_idx));

                if xml_stack_matches(&stack, &steps) {
                    match_count += 1;
                    if let Some(attr_name) = attr {
                        let updated = rewrite_start_attr(&e, attr_name, value, expect, path)?;
                        writer
                            .write_event(Event::Empty(updated))
                            .map_err(|er| ModError::Patch(format!("XML write error: {er}")))?;
                    } else {
                        return Err(ModError::Precondition(format!(
                            "XML path '{path}' is self-closing; cannot replace inner text"
                        )));
                    }
                } else {
                    writer
                        .write_event(Event::Empty(e.into_owned()))
                        .map_err(|er| ModError::Patch(format!("XML write error: {er}")))?;
                }
                stack.pop();
            }
            Event::End(e) => {
                if let Some(target_depth) = in_text_target_depth {
                    if stack.len() == target_depth {
                        if let Some(exp) = expect {
                            if captured_text != exp {
                                return Err(ModError::Precondition(format!(
                                    "XML {path} text expected {:?}, found {:?}",
                                    exp, captured_text
                                )));
                            }
                        }
                        let escaped = BytesText::new(value);
                        writer
                            .write_event(Event::Text(escaped))
                            .map_err(|er| ModError::Patch(format!("XML write error: {er}")))?;
                        in_text_target_depth = None;
                    }
                }
                stack.pop();
                if sibling_counts.len() > 1 {
                    sibling_counts.pop();
                }
                writer
                    .write_event(Event::End(e.into_owned()))
                    .map_err(|er| ModError::Patch(format!("XML write error: {er}")))?;
            }
            Event::Text(t) => {
                if in_text_target_depth.is_some() {
                    captured_text.push_str(t.as_ref());
                } else {
                    writer
                        .write_event(Event::Text(t.into_owned()))
                        .map_err(|er| ModError::Patch(format!("XML write error: {er}")))?;
                }
            }
            Event::GeneralRef(r) => {
                if in_text_target_depth.is_some() {
                    let ch = r
                        .resolve_char_ref()
                        .map_err(|e| ModError::Patch(format!("XML char ref error: {e}")))?;
                    if let Some(c) = ch {
                        captured_text.push(c);
                    } else {
                        let name = r.as_ref();
                        match name {
                            "amp" => captured_text.push('&'),
                            "lt" => captured_text.push('<'),
                            "gt" => captured_text.push('>'),
                            "quot" => captured_text.push('"'),
                            "apos" => captured_text.push('\''),
                            _ => {
                                captured_text.push('&');
                                captured_text.push_str(name);
                                captured_text.push(';');
                            }
                        }
                    }
                } else {
                    writer
                        .write_event(Event::GeneralRef(r.into_owned()))
                        .map_err(|er| ModError::Patch(format!("XML write error: {er}")))?;
                }
            }
            other => {
                writer
                    .write_event(other.into_owned())
                    .map_err(|er| ModError::Patch(format!("XML write error: {er}")))?;
            }
        }
        buf.clear();
    }

    if match_count != 1 {
        return Err(ModError::Precondition(format!(
            "XML path '{path}' matched {match_count} element(s); expected exactly 1"
        )));
    }
    String::from_utf8(writer.into_inner().into_inner())
        .map_err(|e| ModError::Patch(format!("XML output not UTF-8: {e}")))
}

fn rewrite_start_attr(
    src: &quick_xml::events::BytesStart<'_>,
    attr_name: &str,
    new_value: &str,
    expect: Option<&str>,
    path: &str,
) -> ModResult<quick_xml::events::BytesStart<'static>> {
    use quick_xml::events::BytesStart;
    let tag_name = src.name().as_ref().to_string();
    let mut out = BytesStart::new(tag_name);
    let mut found = false;

    for attr_res in src.attributes() {
        let attr = attr_res.map_err(|e| ModError::Patch(format!("XML attribute error: {e}")))?;
        let key_str = attr.key.as_ref();
        let val = attr
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map_err(|e| ModError::Patch(format!("XML attribute decode error: {e}")))?;
        if key_str == attr_name {
            if let Some(exp) = expect {
                if val.as_ref() != exp {
                    return Err(ModError::Precondition(format!(
                        "XML {path}@{attr_name} expected {:?}, found {:?}",
                        exp,
                        val.as_ref()
                    )));
                }
            }
            out.push_attribute((key_str, new_value));
            found = true;
        } else {
            out.push_attribute((key_str, val.as_ref()));
        }
    }
    if !found {
        return Err(ModError::Precondition(format!(
            "attribute '{attr_name}' missing on XML path '{path}'"
        )));
    }
    Ok(out.into_owned())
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
        cur = if cur.is_object() {
            cur.get_mut(*seg)
        } else if let Ok(idx) = seg.parse::<usize>() {
            cur.get_mut(idx)
        } else {
            None
        }
        .ok_or_else(|| ModError::Precondition(format!("JSON path segment '{seg}' not found")))?;
    }
    let last = parts.last().unwrap();
    let slot = if cur.is_object() {
        cur.get_mut(*last)
    } else if let Ok(idx) = last.parse::<usize>() {
        cur.get_mut(idx)
    } else {
        None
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

#[cfg(test)]
mod tests {
    use super::*;
    use vicevi_assets::metadata::gxt::TextTable;

    #[test]
    fn xml_patch_supports_intermediate_index_exact_attr_escape_and_comments() {
        let xml = r#"<?xml version="1.0"?>
<!-- header comment -->
<Root>
  <Items>
    <Item valid="true" id='a'><fMass>100</fMass></Item>
    <Item valid="true" id='b'><fMass>200</fMass></Item>
  </Items>
  <Raw><![CDATA[<keep/>]]></Raw>
</Root>"#;

        let out1 = apply_xml_path_patch(
            xml,
            "Root/Items/Item[1]/fMass",
            None,
            "350 & <fast>",
            Some("200"),
        )
        .unwrap();
        assert!(out1.contains("<!-- header comment -->"));
        assert!(out1.contains("<![CDATA[<keep/>]]>"));
        assert!(out1.contains("<fMass>100</fMass>"));
        assert!(out1.contains("<fMass>350 &amp; &lt;fast&gt;</fMass>"));

        // Exact attribute match must not confuse `id` with `valid`.
        let out2 =
            apply_xml_path_patch(xml, "Root/Items/Item[1]", Some("id"), "b2", Some("b")).unwrap();
        assert!(out2.contains("valid=\"true\""));
        assert!(out2.contains("id=\"b2\""));
        assert!(
            apply_xml_path_patch(xml, "Root/Items/Item[1]", Some("id"), "x", Some("wrong"))
                .is_err()
        );
    }

    #[test]
    fn json_numeric_object_key_and_gxt_missing_expect() {
        let mut doc = serde_json::json!({ "123": { "speed": 10 }, "arr": [1, 2] });
        apply_json_path_patch(
            &mut doc,
            "123/speed",
            serde_json::json!(42),
            Some(&serde_json::json!(10)),
        )
        .unwrap();
        apply_json_path_patch(
            &mut doc,
            "arr/1",
            serde_json::json!(99),
            Some(&serde_json::json!(2)),
        )
        .unwrap();
        assert_eq!(doc["123"]["speed"], 42);
        assert_eq!(doc["arr"][1], 99);

        let tbl = TextTable {
            groups: 1,
            string_pages: 1,
            entries: vec![],
        };
        let raw = tbl.to_bytes().unwrap();
        let err = apply_op(
            &raw,
            &PatchOp::Gxt {
                key: "MISSING_KEY".into(),
                value: "hi".into(),
                expect: Some("old".into()),
            },
            "strings.zmt",
        )
        .unwrap_err();
        assert!(matches!(err, ModError::Precondition(_)));
    }
}
