import React, { useState } from "react";
import { BookOpen, FolderSync, RefreshCw, X } from "lucide-react";
import type { GameProfile, ImportNameDictionaryStats } from "../types/vicevi";
import { platformLabel } from "../utils/format";

interface SettingsModalProps {
  profile: GameProfile;
  maxNestedDepth: number;
  onChangeMaxNestedDepth: (depth: number) => void;
  onClose: () => void;
  onRelink: (newDir: string) => Promise<void>;
  onImportDictionary: (path: string) => Promise<ImportNameDictionaryStats>;
  onFullReindex: () => void;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  profile,
  maxNestedDepth,
  onChangeMaxNestedDepth,
  onClose,
  onRelink,
  onImportDictionary,
  onFullReindex,
}) => {
  const [relinkDir, setRelinkDir] = useState(profile.game_dir);
  const [dictPath, setDictPath] = useState("");
  const [dictStats, setDictStats] = useState<ImportNameDictionaryStats | null>(null);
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
