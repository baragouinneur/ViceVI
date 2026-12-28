//! Clean-room `RBF0` binary XML reader and writer strictly matching `FORMAT.md`.

use crate::{AssetError, AssetResult};
use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};
use std::collections::HashMap;
use std::io::Cursor;

const RBF0_MAGIC: &[u8; 4] = b"RBF0";
const MAX_DEPTH: usize = 256;

/// Convert `RBF0` binary bytes into readable XML.
pub fn rbf0_to_xml(data: &[u8]) -> AssetResult<String> {
    if data.len() < 6 || &data[0..4] != RBF0_MAGIC {
        return Err(AssetError::InvalidFormat("missing RBF0 magic".into()));
    }
    let mut cur = 4usize;
    let mut version: Option<u16> = None;
    if u16_le(data, cur)? == 0xFFFB {
        version = Some(u16_le(data, cur + 2)?);
        cur += 4;
    }
    let wide = version == Some(1);
    let mut names: Vec<String> = Vec::new();
    let mut writer = Writer::new_with_indent(Cursor::new(Vec::new()), ' ', 2);

    let mut root_open = BytesStart::new("rbf");
    if let Some(v) = version {
        root_open.push_attribute(("version", v.to_string().as_str()));
    }
    writer
        .write_event(Event::Start(root_open))
        .map_err(|e| AssetError::Xml(e.to_string()))?;

    read_node(data, &mut cur, wide, &mut names, &mut writer, 0)?;

    writer
        .write_event(Event::End(BytesEnd::new("rbf")))
        .map_err(|e| AssetError::Xml(e.to_string()))?;
    String::from_utf8(writer.into_inner().into_inner()).map_err(|e| AssetError::Xml(e.to_string()))
}

/// Convert ViceVI/RBF0 XML back to binary `RBF0`.
pub fn xml_to_rbf0(xml: &str) -> AssetResult<Vec<u8>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut out = Vec::new();
    out.extend_from_slice(RBF0_MAGIC);

    let mut names: HashMap<String, u32> = HashMap::new();
    let mut wide = true;
    let mut in_rbf = false;
    let mut elem_stack: Vec<String> = Vec::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = e.name().as_ref().to_string();
                if !in_rbf && name == "rbf" {
                    in_rbf = true;
                    let mut has_version = false;
                    for a in e.attributes().flatten() {
                        if a.key.as_ref() == "version" {
                            let val = a.value.as_ref();
                            let v: u16 = val.parse().map_err(|_| {
                                AssetError::InvalidFormat("invalid RBF0 version".into())
                            })?;
                            if v != 1 {
                                return Err(AssetError::WriteRefused(format!(
                                    "unsupported RBF0 version {v}; only version 1 or unversioned is supported"
                                )));
                            }
                            out.extend_from_slice(&0xFFFBu16.to_le_bytes());
                            out.extend_from_slice(&v.to_le_bytes());
                            wide = true;
                            has_version = true;
                        }
                    }
                    if !has_version {
                        wide = false;
                    }
                    continue;
                }
                if elem_stack.len() >= MAX_DEPTH {
                    return Err(AssetError::InvalidFormat("RBF0 XML nesting > 256".into()));
                }
                write_elem_open(&mut out, &name, &e, wide, &mut names)?;
                elem_stack.push(name);
            }
            Ok(Event::Empty(e)) => {
                let name = e.name().as_ref().to_string();
                write_elem_open(&mut out, &name, &e, wide, &mut names)?;
                out.extend_from_slice(&0xFFFFu16.to_le_bytes());
            }
            Ok(Event::End(e)) => {
                let name = e.name().as_ref().to_string();
                if in_rbf && elem_stack.is_empty() && name == "rbf" {
                    break;
                }
                elem_stack.pop();
                out.extend_from_slice(&0xFFFFu16.to_le_bytes());
            }
            Ok(Event::Text(t)) => {
                let s = quick_xml::escape::unescape(t.as_ref())
                    .map_err(|e| AssetError::Xml(e.to_string()))?
                    .to_string();
                if !s.is_empty() {
                    let mut bytes = s.into_bytes();
                    bytes.push(0); // trailing NUL per spec
                    out.extend_from_slice(&0xFFFDu16.to_le_bytes());
                    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                    out.extend_from_slice(&bytes);
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => return Err(AssetError::Xml(e.to_string())),
        }
        buf.clear();
    }
    Ok(out)
}

