//! Frontend-independent GTA VI game discovery, profiles, and incremental SQLite indexer.

pub mod db;
pub mod indexer;
pub mod profiles;
pub mod search;

pub use db::{
    ArchiveRow, EntryListPage, EntryRow, EntrySortField, IndexDb, NewEntryRecord, SortDir,
};
pub use indexer::{
    run_index, IndexConfig, IndexHandle, IndexProgress, IndexState, NoopProgressSink, ProgressSink,
};
pub use profiles::{
    auto_detect_installations, DetectedInstallation, GameProfile, ProfileStatus, ProfileStore,
    ProfileStoreData, ProfileValidation,
};
pub use search::{search_entries, SearchQuery, SearchResultPage};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum IndexError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("profile error: {0}")]
    Profile(String),
}

pub type IndexResult<T> = Result<T, IndexError>;
