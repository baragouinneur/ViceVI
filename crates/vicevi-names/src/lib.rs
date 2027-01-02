//! Dual-source MurmurHash3-64 / JOAAT-32 hash resolution registry.
//!
//! Ships zero copyrighted wordlists. Supports:
//! 1. Importing user-supplied/community hash dictionaries (plain lines, `.tsv`, `.tsv.gz`, `hash=name`).
//! 2. Local string harvesting from the user's own executables and archive entries.
//! 3. Custom user labels (highest precedence), saved locally per profile.

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::Path;
use thiserror::Error;
use vicevi_crypto::PlatformProfile;
use vicevi_rpf9::{joaat, joaat_raw, name64};

#[derive(Debug, Error)]
pub enum NameError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid dictionary line {line}: {reason}")]
    InvalidLine { line: usize, reason: String },
}

pub type NameResult<T> = Result<T, NameError>;

/// Precedence order: CustomLabel > Harvested > Dictionary > Unresolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NameSource {
    CustomLabel,
    Harvested,
    Dictionary,
    Unresolved,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedName {
    pub display_name: String,
    pub stem: Option<String>,
    pub extension: Option<String>,
    pub source: NameSource,
    pub is_resolved: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ImportStats {
    pub lines_read: usize,
    pub entries_added: usize,
    pub mismatched_hashes: usize,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct NameRegistry {
    // Lowercase stem -> source tables.
    dict_name64: HashMap<u64, String>,
    dict_joaat: HashMap<u32, String>,
    harvested_name64: HashMap<u64, String>,
    harvested_joaat: HashMap<u32, String>,
    custom_name64: HashMap<u64, String>,
    custom_joaat: HashMap<u32, String>,
}

impl NameRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn counts(&self) -> (usize, usize, usize) {
        (
            self.dict_name64.len(),
            self.harvested_name64.len(),
            self.custom_name64.len(),
        )
    }

    /// Insert a verified name into the dictionary layer.
    /// Also hashes the extension-stripped stem when the input ends with a known extension
    /// so typed RPF9 entries (which store hashes without extensions) resolve cleanly.
    pub fn insert_dictionary_name(&mut self, name: &str) {
        let raw = name.trim();
        let stem = normalize_stem(raw);
        if stem.is_empty() {
            return;
        }
        let h64 = name64(&stem);
        let j = joaat(stem.as_bytes());
        let is_ident = !raw.contains('/') && !raw.contains('\\');
        let display_j = if is_ident { raw } else { stem.as_str() };
        self.dict_name64.entry(h64).or_insert_with(|| stem.clone());
        match self.dict_joaat.entry(j) {
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(display_j.to_string());
            }
            std::collections::hash_map::Entry::Occupied(mut e) => {
                if is_ident && raw != stem && e.get() == &stem {
                    *e.get_mut() = raw.to_string();
                }
            }
        }
        if is_ident && raw != stem {
            let j_raw = joaat_raw(raw.as_bytes());
            self.dict_joaat
                .entry(j_raw)
                .or_insert_with(|| raw.to_string());
        }
        if let Some((no_ext, ext)) = stem.rsplit_once('.') {
            if !no_ext.is_empty() && !ext.contains('/') {
                let s_h64 = name64(no_ext);
                let s_j = joaat(no_ext.as_bytes());
                self.dict_name64
                    .entry(s_h64)
                    .or_insert_with(|| no_ext.to_string());
                self.dict_joaat
                    .entry(s_j)
                    .or_insert_with(|| no_ext.to_string());
            }
        }
    }

    /// Insert a locally harvested name (derived strictly from user's own game files).
    pub fn insert_harvested_name(&mut self, name: &str) {
        let raw = name.trim();
        let stem = normalize_stem(raw);
        if stem.is_empty() {
            return;
        }
        let h64 = name64(&stem);
        let j = joaat(stem.as_bytes());
        let is_ident = !raw.contains('/') && !raw.contains('\\');
        let display_j = if is_ident { raw } else { stem.as_str() };
        self.harvested_name64
            .entry(h64)
            .or_insert_with(|| stem.clone());
        match self.harvested_joaat.entry(j) {
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(display_j.to_string());
            }
            std::collections::hash_map::Entry::Occupied(mut e) => {
                if is_ident && raw != stem && e.get() == &stem {
                    *e.get_mut() = raw.to_string();
                }
            }
        }
        if is_ident && raw != stem {
            let j_raw = joaat_raw(raw.as_bytes());
            self.harvested_joaat
                .entry(j_raw)
                .or_insert_with(|| raw.to_string());
        }
    }

    /// Set or clear a custom user label (highest precedence).
    /// `custom_name64` is authoritative; clearing only removes `custom_joaat` when it holds
    /// the same label so colliding 32-bit JOAAT entries do not clobber each other.
    pub fn set_custom_label(
        &mut self,
        hash64: u64,
        joaat_hash: Option<u32>,
        label: Option<String>,
    ) {
        match label {
            Some(l) if !l.trim().is_empty() => {
                let trimmed = l.trim().to_string();
                self.custom_name64.insert(hash64, trimmed.clone());
                if let Some(j) = joaat_hash {
                    self.custom_joaat.insert(j, trimmed);
                }
            }
            _ => {
                let removed = self.custom_name64.remove(&hash64);
                if let Some(j) = joaat_hash {
                    if let Some(old_label) = removed {
                        if self
                            .custom_joaat
                            .get(&j)
                            .is_some_and(|cur| cur == &old_label)
                        {
                            self.custom_joaat.remove(&j);
                        }
                    }
                }
            }
        }
    }

    /// Import a dictionary file (supports plain lines, `.tsv`, `.tsv.gz`, or `0xhash=name`).
    /// Validates explicit hash prefixes when provided; rejects mismatched claims cleanly.
    pub fn import_dictionary_file(&mut self, path: &Path) -> NameResult<ImportStats> {
        use std::io::Read;
        const MAX_DICTIONARY_BYTES: u64 = 128 * 1024 * 1024;

        let file = File::open(path)?;
        let is_gz = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("gz"));
        if is_gz {
            let dec = GzDecoder::new(file).take(MAX_DICTIONARY_BYTES + 1);
            let mut limited = Vec::new();
            std::io::BufReader::new(dec).read_to_end(&mut limited)?;
            if (limited.len() as u64) > MAX_DICTIONARY_BYTES {
                return Err(NameError::InvalidLine {
                    line: 0,
                    reason: format!(
                        "decompressed dictionary exceeds safety limit ({} MiB)",
                        MAX_DICTIONARY_BYTES / (1024 * 1024)
                    ),
                });
            }
            self.import_reader(BufReader::new(std::io::Cursor::new(limited)))
        } else {
            self.import_reader(BufReader::new(file.take(MAX_DICTIONARY_BYTES)))
        }
    }

    pub fn import_reader<R: BufRead>(&mut self, reader: R) -> NameResult<ImportStats> {
        let mut stats = ImportStats::default();
        for line_res in reader.lines() {
            let line = line_res?;
            stats.lines_read += 1;
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
                continue;
            }

            let candidate = if let Some((lhs, rhs)) = trimmed.split_once('=') {
                let name = rhs.trim();
                let stem = normalize_stem(name);
                if let Ok(expected) = parse_hex_u64(lhs.trim()) {
                    if !hash_matches_stem(expected, &stem) {
                        stats.mismatched_hashes += 1;
                        continue;
                    }
                }
                stem
            } else if let Some((col1, col2)) = trimmed.split_once('\t') {
                let c1 = col1.trim();
                let c2 = col2.trim();
                // Treat col1 as hash only when explicitly prefixed `0x...` OR an exact 8/16-hex digest matching col2.
                if c1.starts_with("0x") || c1.starts_with("0X") {
                    let stem = normalize_stem(c2);
                    match parse_hex_u64(c1) {
                        Ok(expected) if !hash_matches_stem(expected, &stem) => {
                            stats.mismatched_hashes += 1;
                            continue;
                        }
                        Ok(_) => stem,
                        Err(_) => normalize_stem(c1),
                    }
                } else if matches!(c1.len(), 8 | 16)
                    && c1.bytes().all(|b| b.is_ascii_hexdigit())
                    && parse_hex_u64(c1).is_ok_and(|h| hash_matches_stem(h, &normalize_stem(c2)))
                {
                    normalize_stem(c2)
                } else {
                    normalize_stem(c1)
                }
            } else {
                normalize_stem(trimmed)
            };

            if candidate.is_empty() {
                continue;
            }
            let h64 = name64(&candidate);
            if !self.dict_name64.contains_key(&h64) {
                stats.entries_added += 1;
            }
            self.insert_dictionary_name(&candidate);
        }
        Ok(stats)
    }

    /// Scan arbitrary bytes (e.g. executable `.rdata` or decoded XML/text/PSIN files)
    /// for printable identifier/path strings and add any that match `target_name64` or `target_joaat`.
    pub fn harvest_from_bytes(
        &mut self,
        bytes: &[u8],
        target_name64: &HashSet<u64>,
        target_joaat: &HashSet<u32>,
    ) -> usize {
        let mut added = 0usize;
        let mut run = Vec::with_capacity(128);

        let mut flush = |run: &mut Vec<u8>| {
            if run.len() >= 2 && run.len() <= 260 {
                if let Ok(s) = std::str::from_utf8(run) {
                    for candidate in expand_candidates(s) {
                        let stem = normalize_stem(&candidate);
                        if stem.is_empty() {
                            continue;
                        }
                        let h64 = name64(&stem);
                        let j = joaat(stem.as_bytes());
                        let is_ident = !candidate.contains('/') && !candidate.contains('\\');
                        let display_j = if is_ident {
                            candidate.as_str()
                        } else {
                            stem.as_str()
                        };
                        let hit64 = target_name64.contains(&h64);
                        let hit_j = target_joaat.contains(&j);
                        let mut matched_any = false;
                        if hit64 || hit_j {
                            let ins64 = if let std::collections::hash_map::Entry::Vacant(e) =
                                self.harvested_name64.entry(h64)
                            {
                                e.insert(stem.clone());
                                true
                            } else {
                                false
                            };
                            let ins_j = match self.harvested_joaat.entry(j) {
                                std::collections::hash_map::Entry::Vacant(e) => {
                                    e.insert(display_j.to_string());
                                    hit_j
                                }
                                std::collections::hash_map::Entry::Occupied(mut e) => {
                                    if is_ident && candidate != stem && e.get() == &stem {
                                        *e.get_mut() = candidate.clone();
                                    }
                                    false
                                }
                            };
                            if ins64 || ins_j {
                                matched_any = true;
                            }
                        }
                        if is_ident && candidate != stem {
                            let j_raw = joaat_raw(candidate.as_bytes());
                            if target_joaat.contains(&j_raw) {
                                if let std::collections::hash_map::Entry::Vacant(e) =
                                    self.harvested_joaat.entry(j_raw)
                                {
                                    e.insert(candidate.clone());
                                    matched_any = true;
                                }
                            }
                        }
                        if matched_any {
                            added += 1;
                        }
                    }
                }
            }
            run.clear();
        };

        for &b in bytes {
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'/' | b'\\' | b'.' | b'-' | b'@') {
                run.push(b);
            } else {
                flush(&mut run);
            }
        }
        flush(&mut run);
        added
    }

    /// Resolve an entry's hash pair + type id into a human-readable display name.
    pub fn resolve(
        &self,
        hash64: u64,
        joaat_hash: Option<u32>,
        type_id: u8,
        platform: &PlatformProfile,
    ) -> ResolvedName {
        let ext = platform.extension_for_type(type_id).map(|s| s.to_string());

        let lookup = |m64: &HashMap<u64, String>, mj: &HashMap<u32, String>| -> Option<String> {
            m64.get(&hash64)
                .cloned()
                .or_else(|| joaat_hash.and_then(|j| mj.get(&j).cloned()))
        };

        if let Some(label) = lookup(&self.custom_name64, &self.custom_joaat) {
            let display_name = format_with_ext(&label, ext.as_deref());
            return ResolvedName {
                display_name,
                stem: Some(label),
                extension: ext,
                source: NameSource::CustomLabel,
                is_resolved: true,
            };
        }
        if let Some(stem) = lookup(&self.harvested_name64, &self.harvested_joaat) {
            let display_name = format_with_ext(&stem, ext.as_deref());
            return ResolvedName {
                display_name,
                stem: Some(stem),
                extension: ext,
                source: NameSource::Harvested,
                is_resolved: true,
            };
        }
        if let Some(stem) = lookup(&self.dict_name64, &self.dict_joaat) {
            let display_name = format_with_ext(&stem, ext.as_deref());
            return ResolvedName {
                display_name,
                stem: Some(stem),
                extension: ext,
                source: NameSource::Dictionary,
                is_resolved: true,
            };
        }

        let fallback = match ext.as_deref() {
            Some(e) => format!("0x{hash64:016x}.{e}"),
            None => format!("0x{hash64:016x}"),
        };
        ResolvedName {
            display_name: fallback,
            stem: None,
            extension: ext,
            source: NameSource::Unresolved,
            is_resolved: false,
        }
    }

    pub fn resolve_hash_only(&self, joaat_hash: u32) -> Option<&str> {
        self.custom_joaat
            .get(&joaat_hash)
            .or_else(|| self.harvested_joaat.get(&joaat_hash))
            .or_else(|| self.dict_joaat.get(&joaat_hash))
            .map(String::as_str)
    }

    pub fn resolve_hash64_only(&self, hash64: u64) -> Option<&str> {
        self.custom_name64
            .get(&hash64)
            .or_else(|| self.harvested_name64.get(&hash64))
            .or_else(|| self.dict_name64.get(&hash64))
            .map(String::as_str)
    }

    pub fn has_resolved_joaat(&self, joaat_hash: u32) -> bool {
        self.resolve_hash_only(joaat_hash).is_some()
    }

    pub fn has_resolved_name64(&self, hash64: u64) -> bool {
        self.resolve_hash64_only(hash64).is_some()
    }

    /// Persist harvested names and custom labels (or full registry) as JSON.
    pub fn save_json(&self, path: &Path) -> NameResult<()> {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p)?;
        }
        fs::write(path, serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }

    pub fn load_json(path: &Path) -> NameResult<Self> {
        let data = fs::read(path)?;
        Ok(serde_json::from_slice(&data)?)
    }

    /// Return all locally harvested entries sorted by stem, then hash.
    pub fn harvested_entries(&self) -> Vec<(u64, String)> {
        let mut out: Vec<(u64, String)> = self
            .harvested_name64
            .iter()
            .map(|(h, s)| (*h, s.clone()))
            .collect();
        out.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        out
    }

    /// Export locally harvested names atomically as plain `.txt` (`stem`) or `.tsv` (`0xhash\tstem`).
    pub fn export_harvested_dictionary(&self, path: &Path, as_tsv: bool) -> NameResult<usize> {
        use std::io::Write;
        let entries = self.harvested_entries();
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        for (h, stem) in &entries {
            if as_tsv {
                writeln!(tmp, "0x{h:016x}\t{stem}")?;
            } else {
                writeln!(tmp, "{stem}")?;
            }
        }
        tmp.flush()?;
        tmp.persist(path).map_err(|e| NameError::Io(e.error))?;
        Ok(entries.len())
    }
}

