//! Structural auto-diff generator for Export-as-Mod (`GXT`, `JSON`, UTF-8 `XML`).
//! Always verifies generated ops by round-tripping against `apply_op`; returns `None` on
//! any structural mismatch, binary/RBF0 payload, or cap overflow so callers fall back to `file`.

use crate::manifest::PatchOp;
use crate::patch::apply_op;
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::{BTreeMap, HashMap};
use vicevi_assets::metadata::gxt::TextTable;

const MAX_GXT_OPS: usize = 500;
const MAX_JSON_OPS: usize = 256;
const MAX_XML_OPS: usize = 256;

/// Attempt to synthesize minimal, SHA-guarded structural `PatchOp`s transforming `original`
/// into `modified`. Returns `Some(vec![])` when identical, `Some(ops)` when round-trip verified,
/// or `None` when binary `file` replacement should be used.
pub fn generate_structural_ops(
    kind: &str,
    original: &[u8],
    modified: &[u8],
) -> Option<Vec<PatchOp>> {
    if original == modified {
        return Some(Vec::new());
    }
    if original.starts_with(b"RBF0") || modified.starts_with(b"RBF0") {
        return None;
    }

    if kind == "gxt" || (original.starts_with(b"0DRP") && modified.starts_with(b"0DRP")) {
        return diff_gxt(original, modified);
    }

    let orig_str = std::str::from_utf8(original).ok()?;
    let mod_str = std::str::from_utf8(modified).ok()?;

    if let (Ok(orig_json), Ok(mod_json)) = (
        serde_json::from_str::<serde_json::Value>(orig_str),
        serde_json::from_str::<serde_json::Value>(mod_str),
    ) {
        if let Some(ops) = diff_json(&orig_json, &mod_json, original, &mod_json) {
            return Some(ops);
        }
    }

    diff_xml(orig_str, mod_str, original)
}

fn diff_gxt(original: &[u8], modified: &[u8]) -> Option<Vec<PatchOp>> {
    let orig_tbl = TextTable::parse(original).ok()?;
    let mod_tbl = TextTable::parse(modified).ok()?;

    let orig_map: HashMap<u32, &str> = orig_tbl
        .entries
        .iter()
        .map(|e| (e.hash, e.text.as_str()))
        .collect();
    let mod_map: HashMap<u32, &str> = mod_tbl
        .entries
        .iter()
        .map(|e| (e.hash, e.text.as_str()))
        .collect();

    // Refuse structural diff if any key was deleted.
    if orig_map.keys().any(|k| !mod_map.contains_key(k)) {
        return None;
    }

    let mut ops = Vec::new();
    for entry in &mod_tbl.entries {
        match orig_map.get(&entry.hash) {
            Some(&old_text) if old_text == entry.text => continue,
            Some(&old_text) => ops.push(PatchOp::Gxt {
                key: format!("0x{:08x}", entry.hash),
                value: entry.text.clone(),
                expect: Some(old_text.to_string()),
            }),
            None => ops.push(PatchOp::Gxt {
                key: format!("0x{:08x}", entry.hash),
                value: entry.text.clone(),
                expect: None,
            }),
        }
        if ops.len() > MAX_GXT_OPS {
            return None;
        }
    }

    if ops.is_empty() {
        return None;
    }

    // Round-trip verify via apply_op.
    let mut current = original.to_vec();
    for op in &ops {
        current = apply_op(&current, op, "gxt_verify").ok()?;
    }
    let check_tbl = TextTable::parse(&current).ok()?;
    let check_map: BTreeMap<u32, &str> = check_tbl
        .entries
        .iter()
        .map(|e| (e.hash, e.text.as_str()))
        .collect();
    let target_map: BTreeMap<u32, &str> = mod_tbl
        .entries
        .iter()
        .map(|e| (e.hash, e.text.as_str()))
        .collect();
    (check_map == target_map).then_some(ops)
}

fn diff_json(
    orig: &serde_json::Value,
    modified: &serde_json::Value,
    orig_bytes: &[u8],
    target_val: &serde_json::Value,
) -> Option<Vec<PatchOp>> {
    let mut ops = Vec::new();
    if !collect_json_diff("", orig, modified, &mut ops) {
        return None;
    }
    if ops.is_empty() || ops.len() > MAX_JSON_OPS {
        return None;
    }
    let mut current = orig_bytes.to_vec();
    for op in &ops {
        current = apply_op(&current, op, "json_verify").ok()?;
    }
    let round_trip: serde_json::Value = serde_json::from_slice(&current).ok()?;
    (&round_trip == target_val).then_some(ops)
}

