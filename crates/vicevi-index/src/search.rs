//! Global search across indexed archives: FTS5 prefix/token matching, exact hash lookup,
//! extension/kind/coverage filters, and fuzzy subsequence re-ranking.

use crate::db::{map_entry_row, EntryRow, EntrySortField, IndexDb, SortDir};
use crate::IndexResult;
use rusqlite::params_from_iter;
use rusqlite::types::Value;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SearchQuery {
    pub text: String,
    pub extension: Option<String>,
    pub asset_kind: Option<String>,
    pub spec_coverage: Option<String>,
    pub limit: usize,
    pub offset: usize,
    #[serde(default)]
    pub sort_by: Option<EntrySortField>,
    #[serde(default)]
    pub sort_dir: Option<SortDir>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResultPage {
    pub items: Vec<EntryRow>,
    pub total_returned: usize,
    pub used_fuzzy_fallback: bool,
}

/// Execute global search against the profile's SQLite index.
pub fn search_entries(db: &IndexDb, q: &SearchQuery) -> IndexResult<SearchResultPage> {
    let limit = if q.limit == 0 { 100 } else { q.limit.min(500) };
    let text = q.text.trim();
    let order_clause = q
        .sort_by
        .unwrap_or(EntrySortField::Name)
        .sql_order_clause(q.sort_dir.unwrap_or(SortDir::Asc));

    // Direct hex hash shortcut (`0x...`).
    if text.starts_with("0x") || text.starts_with("0X") {
        let lower = text.to_ascii_lowercase();
        let pattern = format!("{lower}%");
        let mut sql = String::from(
            "SELECT e.id, e.archive_id, a.virtual_path, e.entry_index, e.virtual_path,
                    e.display_name, e.extension, e.name64_hex, e.joaat_hex, e.type_id,
                    e.asset_kind, e.spec_coverage, e.storage_form, e.stored_size, e.decoded_size,
                    e.is_encrypted, e.is_nested_rpf, e.name_source
             FROM entries e JOIN archives a ON a.id = e.archive_id
             WHERE (e.name64_hex LIKE ? OR e.joaat_hex LIKE ?)",
        );
        let mut bind: Vec<Value> = vec![Value::Text(pattern.clone()), Value::Text(pattern)];
        append_filters(&mut sql, &mut bind, q);
        sql.push(' ');
        sql.push_str(order_clause);
        sql.push_str(" LIMIT ? OFFSET ?");
        bind.push(Value::Integer(limit as i64));
        bind.push(Value::Integer(q.offset as i64));
        let mut stmt = db.conn.prepare(&sql)?;
        let items = stmt
            .query_map(params_from_iter(bind.iter()), map_entry_row)?
            .collect::<Result<Vec<_>, _>>()?;
        let total_returned = items.len();
        return Ok(SearchResultPage {
            items,
            total_returned,
            used_fuzzy_fallback: false,
        });
    }

    // Fast path: empty text -> filtered browse.
    if text.is_empty() {
        let mut sql = String::from(
            "SELECT e.id, e.archive_id, a.virtual_path, e.entry_index, e.virtual_path,
                    e.display_name, e.extension, e.name64_hex, e.joaat_hex, e.type_id,
                    e.asset_kind, e.spec_coverage, e.storage_form, e.stored_size, e.decoded_size,
                    e.is_encrypted, e.is_nested_rpf, e.name_source
             FROM entries e JOIN archives a ON a.id = e.archive_id WHERE 1=1",
        );
        let mut bind: Vec<Value> = Vec::new();
        append_filters(&mut sql, &mut bind, q);
        sql.push(' ');
        sql.push_str(order_clause);
        sql.push_str(" LIMIT ? OFFSET ?");
        bind.push(Value::Integer(limit as i64));
        bind.push(Value::Integer(q.offset as i64));
        let mut stmt = db.conn.prepare(&sql)?;
        let items = stmt
            .query_map(params_from_iter(bind.iter()), map_entry_row)?
            .collect::<Result<Vec<_>, _>>()?;
        let total_returned = items.len();
        return Ok(SearchResultPage {
            items,
            total_returned,
            used_fuzzy_fallback: false,
        });
    }

    // 1. Substring + FTS5 candidate lookup.
    let fts_query = build_fts_query(text);
    let mut items = Vec::new();
    if !fts_query.is_empty() {
        let mut sql = String::from(
            "SELECT e.id, e.archive_id, a.virtual_path, e.entry_index, e.virtual_path,
                    e.display_name, e.extension, e.name64_hex, e.joaat_hex, e.type_id,
                    e.asset_kind, e.spec_coverage, e.storage_form, e.stored_size, e.decoded_size,
                    e.is_encrypted, e.is_nested_rpf, e.name_source
             FROM entries_fts f
             JOIN entries e ON e.id = f.rowid
             JOIN archives a ON a.id = e.archive_id
             WHERE entries_fts MATCH ?",
        );
        let mut bind = vec![Value::Text(fts_query)];
        append_filters(&mut sql, &mut bind, q);
        sql.push_str(" LIMIT ? OFFSET ?");
        bind.push(Value::Integer(limit as i64));
        bind.push(Value::Integer(q.offset as i64));
        if let Ok(mut stmt) = db.conn.prepare(&sql) {
            if let Ok(rows) = stmt.query_map(params_from_iter(bind.iter()), map_entry_row) {
                items = rows.filter_map(Result::ok).collect();
            }
        }
    }

    if !items.is_empty() {
        let needle = text.to_ascii_lowercase();
        items.sort_by_key(|r| fuzzy_score(&r.display_name, &needle).unwrap_or(10_000));
        let total_returned = items.len();
        return Ok(SearchResultPage {
            items,
            total_returned,
            used_fuzzy_fallback: false,
        });
    }

    // 2. Fuzzy LIKE fallback (e.g. `pvs` matching `pausemenu_textures`, or partial tokens).
    let like_pat = format!("%{}%", text.to_ascii_lowercase());
    let mut sql = String::from(
        "SELECT e.id, e.archive_id, a.virtual_path, e.entry_index, e.virtual_path,
                e.display_name, e.extension, e.name64_hex, e.joaat_hex, e.type_id,
                e.asset_kind, e.spec_coverage, e.storage_form, e.stored_size, e.decoded_size,
                e.is_encrypted, e.is_nested_rpf, e.name_source
         FROM entries e JOIN archives a ON a.id = e.archive_id
         WHERE (LOWER(e.display_name) LIKE ? OR LOWER(e.virtual_path) LIKE ?)",
    );
    let mut bind = vec![Value::Text(like_pat.clone()), Value::Text(like_pat)];
    append_filters(&mut sql, &mut bind, q);
    sql.push_str(" LIMIT ?");
    bind.push(Value::Integer((limit * 2) as i64));
    let mut stmt = db.conn.prepare(&sql)?;
    let mut candidates: Vec<EntryRow> = stmt
        .query_map(params_from_iter(bind.iter()), map_entry_row)?
        .collect::<Result<Vec<_>, _>>()?;

    if candidates.is_empty() && text.len() <= 24 {
        // Bounded subsequence fuzzy scan on display_name.
        let mut s_sql = String::from(
            "SELECT e.id, e.archive_id, a.virtual_path, e.entry_index, e.virtual_path,
                    e.display_name, e.extension, e.name64_hex, e.joaat_hex, e.type_id,
                    e.asset_kind, e.spec_coverage, e.storage_form, e.stored_size, e.decoded_size,
                    e.is_encrypted, e.is_nested_rpf, e.name_source
             FROM entries e JOIN archives a ON a.id = e.archive_id WHERE 1=1",
        );
        let mut s_bind = Vec::new();
        append_filters(&mut s_sql, &mut s_bind, q);
        s_sql.push_str(" LIMIT 5000");
        let mut s_stmt = db.conn.prepare(&s_sql)?;
        let pool: Vec<EntryRow> = s_stmt
            .query_map(params_from_iter(s_bind.iter()), map_entry_row)?
            .collect::<Result<Vec<_>, _>>()?;
        let needle = text.to_ascii_lowercase();
        let mut scored: Vec<(i32, EntryRow)> = pool
            .into_iter()
            .filter_map(|row| fuzzy_score(&row.display_name, &needle).map(|sc| (sc, row)))
            .collect();
        scored.sort_by_key(|(sc, _)| *sc);
        candidates = scored.into_iter().skip(q.offset).take(limit).map(|(_, r)| r).collect();
    } else {
        let needle = text.to_ascii_lowercase();
        candidates.sort_by_key(|r| fuzzy_score(&r.display_name, &needle).unwrap_or(10_000));
        candidates = candidates.into_iter().skip(q.offset).take(limit).collect();
    }

    let total_returned = candidates.len();
    Ok(SearchResultPage {
        items: candidates,
        total_returned,
        used_fuzzy_fallback: true,
    })
}

fn append_filters(sql: &mut String, bind: &mut Vec<Value>, q: &SearchQuery) {
    if let Some(ref ext) = q.extension {
        let clean = ext.trim_start_matches('.').to_ascii_lowercase();
        if !clean.is_empty() {
            sql.push_str(" AND LOWER(e.extension) = ?");
            bind.push(Value::Text(clean));
        }
    }
    if let Some(ref kind) = q.asset_kind {
        if !kind.is_empty() {
            sql.push_str(" AND e.asset_kind = ?");
            bind.push(Value::Text(kind.clone()));
        }
    }
    if let Some(ref cov) = q.spec_coverage {
        if !cov.is_empty() {
            sql.push_str(" AND e.spec_coverage = ?");
            bind.push(Value::Text(cov.clone()));
        }
    }
}

fn build_fts_query(raw: &str) -> String {
    raw.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|t| !t.is_empty())
        .map(|t| format!("{t}*"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Simple subsequence fuzzy scorer (lower = better match).
fn fuzzy_score(haystack: &str, needle: &str) -> Option<i32> {
    let h = haystack.to_ascii_lowercase();
    if h == needle {
        return Some(0);
    }
    if h.starts_with(needle) {
        return Some(5 + (h.len() - needle.len()) as i32);
    }
    if let Some(pos) = h.find(needle) {
        return Some(20 + pos as i32);
    }
    let mut hi = h.bytes().enumerate();
    let mut score = 100i32;
    let mut prev = 0usize;
    for nb in needle.bytes() {
        let mut matched = false;
        for (idx, hb) in hi.by_ref() {
            if hb == nb {
                score += (idx - prev) as i32;
                prev = idx + 1;
                matched = true;
                break;
            }
        }
        if !matched {
            return None;
        }
    }
    Some(score)
}
