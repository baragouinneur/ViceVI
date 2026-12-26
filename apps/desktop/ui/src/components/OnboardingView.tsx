import React, { useMemo, useState } from "react";
import {
  AlertTriangle,
  ArrowRight,
  Box,
  FastForward,
  FlaskConical,
  FolderOpen,
  Gamepad2,
  Monitor,
  Plus,
  RefreshCw,
} from "lucide-react";
import type {
  DetectedInstallation,
  GameProfile,
  PlatformKind,
  ProfileValidation,
} from "../types/vicevi";
import { platformLabel } from "../utils/format";

interface OnboardingViewProps {
  profiles: GameProfile[];
  validations: Record<string, ProfileValidation>;
  detected: DetectedInstallation[];
  activeProfileId: string | null;
  onRescan: () => void;
  onOpenProfile: (profileId: string) => void;
  onAddProfile: (name: string, gameDir: string, platform: PlatformKind) => Promise<void>;
  onCreateDemo?: (name: string, targetDir: string) => Promise<void>;
  onLaunchDevSandbox: (targetDir?: string, reset?: boolean) => Promise<void>;
  onSkip: () => Promise<void>;
  onRelinkProfile: (profileId: string, newDir: string) => Promise<void>;
  onOpenExplorerDirect?: () => void;
}

function PlatformIcon({ platform }: { platform: PlatformKind }) {
  if (platform === "pc_future") return <Monitor size={17} />;
  if (platform === "synthetic_demo") return <FlaskConical size={17} />;
  return <Gamepad2 size={17} />;
}

