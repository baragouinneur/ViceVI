import React, { useState } from "react";
import { AlertTriangle, Pause, Play, RefreshCw, Square } from "lucide-react";
import type { GameProfile, IndexProgress } from "../types/vicevi";
import { formatBytes } from "../utils/format";

interface StatusBarProps {
  activeProfile: GameProfile | null;
  archivesCount: number;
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
  archivesCount,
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

  const indexedArchives = progress?.archives_done || archivesCount;

  return (
    <footer className="status-bar mono" style={{ fontSize: 11 }}>
      <div className="status-left">
        <span className={`status-dot ${dotClass}`} role="status" aria-label="Workspace status" />
        <span className="truncate">
          RAGE 9 Engine Ready · {indexedArchives} {indexedArchives === 1 ? "Archive" : "Archives"} Indexed
        </span>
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
        {progress && progress.state !== "idle" && (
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
            {!isActive && activeProfile && (
              <button
                type="button"
                className="btn-icon btn-icon-bare"
                style={{ width: 20, height: 20 }}
                onClick={onReindex}
                title="Full reindex"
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
        )}
      </div>

      <div className="status-right">
        {selectedLabel && (
          <span className="tabular truncate" style={{ maxWidth: 210, color: "var(--subtle)" }}>
            {selectedLabel}
            {selectedSize !== null ? ` · ${formatBytes(selectedSize)}` : ""}
          </span>
        )}
        <span style={{ color: "var(--accent)", fontWeight: 500 }}>Engine Status</span>
        <span style={{ color: "var(--border)" }}>|</span>
        <span style={{ color: editMode ? "var(--accent)" : "var(--muted)" }}>{modeLabel}</span>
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