fn collect_json_diff(
    prefix: &str,
    orig: &serde_json::Value,
    modified: &serde_json::Value,
    ops: &mut Vec<PatchOp>,
) -> bool {
    if ops.len() > MAX_JSON_OPS {
        return false;
    }
    if orig == modified {
        return true;
    }
    match (orig, modified) {
        (serde_json::Value::Object(om), serde_json::Value::Object(mm)) => {
            if om.len() != mm.len() {
                return false;
            }
            for (k, ov) in om {
                let Some(mv) = mm.get(k) else {
                    return false;
                };
                // Keys containing `/` cannot be represented unambiguously in slash-delimited paths.
                if k.contains('/') {
                    return false;
                }
                let child = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}/{k}")
                };
                if !collect_json_diff(&child, ov, mv, ops) {
                    return false;
                }
            }
            true
        }
        (serde_json::Value::Array(oa), serde_json::Value::Array(ma)) => {
            if oa.len() != ma.len() {
                return false;
            }
            for (i, (ov, mv)) in oa.iter().zip(ma.iter()).enumerate() {
                let child = if prefix.is_empty() {
                    i.to_string()
                } else {
                    format!("{prefix}/{i}")
                };
                if !collect_json_diff(&child, ov, mv, ops) {
                    return false;
                }
            }
            true
        }
        _ => {
            if prefix.is_empty() {
                return false;
            }
            ops.push(PatchOp::Json {
                path: prefix.to_string(),
                value: modified.clone(),
                expect: Some(orig.clone()),
            });
            ops.len() <= MAX_JSON_OPS
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct XmlNode {
    name: String,
    attrs: Vec<(String, String)>,
    text: String,
    children: Vec<XmlNode>,
}

fn parse_xml_tree(xml: &str) -> Option<Vec<XmlNode>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut roots: Vec<XmlNode> = Vec::new();
    let mut stack: Vec<XmlNode> = Vec::new();

    loop {
        match reader.read_event_into(&mut buf).ok()? {
            Event::Start(e) => {
                let name = e.name().as_ref().to_string();
                let mut attrs = Vec::new();
                for a in e.attributes() {
                    let a = a.ok()?;
                    let k = a.key.as_ref().to_string();
                    let v = a
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .ok()?
                        .into_owned();
                    attrs.push((k, v));
                }
                stack.push(XmlNode {
                    name,
                    attrs,
                    text: String::new(),
                    children: Vec::new(),
                });
            }
            Event::Empty(e) => {
                let name = e.name().as_ref().to_string();
                let mut attrs = Vec::new();
                for a in e.attributes() {
                    let a = a.ok()?;
                    let k = a.key.as_ref().to_string();
                    let v = a
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .ok()?
                        .into_owned();
                    attrs.push((k, v));
                }
                let node = XmlNode {
                    name,
                    attrs,
                    text: String::new(),
                    children: Vec::new(),
                };
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(node);
                } else {
                    roots.push(node);
                }
            }
            Event::End(_) => {
                let node = stack.pop()?;
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(node);
                } else {
                    roots.push(node);
                }
            }
            Event::Text(t) => {
                if let Some(cur) = stack.last_mut() {
                    let s = t.xml10_content();
                    cur.text.push_str(s.as_ref());
                }
            }
            Event::GeneralRef(r) => {
                if let Some(cur) = stack.last_mut() {
                    if let Some(c) = r.resolve_char_ref().ok()? {
                        cur.text.push(c);
                    } else {
                        match r.as_ref() {
                            "amp" => cur.text.push('&'),
                            "lt" => cur.text.push('<'),
                            "gt" => cur.text.push('>'),
                            "quot" => cur.text.push('"'),
                            "apos" => cur.text.push('\''),
                            other => {
                                cur.text.push('&');
                                cur.text.push_str(other);
                                cur.text.push(';');
                            }
                        }
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }

    if !stack.is_empty() || roots.is_empty() {
        return None;
    }
    Some(roots)
}

fn diff_xml(orig_str: &str, mod_str: &str, orig_bytes: &[u8]) -> Option<Vec<PatchOp>> {
    let orig_roots = parse_xml_tree(orig_str)?;
    let mod_roots = parse_xml_tree(mod_str)?;
    if orig_roots.len() != mod_roots.len() {
        return None;
    }
    let mut ops = Vec::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for (o, m) in orig_roots.iter().zip(mod_roots.iter()) {
        if o.name != m.name {
            return None;
        }
        let idx = *counts.entry(o.name.clone()).or_insert(0);
        *counts.get_mut(&o.name).unwrap() += 1;
        let path = format!("{}[{idx}]", o.name);
        if !collect_xml_diff(&path, o, m, &mut ops) {
            return None;
        }
    }
    if ops.is_empty() || ops.len() > MAX_XML_OPS {
        return None;
    }
    // Round-trip verify via apply_op and compare parsed trees.
    let mut current = orig_bytes.to_vec();
    for op in &ops {
        current = apply_op(&current, op, "xml_verify").ok()?;
    }
    let rt_str = std::str::from_utf8(&current).ok()?;
    let rt_roots = parse_xml_tree(rt_str)?;
    (rt_roots == mod_roots).then_some(ops)
}

fn collect_xml_diff(
    path: &str,
    orig: &XmlNode,
    modified: &XmlNode,
    ops: &mut Vec<PatchOp>,
) -> bool {
    if ops.len() > MAX_XML_OPS
        || orig.name != modified.name
        || orig.children.len() != modified.children.len()
    {
        return false;
    }
    if orig.attrs.len() != modified.attrs.len() {
        return false;
    }
    let orig_attr_map: BTreeMap<&str, &str> = orig
        .attrs
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let mod_attr_map: BTreeMap<&str, &str> = modified
        .attrs
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    for (k, ov) in &orig_attr_map {
        let Some(mv) = mod_attr_map.get(k) else {
            return false;
        };
        if ov != mv {
            ops.push(PatchOp::Xml {
                path: path.to_string(),
                attr: Some((*k).to_string()),
                value: (*mv).to_string(),
                expect: Some((*ov).to_string()),
            });
            if ops.len() > MAX_XML_OPS {
                return false;
            }
        }
    }
    if orig.children.is_empty() && orig.text != modified.text {
        ops.push(PatchOp::Xml {
            path: path.to_string(),
            attr: None,
            value: modified.text.clone(),
            expect: Some(orig.text.clone()),
        });
        if ops.len() > MAX_XML_OPS {
            return false;
        }
    }
    let mut sib_counts: HashMap<&str, usize> = HashMap::new();
    for (oc, mc) in orig.children.iter().zip(modified.children.iter()) {
        if oc.name != mc.name {
            return false;
        }
        let idx = *sib_counts.entry(oc.name.as_str()).or_insert(0);
        *sib_counts.get_mut(oc.name.as_str()).unwrap() += 1;
        let child_path = format!("{path}/{}[{idx}]", oc.name);
        if !collect_xml_diff(&child_path, oc, mc, ops) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_attr_and_text_diff_round_trips() {
        let orig = br#"<Root><Items><Item id="a"><Mass>100</Mass></Item><Item id="b"><Mass>200</Mass></Item></Items></Root>"#;
        let modified = br#"<Root><Items><Item id="a"><Mass>100</Mass></Item><Item id="b2"><Mass>350</Mass></Item></Items></Root>"#;
        let ops = generate_structural_ops("text", orig, modified).unwrap();
        assert_eq!(ops.len(), 2);
        let mut cur = orig.to_vec();
        for op in &ops {
            cur = apply_op(&cur, op, "test.xml").unwrap();
        }
        let s = String::from_utf8(cur).unwrap();
        assert!(s.contains(r#"id="b2""#));
        assert!(s.contains("<Mass>350</Mass>"));
    }

    #[test]
    fn xml_topology_change_and_rbf0_fall_back_to_none() {
        let orig = br#"<Root><A>1</A></Root>"#;
        let added = br#"<Root><A>1</A><B>2</B></Root>"#;
        assert!(generate_structural_ops("text", orig, added).is_none());
        assert!(generate_structural_ops("text", b"RBF0\x00\x01", b"RBF0\x00\x02").is_none());
    }

    #[test]
    fn json_nested_diff_round_trips() {
        let orig = br#"{"car":{"speed":100,"gears":[1,2,3]}}"#;
        let modified = br#"{"car":{"speed":180,"gears":[1,2,5]}}"#;
        let ops = generate_structural_ops("text", orig, modified).unwrap();
        assert_eq!(ops.len(), 2);
        let mut cur = orig.to_vec();
        for op in &ops {
            cur = apply_op(&cur, op, "cfg.json").unwrap();
        }
        let v: serde_json::Value = serde_json::from_slice(&cur).unwrap();
        assert_eq!(v["car"]["speed"], 180);
        assert_eq!(v["car"]["gears"][2], 5);
    }

    #[test]
    fn gxt_label_diff_round_trips() {
        let mut t1 = TextTable {
            groups: 1,
            string_pages: 1,
            entries: Vec::new(),
        };
        t1.set_label("HELLO", "World".into());
        t1.set_label("KEEP", "Same".into());
        let orig = t1.to_bytes().unwrap();

        let mut t2 = t1.clone();
        t2.set_label("HELLO", "Vice City".into());
        t2.set_label("NEW_KEY", "Bonus".into());
        let modified = t2.to_bytes().unwrap();

        let ops = generate_structural_ops("gxt", &orig, &modified).unwrap();
        assert_eq!(ops.len(), 2);
        let mut cur = orig;
        for op in &ops {
            cur = apply_op(&cur, op, "lang").unwrap();
        }
        let parsed = TextTable::parse(&cur).unwrap();
        assert_eq!(parsed.entries.len(), 3);
    }
}
