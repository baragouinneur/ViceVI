//! Per-profile persistent SQLite database (WAL mode, FTS5 global search, integrity check, transactions).

use crate::{IndexError, IndexResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const SCHEMA_VERSION: i64 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveRow {
    pub id: i64,
    pub virtual_path: String,
    pub disk_path: String,
    pub parent_archive_id: Option<i64>,
    pub file_size: i64,
    pub mtime_ns: i64,
    pub header_fingerprint: String,
    pub toc_encrypted: bool,
    pub entry_count: i64,
    pub status: String, // "ok" | "corrupt" | "locked" | "unsupported"
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntryRow {
    pub id: i64,
    pub archive_id: i64,
    pub archive_path: String,
    pub entry_index: i64,
    pub virtual_path: String,
    pub display_name: String,
    pub extension: Option<String>,
    pub name64_hex: String,
    pub joaat_hex: Option<String>,
    pub type_id: i64,
    pub asset_kind: String,
    pub spec_coverage: String,
    pub storage_form: String,
    pub stored_size: i64,
    pub decoded_size: i64,
    pub is_encrypted: bool,
    pub is_nested_rpf: bool,
    pub name_source: String,
}

pub struct IndexDb {
    pub conn: Connection,
}

impl IndexDb {
    pub fn open(path: &Path) -> IndexResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;

        let db = Self { conn };
        db.migrate()?;
        Ok(db)
    }

    pub fn integrity_check(&self) -> IndexResult<bool> {
        let res: String = self
            .conn
            .query_row("PRAGMA integrity_check;", [], |r| r.get(0))?;
        Ok(res.eq_ignore_ascii_case("ok"))
    }

    fn migrate(&self) -> IndexResult<()> {
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS index_meta (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS archives (
                id                 INTEGER PRIMARY KEY AUTOINCREMENT,
                virtual_path       TEXT NOT NULL UNIQUE,
                disk_path          TEXT NOT NULL,
                parent_archive_id  INTEGER REFERENCES archives(id) ON DELETE CASCADE,
                file_size          INTEGER NOT NULL,
                mtime_ns           INTEGER NOT NULL,
                header_fingerprint TEXT NOT NULL,
                toc_encrypted      INTEGER NOT NULL DEFAULT 0,
                entry_count        INTEGER NOT NULL DEFAULT 0,
                status             TEXT NOT NULL,
                error_message      TEXT,
                indexed_at         TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS entries (
                id             INTEGER PRIMARY KEY AUTOINCREMENT,
                archive_id     INTEGER NOT NULL REFERENCES archives(id) ON DELETE CASCADE,
                entry_index    INTEGER NOT NULL,
                virtual_path   TEXT NOT NULL,
                display_name   TEXT NOT NULL,
                extension      TEXT,
                name64_hex     TEXT NOT NULL,
                joaat_hex      TEXT,
                type_id        INTEGER NOT NULL,
                asset_kind     TEXT NOT NULL,
                spec_coverage  TEXT NOT NULL,
                storage_form   TEXT NOT NULL,
                stored_size    INTEGER NOT NULL,
                decoded_size   INTEGER NOT NULL,
                is_encrypted   INTEGER NOT NULL DEFAULT 0,
                is_nested_rpf  INTEGER NOT NULL DEFAULT 0,
                name_source    TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_entries_archive ON entries(archive_id);
            CREATE INDEX IF NOT EXISTS idx_entries_ext ON entries(extension);
            CREATE INDEX IF NOT EXISTS idx_entries_kind ON entries(asset_kind);
            CREATE INDEX IF NOT EXISTS idx_entries_name64 ON entries(name64_hex);
            CREATE INDEX IF NOT EXISTS idx_entries_joaat ON entries(joaat_hex);

            CREATE VIRTUAL TABLE IF NOT EXISTS entries_fts USING fts5(
                display_name,
                virtual_path,
                extension,
                name64_hex,
                joaat_hex,
                content='entries',
                content_rowid='id'
            );

            CREATE TRIGGER IF NOT EXISTS entries_ai AFTER INSERT ON entries BEGIN
                INSERT INTO entries_fts(rowid, display_name, virtual_path, extension, name64_hex, joaat_hex)
                VALUES (new.id, new.display_name, new.virtual_path, COALESCE(new.extension,''), new.name64_hex, COALESCE(new.joaat_hex,''));
            END;

            CREATE TRIGGER IF NOT EXISTS entries_ad AFTER DELETE ON entries BEGIN
                INSERT INTO entries_fts(entries_fts, rowid, display_name, virtual_path, extension, name64_hex, joaat_hex)
                VALUES('delete', old.id, old.display_name, old.virtual_path, COALESCE(old.extension,''), old.name64_hex, COALESCE(old.joaat_hex,''));
            END;

            CREATE TRIGGER IF NOT EXISTS entries_au AFTER UPDATE ON entries BEGIN
                INSERT INTO entries_fts(entries_fts, rowid, display_name, virtual_path, extension, name64_hex, joaat_hex)
                VALUES('delete', old.id, old.display_name, old.virtual_path, COALESCE(old.extension,''), old.name64_hex, COALESCE(old.joaat_hex,''));
                INSERT INTO entries_fts(rowid, display_name, virtual_path, extension, name64_hex, joaat_hex)
                VALUES (new.id, new.display_name, new.virtual_path, COALESCE(new.extension,''), new.name64_hex, COALESCE(new.joaat_hex,''));
            END;

            CREATE TABLE IF NOT EXISTS custom_labels (
                hash64_hex TEXT PRIMARY KEY,
                joaat_hex  TEXT,
                label      TEXT NOT NULL
            );
            ",
        )?;

        self.conn.execute(
            "INSERT OR REPLACE INTO index_meta(key, value) VALUES('schema_version', ?1)",
            params![SCHEMA_VERSION.to_string()],
        )?;
        Ok(())
    }

    pub fn lookup_archive(&self, virtual_path: &str) -> IndexResult<Option<ArchiveRow>> {
        let row = self
            .conn
            .query_row(
                "SELECT id, virtual_path, disk_path, parent_archive_id, file_size, mtime_ns,
                        header_fingerprint, toc_encrypted, entry_count, status, error_message
                 FROM archives WHERE virtual_path = ?1",
                params![virtual_path],
                |r| {
                    Ok(ArchiveRow {
                        id: r.get(0)?,
                        virtual_path: r.get(1)?,
                        disk_path: r.get(2)?,
                        parent_archive_id: r.get(3)?,
                        file_size: r.get(4)?,
                        mtime_ns: r.get(5)?,
                        header_fingerprint: r.get(6)?,
                        toc_encrypted: r.get::<_, i64>(7)? != 0,
                        entry_count: r.get(8)?,
                        status: r.get(9)?,
                        error_message: r.get(10)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn clear_all(&mut self) -> IndexResult<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM entries", [])?;
        tx.execute("DELETE FROM archives", [])?;
        tx.commit()?;
        Ok(())
    }

    /// Transactionally replace an archive record and all its child entries (cascade deletes descendants).
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_archive_and_entries(
        &mut self,
        virtual_path: &str,
        disk_path: &str,
        parent_archive_id: Option<i64>,
        file_size: i64,
        mtime_ns: i64,
        header_fingerprint: &str,
        toc_encrypted: bool,
        status: &str,
        error_message: Option<&str>,
        entries: &[NewEntryRecord],
    ) -> IndexResult<i64> {
        let tx = self.conn.transaction()?;
        // Remove previous archive row (ON DELETE CASCADE removes old entries & nested archives).
        tx.execute(
            "DELETE FROM archives WHERE virtual_path = ?1",
            params![virtual_path],
        )?;
        let now = jiff::Timestamp::now().to_string();
        tx.execute(
            "INSERT INTO archives(
                virtual_path, disk_path, parent_archive_id, file_size, mtime_ns,
                header_fingerprint, toc_encrypted, entry_count, status, error_message, indexed_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                virtual_path,
                disk_path,
                parent_archive_id,
                file_size,
                mtime_ns,
                header_fingerprint,
                if toc_encrypted { 1 } else { 0 },
                entries.len() as i64,
                status,
                error_message,
                now
            ],
        )?;
        let archive_id = tx.last_insert_rowid();

        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO entries(
                    archive_id, entry_index, virtual_path, display_name, extension,
                    name64_hex, joaat_hex, type_id, asset_kind, spec_coverage,
                    storage_form, stored_size, decoded_size, is_encrypted, is_nested_rpf, name_source
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            )?;
            for e in entries {
                stmt.execute(params![
                    archive_id,
                    e.entry_index,
                    e.virtual_path,
                    e.display_name,
                    e.extension,
                    e.name64_hex,
                    e.joaat_hex,
                    e.type_id,
                    e.asset_kind,
                    e.spec_coverage,
                    e.storage_form,
                    e.stored_size,
                    e.decoded_size,
                    if e.is_encrypted { 1 } else { 0 },
                    if e.is_nested_rpf { 1 } else { 0 },
                    e.name_source,
                ])?;
            }
        }
        tx.commit()?;
        Ok(archive_id)
    }

    pub fn list_archives(&self) -> IndexResult<Vec<ArchiveRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, virtual_path, disk_path, parent_archive_id, file_size, mtime_ns,
                    header_fingerprint, toc_encrypted, entry_count, status, error_message
             FROM archives ORDER BY virtual_path",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ArchiveRow {
                    id: r.get(0)?,
                    virtual_path: r.get(1)?,
                    disk_path: r.get(2)?,
                    parent_archive_id: r.get(3)?,
                    file_size: r.get(4)?,
                    mtime_ns: r.get(5)?,
                    header_fingerprint: r.get(6)?,
                    toc_encrypted: r.get::<_, i64>(7)? != 0,
                    entry_count: r.get(8)?,
                    status: r.get(9)?,
                    error_message: r.get(10)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntrySortField {
    #[default]
    Name,
    Kind,
    Coverage,
    Storage,
    Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortDir {
    #[default]
    Asc,
    Desc,
}

impl EntrySortField {
    pub fn sql_order_clause(self, dir: SortDir) -> &'static str {
        match (self, dir) {
            (Self::Name, SortDir::Asc) => "ORDER BY LOWER(e.display_name) ASC, e.id ASC",
            (Self::Name, SortDir::Desc) => "ORDER BY LOWER(e.display_name) DESC, e.id DESC",
            (Self::Kind, SortDir::Asc) => "ORDER BY e.asset_kind ASC, LOWER(e.display_name) ASC",
            (Self::Kind, SortDir::Desc) => "ORDER BY e.asset_kind DESC, LOWER(e.display_name) ASC",
            (Self::Coverage, SortDir::Asc) => {
                "ORDER BY e.spec_coverage ASC, LOWER(e.display_name) ASC"
            }
            (Self::Coverage, SortDir::Desc) => {
                "ORDER BY e.spec_coverage DESC, LOWER(e.display_name) ASC"
            }
            (Self::Storage, SortDir::Asc) => {
                "ORDER BY e.storage_form ASC, LOWER(e.display_name) ASC"
            }
            (Self::Storage, SortDir::Desc) => {
                "ORDER BY e.storage_form DESC, LOWER(e.display_name) ASC"
            }
            (Self::Size, SortDir::Asc) => "ORDER BY e.decoded_size ASC, LOWER(e.display_name) ASC",
            (Self::Size, SortDir::Desc) => {
                "ORDER BY e.decoded_size DESC, LOWER(e.display_name) ASC"
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntryListPage {
    pub items: Vec<EntryRow>,
    pub total_in_archive: u64,
    pub has_more: bool,
}

impl IndexDb {
    pub fn list_entries_in_archive_paged(
        &self,
        archive_virtual_path: &str,
        limit: usize,
        offset: usize,
        sort_by: EntrySortField,
        sort_dir: SortDir,
    ) -> IndexResult<EntryListPage> {
        let total: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM entries e JOIN archives a ON a.id = e.archive_id WHERE a.virtual_path = ?1",
            params![archive_virtual_path],
            |r| r.get(0),
        )?;
        let order = sort_by.sql_order_clause(sort_dir);
        let sql = format!(
            "SELECT e.id, e.archive_id, a.virtual_path, e.entry_index, e.virtual_path,
                    e.display_name, e.extension, e.name64_hex, e.joaat_hex, e.type_id,
                    e.asset_kind, e.spec_coverage, e.storage_form, e.stored_size, e.decoded_size,
                    e.is_encrypted, e.is_nested_rpf, e.name_source
             FROM entries e
             JOIN archives a ON a.id = e.archive_id
             WHERE a.virtual_path = ?1
             {order}
             LIMIT ?2 OFFSET ?3"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let items = stmt
            .query_map(
                params![archive_virtual_path, limit as i64, offset as i64],
                map_entry_row,
            )?
            .collect::<Result<Vec<_>, _>>()?;
        let total_u64 = total.max(0) as u64;
        let has_more = (offset as u64).saturating_add(items.len() as u64) < total_u64;
        Ok(EntryListPage {
            items,
            total_in_archive: total_u64,
            has_more,
        })
    }

    pub fn list_entries_in_archive(
        &self,
        archive_virtual_path: &str,
        limit: usize,
        offset: usize,
    ) -> IndexResult<Vec<EntryRow>> {
        Ok(self
            .list_entries_in_archive_paged(
                archive_virtual_path,
                limit,
                offset,
                EntrySortField::Name,
                SortDir::Asc,
            )?
            .items)
    }

    pub fn stats(&self) -> IndexResult<(i64, i64, i64)> {
        let archives: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM archives", [], |r| r.get(0))?;
        let entries: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM entries", [], |r| r.get(0))?;
        let failed: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM archives WHERE status != 'ok'",
            [],
            |r| r.get(0),
        )?;
        Ok((archives, entries, failed))
    }

    pub fn set_custom_label(
        &self,
        hash64_hex: &str,
        joaat_hex: Option<&str>,
        label: &str,
    ) -> IndexResult<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO custom_labels(hash64_hex, joaat_hex, label) VALUES (?1, ?2, ?3)",
            params![hash64_hex.to_ascii_lowercase(), joaat_hex.map(|s| s.to_ascii_lowercase()), label],
        )?;
        Ok(())
    }

    pub fn load_custom_labels(&self) -> IndexResult<Vec<(String, Option<String>, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT hash64_hex, joaat_hex, label FROM custom_labels")?;
        let out = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(out)
    }

    /// Re-resolve entry display names against `names` inside a single transaction.
    /// Fires the `entries_au` trigger so FTS5 search immediately reflects newly imported dictionaries.
    pub fn refresh_resolved_names(
        &mut self,
        names: &vicevi_names::NameRegistry,
        platform: vicevi_crypto::PlatformKind,
    ) -> IndexResult<usize> {
        let profile = vicevi_crypto::PlatformProfile::for_kind(platform);
        type RefreshRow = (i64, String, String, String, Option<String>, i64, String);
        let rows: Vec<RefreshRow> = {
            let mut stmt = self.conn.prepare(
                "SELECT e.id, a.virtual_path, e.display_name, e.name64_hex, e.joaat_hex, e.type_id, e.name_source
                 FROM entries e
                 JOIN archives a ON a.id = e.archive_id",
            )?;
            let mapped = stmt.query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            })?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };

        let mut updates: Vec<(i64, String, String, String)> = Vec::new();
        for (id, arch_vpath, cur_name, n64_hex, j_hex, type_id, cur_src) in rows {
            let Ok(h64) = u64::from_str_radix(
                n64_hex.trim_start_matches("0x").trim_start_matches("0X"),
                16,
            ) else {
                continue;
            };
            let joaat = j_hex.as_deref().and_then(|s| {
                u32::from_str_radix(s.trim_start_matches("0x").trim_start_matches("0X"), 16).ok()
            });
            let resolved = names.resolve(h64, joaat, type_id as u8, &profile);
            let new_src = match resolved.source {
                vicevi_names::NameSource::CustomLabel => "custom_label",
                vicevi_names::NameSource::Harvested => "harvested",
                vicevi_names::NameSource::Dictionary => "dictionary",
                vicevi_names::NameSource::Unresolved => "unresolved",
            };
            if arch_vpath == crate::LOOSE_FILES_ARCHIVE || cur_src == "disk" {
                continue;
            }
            if cur_src == "custom_label" && new_src != "custom_label" {
                continue;
            }
            if resolved.is_resolved && (resolved.display_name != cur_name || new_src != cur_src) {
                let new_vpath = format!("{arch_vpath}/{}", resolved.display_name);
                updates.push((id, resolved.display_name, new_vpath, new_src.to_string()));
            }
        }

        if updates.is_empty() {
            return Ok(0);
        }
        let count = updates.len();
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "UPDATE entries SET display_name = ?1, virtual_path = ?2, name_source = ?3 WHERE id = ?4",
            )?;
            for (id, dname, vpath, src) in updates {
                stmt.execute(params![dname, vpath, src, id])?;
            }
        }
        tx.commit()?;
        Ok(count)
    }

    /// Look up a single indexed entry by archive virtual path, Murmur3-64 hex hash, and optional type id.
    pub fn find_entry_by_archive_and_hash(
        &self,
        archive_virtual_path: &str,
        name64_hex: &str,
        type_id: Option<i64>,
    ) -> IndexResult<Option<EntryRow>> {
        let lower_hash = name64_hex.to_ascii_lowercase();
        let row = if let Some(tid) = type_id {
            self.conn
                .query_row(
                    "SELECT e.id, e.archive_id, a.virtual_path, e.entry_index, e.virtual_path,
                            e.display_name, e.extension, e.name64_hex, e.joaat_hex, e.type_id,
                            e.asset_kind, e.spec_coverage, e.storage_form, e.stored_size, e.decoded_size,
                            e.is_encrypted, e.is_nested_rpf, e.name_source
                     FROM entries e
                     JOIN archives a ON a.id = e.archive_id
                     WHERE a.virtual_path = ?1 AND LOWER(e.name64_hex) = ?2 AND e.type_id = ?3
                     LIMIT 1",
                    params![archive_virtual_path, lower_hash, tid],
                    map_entry_row,
                )
                .optional()?
        } else {
            self.conn
                .query_row(
                    "SELECT e.id, e.archive_id, a.virtual_path, e.entry_index, e.virtual_path,
                            e.display_name, e.extension, e.name64_hex, e.joaat_hex, e.type_id,
                            e.asset_kind, e.spec_coverage, e.storage_form, e.stored_size, e.decoded_size,
                            e.is_encrypted, e.is_nested_rpf, e.name_source
                     FROM entries e
                     JOIN archives a ON a.id = e.archive_id
                     WHERE a.virtual_path = ?1 AND LOWER(e.name64_hex) = ?2
                     LIMIT 1",
                    params![archive_virtual_path, lower_hash],
                    map_entry_row,
                )
                .optional()?
        };
        Ok(row)
    }

    /// Delete archive rows for top-level files that no longer exist on disk.
    pub fn prune_missing_disk_archives(
        &mut self,
        valid_disk_paths: &std::collections::HashSet<String>,
    ) -> IndexResult<usize> {
        let rows = self.list_archives()?;
        let mut removed = 0usize;
        let tx = self.conn.transaction()?;
        for r in rows {
            if r.parent_archive_id.is_none() && !valid_disk_paths.contains(&r.disk_path) {
                tx.execute("DELETE FROM archives WHERE id = ?1", params![r.id])?;
                removed += 1;
            }
        }
        tx.commit()?;
        Ok(removed)
    }

    /// Return `(unresolved_name64_set, unresolved_joaat_set)` for local string harvesting.
    pub fn unresolved_hash_sets(
        &self,
    ) -> IndexResult<(
        std::collections::HashSet<u64>,
        std::collections::HashSet<u32>,
    )> {
        let mut h64_set = std::collections::HashSet::new();
        let mut j_set = std::collections::HashSet::new();
        let mut stmt = self.conn.prepare(
            "SELECT name64_hex, joaat_hex FROM entries WHERE name_source = 'unresolved'",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })?;
        for row in rows {
            let (n64_hex, j_hex) = row?;
            if let Ok(v) = u64::from_str_radix(
                n64_hex.trim_start_matches("0x").trim_start_matches("0X"),
                16,
            ) {
                h64_set.insert(v);
            }
            if let Some(jh) = j_hex {
                if let Ok(v) =
                    u32::from_str_radix(jh.trim_start_matches("0x").trim_start_matches("0X"), 16)
                {
                    j_set.insert(v);
                }
            }
        }
        Ok((h64_set, j_set))
    }

    /// List decoded-size-bounded text/metadata archive entries suitable for local string harvesting.
    pub fn list_harvestable_entries(
        &self,
        max_decoded_size: u64,
    ) -> IndexResult<Vec<HarvestableEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT a.virtual_path, a.disk_path, e.display_name, e.name64_hex, e.type_id, e.asset_kind, e.decoded_size
             FROM entries e
             JOIN archives a ON a.id = e.archive_id
             WHERE a.status = 'ok'
               AND e.asset_kind IN ('xml_text', 'metadata_psin', 'metadata_rbf0', 'text_table')
               AND e.decoded_size > 0
               AND e.decoded_size <= ?1
             ORDER BY a.virtual_path, e.entry_index",
        )?;
        let max_i64 = i64::try_from(max_decoded_size).unwrap_or(i64::MAX);
        let mapped = stmt.query_map(params![max_i64], |r| {
            let arch_vpath: String = r.get(0)?;
            let disk_path: String = r.get(1)?;
            let display_name: String = r.get(2)?;
            let n64_hex: String = r.get(3)?;
            let type_id: i64 = r.get(4)?;
            let asset_kind: String = r.get(5)?;
            let decoded_size: i64 = r.get(6)?;
            Ok((
                arch_vpath,
                disk_path,
                display_name,
                n64_hex,
                type_id,
                asset_kind,
                decoded_size,
            ))
        })?;
        let mut out = Vec::new();
        for row in mapped {
            let (arch_vpath, disk_path, display_name, n64_hex, type_id, asset_kind, decoded_size) =
                row?;
            let Ok(h64) = u64::from_str_radix(
                n64_hex.trim_start_matches("0x").trim_start_matches("0X"),
                16,
            ) else {
                continue;
            };
            out.push(HarvestableEntry {
                archive_virtual_path: arch_vpath,
                disk_path,
                display_name,
                name64: h64,
                type_id: type_id.clamp(0, 255) as u8,
                asset_kind,
                decoded_size: decoded_size.max(0) as u64,
            });
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HarvestableEntry {
    pub archive_virtual_path: String,
    pub disk_path: String,
    pub display_name: String,
    pub name64: u64,
    pub type_id: u8,
    pub asset_kind: String,
    pub decoded_size: u64,
}

pub(crate) fn map_entry_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<EntryRow> {
    Ok(EntryRow {
        id: r.get(0)?,
        archive_id: r.get(1)?,
        archive_path: r.get(2)?,
        entry_index: r.get(3)?,
        virtual_path: r.get(4)?,
        display_name: r.get(5)?,
        extension: r.get(6)?,
        name64_hex: r.get(7)?,
        joaat_hex: r.get(8)?,
        type_id: r.get(9)?,
        asset_kind: r.get(10)?,
        spec_coverage: r.get(11)?,
        storage_form: r.get(12)?,
        stored_size: r.get(13)?,
        decoded_size: r.get(14)?,
        is_encrypted: r.get::<_, i64>(15)? != 0,
        is_nested_rpf: r.get::<_, i64>(16)? != 0,
        name_source: r.get(17)?,
    })
}

#[derive(Debug, Clone)]
pub struct NewEntryRecord {
    pub entry_index: i64,
    pub virtual_path: String,
    pub display_name: String,
    pub extension: Option<String>,
    pub name64_hex: String,
    pub joaat_hex: Option<String>,
    pub type_id: i64,
    pub asset_kind: String,
    pub spec_coverage: String,
    pub storage_form: String,
    pub stored_size: i64,
    pub decoded_size: i64,
    pub is_encrypted: bool,
    pub is_nested_rpf: bool,
    pub name_source: String,
}

impl IndexError {
    #[allow(dead_code)]
    fn from_sql(e: rusqlite::Error) -> Self {
        Self::Sqlite(e)
    }
}

#[cfg(test)]
mod sort_tests {
    use super::*;

    #[test]
    fn paged_archive_entries_sort_by_all_columns() {
        let db_path =
            std::env::temp_dir().join(format!("vicevi_sort_test_{}.sqlite", uuid::Uuid::new_v4()));
        let mut db = IndexDb::open(&db_path).unwrap();
        let mk = |idx: i64, name: &str, kind: &str, size: i64| NewEntryRecord {
            entry_index: idx,
            virtual_path: format!("common.rpf/{name}"),
            display_name: name.into(),
            extension: Some("ztd".into()),
            name64_hex: format!("0x{idx:016x}"),
            joaat_hex: None,
            type_id: 5,
            asset_kind: kind.into(),
            spec_coverage: "verified".into(),
            storage_form: "deflate".into(),
            stored_size: size / 2,
            decoded_size: size,
            is_encrypted: false,
            is_nested_rpf: false,
            name_source: "dictionary".into(),
        };
        db.upsert_archive_and_entries(
            "common.rpf",
            "common.rpf",
            None,
            1024,
            0,
            "fp",
            false,
            "ok",
            None,
            &[
                mk(0, "zeta.ztd", "texture_dict", 100),
                mk(1, "alpha.awc", "audio_awc", 5000),
                mk(2, "mid.meta", "xml_text", 500),
            ],
        )
        .unwrap();

        let p_name = db
            .list_entries_in_archive_paged("common.rpf", 2, 0, EntrySortField::Name, SortDir::Asc)
            .unwrap();
        assert_eq!(p_name.total_in_archive, 3);
        assert!(p_name.has_more);
        assert_eq!(p_name.items[0].display_name, "alpha.awc");
        assert_eq!(p_name.items[1].display_name, "mid.meta");

        let p_size = db
            .list_entries_in_archive_paged("common.rpf", 10, 0, EntrySortField::Size, SortDir::Desc)
            .unwrap();
        assert!(!p_size.has_more);
        assert_eq!(p_size.items[0].display_name, "alpha.awc");
        assert_eq!(p_size.items[2].display_name, "zeta.ztd");
        drop(db);
        let _ = std::fs::remove_file(&db_path);
    }
}
