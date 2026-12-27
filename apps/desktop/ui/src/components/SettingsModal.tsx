import React, { useState } from "react";
import { BookOpen, DownloadCloud, ExternalLink, FolderSync, RefreshCw, X } from "lucide-react";
import type {
  GameProfile,
  ImportNameDictionaryStats,
  UpdateCheckResult,
} from "../types/vicevi";
import { platformLabel } from "../utils/format";

const UPDATE_REPO_STORAGE_KEY = "vicevi.updateRepo";

interface SettingsModalProps {
  profile: GameProfile;
  maxNestedDepth: number;
  onChangeMaxNestedDepth: (depth: number) => void;
  onClose: () => void;
  onRelink: (newDir: string) => Promise<void>;
  onImportDictionary: (path: string) => Promise<ImportNameDictionaryStats>;
  onFullReindex: () => void;
  onCheckForUpdates: (repo?: string) => Promise<UpdateCheckResult>;
  onOpenReleaseUrl: (url: string) => Promise<void>;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  profile,
  maxNestedDepth,
  onChangeMaxNestedDepth,
  onClose,
  onRelink,
  onImportDictionary,
  onFullReindex,
  onCheckForUpdates,
  onOpenReleaseUrl,
}) => {
  const [relinkDir, setRelinkDir] = useState(profile.game_dir);
  const [dictPath, setDictPath] = useState("");
  const [dictStats, setDictStats] = useState<ImportNameDictionaryStats | null>(null);
  const [updateRepo, setUpdateRepo] = useState(() => {
    try {
      return window.localStorage.getItem(UPDATE_REPO_STORAGE_KEY) ?? "";
    } catch {
      return "";
    }
  });
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [updateResult, setUpdateResult] = useState<UpdateCheckResult | null>(null);
  const [busy, setBusy] = useState(false);

  const keySource = profile.external_tables_path || profile.external_keys_path
    ? "external-tables-keys"
    : profile.exe_path
      ? "runtime-exe"
      : "none";

  const handleImport = async () => {
    if (!dictPath.trim()) return;
    setBusy(true);
    try {
      const stats = await onImportDictionary(dictPath.trim());
      setDictStats(stats);
    } finally {
      setBusy(false);
    }
  };

  const handleRepoChange = (val: string) => {
    setUpdateRepo(val);
    try {
      window.localStorage.setItem(UPDATE_REPO_STORAGE_KEY, val);
    } catch {
      // Ignore storage errors in restricted WebViews.
    }
  };

  const handleCheckUpdates = async () => {
    setCheckingUpdates(true);
    try {
      const res = await onCheckForUpdates(updateRepo.trim() || undefined);
      setUpdateResult(res);
    } finally {
      setCheckingUpdates(false);
    }
  };

  const statusPillClass =
    updateResult?.status === "update_available"
      ? "pill-accent"
      : updateResult?.status === "up_to_date"
        ? "pill-green"
        : "pill-amber";

  const statusPillLabel =
    updateResult?.status === "update_available"
      ? "Update Available"
      : updateResult?.status === "up_to_date"
        ? "Up to Date"
        : updateResult?.status === "not_configured"
          ? "Not Configured"
          : "Unavailable";

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Settings and Hash Dictionaries">
      <div className="modal-card">
        <div className="modal-header">
          <strong>Settings &amp; Hash Dictionaries</strong>
          <button type="button" className="btn-icon" onClick={onClose} aria-label="Close settings">
            <X size={16} />
          </button>
        </div>

        <div className="modal-body">
          <div className="kv-card">
            <div className="kv-row">
              <span className="kv-key">Active Profile</span>
              <span className="kv-val">{profile.name}</span>
            </div>
            <div className="kv-row">
              <span className="kv-key">Platform</span>
              <span className="kv-val">{platformLabel(profile.platform)}</span>
            </div>
            <div className="kv-row">
              <span className="kv-key">Key Source</span>
              <span className={`pill pill-mono ${keySource === "none" ? "pill-amber" : "pill-green"}`}>
                {keySource}
              </span>
            </div>
            <div className="kv-row">
              <span className="kv-key">Executable</span>
              <span className="kv-val mono" style={{ fontSize: 11 }}>{profile.exe_path ?? "Not set"}</span>
            </div>
          </div>

          <div className="form-field">
            <label className="form-label" htmlFor="settings-relink-input">Game Directory (Relink)</label>
            <div style={{ display: "flex", gap: 8 }}>
              <input
                id="settings-relink-input"
                className="text-input mono"
                style={{ flex: 1, fontSize: 12 }}
                value={relinkDir}
                onChange={(e) => setRelinkDir(e.target.value)}
              />
              <button
                type="button"
                className="btn btn-secondary"
                disabled={busy || !relinkDir.trim() || relinkDir === profile.game_dir}
                onClick={async () => {
                  setBusy(true);
                  try {
                    await onRelink(relinkDir.trim());
                  } finally {
                    setBusy(false);
                  }
                }}
              >
                <FolderSync size={13} /> Relink
              </button>
            </div>
          </div>

          <div className="form-field">
            <label className="form-label" htmlFor="settings-dict-input">Import Hash Dictionary (.txt)</label>
            <div style={{ display: "flex", gap: 8 }}>
              <input
                id="settings-dict-input"
                className="text-input mono"
                style={{ flex: 1, fontSize: 12 }}
                value={dictPath}
                onChange={(e) => setDictPath(e.target.value)}
                placeholder="/path/to/community_names.txt"
              />
              <button
                type="button"
                className="btn btn-secondary"
                disabled={busy || !dictPath.trim()}
                onClick={handleImport}
              >
                <BookOpen size={13} /> Import
              </button>
            </div>
            {dictStats && (
              <span className="mono" style={{ fontSize: 11, color: "var(--green)" }}>
                Read {dictStats.lines_read} lines · +{dictStats.entries_added} added · {dictStats.mismatched_hashes} mismatches
              </span>
            )}
          </div>

          <div className="form-field">
            <label className="form-label" htmlFor="settings-depth-input">
              Max Nested RPF9 Indexing Depth: <span className="mono">{maxNestedDepth}</span>
            </label>
            <input
              id="settings-depth-input"
              type="range"
              min={1}
              max={16}
              value={maxNestedDepth}
              onChange={(e) => onChangeMaxNestedDepth(Number(e.target.value))}
            />
          </div>

          <div className="form-field" style={{ borderTop: "1px solid var(--border-subtle)", paddingTop: 12 }}>
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
              <label className="form-label" htmlFor="settings-update-repo-input" style={{ margin: 0 }}>
                Application Updates
              </label>
              <span className="pill pill-neutral pill-mono" style={{ fontSize: 10.5 }}>
                v{updateResult?.current_version ?? "0.1.0"}
              </span>
            </div>
            <div style={{ display: "flex", gap: 8 }}>
              <input
                id="settings-update-repo-input"
                className="text-input mono"
                style={{ flex: 1, fontSize: 12 }}
                value={updateRepo}
                onChange={(e) => handleRepoChange(e.target.value)}
                placeholder="owner/ViceVI"
              />
              <button
                type="button"
                className="btn btn-secondary"
                disabled={checkingUpdates}
                onClick={handleCheckUpdates}
              >
                <DownloadCloud size={13} />
                <span>{checkingUpdates ? "Checking…" : "Check for Updates"}</span>
              </button>
            </div>
            {updateResult && (
              <div className="kv-card" style={{ gap: 8, padding: 10 }}>
                <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                  <span className={`pill pill-mono ${statusPillClass}`} style={{ fontSize: 10.5 }}>
                    {statusPillLabel}
                  </span>
                  <span style={{ fontSize: 12, color: "var(--text)" }}>{updateResult.message}</span>
                </div>
                {updateResult.update_available && (
                  <>
                    {(updateResult.release_name || updateResult.published_at) && (
                      <div style={{ fontSize: 11.5, color: "var(--muted)" }}>
                        {updateResult.release_name ?? `v${updateResult.latest_version}`}
                        {updateResult.published_at ? ` · ${updateResult.published_at.slice(0, 10)}` : ""}
                      </div>
                    )}
                    {updateResult.release_notes && (
                      <div
                        className="mono"
                        style={{
                          fontSize: 11,
                          color: "var(--muted)",
                          whiteSpace: "pre-wrap",
                          maxHeight: 110,
                          overflowY: "auto",
                          padding: 6,
                          borderRadius: "var(--radius-sm)",
                          background: "var(--bg)",
                          border: "1px solid var(--border-subtle)",
                        }}
                      >
                        {updateResult.release_notes}
                      </div>
                    )}
                    <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                      {updateResult.download_url && (
                        <button
                          type="button"
                          className="btn btn-primary btn-sm"
                          onClick={() => void onOpenReleaseUrl(updateResult.download_url!)}
                        >
                          <DownloadCloud size={12} />
                          <span>Download {updateResult.download_name ?? "Update"}</span>
                        </button>
                      )}
                      {updateResult.release_url && (
                        <button
                          type="button"
                          className="btn btn-secondary btn-sm"
                          onClick={() => void onOpenReleaseUrl(updateResult.release_url!)}
                        >
                          <ExternalLink size={12} />
                          <span>View Release</span>
                        </button>
                      )}
                    </div>
                  </>
                )}
              </div>
            )}
          </div>
        </div>

        <div className="modal-footer" style={{ justifyContent: "space-between" }}>
          <button
            type="button"
            className="btn btn-secondary"
            onClick={() => {
              onFullReindex();
              onClose();
            }}
          >
            <RefreshCw size={13} /> Full Reindex
          </button>
          <button type="button" className="btn btn-primary" onClick={onClose}>
            Done
          </button>
        </div>
      </div>
    </div>
  );
};
