import React, { useState } from "react";
import { AlertTriangle, Download, Pause, Play, RefreshCw, Square, User } from "lucide-react";
import type { BatchExtractProgress, GameProfile, IndexProgress } from "../types/vicevi";
import { formatBytes } from "../utils/format";

interface StatusBarProps {
  activeProfile: GameProfile | null;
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
}

export const StatusBar: React.FC<StatusBarProps> = ({
  activeProfile,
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
}) => {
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
    ? `First-Run Setup · ${detectedCount} ${detectedCount === 1 ? "Profile" : "Profiles"} Detected`
    : !activeProfile
      ? "No Game Folder Mounted · 0 Archives Indexed"
      : `RAGE 9 Engine Ready · ${indexedArchives} ${indexedArchives === 1 ? "Archive" : "Archives"} Indexed`;

  return (
    <footer className="status-bar mono" style={{ fontSize: 11 }}>
      <div className="status-left">
        <span className={`status-dot ${dotClass}`} role="status" aria-label="Workspace status" />
        <span className="truncate">{leftStatusText}</span>
        {isPreviewMode ? (
          <span className="pill pill-neutral pill-mono" style={{ padding: "1px 6px", fontSize: 10 }}>
            UI Preview
          </span>
        ) : activeProfile?.platform === "synthetic_demo" ? (
          <span className="pill pill-accent pill-mono" style={{ padding: "1px 6px", fontSize: 10 }}>
            Dev Sandbox
          </span>
        ) : null}
      </div>

      <div className="status-center">
        {batchProgress && batchProgress.done < batchProgress.total ? (
          <div className="index-strip">
            <Download size={11} color="var(--accent)" />
            <span className="truncate" style={{ fontSize: 10.5, color: "var(--text)" }}>
              Extracting {batchProgress.done}/{batchProgress.total} ({formatBytes(batchProgress.bytes_written)})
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
                  Indexing {progress.current_archive ? progress.current_archive.split("/").pop() : "archives"} (
                  {progress.archives_done}/{progress.archives_total})
                </span>
                <div className="progress-track" aria-label={`Indexing ${pct}%`}>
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
                title="Pause indexing"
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
                title="Resume indexing"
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
                title="Cancel indexing"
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
                title="Full reindex (F5)"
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
                  {progress.warnings.length} {progress.warnings.length === 1 ? "warning" : "warnings"}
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
            {selectedSize !== null ? ` · ${formatBytes(selectedSize)}` : ""}
          </span>
        )}
        <button
          type="button"
          className={`status-profile-btn ${!activeProfile && !isOnboarding ? "empty" : ""}`}
          onClick={onOpenProfilesInSettings}
          title="Switch or manage game profiles in Settings (Ctrl+Shift+P)"
        >
          <User size={11} color={activeProfile ? "var(--accent)" : undefined} />
          <span className="truncate" style={{ maxWidth: 170 }}>
            {activeProfile
              ? `Profile: ${activeProfile.name}`
              : isOnboarding
                ? "Manage later in Settings"
                : "No Profile · Configure"}
          </span>
        </button>
        <span style={{ color: "var(--border)" }}>|</span>
        <span style={{ color: "var(--accent)", fontWeight: 500 }}>Engine Status</span>
      </div>

      {showWarnings && progress && progress.warnings.length > 0 && (
        <div className="warnings-popover" role="dialog" aria-label="Indexing warnings">
          <div style={{ display: "flex", justifyContent: "space-between", marginBottom: 8 }}>
            <strong style={{ fontSize: 12 }}>Indexing Warnings ({progress.warnings.length})</strong>
            <button type="button" className="btn btn-secondary btn-sm" onClick={() => setShowWarnings(false)}>
              Close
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
