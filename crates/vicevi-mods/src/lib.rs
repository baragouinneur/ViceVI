//! Edit Mode workspace, `mod.toml` v2 structural patch engine, conflict detection,
//! pre-flight verification, atomic deployment, and 1-click rollback.

pub mod diff_gen;
pub mod manager;
pub mod manifest;
pub mod patch;
pub mod presets;
pub mod workspace;

pub use diff_gen::generate_structural_ops;
pub use manager::{
    ConflictReport, DeployArchivePlan, DeployOptions, DeployPreflight, DeployReceipt,
    DeployTargetMode, InstalledMod, ModManager,
};
pub use manifest::{ModAddonFile, ModManifest, ModMeta, ModPatch, PatchOp};
pub use patch::{apply_op, apply_patch, parse_archive_chain, sha256_hex};
pub use presets::{ApplyPresetResult, ModPreset, ModPresetEntry, PresetStore};
pub use workspace::{ChangeSetState, EditWorkspace, ExportModStats, StagedChange};

/// Virtual archive key targeting loose non-archive files on disk inside `game_dir`.
pub const LOOSE_FILES_ARCHIVE: &str = "@loose";

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ModError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("RPF9 error: {0}")]
    Rpf(#[from] vicevi_rpf9::RpfError),
    #[error("manifest error: {0}")]
    Manifest(String),
    #[error("patch error: {0}")]
    Patch(String),
    #[error("precondition failed: {0}")]
    Precondition(String),
    #[error("safety refusal: {0}")]
    SafetyRefusal(String),
}

pub type ModResult<T> = Result<T, ModError>;
