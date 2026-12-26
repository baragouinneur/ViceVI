import React, { useState } from "react";
import { AlertTriangle, Pause, Play, RefreshCw, Square } from "lucide-react";
import type { GameProfile, IndexProgress } from "../types/vicevi";
import { formatBytes } from "../utils/format";

interface StatusBarProps {
  activeProfile: GameProfile | null;
  progress: IndexProgress | null;
  onPause: () => void;
  onResume: () => void;
  onCancel: () => void;
  onReindex: () => void;
  selectedLabel: string | null;
  selectedSize: number | null;
  modeLabel: string;
  editMode: boolean;
  isPreviewMode: boolean;
}

export const StatusBar: React.FC<StatusBarProps> = ({
  activeProfile,
  progress,
  onPause,
  onResume,
  onCancel,
  onReindex,
  selectedLabel,
  selectedSize,
  modeLabel,
  editMode,
  isPreviewMode,
}) => {
  const [showWarnings, setShowWarnings] = useState(false);

  const isRunning = progress?.state === "running";
  const isPaused = progress?.state === "paused";
  const isActive = isRunning || isPaused;
  const pct =
    progress && progress.archives_total > 0
      ? Math.min(100, Math.round((progress.archives_done / progress.archives_total) * 100))
      : 0;

  const dotClass =
    progress?.state === "failed"
      ? "dot-red"
      : isActive
        ? "dot-amber"
        : editMode
          ? "dot-accent"
          : "dot-green";

  return (
    <footer className="status-bar">
      <div className="status-left">
        <span className={`status-dot ${dotClass}`} role="status" aria-label="Workspace status" />
        <span className="truncate">
          ViceVI v0.1{activeProfile ? ` · ${activeProfile.name}` : " · Profile Manager"}
        </span>
        {isPreviewMode ? (
          <span className="pill pill-neutral pill-mono" style={{ padding: "1px 6px", fontSize: 10 }}>
            Skip / UI Preview
          </span>
        ) : activeProfile?.platform === "synthetic_demo" ? (
          <span className="pill pill-accent pill-mono" style={{ padding: "1px 6px", fontSize: 10 }}>
            Dev Sandbox
          </span>
        ) : null}
      </div>

      <div className="status-center">
        {progress && progress.state !== "idle" && (
          <div className="index-strip">
            <span
              className={`pill pill-mono ${
                isRunning
                  ? "pill-accent"
                  : isPaused
                    ? "pill-amber"
                    : progress.state === "failed"
                      ? "pill-red"
                      : "pill-green"
              }`}
              style={{ padding: "1px 6px", fontSize: 10.5 }}
            >
              {progress.state}
            </span>

            {isActive && (
              <div className="progress-track" aria-label={`Indexing ${pct}%`}>
                <div className="progress-fill" style={{ width: `${pct}%` }} />
              </div>
            )}

            <span className="mono tabular truncate" style={{ fontSize: 11, color: "var(--muted)" }}>
              {progress.archives_done}/{progress.archives_total} archives · {progress.entries_indexed} entries
              {isActive && progress.current_archive ? ` · ${progress.current_archive}` : ""}
              {isActive && progress.eta_seconds !== null ? ` · ETA ${progress.eta_seconds.toFixed(1)}s` : ""}
              {progress.archives_skipped_unchanged > 0
                ? ` (${progress.archives_skipped_unchanged} cached)`
                : ""}
            </span>

            {isRunning && (
              <button type="button" className="btn-icon" style={{ width: 22, height: 22 }} onClick={onPause} title="Pause indexing">
                <Pause size={12} />
              </button>
            )}
            {isPaused && (
              <button type="button" className="btn-icon" style={{ width: 22, height: 22 }} onClick={onResume} title="Resume indexing">
                <Play size={12} />
              </button>
            )}
            {isActive && (
              <button type="button" className="btn-icon" style={{ width: 22, height: 22 }} onClick={onCancel} title="Cancel indexing">
                <Square size={11} />
              </button>
            )}
            {!isActive && activeProfile && (
              <button type="button" className="btn-icon" style={{ width: 22, height: 22 }} onClick={onReindex} title="Full reindex">
                <RefreshCw size={11} />
              </button>
            )}

            {progress.warnings.length > 0 && (
              <button
                type="button"
                className="pill pill-amber pill-mono"
                style={{ padding: "1px 6px", fontSize: 10.5 }}
                onClick={() => setShowWarnings((v) => !v)}
              >
                <AlertTriangle size={11} />
                {progress.warnings.length}
              </button>
            )}
          </div>
        )}
      </div>

      <div className="status-right">
        {selectedLabel && (
          <span className="mono tabular truncate" style={{ maxWidth: 260 }}>
            {selectedLabel}
            {selectedSize !== null ? ` · ${formatBytes(selectedSize)}` : ""}
          </span>
        )}
        <span style={{ fontWeight: 500, color: editMode ? "var(--accent)" : "var(--muted)" }}>
          {modeLabel}
        </span>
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
