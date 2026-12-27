import React, { useState } from "react";
import {
  ArrowUpCircle,
  BookOpen,
  DownloadCloud,
  ExternalLink,
  FlaskConical,
  FolderOpen,
  Gamepad2,
  HardDrive,
  Languages,
  Minus,
  Plus,
  RefreshCw,
  ShieldCheck,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { pickFileDialog, pickFolderDialog } from "../api/dialogs";
import { useI18n } from "../i18n";
import type { LocalePreference } from "../i18n/translations";
import type {
  AutoUpdateOutcome,
  GameProfile,
  ImportNameDictionaryStats,
  InstallMode,
  PendingUpdate,
  PlatformKind,
  ProfileValidation,
  UpdateCheckResult,
  VerifiedUpdateDownload,
} from "../types/vicevi";
import { formatBytes, platformLabel } from "../utils/format";

const UPDATE_REPO_STORAGE_KEY = "vicevi.updateRepo";

function installModeLabel(mode: InstallMode): string {
  switch (mode) {
    case "windows_nsis":
      return "NSIS";
    case "windows_msi":
      return "MSI";
    case "windows_portable":
      return "Portable";
    case "linux_app_image":
      return "AppImage";
    case "linux_deb":
      return ".deb";
    case "linux_portable":
      return "Portable";
    case "macos_app":
      return "macOS";
    case "macos_portable":
      return "Portable";
  }
}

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
  autoUpdateEnabled: boolean;
  onToggleAutoUpdate: (enabled: boolean) => void;
  pendingUpdate: PendingUpdate | null;
  applyingUpdate: boolean;
  onAutoCheckAndDownload: () => Promise<AutoUpdateOutcome>;
  onApplyPendingUpdate: () => Promise<void>;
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
  autoUpdateEnabled,
  onToggleAutoUpdate,
  pendingUpdate,
  applyingUpdate,
  onAutoCheckAndDownload,
  onApplyPendingUpdate,
  droppedDictPath,
}) => {
  const { t, preference, setPreference } = useI18n();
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
  const [autoOutcomeMsg, setAutoOutcomeMsg] = useState<string | null>(null);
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
    setAutoOutcomeMsg(null);
    setVerifiedDownload(null);
    try {
      const customRepo = updateRepo.trim();
      if (!customRepo && autoUpdateEnabled) {
        const outcome = await onAutoCheckAndDownload();
        if (outcome.status === "error") {
          setUpdateError(outcome.message);
        } else {
          setAutoOutcomeMsg(outcome.message);
        }
        return;
      }
      const res = await onCheckForUpdates(customRepo || undefined);
      setUpdateResult(res);
    } catch (err) {
      setUpdateError(String(err));
    } finally {
      setCheckingUpdates(false);
    }
  };

  const handleDownloadAndPrepare = async () => {
    setDownloadingUpdate(true);
    setUpdateError(null);
    setAutoOutcomeMsg(null);
    try {
      const outcome = await onAutoCheckAndDownload();
      if (outcome.status === "error") {
        setUpdateError(outcome.message);
      } else {
        setAutoOutcomeMsg(outcome.message);
        setUpdateResult(null);
      }
    } catch (err) {
      setUpdateError(String(err));
    } finally {
      setDownloadingUpdate(false);
    }
  };

  const statusPillClass = pendingUpdate
    ? "pill-green"
    : updateResult?.status === "update_available"
      ? "pill-accent"
      : updateResult?.status === "up_to_date"
        ? "pill-green"
        : "pill-amber";

  const statusPillLabel = pendingUpdate
    ? t("update.readyBadge")
    : updateResult?.status === "update_available"
      ? t("update.available")
      : updateResult?.status === "up_to_date"
        ? t("update.upToDate")
        : updateResult?.status === "not_configured"
          ? t("update.notConfigured")
          : t("update.unavailable");

  const activeInstallMode = pendingUpdate?.install_mode ?? updateResult?.install_mode ?? null;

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
              <strong style={{ fontSize: 15, display: "block" }}>{t("settings.title")}</strong>
              <span style={{ fontSize: 11.5, color: "var(--muted)" }}>
                {t("settings.subtitle")}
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
                <strong style={{ fontSize: 13.5 }}>{t("settings.profilesTitle")}</strong>
                <span className="pill pill-neutral pill-mono" style={{ fontSize: 10.5 }}>
                  {profiles.length} {t("empty.saved")}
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
                  <span>{t("settings.devSandbox")}</span>
                </button>
                <button
                  type="button"
                  className="btn btn-primary btn-sm"
                  onClick={() => setAddingProfile((v) => !v)}
                >
                  <Plus size={12} />
                  <span>{t("settings.addProfile")}</span>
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
                            {t("settings.relink")}
                          </button>
                        ) : isActive ? (
                          <button
                            type="button"
                            className="btn btn-secondary btn-sm"
                            disabled={busy}
                            onClick={() => handleBrowseRelink(prof)}
                          >
                            {t("settings.browse")}
                          </button>
                        ) : (
                          <button
                            type="button"
                            className="btn btn-secondary btn-sm"
                            disabled={busy}
                            onClick={() => onSelectProfile(prof.id)}
                          >
                            {t("settings.switch")}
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

          {/* Section 2: Interface Language (FR / EN) */}
          <section className="settings-section">
            <div className="settings-section-head">
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <Languages size={15} color="var(--accent)" />
                <div>
                  <strong style={{ fontSize: 13.5, display: "block" }}>{t("settings.languageTitle")}</strong>
                  <span style={{ fontSize: 11, color: "var(--muted)" }}>{t("settings.languageDesc")}</span>
                </div>
              </div>
              <div className="segmented" role="group" aria-label="Interface language">
                {(
                  [
                    ["auto", t("settings.langAuto")],
                    ["en", t("settings.langEn")],
                    ["fr", t("settings.langFr")],
                  ] as [LocalePreference, string][]
                ).map(([code, label]) => (
                  <button
                    key={code}
                    type="button"
                    className={`segmented-btn ${preference === code ? "active" : ""}`}
                    aria-pressed={preference === code}
                    onClick={() => setPreference(code)}
                  >
                    {label}
                  </button>
                ))}
              </div>
            </div>
          </section>

          {/* Section 3: Hash Dictionaries & Custom Labels */}
          <section className="settings-section">
            <div className="settings-section-head">
              <div>
                <strong style={{ fontSize: 13.5, display: "block" }}>{t("settings.hashDictTitle")}</strong>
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
                <span>{t("settings.browse")} (.txt / .csv)</span>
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

          {/* Section 4: Automatic Verified Application Updates */}
          <section className="settings-section" id="settings-updates-section">
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 12 }}>
              <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
                <strong style={{ fontSize: 13.5 }}>{t("settings.updatesTitle")}</strong>
                <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                  <span className="mono" style={{ fontSize: 11.5, color: "var(--muted)" }}>
                    ViceVI v0.3.0 · {updateResult?.checked_repo ?? (updateRepo.trim() || "baragouinneur/ViceVI")}
                  </span>
                  {activeInstallMode && (
                    <span className="pill pill-neutral pill-mono" style={{ fontSize: 10 }}>
                      {installModeLabel(activeInstallMode)}
                    </span>
                  )}
                  <span
                    className={`pill pill-mono ${pendingUpdate || updateResult ? statusPillClass : "pill-green"}`}
                    style={{ fontSize: 10.5 }}
                  >
                    <ShieldCheck size={11} />
                    <span>{pendingUpdate || updateResult ? statusPillLabel : t("update.readyDefault")}</span>
                  </span>
                </div>
              </div>
              <button
                type="button"
                className="btn btn-secondary"
                disabled={checkingUpdates || downloadingUpdate}
                onClick={handleCheckUpdates}
              >
                <DownloadCloud size={13} />
                <span>{checkingUpdates ? t("update.checking") : t("settings.checkUpdates")}</span>
              </button>
            </div>

            <div
              style={{
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
                gap: 12,
                padding: "9px 11px",
                borderRadius: 8,
                background: "var(--bg)",
                border: "1px solid var(--border)",
              }}
            >
              <div style={{ display: "flex", flexDirection: "column", gap: 2, minWidth: 0 }}>
                <span style={{ fontSize: 12.5, fontWeight: 500, color: "var(--text)" }}>
                  {t("settings.autoUpdateTitle")}
                </span>
                <span style={{ fontSize: 11, color: "var(--muted)" }}>
                  {t("settings.autoUpdateDesc")}
                </span>
              </div>
              <button
                type="button"
                role="switch"
                id="toggle-auto-update"
                aria-checked={autoUpdateEnabled}
                aria-label={t("settings.autoUpdateTitle")}
                className="switch"
                onClick={() => onToggleAutoUpdate(!autoUpdateEnabled)}
              >
                <span className="switch-knob" />
              </button>
            </div>

            {pendingUpdate && (
              <div
                className="alert-banner alert-green"
                style={{ flexDirection: "column", alignItems: "stretch", gap: 8 }}
              >
                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
                  <div style={{ display: "flex", alignItems: "center", gap: 6, fontWeight: 600 }}>
                    <ShieldCheck size={14} />
                    <span>
                      {t("update.readyBannerTitle")} — v{pendingUpdate.version}
                    </span>
                  </div>
                  <span className="pill pill-neutral pill-mono" style={{ fontSize: 10 }}>
                    {installModeLabel(pendingUpdate.install_mode)}
                  </span>
                </div>
                <div className="mono" style={{ fontSize: 11, wordBreak: "break-all", color: "var(--text)" }}>
                  {pendingUpdate.file_name} ({formatBytes(pendingUpdate.bytes_written)})
                  <br />
                  SHA-256: {pendingUpdate.sha256}
                </div>
                {pendingUpdate.release_notes && (
                  <pre className="mono" style={{ margin: 0, fontSize: 10.5, color: "var(--muted)", whiteSpace: "pre-wrap" }}>
                    {pendingUpdate.release_notes}
                  </pre>
                )}
                <div style={{ display: "flex", justifyContent: "flex-end", gap: 8, flexWrap: "wrap" }}>
                  {pendingUpdate.release_url && (
                    <button
                      type="button"
                      className="btn btn-secondary btn-sm"
                      onClick={() => pendingUpdate.release_url && onOpenReleaseUrl(pendingUpdate.release_url)}
                    >
                      <ExternalLink size={12} />
                      <span>{t("update.openGithubRelease")}</span>
                    </button>
                  )}
                  <button
                    type="button"
                    id="btn-settings-apply-update"
                    className="btn btn-primary btn-sm"
                    disabled={applyingUpdate}
                    onClick={() => void onApplyPendingUpdate()}
                  >
                    {applyingUpdate ? (
                      <RefreshCw size={12} className="spin-icon" />
                    ) : (
                      <ArrowUpCircle size={12} />
                    )}
                    <span>
                      {applyingUpdate
                        ? t("update.applying")
                        : pendingUpdate.auto_apply_supported
                          ? `${t("update.restartAndUpdate")} (v${pendingUpdate.version})`
                          : `${t("update.openVerifiedPkg")} (v${pendingUpdate.version})`}
                    </span>
                  </button>
                </div>
              </div>
            )}

            <div className="form-field">
              <label className="form-label" htmlFor="settings-update-repo">
                {t("settings.customRepoLabel")}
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

            {autoOutcomeMsg && !pendingUpdate && (
              <div className="update-result-card">
                <div style={{ fontSize: 12, color: "var(--text)" }}>{autoOutcomeMsg}</div>
              </div>
            )}

            {updateResult && !pendingUpdate && (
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
                      onClick={() => void handleDownloadAndPrepare()}
                    >
                      <ShieldCheck size={12} />
                      <span>
                        {downloadingUpdate
                          ? t("update.downloading")
                          : `${t("update.downloadAndPrepare")} (${updateResult.download_name})`}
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
                      <span>{t("update.openGithubRelease")}</span>
                    </button>
                  )}
                </div>
              </div>
            )}

            {/* Legacy manual verified installer box (fallback when invoked directly) */}
            {verifiedDownload && !pendingUpdate && (
              <div className="alert-banner alert-green" style={{ flexDirection: "column", alignItems: "stretch", gap: 8 }}>
                <div style={{ display: "flex", alignItems: "center", gap: 6, fontWeight: 600 }}>
                  <ShieldCheck size={14} />
                  <span>{t("update.readyBannerTitle")}</span>
                </div>
                <div className="mono" style={{ fontSize: 11, wordBreak: "break-all", color: "var(--text)" }}>
                  {verifiedDownload.file_name} ({formatBytes(verifiedDownload.bytes_written)})
                  <br />
                  SHA-256: {verifiedDownload.sha256}
                </div>
                <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    onClick={() => setVerifiedDownload(null)}
                  >
                    {t("settings.dismiss")}
                  </button>
                  <button
                    type="button"
                    className="btn btn-primary btn-sm"
                    onClick={async () => {
                      await onLaunchVerifiedInstaller(verifiedDownload.file_path, verifiedDownload.sha256);
                      setVerifiedDownload(null);
                    }}
                  >
                    {t("update.openVerifiedPkg")}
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
            <span>{t("settings.fullReindex")}</span>
          </button>

          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <button type="button" className="btn btn-secondary" onClick={onClose}>
              {t("settings.cancel")}
            </button>
            <button type="button" className="btn btn-primary" onClick={onClose}>
              {t("settings.saveSettings")}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