fn write_elem_open(
    out: &mut Vec<u8>,
    name: &str,
    ev: &BytesStart<'_>,
    wide: bool,
    names: &mut HashMap<String, u32>,
) -> AssetResult<()> {
    emit_token(out, 0, name, names);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    let attrs: Vec<(String, String)> = ev
        .attributes()
        .filter_map(Result::ok)
        .map(|a| (a.key.as_ref().to_string(), a.value.into_owned()))
        .collect();
    out.extend_from_slice(&(attrs.len() as u16).to_le_bytes());
    for (k, v) in attrs {
        if let Some(rest) = v.strip_prefix("int:") {
            emit_token(out, 1, &k, names);
            let n: i64 = rest
                .parse()
                .map_err(|_| AssetError::InvalidFormat(format!("invalid int attr {k}={v}")))?;
            if wide {
                out.extend_from_slice(&n.to_le_bytes());
            } else {
                out.extend_from_slice(&(n as i32).to_le_bytes());
            }
        } else if let Some(rest) = v.strip_prefix("float:") {
            emit_token(out, 4, &k, names);
            let f: f64 = rest
                .parse()
                .map_err(|_| AssetError::InvalidFormat(format!("invalid float attr {k}={v}")))?;
            if wide {
                out.extend_from_slice(&f.to_le_bytes());
            } else {
                out.extend_from_slice(&(f as f32).to_le_bytes());
            }
        } else if v == "bool:true" {
            emit_token(out, 2, &k, names);
        } else if v == "bool:false" {
            emit_token(out, 3, &k, names);
        } else {
            let clean = v.strip_prefix("str:").unwrap_or(&v);
            emit_token(out, 6, &k, names);
            let b = clean.as_bytes();
            if b.len() > u16::MAX as usize {
                return Err(AssetError::WriteRefused(
                    "RBF0 string attr > 65535 bytes".into(),
                ));
            }
            out.extend_from_slice(&(b.len() as u16).to_le_bytes());
            out.extend_from_slice(b);
        }
    }
    Ok(())
}

fn emit_token(out: &mut Vec<u8>, ty: u8, name: &str, names: &mut HashMap<String, u32>) {
    let next_id = names.len() as u32;
    let is_new = !names.contains_key(name);
    let id = *names.entry(name.to_string()).or_insert(next_id);
    if id < 0x1000 {
        let tok = ((ty as u16) << 12) | (id as u16);
        out.extend_from_slice(&tok.to_le_bytes());
    } else {
        out.extend_from_slice(&0xFFFEu16.to_le_bytes());
        let tok = ((ty as u32) << 28) | id;
        out.extend_from_slice(&tok.to_le_bytes());
    }
    if is_new {
        let nb = name.as_bytes();
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(nb);
    }
}

fn read_token(data: &[u8], cur: &mut usize, names: &mut Vec<String>) -> AssetResult<(u8, u32)> {
    let first = u16_le(data, *cur)?;
    *cur += 2;
    if first == 0xFFFF || first == 0xFFFD || first == 0xFFFC || first == 0xFFFB {
        return Ok((0x0F, first as u32));
    }
    let (ty, id) = if first == 0xFFFE {
        let w = u32_le(data, *cur)?;
        *cur += 4;
        ((w >> 28) as u8, w & 0x0FFF_FFFF)
    } else {
        ((first >> 12) as u8, (first & 0x0FFF) as u32)
    };
    if id as usize == names.len() {
        let len = u16_le(data, *cur)? as usize;
        *cur += 2;
        let s = std::str::from_utf8(
            data.get(*cur..*cur + len)
                .ok_or_else(|| AssetError::InvalidFormat("RBF0 name truncated".into()))?,
        )
        .map_err(|_| AssetError::InvalidFormat("RBF0 name not UTF-8".into()))?;
        *cur += len;
        names.push(s.to_string());
    }
    Ok((ty, id))
}

