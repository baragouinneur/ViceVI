import React, { useState } from "react";
import {
  BookOpen,
  DownloadCloud,
  ExternalLink,
  FolderSync,
  Minus,
  Plus,
  RefreshCw,
  SlidersHorizontal,
  X,
} from "lucide-react";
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
        ? "Up to date"
        : updateResult?.status === "not_configured"
          ? "Not Configured"
          : "Unavailable";

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Settings and Hash Dictionaries">
      <div className="modal-card modal-settings">
        <div className="modal-header">
          <div style={{ display: "flex", alignItems: "center", gap: 9 }}>
            <SlidersHorizontal size={15} color="var(--accent)" />
            <strong style={{ fontSize: 14 }}>Settings &amp; Hash Dictionaries</strong>
          </div>
          <button type="button" className="btn-icon btn-icon-sm" onClick={onClose} aria-label="Close settings">
            <X size={14} />
          </button>
        </div>

        <div className="modal-body" style={{ gap: 14 }}>
          {/* Section 1: Active Profile & Key Source (Screen 08) */}
          <section className="settings-section">
            <div className="settings-section-head">
              <strong style={{ fontSize: 13 }}>Active Profile &amp; Key Source</strong>
              <span className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
                Profile: {profile.name} · {platformLabel(profile.platform)}
              </span>
            </div>

            <div className="form-field">
              <label className="form-label" htmlFor="settings-relink-input">Game Directory</label>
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
                  <FolderSync size={13} />
                  <span>Change</span>
                </button>
              </div>
            </div>

            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 10 }}>
              <span style={{ fontSize: 12, color: "var(--muted)" }}>Key Source</span>
              <span className={`pill pill-mono ${keySource === "none" ? "pill-amber" : "pill-green"}`}>
                <span className={`status-dot ${keySource === "none" ? "dot-amber" : "dot-green"}`} style={{ width: 6, height: 6 }} />
                <span>{keySource === "none" ? "none" : `${keySource} · Verified`}</span>
              </span>
            </div>

            <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10 }}>
              <div className="form-field">
                <span className="form-label">External tables.bin (Optional)</span>
                <div className="text-input mono truncate" style={{ fontSize: 11, color: "var(--subtle)" }}>
                  {profile.external_tables_path ?? "Auto-detected from runtime"}
                </div>
              </div>
              <div className="form-field">
                <span className="form-label">External keys.bin (Optional)</span>
                <div className="text-input mono truncate" style={{ fontSize: 11, color: "var(--subtle)" }}>
                  {profile.external_keys_path ?? "Auto-detected from runtime"}
                </div>
              </div>
            </div>

            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 12, paddingTop: 2 }}>
              <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                <span style={{ fontSize: 12.5, fontWeight: 600 }}>Max Nested RPF Depth</span>
                <span style={{ fontSize: 11.5, color: "var(--muted)" }}>
                  Limits recursive archive mounting depth
                </span>
              </div>
              <div className="depth-stepper" role="group" aria-label="Max nested RPF depth">
                <button
                  type="button"
                  aria-label="Decrease max nested depth"
                  disabled={maxNestedDepth <= 1}
                  onClick={() => onChangeMaxNestedDepth(Math.max(1, maxNestedDepth - 1))}
                >
                  <Minus size={12} />
                </button>
                <span>{maxNestedDepth}</span>
                <button
                  type="button"
                  aria-label="Increase max nested depth"
                  disabled={maxNestedDepth >= 16}
                  onClick={() => onChangeMaxNestedDepth(Math.min(16, maxNestedDepth + 1))}
                >
                  <Plus size={12} />
                </button>
              </div>
            </div>
          </section>

          {/* Section 2: Hash Dictionaries & Custom Labels (Screen 08) */}
          <section className="settings-section">
            <div className="settings-section-head">
              <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                <strong style={{ fontSize: 13 }}>Hash Dictionaries &amp; Custom Labels</strong>
                <span style={{ fontSize: 11.5, color: "var(--muted)" }}>
                  Import community Murmur3 / JOAAT hash lists (.txt / .csv)
                </span>
              </div>
            </div>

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
                <BookOpen size={13} />
                <span>Import Dictionary</span>
              </button>
            </div>
            {dictStats && (
              <span className="mono" style={{ fontSize: 11, color: "var(--green)" }}>
                Read {dictStats.lines_read} lines · +{dictStats.entries_added} added · {dictStats.mismatched_hashes} mismatches
              </span>
            )}
          </section>

          {/* Section 3: Application Updates (Screen 08) */}
          <section className="settings-section">
            <div className="settings-section-head">
              <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
                <strong style={{ fontSize: 13 }}>Application Updates</strong>
                <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                  <span className="mono" style={{ fontSize: 11.5, color: "var(--muted)" }}>
                    ViceVI v{updateResult?.current_version ?? "0.1.5"} (GitHub Releases)
                  </span>
                  {updateResult && (
                    <span className={`pill pill-mono ${statusPillClass}`} style={{ fontSize: 10.5 }}>
                      {statusPillLabel}
                    </span>
                  )}
                </div>
              </div>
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

            <div className="form-field">
              <label className="form-label" htmlFor="settings-update-repo-input">GitHub Repository (Optional Override)</label>
              <input
                id="settings-update-repo-input"
                className="text-input mono"
                style={{ fontSize: 11.5 }}
                value={updateRepo}
                onChange={(e) => handleRepoChange(e.target.value)}
                placeholder="baragouinneur/ViceVI"
              />
            </div>

            {updateResult && (
              <div className="kv-card" style={{ gap: 8, padding: 10, display: "flex", flexDirection: "column" }}>
                <span style={{ fontSize: 12, color: "var(--text)" }}>{updateResult.message}</span>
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
          </section>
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
            <RefreshCw size={13} />
            <span>Full Reindex</span>
          </button>
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <button type="button" className="btn btn-secondary" onClick={onClose}>
              Cancel
            </button>
            <button type="button" className="btn btn-primary" onClick={onClose}>
              Save Settings
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