/// Normalize a candidate name: lowercase ASCII, forward slashes, strip leading `./` or `/`.
/// Preserves extension for untyped files (`setup2.xml`), callers strip typed extensions when needed.
pub fn normalize_stem(input: &str) -> String {
    let mut s = input.trim().replace('\\', "/").to_ascii_lowercase();
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_string();
    }
    s.trim_start_matches('/').to_string()
}

fn format_with_ext(stem: &str, ext: Option<&str>) -> String {
    match ext {
        Some(e) if !stem.ends_with(&format!(".{e}")) => format!("{stem}.{e}"),
        _ => stem.to_string(),
    }
}

fn hash_matches_stem(expected: u64, stem: &str) -> bool {
    if expected > u32::MAX as u64 {
        name64(stem) == expected
    } else {
        joaat(stem.as_bytes()) == expected as u32 || name64(stem) == expected
    }
}

fn parse_hex_u64(s: &str) -> Result<u64, std::num::ParseIntError> {
    let stripped = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    u64::from_str_radix(stripped, 16)
}

fn expand_candidates(raw: &str) -> Vec<String> {
    let mut out = vec![raw.to_string()];
    let normalized = raw.replace('\\', "/");
    if normalized != raw {
        out.push(normalized.clone());
    }
    // Strip known extension so typed entries (which store hash without ext) also match.
    if let Some((stem, _ext)) = normalized.rsplit_once('.') {
        if !stem.is_empty() {
            out.push(stem.to_string());
        }
    }
    // Also test basename.
    if let Some((_, base)) = normalized.rsplit_once('/') {
        if !base.is_empty() {
            out.push(base.to_string());
            if let Some((stem, _)) = base.rsplit_once('.') {
                if !stem.is_empty() {
                    out.push(stem.to_string());
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolution_precedence_and_harvesting() {
        let p = PlatformProfile::xbox_series();
        let mut reg = NameRegistry::new();
        let h64 = name64("data/version.txt");
        let hj = joaat(b"data/version.txt");

        // Unresolved fallback
        let r = reg.resolve(h64, Some(hj), 0xFF, &p);
        assert!(!r.is_resolved);
        assert_eq!(r.display_name, format!("0x{h64:016x}"));

        // Dictionary import with validation (1 good, 1 mismatched)
        let dict =
            format!("# comment\n0x{h64:016x}=data/version.txt\n0xdeadbeefdeadbeef=wrong_name\n");
        let stats = reg.import_reader(dict.as_bytes()).unwrap();
        assert_eq!(stats.entries_added, 1);
        assert_eq!(stats.mismatched_hashes, 1);
        assert_eq!(
            reg.resolve(h64, Some(hj), 0xFF, &p).source,
            NameSource::Dictionary
        );

        // Local harvest overrides dictionary
        let mut t64 = HashSet::new();
        t64.insert(name64("models/car_demo"));
        let tj = HashSet::new();
        let added = reg.harvest_from_bytes(b"foo models\\car_demo.zdr bar", &t64, &tj);
        assert_eq!(added, 1);
        let res = reg.resolve(name64("models/car_demo"), None, 2, &p);
        assert_eq!(res.display_name, "models/car_demo.zdr");
        assert_eq!(res.source, NameSource::Harvested);

        // Custom label has highest precedence
        reg.set_custom_label(h64, Some(hj), Some("my_version_label".into()));
        let res2 = reg.resolve(h64, Some(hj), 0xFF, &p);
        assert_eq!(res2.display_name, "my_version_label");
        assert_eq!(res2.source, NameSource::CustomLabel);
    }

    #[test]
    fn tsv_hex_word_typed_ext_and_custom_joaat_isolation() {
        let p = PlatformProfile::xbox_series();
        let mut reg = NameRegistry::new();
        let valid_h64 = name64("textures/road");
        let tsv = format!(
            "cafe\tsource_column\n0x{valid_h64:016x}\ttextures/road\n0xdeadbeefdeadbeef\tbad_entry\ntextures/hero.ztd\n"
        );
        let stats = reg.import_reader(tsv.as_bytes()).unwrap();
        assert_eq!(stats.mismatched_hashes, 1);
        assert!(reg.resolve(name64("cafe"), None, 0xFF, &p).is_resolved);
        assert!(
            !reg.resolve(name64("source_column"), None, 0xFF, &p)
                .is_resolved
        );
        assert_eq!(
            reg.resolve(name64("textures/hero"), None, 5, &p)
                .display_name,
            "textures/hero.ztd"
        );

        // Clearing label A must not clear label B sharing the same JOAAT hash.
        let shared_j = 0x1234_5678u32;
        reg.set_custom_label(1, Some(shared_j), Some("label_a".into()));
        reg.set_custom_label(2, Some(shared_j), Some("label_b".into()));
        reg.set_custom_label(1, Some(shared_j), None);
        assert_eq!(reg.resolve_hash_only(shared_j), Some("label_b"));
    }

    #[test]
    fn export_harvested_dictionary_roundtrip() {
        let p = PlatformProfile::xbox_series();
        let mut reg = NameRegistry::new();
        reg.insert_harvested_name("vehicles/miami_gt");
        reg.insert_harvested_name("audio/siren_loop");
        assert_eq!(reg.harvested_entries().len(), 2);

        let dir = tempfile::tempdir().unwrap();
        let txt_path = dir.path().join("harvested.txt");
        let tsv_path = dir.path().join("harvested.tsv");
        assert_eq!(
            reg.export_harvested_dictionary(&txt_path, false).unwrap(),
            2
        );
        assert_eq!(reg.export_harvested_dictionary(&tsv_path, true).unwrap(), 2);

        let mut reg_txt = NameRegistry::new();
        let s_txt = reg_txt.import_dictionary_file(&txt_path).unwrap();
        assert_eq!(s_txt.entries_added, 2);
        assert_eq!(s_txt.mismatched_hashes, 0);
        assert!(
            reg_txt
                .resolve(name64("vehicles/miami_gt"), None, 0xFF, &p)
                .is_resolved
        );

        let mut reg_tsv = NameRegistry::new();
        let s_tsv = reg_tsv.import_dictionary_file(&tsv_path).unwrap();
        assert_eq!(s_tsv.entries_added, 2);
        assert_eq!(s_tsv.mismatched_hashes, 0);
        assert!(
            reg_tsv
                .resolve(name64("audio/siren_loop"), None, 0xFF, &p)
                .is_resolved
        );
    }

    #[test]
    fn mixed_case_joaat_and_independent_targets() {
        let mut reg = NameRegistry::new();
        let j_ci = joaat(b"DemoRoot");
        let j_raw = joaat_raw(b"DemoRoot");
        assert_ne!(j_ci, j_raw);
        let h_shared = name64("demoroot");
        let mut t64 = HashSet::new();
        let mut tj = HashSet::new();
        tj.insert(j_ci);
        tj.insert(j_raw);
        let added = reg.harvest_from_bytes(b"<node name=\"DemoRoot\" />", &t64, &tj);
        assert!(added >= 1);
        assert_eq!(reg.resolve_hash_only(j_ci), Some("DemoRoot"));
        assert_eq!(reg.resolve_hash_only(j_raw), Some("DemoRoot"));
        assert!(reg.has_resolved_joaat(j_ci));
        assert!(reg.has_resolved_joaat(j_raw));
        assert!(reg.has_resolved_name64(h_shared));

        // Even if name64 already exists, an independent target_joaat still matches.
        let mut reg2 = NameRegistry::new();
        reg2.harvest_from_bytes(
            b"target_only",
            &HashSet::from([name64("target_only")]),
            &HashSet::new(),
        );
        let j_only = joaat(b"target_only");
        // Insert a second case-preserved variant sharing the same lowercase stem.
        t64.clear();
        let j_mixed = joaat_raw(b"Target_Only");
        assert!(reg2.harvest_from_bytes(b"Target_Only", &t64, &HashSet::from([j_mixed])) >= 1);
        assert_eq!(reg2.resolve_hash_only(j_mixed), Some("Target_Only"));
        assert!(reg2.has_resolved_joaat(j_only));

        let mut reg3 = NameRegistry::new();
        reg3.insert_dictionary_name("CustomStruct");
        assert_eq!(
            reg3.resolve_hash_only(joaat(b"CustomStruct")),
            Some("CustomStruct")
        );
        assert_eq!(
            reg3.resolve_hash_only(joaat_raw(b"CustomStruct")),
            Some("CustomStruct")
        );
        assert_eq!(
            reg3.resolve_hash64_only(name64("customstruct")),
            Some("customstruct")
        );
    }
}