export const OnboardingView: React.FC<OnboardingViewProps> = ({
  profiles,
  validations,
  detected,
  activeProfileId,
  onRescan,
  onOpenProfile,
  onAddProfile,
  onLaunchDevSandbox,
  onSkip,
  onRelinkProfile,
}) => {
  const [selectedId, setSelectedId] = useState<string | null>(
    activeProfileId ?? profiles[0]?.id ?? null
  );
  const [platform, setPlatform] = useState<PlatformKind>("xbox_series");
  const [profileName, setProfileName] = useState("My GTA VI Profile");
  const [gameDir, setGameDir] = useState("D:\\Games\\Grand Theft Auto VI");
  const [demoDir, setDemoDir] = useState("");
  const [relinkTarget, setRelinkTarget] = useState<GameProfile | null>(null);
  const [relinkPath, setRelinkPath] = useState("");
  const [busy, setBusy] = useState(false);

  const missingProfile = useMemo(
    () =>
      profiles.find((p) => {
        const v = validations[p.id];
        return v && v.status !== "valid";
      }) ?? null,
    [profiles, validations]
  );

  const effectiveSelected =
    profiles.find((p) => p.id === selectedId) ?? profiles[0] ?? null;

  const handleManualAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!gameDir.trim()) return;
    setBusy(true);
    try {
      await onAddProfile(profileName.trim() || "GTA VI", gameDir.trim(), platform);
    } finally {
      setBusy(false);
    }
  };

  const handleLaunchDevSandbox = async () => {
    setBusy(true);
    try {
      await onLaunchDevSandbox(demoDir.trim() || undefined);
    } finally {
      setBusy(false);
    }
  };

  const handleSkip = async () => {
    setBusy(true);
    try {
      await onSkip();
    } finally {
      setBusy(false);
    }
  };

  const handleConfirmRelink = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!relinkTarget || !relinkPath.trim()) return;
    setBusy(true);
    try {
      await onRelinkProfile(relinkTarget.id, relinkPath.trim());
      setRelinkTarget(null);
      setRelinkPath("");
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <header className="top-toolbar" style={{ padding: "0 24px" }}>
        <div className="toolbar-left">
          <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
            <span className="brand-mark">VI</span>
            <span className="brand-name">ViceVI</span>
            <span className="brand-version">v0.1</span>
          </div>
        </div>
        <div className="toolbar-right">
          <button type="button" className="btn btn-secondary" onClick={onRescan} disabled={busy}>
            <RefreshCw size={13} color="var(--accent)" />
            <span>Rescan Drives</span>
          </button>
          <button type="button" className="btn btn-secondary" onClick={handleLaunchDevSandbox} disabled={busy}>
            <FlaskConical size={13} color="var(--accent)" />
            <span>Dev Sandbox</span>
          </button>
          <button type="button" className="btn btn-secondary" onClick={handleSkip} disabled={busy}>
            <FastForward size={13} />
            <span>Skip</span>
          </button>
        </div>
      </header>

      <main className="onboarding-body">
        <div className="onboarding-container">
          <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <h1 style={{ margin: 0, fontSize: 24, fontWeight: 600, letterSpacing: "-0.02em" }}>
              Select a Game Profile
            </h1>
            <p style={{ margin: 0, fontSize: 13.5, color: "var(--muted)" }}>
              Choose a saved or auto-detected Grand Theft Auto VI installation, skip directly into UI Preview, or launch the pre-seeded Dev Sandbox (RPF9).
            </p>
          </div>

          {missingProfile && (
            <div className="alert-banner alert-amber" role="alert">
              <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
                <AlertTriangle size={18} color="var(--amber)" style={{ flexShrink: 0 }} />
                <div style={{ display: "flex", flexWrap: "wrap", gap: 6, alignItems: "baseline", minWidth: 0 }}>
                  <span style={{ fontWeight: 500 }}>Missing game folder:</span>
                  <span className="mono" style={{ color: "var(--amber)", fontSize: 12, wordBreak: "break-all" }}>
                    {missingProfile.game_dir}
                  </span>
                </div>
              </div>
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                onClick={() => {
                  setRelinkTarget(missingProfile);
                  setRelinkPath(missingProfile.game_dir);
                }}
              >
                <FolderOpen size={13} color="var(--amber)" />
                <span>Relink Folder</span>
              </button>
            </div>
          )}

          <div className="onboarding-grid">
            {/* Left: Profiles & Auto-Detected Installs */}
            <section className="card" aria-labelledby="profiles-heading">
              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 10 }}>
                <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                  <h2 id="profiles-heading" style={{ margin: 0, fontSize: 15, fontWeight: 600 }}>
                    Saved &amp; Auto-Detected Installs
                  </h2>
                  <span className="pill pill-neutral pill-mono">{profiles.length}</span>
                </div>
                <span style={{ fontSize: 12, color: "var(--muted)" }}>RPF9 Verified</span>
              </div>

              {profiles.length === 0 ? (
                <div className="empty-state" style={{ padding: "28px 16px" }}>
                  <p style={{ margin: 0 }}>No profiles yet. Add a folder on the right or launch the synthetic demo.</p>
                </div>
              ) : (
                <div role="radiogroup" aria-label="Game profiles" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                  {profiles.map((prof) => {
                    const v = validations[prof.id];
                    const isReady = !v || v.status === "valid";
                    const isSelected = effectiveSelected?.id === prof.id;
                    return (
                      <button
                        key={prof.id}
                        type="button"
                        role="radio"
                        aria-checked={isSelected}
                        className={`profile-card ${isSelected ? "selected" : ""}`}
                        onClick={() => setSelectedId(prof.id)}
                        onDoubleClick={() => onOpenProfile(prof.id)}
                      >
                        <div style={{ display: "flex", alignItems: "flex-start", justifyContent: "space-between", gap: 12 }}>
                          <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
                            <span className="profile-icon-box">
                              <PlatformIcon platform={prof.platform} />
                            </span>
                            <div style={{ display: "flex", flexDirection: "column", minWidth: 0 }}>
                              <span style={{ fontSize: 14, fontWeight: 600, color: "var(--text)" }}>
                                {prof.name}
                              </span>
                              <span style={{ fontSize: 12, color: "var(--muted)" }}>
                                {platformLabel(prof.platform)}
                                {prof.external_tables_path ? " · External keys" : " · Runtime PE64 scanner"}
                              </span>
                            </div>
                          </div>
                          <span className={`pill ${isReady ? "pill-green" : "pill-amber"}`}>
                            <span className={`status-dot ${isReady ? "dot-green" : "dot-amber"}`} />
                            <span>{isReady ? "Ready" : v.status === "missing_executable" ? "No Exe" : "Moved"}</span>
                          </span>
                        </div>
                        <div className="profile-card-footer">
                          <span className="truncate">{prof.game_dir}</span>
                          <span className="tabular" style={{ flexShrink: 0, color: isReady ? "var(--text)" : "var(--muted)" }}>
                            {v ? `${v.rpf_count} RPF9` : "Pending"}
                          </span>
                        </div>
                      </button>
                    );
                  })}
                </div>
              )}

              {detected.length > 0 && (
                <div style={{ borderTop: "1px solid var(--border-subtle)", paddingTop: 10, display: "flex", flexDirection: "column", gap: 6 }}>
                  <span style={{ fontSize: 11.5, color: "var(--muted)", fontWeight: 500 }}>
                    Newly Detected Locations ({detected.length})
                  </span>
                  {detected.map((d) => (
                    <div
                      key={d.path}
                      style={{
                        display: "flex",
                        alignItems: "center",
                        justifyContent: "space-between",
                        gap: 8,
                        padding: "6px 10px",
                        borderRadius: "var(--radius-md)",
                        background: "var(--bg)",
                        border: "1px solid var(--border-subtle)",
                        fontSize: 11.5,
                      }}
                    >
                      <span className="mono truncate" style={{ color: "var(--muted)" }}>{d.path}</span>
                      <button
                        type="button"
                        className="btn btn-secondary btn-sm"
                        onClick={() => onAddProfile(`GTA VI (${platformLabel(d.platform)})`, d.path, d.platform)}
                      >
                        <Plus size={12} /> Add
                      </button>
                    </div>
                  ))}
                </div>
              )}

              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 12, paddingTop: 4 }}>
                <span style={{ fontSize: 12, color: "var(--muted)" }} className="truncate">
                  {effectiveSelected ? `Selected: ${effectiveSelected.name}` : "No profile selected"}
                </span>
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={!effectiveSelected || busy}
                  onClick={() => effectiveSelected && onOpenProfile(effectiveSelected.id)}
                >
                  <span>Open Explorer</span>
                  <ArrowRight size={15} />
                </button>
              </div>
            </section>

            {/* Right Stack: Add Manually + Synthetic Demo Workspace */}
            <div className="onboarding-stack">
              <form className="card" onSubmit={handleManualAdd} aria-labelledby="manual-heading">
                <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                  <h2 id="manual-heading" style={{ margin: 0, fontSize: 15, fontWeight: 600 }}>
                    Add Folder Manually
                  </h2>
                  <p style={{ margin: 0, fontSize: 12, color: "var(--muted)" }}>
                    Select your target platform and locate the game directory.
                  </p>
                </div>

                <div className="form-field">
                  <span className="form-label">Platform</span>
                  <div className="segmented grid-3" role="group" aria-label="Target platform">
                    {(
                      [
                        ["xbox_series", "Xbox Series"],
                        ["ps5", "PS5"],
                        ["pc_future", "PC"],
                      ] as const
                    ).map(([id, label]) => (
                      <button
                        key={id}
                        type="button"
                        className="segmented-btn"
                        aria-pressed={platform === id}
                        onClick={() => setPlatform(id)}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="form-field">
                  <label className="form-label" htmlFor="manual-profile-name">Profile Name</label>
                  <input
                    id="manual-profile-name"
                    className="text-input"
                    value={profileName}
                    onChange={(e) => setProfileName(e.target.value)}
                    placeholder="My Xbox Series Dump"
                  />
                </div>

                <div className="form-field">
                  <label className="form-label" htmlFor="manual-folder-input">Installation Directory</label>
                  <input
                    id="manual-folder-input"
                    className="text-input mono"
                    style={{ fontSize: 12 }}
                    value={gameDir}
                    onChange={(e) => setGameDir(e.target.value)}
                    placeholder="D:\Games\Grand Theft Auto VI"
                  />
                </div>

                <button type="submit" className="btn btn-secondary btn-full" disabled={busy || !gameDir.trim()}>
                  <Plus size={14} />
                  <span>Add Game Profile</span>
                </button>
              </form>

              <section className="card card-sidebar" aria-labelledby="demo-heading">
                <div style={{ display: "flex", alignItems: "flex-start", gap: 10 }}>
                  <span
                    style={{
                      width: 34,
                      height: 34,
                      borderRadius: "var(--radius-md)",
                      background: "var(--elevated)",
                      border: "1px solid var(--border)",
                      display: "inline-flex",
                      alignItems: "center",
                      justifyContent: "center",
                      flexShrink: 0,
                    }}
                  >
                    <FlaskConical size={16} color="var(--accent)" />
                  </span>
                  <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                    <h2 id="demo-heading" style={{ margin: 0, fontSize: 14, fontWeight: 600 }}>
                      Dev Sandbox &amp; Quick Start
                    </h2>
                    <p style={{ margin: 0, fontSize: 12, color: "var(--muted)" }}>
                      Launch a pre-indexed clean-room RPF9 environment or skip straight into the in-memory UI preview with zero disk files.
                    </p>
                  </div>
                </div>

                <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
                  <span className="pill pill-neutral pill-mono" style={{ fontSize: 10.5 }}>
                    5 signed RPF9 + nested RPF
                  </span>
                  <span className="pill pill-neutral pill-mono" style={{ fontSize: 10.5 }}>
                    Textures (.ztd/.ttpf) · 3D (.zdr) · Audio (.awc)
                  </span>
                  <span className="pill pill-neutral pill-mono" style={{ fontSize: 10.5 }}>
                    PSIN / RBF0 / GXT / Hex + 2 auto-merge mods
                  </span>
                </div>

                <div className="form-field">
                  <label className="form-label" htmlFor="demo-dir-input">Workspace Path (optional)</label>
                  <input
                    id="demo-dir-input"
                    className="text-input mono"
                    style={{ fontSize: 12 }}
                    value={demoDir}
                    onChange={(e) => setDemoDir(e.target.value)}
                    placeholder="Auto (AppData/dev-sandbox)"
                  />
                </div>

                <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                  <button
                    type="button"
                    className="btn btn-primary btn-full"
                    disabled={busy}
                    onClick={handleLaunchDevSandbox}
                  >
                    <Box size={14} />
                    <span>Launch Dev Sandbox</span>
                  </button>
                  <button
                    type="button"
                    className="btn btn-secondary btn-full"
                    disabled={busy}
                    onClick={handleSkip}
                  >
                    <FastForward size={14} />
                    <span>Skip — Explore UI Preview</span>
                  </button>
                </div>
              </section>
            </div>
          </div>
        </div>
      </main>

      <footer className="status-bar">
        <div className="status-left">
          <span className="status-dot dot-green" />
          <span>ViceVI v0.1 · Profile Manager</span>
        </div>
        <div className="status-right">
          <span className="mono">RPF9 Keyset Ready</span>
          <span>Read-Only</span>
        </div>
      </footer>

      {relinkTarget && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Relink game folder">
          <form className="modal-card" onSubmit={handleConfirmRelink}>
            <div className="modal-header">
              <strong>Relink Profile Folder</strong>
              <button type="button" className="btn btn-secondary btn-sm" onClick={() => setRelinkTarget(null)}>
                Cancel
              </button>
            </div>
            <div className="modal-body">
              <p style={{ margin: 0, fontSize: 12.5, color: "var(--muted)" }}>
                Point <strong>{relinkTarget.name}</strong> to its new installation directory. Existing bookmarks and labels will be preserved.
              </p>
              <div className="form-field">
                <label className="form-label" htmlFor="relink-dir-input">New Directory Path</label>
                <input
                  id="relink-dir-input"
                  className="text-input mono"
                  value={relinkPath}
                  onChange={(e) => setRelinkPath(e.target.value)}
                  autoFocus
                />
              </div>
            </div>
            <div className="modal-footer">
              <button type="button" className="btn btn-secondary" onClick={() => setRelinkTarget(null)}>
                Cancel
              </button>
              <button type="submit" className="btn btn-primary" disabled={busy || !relinkPath.trim()}>
                Save Relink
              </button>
            </div>
          </form>
        </div>
      )}
    </>
  );
};