fn read_node(
    data: &[u8],
    cur: &mut usize,
    wide: bool,
    names: &mut Vec<String>,
    writer: &mut Writer<Cursor<Vec<u8>>>,
    depth: usize,
) -> AssetResult<()> {
    if depth > MAX_DEPTH {
        return Err(AssetError::InvalidFormat("RBF0 nesting exceeds 256".into()));
    }
    let (ty, id) = read_token(data, cur, names)?;
    if ty == 0x0F {
        return Err(AssetError::InvalidFormat(format!(
            "unexpected RBF0 control token 0x{id:04X}"
        )));
    }
    let name = names
        .get(id as usize)
        .cloned()
        .ok_or_else(|| AssetError::InvalidFormat("RBF0 unknown name index".into()))?;

    match ty {
        0 => {
            *cur += 4; // two dropped zero words
            let attr_count = u16_le(data, *cur)? as usize;
            *cur += 2;
            let mut elem = BytesStart::new(name.as_str());
            let mut owned_attrs = Vec::with_capacity(attr_count);
            for _ in 0..attr_count {
                let (aty, aid) = read_token(data, cur, names)?;
                let aname = names
                    .get(aid as usize)
                    .cloned()
                    .ok_or_else(|| AssetError::InvalidFormat("RBF0 attr name missing".into()))?;
                let aval = match aty {
                    1 => {
                        let v = if wide {
                            let n = i64_le(data, *cur)?;
                            *cur += 8;
                            n
                        } else {
                            let n = i32_le(data, *cur)? as i64;
                            *cur += 4;
                            n
                        };
                        format!("int:{v}")
                    }
                    2 => "bool:true".to_string(),
                    3 => "bool:false".to_string(),
                    4 => {
                        let f = if wide {
                            let n = f64::from_bits(u64_le(data, *cur)?);
                            *cur += 8;
                            n
                        } else {
                            let n = f32::from_bits(u32_le(data, *cur)?) as f64;
                            *cur += 4;
                            n
                        };
                        format!("float:{f}")
                    }
                    6 => {
                        let len = u16_le(data, *cur)? as usize;
                        *cur += 2;
                        let s =
                            std::str::from_utf8(data.get(*cur..*cur + len).ok_or_else(|| {
                                AssetError::InvalidFormat("RBF0 str truncated".into())
                            })?)
                            .map_err(|_| {
                                AssetError::InvalidFormat("RBF0 str invalid utf-8".into())
                            })?;
                        *cur += len;
                        if s.starts_with("int:")
                            || s.starts_with("float:")
                            || s.starts_with("bool:")
                            || s.starts_with("str:")
                        {
                            format!("str:{s}")
                        } else {
                            s.to_string()
                        }
                    }
                    other => {
                        return Err(AssetError::InvalidFormat(format!(
                            "unsupported RBF0 attr type {other}"
                        )))
                    }
                };
                owned_attrs.push((aname, aval));
            }
            for (k, v) in &owned_attrs {
                elem.push_attribute((k.as_str(), v.as_str()));
            }
            writer
                .write_event(Event::Start(elem))
                .map_err(|e| AssetError::Xml(e.to_string()))?;

            loop {
                let peek = u16_le(data, *cur)?;
                if peek == 0xFFFF {
                    *cur += 2;
                    break;
                }
                if peek == 0xFFFD {
                    *cur += 2;
                    let len = u32_le(data, *cur)? as usize;
                    *cur += 4;
                    let raw = data
                        .get(*cur..*cur + len)
                        .ok_or_else(|| AssetError::InvalidFormat("RBF0 text truncated".into()))?;
                    *cur += len;
                    let txt = raw.strip_suffix(&[0]).unwrap_or(raw);
                    if let Ok(s) = std::str::from_utf8(txt) {
                        writer
                            .write_event(Event::Text(BytesText::new(s)))
                            .map_err(|e| AssetError::Xml(e.to_string()))?;
                    } else {
                        let mut bstart = BytesStart::new("rbf-bytes");
                        bstart.push_attribute(("len", len.to_string().as_str()));
                        writer
                            .write_event(Event::Start(bstart))
                            .map_err(|e| AssetError::Xml(e.to_string()))?;
                        writer
                            .write_event(Event::Text(BytesText::new(&hex::encode(raw))))
                            .map_err(|e| AssetError::Xml(e.to_string()))?;
                        writer
                            .write_event(Event::End(BytesEnd::new("rbf-bytes")))
                            .map_err(|e| AssetError::Xml(e.to_string()))?;
                    }
                } else {
                    read_node(data, cur, wide, names, writer, depth + 1)?;
                }
            }
            writer
                .write_event(Event::End(BytesEnd::new(name.as_str())))
                .map_err(|e| AssetError::Xml(e.to_string()))?;
        }
        1 => {
            let v = if wide {
                let n = i64_le(data, *cur)?;
                *cur += 8;
                n
            } else {
                let n = i32_le(data, *cur)? as i64;
                *cur += 4;
                n
            };
            let mut el = BytesStart::new(name.as_str());
            let vs = format!("int:{v}");
            el.push_attribute(("value", vs.as_str()));
            writer
                .write_event(Event::Empty(el))
                .map_err(|e| AssetError::Xml(e.to_string()))?;
        }
        2 | 3 => {
            let mut el = BytesStart::new(name.as_str());
            el.push_attribute(("value", if ty == 2 { "bool:true" } else { "bool:false" }));
            writer
                .write_event(Event::Empty(el))
                .map_err(|e| AssetError::Xml(e.to_string()))?;
        }
        4 => {
            let f = if wide {
                let n = f64::from_bits(u64_le(data, *cur)?);
                *cur += 8;
                n
            } else {
                let n = f32::from_bits(u32_le(data, *cur)?) as f64;
                *cur += 4;
                n
            };
            let mut el = BytesStart::new(name.as_str());
            let fs = format!("float:{f}");
            el.push_attribute(("value", fs.as_str()));
            writer
                .write_event(Event::Empty(el))
                .map_err(|e| AssetError::Xml(e.to_string()))?;
        }
        other => {
            return Err(AssetError::InvalidFormat(format!(
                "unsupported RBF0 node type {other}"
            )))
        }
    }
    Ok(())
}

fn u16_le(b: &[u8], o: usize) -> AssetResult<u16> {
    Ok(u16::from_le_bytes(
        b.get(o..o + 2)
            .ok_or_else(|| AssetError::InvalidFormat("RBF0 EOF u16".into()))?
            .try_into()
            .unwrap(),
    ))
}
fn u32_le(b: &[u8], o: usize) -> AssetResult<u32> {
    Ok(u32::from_le_bytes(
        b.get(o..o + 4)
            .ok_or_else(|| AssetError::InvalidFormat("RBF0 EOF u32".into()))?
            .try_into()
            .unwrap(),
    ))
}
fn i32_le(b: &[u8], o: usize) -> AssetResult<i32> {
    Ok(u32_le(b, o)? as i32)
}
fn u64_le(b: &[u8], o: usize) -> AssetResult<u64> {
    Ok(u64::from_le_bytes(
        b.get(o..o + 8)
            .ok_or_else(|| AssetError::InvalidFormat("RBF0 EOF u64".into()))?
            .try_into()
            .unwrap(),
    ))
}
fn i64_le(b: &[u8], o: usize) -> AssetResult<i64> {
    Ok(u64_le(b, o)? as i64)
}
