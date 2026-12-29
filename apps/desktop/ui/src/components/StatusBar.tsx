import React, { useState } from "react";
import { AlertTriangle, Download, KeyRound, Pause, Play, RefreshCw, Square, User } from "lucide-react";
import { useI18n } from "../i18n";
import type { BatchExtractProgress, GameProfile, IndexProgress, KeySourceStatus } from "../types/vicevi";
import { formatBytes } from "../utils/format";

interface StatusBarProps {
  activeProfile: GameProfile | null;
  keySourceStatus?: KeySourceStatus | null;
  archivesCount: number;
  progress: IndexProgress | null;
  batchProgress?: BatchExtractProgress | null;
  onPause: () => void;
  onResume: () => void;
  onCancel: () => void;
  onReindex: () => void;
  onOpenProfilesInSettings: () => void;
  selectedLabel: string | null;
  selectedSize: number | null;
  editMode: boolean;
  isPreviewMode: boolean;
  isOnboarding?: boolean;
  detectedCount?: number;
  researchMode?: boolean;
  onOpenResearchSettings?: () => void;
}

export const StatusBar: React.FC<StatusBarProps> = ({
  activeProfile,
  keySourceStatus = null,
  archivesCount,
  progress,
  batchProgress = null,
  onPause,
  onResume,
  onCancel,
  onReindex,
  onOpenProfilesInSettings,
  selectedLabel,
  selectedSize,
  editMode,
  isPreviewMode,
  isOnboarding = false,
  detectedCount = 0,
  researchMode = false,
  onOpenResearchSettings,
}) => {
  const { t, locale } = useI18n();
  const [showWarnings, setShowWarnings] = useState(false);

  const isRunning = progress?.state === "running";
  const isPaused = progress?.state === "paused";
  const isActive = isRunning || isPaused;
  const pct =
    progress && progress.archives_total > 0
      ? Math.min(100, Math.round((progress.archives_done / progress.archives_total) * 100))
      : 0;

  const dotClass = !activeProfile
    ? isOnboarding
      ? "dot-accent"
      : "dot-amber"
    : progress?.state === "failed"
      ? "dot-red"
      : isActive
        ? "dot-amber"
        : editMode
          ? "dot-accent"
          : "dot-green";

  const indexedArchives = progress?.archives_done || archivesCount;

  const leftStatusText = isOnboarding
    ? `${t("status.firstRunSetup")} · ${detectedCount} ${t("status.profilesDetected")}`
    : !activeProfile
      ? `${t("status.noGameFolderMounted")} · 0 ${t("status.archivesIndexed")}`
      : `${t("status.engineReady")} · ${indexedArchives} ${t("status.archivesIndexed")}`;

  return (
    <footer className="status-bar mono" style={{ fontSize: 11 }}>
      <div className="status-left">
        <span className={`status-dot ${dotClass}`} role="status" aria-label={t("status.engineReady")} />
        <span className="truncate">{leftStatusText}</span>
        {isPreviewMode ? (
          <span className="pill pill-neutral pill-mono" style={{ padding: "1px 6px", fontSize: 10 }}>
            {t("status.uiPreview")}
          </span>
        ) : activeProfile?.platform === "synthetic_demo" ? (
          <span className="pill pill-accent pill-mono" style={{ padding: "1px 6px", fontSize: 10 }}>
            {t("status.devSandbox")}
          </span>
        ) : null}
        {researchMode && (
          <button
            type="button"
            className="pill pill-amber pill-mono"
            style={{ padding: "1px 6px", fontSize: 10, cursor: "pointer", border: "1px solid rgba(245,158,11,0.5)" }}
            onClick={onOpenResearchSettings}
            title={t("research.badgeTitle")}
          >
            {t("research.badgeShort")}
          </button>
        )}
      </div>

      <div className="status-center">
        {batchProgress && batchProgress.done < batchProgress.total ? (
          <div className="index-strip">
            <Download size={11} color="var(--accent)" />
            <span className="truncate" style={{ fontSize: 10.5, color: "var(--text)" }}>
              {t("toolbar.extract")} {batchProgress.done}/{batchProgress.total} ({formatBytes(batchProgress.bytes_written, locale)})
            </span>
            <div className="progress-track">
              <div
                className="progress-fill"
                style={{ width: `${Math.round((batchProgress.done / Math.max(1, batchProgress.total)) * 100)}%` }}
              />
            </div>
          </div>
        ) : progress && progress.state !== "idle" && activeProfile ? (
          <div className="index-strip">
            {isActive && (
              <>
                <span className="truncate" style={{ fontSize: 10.5, color: "var(--muted)" }}>
                  {progress.current_archive ? progress.current_archive.split("/").pop() : "RPF9"} (
                  {progress.archives_done}/{progress.archives_total})
                </span>
                <div className="progress-track" aria-label={`${pct}%`}>
                  <div className="progress-fill" style={{ width: `${pct}%` }} />
                </div>
              </>
            )}

            {isRunning && (
              <button
                type="button"
                className="btn-icon btn-icon-bare"
                style={{ width: 20, height: 20 }}
                onClick={onPause}
                title={t("status.pause")}
                aria-label={t("status.pause")}
              >
                <Pause size={11} />
              </button>
            )}
            {isPaused && (
              <button
                type="button"
                className="btn-icon btn-icon-bare"
                style={{ width: 20, height: 20 }}
                onClick={onResume}
                title={t("status.resume")}
                aria-label={t("status.resume")}
              >
                <Play size={11} />
              </button>
            )}
            {isActive && (
              <button
                type="button"
                className="btn-icon btn-icon-bare"
                style={{ width: 20, height: 20 }}
                onClick={onCancel}
                title={t("status.cancel")}
                aria-label={t("status.cancel")}
              >
                <Square size={10} />
              </button>
            )}
            {!isActive && (
              <button
                type="button"
                className="btn-icon btn-icon-bare"
                style={{ width: 20, height: 20 }}
                onClick={onReindex}
                title={t("menu.refreshReindex")}
                aria-label={t("menu.refreshReindex")}
              >
                <RefreshCw size={11} />
              </button>
            )}

            {progress.warnings.length > 0 && (
              <button
                type="button"
                className="pill pill-amber pill-mono"
                style={{ padding: "1px 6px", fontSize: 10 }}
                onClick={() => setShowWarnings((v) => !v)}
              >
                <AlertTriangle size={10} />
                <span>
                  {progress.warnings.length}{" "}
                  {progress.warnings.length === 1 ? t("status.warning") : t("status.warnings")}
                </span>
              </button>
            )}
          </div>
        ) : null}
      </div>

      <div className="status-right">
        {selectedLabel && activeProfile && (
          <span className="tabular truncate" style={{ maxWidth: 180, color: "var(--subtle)" }}>
            {selectedLabel}
            {selectedSize !== null ? ` · ${formatBytes(selectedSize, locale)}` : ""}
          </span>
        )}
        <button
          type="button"
          className={`status-profile-btn ${!activeProfile && !isOnboarding ? "empty" : ""}`}
          onClick={onOpenProfilesInSettings}
          title={t("toolbar.settingsTitle")}
        >
          <User size={11} color={activeProfile ? "var(--accent)" : undefined} />
          <span className="truncate" style={{ maxWidth: 170 }}>
            {activeProfile
              ? `${t("status.profile")}: ${activeProfile.name}`
              : isOnboarding
                ? t("empty.openSettings")
                : t("status.noProfileConfigure")}
          </span>
        </button>
        <span style={{ color: "var(--border)" }}>|</span>
        <button
          type="button"
          className="status-profile-btn"
          onClick={onOpenProfilesInSettings}
          title={keySourceStatus?.detail ?? t("settings.keySourceTitle")}
          style={{
            color: keySourceStatus?.has_decrypt_support ? "var(--green)" : "var(--amber)",
            fontWeight: 500,
          }}
        >
          <KeyRound size={11} />
          <span>
            {keySourceStatus
              ? keySourceStatus.has_decrypt_support
                ? t("status.keysReady")
                : t("status.keysMissing")
              : t("settings.keySourceTitle")}
          </span>
        </button>
      </div>

      {showWarnings && progress && progress.warnings.length > 0 && (
        <div className="warnings-popover" role="dialog" aria-label={t("status.warningsTitle")}>
          <div style={{ display: "flex", justifyContent: "space-between", marginBottom: 8 }}>
            <strong style={{ fontSize: 12 }}>
              {t("status.warningsTitle")} ({progress.warnings.length})
            </strong>
            <button type="button" className="btn btn-secondary btn-sm" onClick={() => setShowWarnings(false)}>
              {t("common.close")}
            </button>
          </div>
          <ul style={{ margin: 0, paddingLeft: 16, display: "flex", flexDirection: "column", gap: 4 }}>
            {progress.warnings.map((w, i) => (
              <li key={i} className="mono" style={{ fontSize: 11, color: "var(--amber)" }}>
                {w}
              </li>
            ))}
          </ul>
        </div>
      )}
    </footer>
  );
};
