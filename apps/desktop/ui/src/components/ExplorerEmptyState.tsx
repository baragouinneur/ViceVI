import React from "react";
import { Archive, FlaskConical, FolderOpen, Gamepad2, Settings } from "lucide-react";
import type { DetectedInstallation, GameProfile } from "../types/vicevi";

interface ExplorerEmptyStateProps {
  detected: DetectedInstallation[];
  savedProfiles: GameProfile[];
  onSelectGameFolder: () => void;
  onLaunchDevSandbox: () => void;
  onMountDetected: (inst: DetectedInstallation) => void;
  onOpenSavedProfile: (profileId: string) => void;
  onOpenSettings: () => void;
}

export const ExplorerEmptyState: React.FC<ExplorerEmptyStateProps> = ({
  detected,
  savedProfiles,
  onSelectGameFolder,
  onLaunchDevSandbox,
  onMountDetected,
  onOpenSavedProfile,
  onOpenSettings,
}) => {
  const filters = ["All", "Textures", "Models", "Audio", "Metadata", "Mods"];

  return (
    <div className="workbench no-right">
      {/* Empty VFS Left Sidebar matching Stitch Screen 09 */}
      <aside className="pane-sidebar" aria-label="Empty VFS sidebar">
        <div className="pane-sidebar-scroll">
          <section className="sidebar-section">
            <div className="sidebar-section-header">
              <span>Asset Filter</span>
            </div>
            <div className="asset-filter-grid" role="group" aria-label="Asset kind filter (disabled)">
              {filters.map((label) => (
                <button key={label} type="button" className="asset-filter-btn" disabled>
                  {label}
                </button>
              ))}
            </div>
          </section>

          <section className="sidebar-section">
            <div className="sidebar-section-header">
              <span>VFS Archives</span>
              <span className="mono" style={{ fontSize: 10, color: "var(--subtle)" }}>
                0 RPF
              </span>
            </div>
            <div className="empty-sidebar-box">
              <Archive size={16} color="var(--subtle)" />
              <strong style={{ fontSize: 11.5, fontWeight: 500, color: "var(--muted)" }}>
                No folder mounted
              </strong>
              <span style={{ fontSize: 10.5, color: "var(--subtle)", lineHeight: 1.45 }}>
                Select a GTA VI directory or start the Dev Sandbox to browse RPF9 archives.
              </span>
            </div>
          </section>
        </div>

        <div className="pane-sidebar-footer">
          <div className="sidebar-summary-card">
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
              <span style={{ color: "var(--muted)" }}>Archives Mounted</span>
              <span className="mono tabular" style={{ color: "var(--text)", fontWeight: 600 }}>
                0
              </span>
            </div>
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
              <span style={{ color: "var(--muted)" }}>Indexed Entries</span>
              <span className="mono tabular" style={{ color: "var(--subtle)", fontWeight: 600 }}>
                0
              </span>
            </div>
          </div>
        </div>
      </aside>

      {/* Center Empty State Canvas matching Stitch Screen 09 */}
      <main className="pane-center" aria-label="No game folder selected">
        <div className="pane-center-header" style={{ padding: "8px 16px" }}>
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <span style={{ fontSize: 12.5, fontWeight: 600, color: "var(--muted)" }}>RPF9 Explorer</span>
            <span className="pill pill-amber pill-mono" style={{ padding: "1px 7px", fontSize: 10.5 }}>
              No folder mounted
            </span>
          </div>
          <span className="mono" style={{ fontSize: 11, color: "var(--subtle)" }}>
            0 entries
          </span>
        </div>

        <div className="empty-explorer-canvas">
          <div className="empty-explorer-card">
            <div className="empty-explorer-icon">
              <FolderOpen size={24} />
            </div>

            <div style={{ display: "flex", flexDirection: "column", gap: 7, maxWidth: 460 }}>
              <h1 style={{ margin: 0, fontSize: 20, fontWeight: 600, letterSpacing: "-0.015em" }}>
                No GTA VI Game Folder Selected
              </h1>
              <p style={{ margin: 0, fontSize: 13, lineHeight: 1.55, color: "var(--muted)" }}>
                Select your Grand Theft Auto VI installation directory to mount{" "}
                <code style={{ color: "var(--text)" }}>.rpf</code> archives, inspect textures, 3D models,
                and audio banks, or start editing in the non-destructive sandbox.
              </p>
            </div>

            <div style={{ display: "flex", alignItems: "center", justifyContent: "center", gap: 10, width: "100%" }}>
              <button
                type="button"
                className="btn btn-primary"
                style={{ height: 38, padding: "0 16px", fontSize: 13 }}
                onClick={onSelectGameFolder}
              >
                <FolderOpen size={15} />
                <span>Select Game Folder…</span>
                <span
                  className="mono"
                  style={{
                    fontSize: 10,
                    padding: "1px 5px",
                    borderRadius: 4,
                    background: "rgba(22,22,24,0.16)",
                    color: "#161618",
                  }}
                >
                  Ctrl+O
                </span>
              </button>

              <button
                type="button"
                className="btn btn-secondary"
                style={{ height: 38, padding: "0 16px", fontSize: 13 }}
                onClick={onLaunchDevSandbox}
              >
                <FlaskConical size={15} />
                <span>Launch Dev Sandbox</span>
              </button>
            </div>

            {(detected.length > 0 || savedProfiles.length > 0) && (
              <div className="empty-detected-block">
                <div className="sidebar-section-header" style={{ padding: 0 }}>
                  <span>{detected.length > 0 ? "Detected Installations" : "Saved Profiles"}</span>
                  <span className="mono" style={{ fontSize: 10.5, color: "var(--subtle)", textTransform: "none", letterSpacing: 0 }}>
                    {detected.length > 0
                      ? `${detected.length} available on disk`
                      : `${savedProfiles.length} saved`}
                  </span>
                </div>

                {detected.slice(0, 2).map((inst) => (
                  <div className="empty-detected-row" key={inst.path}>
                    <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
                      <span className="empty-detected-badge">
                        <Gamepad2 size={15} />
                      </span>
                      <div style={{ minWidth: 0, textAlign: "left" }}>
                        <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                          <strong style={{ fontSize: 12.5 }}>{inst.source}</strong>
                          <span className="pill pill-green pill-mono" style={{ fontSize: 10, padding: "1px 6px" }}>
                            {inst.rpf_count} RPF9
                          </span>
                        </div>
                        <div className="mono truncate" style={{ fontSize: 11, color: "var(--muted)", marginTop: 2 }}>
                          {inst.path}
                        </div>
                      </div>
                    </div>
                    <button
                      type="button"
                      className="btn btn-secondary btn-sm"
                      style={{ color: "var(--accent)", fontWeight: 600 }}
                      onClick={() => onMountDetected(inst)}
                    >
                      Mount
                    </button>
                  </div>
                ))}

                {detected.length === 0 &&
                  savedProfiles.slice(0, 2).map((p) => (
                    <div className="empty-detected-row" key={p.id}>
                      <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
                        <span className="empty-detected-badge">
                          <Gamepad2 size={15} />
                        </span>
                        <div style={{ minWidth: 0, textAlign: "left" }}>
                          <strong style={{ fontSize: 12.5 }}>{p.name}</strong>
                          <div className="mono truncate" style={{ fontSize: 11, color: "var(--muted)", marginTop: 2 }}>
                            {p.game_dir}
                          </div>
                        </div>
                      </div>
                      <button
                        type="button"
                        className="btn btn-secondary btn-sm"
                        style={{ color: "var(--accent)", fontWeight: 600 }}
                        onClick={() => onOpenSavedProfile(p.id)}
                      >
                        Mount
                      </button>
                    </div>
                  ))}
              </div>
            )}

            <div className="empty-explorer-footer">
              <span>
                Manage or switch profiles anytime in <strong style={{ color: "var(--muted)" }}>Settings</strong>{" "}
                or <strong style={{ color: "var(--muted)" }}>File → Manage Profiles</strong>
              </span>
              <button
                type="button"
                className="empty-settings-link"
                onClick={onOpenSettings}
              >
                <Settings size={13} />
                <span>Open Settings</span>
              </button>
            </div>
          </div>
        </div>
      </main>
    </div>
  );
};
