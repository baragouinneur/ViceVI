import React, { useState } from "react";
import {
  BookOpen,
  DownloadCloud,
  ExternalLink,
  FlaskConical,
  FolderOpen,
  Gamepad2,
  HardDrive,
  Minus,
  Plus,
  RefreshCw,
  ShieldCheck,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { pickFileDialog, pickFolderDialog } from "../api/dialogs";
import type {
  GameProfile,
  ImportNameDictionaryStats,
  PlatformKind,
  ProfileValidation,
  UpdateCheckResult,
  VerifiedUpdateDownload,
} from "../types/vicevi";
import { formatBytes, platformLabel } from "../utils/format";

const UPDATE_REPO_STORAGE_KEY = "vicevi.updateRepo";

interface SettingsModalProps {
  profiles: GameProfile[];
  activeProfile: GameProfile | null;
  validations: Record<string, ProfileValidation>;
  maxNestedDepth: number;
  onChangeMaxNestedDepth: (depth: number) => void;
  onClose: () => void;
  onSelectProfile: (profileId: string) => Promise<void>;
  onAddProfile: (name: string, gameDir: string, platform: PlatformKind) => Promise<void>;
  onRelinkProfile: (profileId: string, newDir: string) => Promise<void>;
  onLaunchDevSandbox: () => Promise<void>;
  onImportDictionary: (path: string) => Promise<ImportNameDictionaryStats>;
  onFullReindex: () => void;
  onCheckForUpdates: (repo?: string) => Promise<UpdateCheckResult>;
  onOpenReleaseUrl: (url: string) => Promise<void>;
  onDownloadAndVerifyUpdate: (
    downloadUrl: string,
    assetName: string,
    checksumsUrl: string
  ) => Promise<VerifiedUpdateDownload>;
  onLaunchVerifiedInstaller: (filePath: string, expectedSha256: string) => Promise<void>;
  droppedDictPath?: string | null;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  profiles,
  activeProfile,
  validations,
  maxNestedDepth,
  onChangeMaxNestedDepth,
  onClose,
  onSelectProfile,
  onAddProfile,
  onRelinkProfile,
  onLaunchDevSandbox,
  onImportDictionary,
  onFullReindex,
  onCheckForUpdates,
  onOpenReleaseUrl,
  onDownloadAndVerifyUpdate,
  onLaunchVerifiedInstaller,
  droppedDictPath,
}) => {
  const [addingProfile, setAddingProfile] = useState(false);
  const [newName, setNewName] = useState("");
  const [newDir, setNewDir] = useState("");
  const [newPlatform, setNewPlatform] = useState<PlatformKind>("xbox_series");

  const [dictPath, setDictPath] = useState(droppedDictPath ?? "");
  const [dictStats, setDictStats] = useState<ImportNameDictionaryStats | null>(null);
  const [updateRepo, setUpdateRepo] = useState(() => {
    try {
      return window.localStorage.getItem(UPDATE_REPO_STORAGE_KEY) ?? "";
    } catch {
      return "";
    }
  });
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [downloadingUpdate, setDownloadingUpdate] = useState(false);
  const [updateResult, setUpdateResult] = useState<UpdateCheckResult | null>(null);
  const [verifiedDownload, setVerifiedDownload] = useState<VerifiedUpdateDownload | null>(null);
  const [updateError, setUpdateError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  React.useEffect(() => {
    if (droppedDictPath) setDictPath(droppedDictPath);
  }, [droppedDictPath]);

  React.useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const handleImport = async (pathOverride?: string) => {
    const target = (pathOverride ?? dictPath).trim();
    if (!target) return;
    setBusy(true);
    try {
      const stats = await onImportDictionary(target);
      setDictStats(stats);
    } finally {
      setBusy(false);
    }
  };

  const handleBrowseDict = async () => {
    const chosen = await pickFileDialog("Select Hash Dictionary (.txt / .csv)", [
      { name: "Hash Dictionaries", extensions: ["txt", "csv"] },
    ]);
    if (chosen) {
      setDictPath(chosen);
      await handleImport(chosen);
    }
  };

  const handleBrowseRelink = async (prof: GameProfile) => {
    const chosen = await pickFolderDialog(`Select Game Folder for ${prof.name}`, prof.game_dir);
    if (!chosen) return;
    setBusy(true);
    try {
      await onRelinkProfile(prof.id, chosen);
    } finally {
      setBusy(false);
    }
  };

  const handleCreateProfile = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newName.trim() || !newDir.trim()) return;
    setBusy(true);
    try {
      await onAddProfile(newName.trim(), newDir.trim(), newPlatform);
      setNewName("");
      setNewDir("");
      setAddingProfile(false);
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
    setUpdateError(null);
    setVerifiedDownload(null);
    try {
      const res = await onCheckForUpdates(updateRepo.trim() || undefined);
      setUpdateResult(res);
    } catch (err) {
      setUpdateError(String(err));
    } finally {
      setCheckingUpdates(false);
    }
  };

  const handleDownloadVerified = async () => {
    if (!updateResult?.download_url || !updateResult.download_name || !updateResult.checksums_url) {
      return;
    }
    setDownloadingUpdate(true);
    setUpdateError(null);
    try {
      const dl = await onDownloadAndVerifyUpdate(
        updateResult.download_url,
        updateResult.download_name,
        updateResult.checksums_url
      );
      setVerifiedDownload(dl);
    } catch (err) {
      setUpdateError(String(err));
    } finally {
      setDownloadingUpdate(false);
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
        ? "SHA-256 Verified · Up to date"
        : updateResult?.status === "not_configured"
          ? "Not Configured"
          : "Unavailable";

  const canInAppDownload =
    !!updateResult?.update_available &&
    updateResult.is_official_repo &&
    !!updateResult.download_url &&
    !!updateResult.download_name &&
    !!updateResult.checksums_url;

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Settings and Profiles">
      <div className="modal-card modal-settings" style={{ width: 740, maxWidth: "calc(100vw - 32px)" }}>
        <div className="modal-header">
          <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
            <span
              style={{
                width: 28,
                height: 28,
                borderRadius: 7,
                background: "var(--accent-soft)",
                border: "1px solid var(--accent-border)",
                color: "var(--accent)",
                display: "inline-flex",
                alignItems: "center",
                justifyContent: "center",
              }}
            >
              <SlidersHorizontal size={15} />
            </span>
            <div>
              <strong style={{ fontSize: 15, display: "block" }}>Settings &amp; Profiles</strong>
              <span style={{ fontSize: 11.5, color: "var(--muted)" }}>
                Switch GTA VI installations, configure key sources, hash dictionaries, and verified updates
              </span>
            </div>
          </div>
          <button type="button" className="btn-icon btn-icon-sm" onClick={onClose} aria-label="Close settings">
            <X size={14} />
          </button>
        </div>

        <div className="modal-body" style={{ gap: 13 }}>
          {/* Section 1: Game Profiles & Active Installation (Stitch Screen 08) */}
          <section className="settings-section">
            <div className="settings-section-head">
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <strong style={{ fontSize: 13.5 }}>Game Profiles &amp; Active Installation</strong>
                <span className="pill pill-neutral pill-mono" style={{ fontSize: 10.5 }}>
                  {profiles.length} saved
                </span>
              </div>
              <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  disabled={busy}
                  onClick={async () => {
                    setBusy(true);
                    try {
                      await onLaunchDevSandbox();
                    } finally {
                      setBusy(false);
                    }
                  }}
                >
                  <FlaskConical size={12} />
                  <span>Dev Sandbox</span>
                </button>
                <button
                  type="button"
                  className="btn btn-primary btn-sm"
                  onClick={() => setAddingProfile((v) => !v)}
                >
                  <Plus size={12} />
                  <span>Add Profile</span>
                </button>
              </div>
            </div>

            {addingProfile && (
              <form
                onSubmit={handleCreateProfile}
                style={{
                  padding: 10,
                  borderRadius: 8,
                  background: "var(--bg)",
                  border: "1px solid var(--border)",
                  display: "flex",
                  flexDirection: "column",
                  gap: 8,
                }}
              >
                <div style={{ display: "grid", gridTemplateColumns: "1fr 140px", gap: 8 }}>
                  <input
                    className="text-input"
                    placeholder="Profile Name (e.g. GTA VI — Retail)"
                    value={newName}
                    onChange={(e) => setNewName(e.target.value)}
                    required
                  />
                  <select
                    className="select-compact"
                    value={newPlatform}
                    onChange={(e) => setNewPlatform(e.target.value as PlatformKind)}
                  >
                    <option value="xbox_series">Xbox Series</option>
                    <option value="ps5">PS5</option>
                    <option value="pc_future">PC</option>
                  </select>
                </div>
                <div style={{ display: "flex", gap: 6 }}>
                  <input
                    className="text-input mono"
                    style={{ flex: 1, fontSize: 11.5 }}
                    placeholder="D:\Games\Grand Theft Auto VI"
                    value={newDir}
                    onChange={(e) => setNewDir(e.target.value)}
                    required
                  />
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    onClick={async () => {
                      const folder = await pickFolderDialog("Select GTA VI Game Folder");
                      if (folder) {
                        setNewDir(folder);
                        if (!newName.trim()) {
                          const seg = folder.split(/[\\/]/).filter(Boolean).pop();
                          setNewName(seg ? `GTA VI — ${seg}` : "GTA VI Installation");
                        }
                      }
                    }}
                  >
                    <FolderOpen size={12} />
                    <span>Browse…</span>
                  </button>
                  <button type="submit" className="btn btn-primary btn-sm" disabled={busy}>
                    Save
                  </button>
                </div>
              </form>
            )}

            <div style={{ display: "flex", flexDirection: "column", gap: 7 }}>
              {profiles.length === 0 ? (
                <div
                  style={{
                    padding: "14px 12px",
                    borderRadius: 8,
                    background: "var(--bg)",
                    border: "1px dashed var(--border)",
                    fontSize: 12,
                    color: "var(--muted)",
                    textAlign: "center",
                  }}
                >
                  No game profiles saved yet. Click <strong>+ Add Profile</strong> or{" "}
                  <strong>Dev Sandbox</strong> to get started.
                </div>
              ) : (
                profiles.map((prof) => {
                  const isActive = activeProfile?.id === prof.id;
                  const val = validations[prof.id];
                  const isMissing = val?.status === "moved_or_missing";
                  const isSandbox = prof.platform === "synthetic_demo";
                  return (
                    <div
                      key={prof.id}
                      className={`settings-profile-row ${isActive ? "active" : ""}`}
                    >
                      <button
                        type="button"
                        style={{
                          display: "flex",
                          alignItems: "center",
                          gap: 10,
                          minWidth: 0,
                          flex: 1,
                          textAlign: "left",
                        }}
                        onClick={() => !isActive && onSelectProfile(prof.id)}
                      >
                        <span className={`radio-ring ${isActive ? "checked" : ""}`}>
                          {isActive && <span className="radio-dot" />}
                        </span>
                        <span
                          style={{
                            width: 30,
                            height: 30,
                            borderRadius: 7,
                            background: isActive ? "var(--accent)" : "var(--elevated)",
                            border: isActive ? "none" : "1px solid var(--border)",
                            color: isActive ? "var(--accent-fg)" : isSandbox ? "var(--purple)" : "var(--muted)",
                            display: "inline-flex",
                            alignItems: "center",
                            justifyContent: "center",
                            flexShrink: 0,
                          }}
                        >
                          {isSandbox ? (
                            <FlaskConical size={14} />
                          ) : prof.platform === "xbox_series" ? (
                            <Gamepad2 size={14} />
                          ) : (
                            <HardDrive size={14} />
                          )}
                        </span>
                        <div style={{ minWidth: 0 }}>
                          <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                            <strong style={{ fontSize: 12.5 }}>{prof.name}</strong>
                            {isActive && (
                              <span className="pill pill-accent pill-mono" style={{ fontSize: 10, padding: "1px 6px" }}>
                                ACTIVE
                              </span>
                            )}
                            {isMissing ? (
                              <span className="pill pill-amber pill-mono" style={{ fontSize: 10, padding: "1px 6px" }}>
                                Moved / Missing
                              </span>
                            ) : isSandbox ? (
                              <span
                                className="pill pill-mono"
                                style={{
                                  fontSize: 10,
                                  padding: "1px 6px",
                                  background: "var(--purple-bg)",
                                  color: "var(--purple)",
                                  border: "1px solid rgba(218,143,255,0.32)",
                                }}
                              >
                                Demo · {val?.rpf_count ?? 5} RPF9
                              </span>
                            ) : (
                              <span className="pill pill-green pill-mono" style={{ fontSize: 10, padding: "1px 6px" }}>
                                {val?.rpf_count ?? 0} RPF9 · {platformLabel(prof.platform)}
                              </span>
                            )}
                          </div>
                          <div className="mono truncate" style={{ fontSize: 11, color: "var(--muted)", marginTop: 2 }}>
                            {prof.game_dir}
                          </div>
                        </div>
                      </button>

                      <div style={{ display: "flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
                        {isMissing ? (
                          <button
                            type="button"
                            className="btn btn-sm"
                            style={{
                              background: "var(--amber-bg)",
                              border: "1px solid var(--amber-border)",
                              color: "var(--amber)",
                            }}
                            disabled={busy}
                            onClick={() => handleBrowseRelink(prof)}
                          >
                            Relink…
                          </button>
                        ) : isActive ? (
                          <button
                            type="button"
                            className="btn btn-secondary btn-sm"
                            disabled={busy}
                            onClick={() => handleBrowseRelink(prof)}
                          >
                            Browse…
                          </button>
                        ) : (
                          <button
                            type="button"
                            className="btn btn-secondary btn-sm"
                            disabled={busy}
                            onClick={() => onSelectProfile(prof.id)}
                          >
                            Switch
                          </button>
                        )}
                      </div>
                    </div>
                  );
                })
              )}
            </div>

            {/* Key Source & Nested Depth row */}
            <div
              style={{
                display: "grid",
                gridTemplateColumns: "1fr 1fr auto",
                gap: 10,
                paddingTop: 10,
                borderTop: "1px solid var(--border-subtle)",
                alignItems: "end",
              }}
            >
              <div className="form-field">
                <span className="form-label">External tables.bin (optional)</span>
                <div className="text-input mono truncate" style={{ fontSize: 11, color: "var(--subtle)" }}>
                  {activeProfile?.external_tables_path ?? "Auto-detected from runtime"}
                </div>
              </div>
              <div className="form-field">
                <span className="form-label">External keys.bin (optional)</span>
                <div className="text-input mono truncate" style={{ fontSize: 11, color: "var(--subtle)" }}>
                  {activeProfile?.external_keys_path ?? "Auto-detected from runtime"}
                </div>
              </div>
              <div className="form-field">
                <span className="form-label">Max RPF Depth</span>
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
            </div>
          </section>

          {/* Section 2: Hash Dictionaries & Custom Labels */}
          <section className="settings-section">
            <div className="settings-section-head">
              <div>
                <strong style={{ fontSize: 13.5, display: "block" }}>Hash Dictionaries &amp; Custom Labels</strong>
                <span className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
                  Import Murmur3 / JOAAT hash lists · Drop .txt / .csv onto window or click Browse
                </span>
              </div>
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                disabled={busy || !activeProfile}
                onClick={handleBrowseDict}
              >
                <FolderOpen size={12} />
                <span>Browse (.txt / .csv)</span>
              </button>
            </div>

            <div style={{ display: "flex", gap: 8 }}>
              <input
                id="settings-dict-input"
                className="text-input mono"
                style={{ flex: 1, fontSize: 11.5 }}
                value={dictPath}
                onChange={(e) => setDictPath(e.target.value)}
                placeholder="Path to community_names.txt or .csv..."
                disabled={!activeProfile}
              />
              <button
                type="button"
                className="btn btn-secondary"
                disabled={busy || !activeProfile || !dictPath.trim()}
                onClick={() => handleImport()}
              >
                <BookOpen size={13} />
                <span>Import</span>
              </button>
            </div>
            {dictStats && (
              <span className="mono" style={{ fontSize: 11, color: "var(--green)" }}>
                Read {dictStats.lines_read} lines · +{dictStats.entries_added} added · {dictStats.mismatched_hashes} mismatches
              </span>
            )}
          </section>

          {/* Section 3: Verified Application Updates */}
          <section className="settings-section">
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 12 }}>
              <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
                <strong style={{ fontSize: 13.5 }}>Application Updates</strong>
                <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                  <span className="mono" style={{ fontSize: 11.5, color: "var(--muted)" }}>
                    ViceVI v0.2.0 · {updateResult?.checked_repo ?? (updateRepo.trim() || "baragouinneur/ViceVI")}
                  </span>
                  <span className={`pill pill-mono ${updateResult ? statusPillClass : "pill-green"}`} style={{ fontSize: 10.5 }}>
                    <ShieldCheck size={11} />
                    <span>{updateResult ? statusPillLabel : "SHA-256 Verified · Ready"}</span>
                  </span>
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
              <label className="form-label" htmlFor="settings-update-repo">
                Custom Release Repository Override (optional — browser download only)
              </label>
              <input
                id="settings-update-repo"
                className="text-input mono"
                style={{ fontSize: 11.5 }}
                value={updateRepo}
                onChange={(e) => handleRepoChange(e.target.value)}
                placeholder="Default: baragouinneur/ViceVI (compile-time official repo)"
              />
            </div>

            {updateError && (
              <div className="alert-banner alert-red" style={{ fontSize: 11.5 }}>
                {updateError}
              </div>
            )}

            {updateResult && (
              <div className="update-result-card">
                <div style={{ fontSize: 12, color: "var(--text)" }}>{updateResult.message}</div>
                {updateResult.release_notes && (
                  <pre className="mono" style={{ margin: 0, fontSize: 10.5, color: "var(--muted)", whiteSpace: "pre-wrap" }}>
                    {updateResult.release_notes}
                  </pre>
                )}
                <div style={{ display: "flex", gap: 8, flexWrap: "wrap", marginTop: 4 }}>
                  {canInAppDownload && (
                    <button
                      type="button"
                      className="btn btn-primary btn-sm"
                      disabled={downloadingUpdate}
                      onClick={handleDownloadVerified}
                    >
                      <ShieldCheck size={12} />
                      <span>
                        {downloadingUpdate
                          ? "Downloading & Verifying SHA-256…"
                          : `Download & Verify (${updateResult.download_name})`}
                      </span>
                    </button>
                  )}
                  {updateResult.release_url && (
                    <button
                      type="button"
                      className="btn btn-secondary btn-sm"
                      onClick={() => updateResult.release_url && onOpenReleaseUrl(updateResult.release_url)}
                    >
                      <ExternalLink size={12} />
                      <span>Open GitHub Release</span>
                    </button>
                  )}
                </div>
              </div>
            )}

            {/* Verified Installer Confirmation Box */}
            {verifiedDownload && (
              <div className="alert-banner alert-green" style={{ flexDirection: "column", alignItems: "stretch", gap: 8 }}>
                <div style={{ display: "flex", alignItems: "center", gap: 6, fontWeight: 600 }}>
                  <ShieldCheck size={14} />
                  <span>SHA-256 Integrity Verified — Ready to Install</span>
                </div>
                <div className="mono" style={{ fontSize: 11, wordBreak: "break-all", color: "var(--text)" }}>
                  File: {verifiedDownload.file_name} ({formatBytes(verifiedDownload.bytes_written)})
                  <br />
                  SHA-256: {verifiedDownload.sha256}
                </div>
                <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    onClick={() => setVerifiedDownload(null)}
                  >
                    Dismiss
                  </button>
                  <button
                    type="button"
                    className="btn btn-primary btn-sm"
                    onClick={async () => {
                      await onLaunchVerifiedInstaller(verifiedDownload.file_path, verifiedDownload.sha256);
                      setVerifiedDownload(null);
                    }}
                  >
                    Confirm &amp; Launch Installer
                  </button>
                </div>
              </div>
            )}
          </section>
        </div>

        <div className="modal-footer" style={{ justifyContent: "space-between" }}>
          <button
            type="button"
            className="btn btn-secondary"
            disabled={!activeProfile}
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
