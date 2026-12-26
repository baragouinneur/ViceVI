import React, { useMemo, useState } from "react";
import {
  AlertTriangle,
  ChevronDown,
  ChevronUp,
  FolderPlus,
  FolderGit2,
  History,
  Layers,
  RefreshCw,
  Rocket,
  X,
} from "lucide-react";
import type {
  DeployPreflight,
  DeployReceipt,
  GameProfile,
  InstalledMod,
} from "../types/vicevi";

type ModSubView = "load_order" | "snapshots";

interface ModManagerViewProps {
  profile: GameProfile;
  mods: InstalledMod[];
  preflight: DeployPreflight | null;
  receipts: DeployReceipt[];
  searchText: string;
  rightPaneOpen: boolean;
  onToggleMod: (modId: string, enabled: boolean) => Promise<void>;
  onReorderMods: (orderedIds: string[]) => Promise<void>;
  onInstallModPackage: (packagePath: string) => Promise<void>;
  onRefreshPreflight: () => Promise<void>;
  onDeploy: (targetDir: string, confirmOriginalMutation: boolean) => Promise<void>;
  onRollback: (receiptId: string) => Promise<void>;
  onOpenExplorer: () => void;
}

export const ModManagerView: React.FC<ModManagerViewProps> = ({
  profile,
  mods,
  preflight,
  receipts,
  searchText,
  rightPaneOpen,
  onToggleMod,
  onReorderMods,
  onInstallModPackage,
  onRefreshPreflight,
  onDeploy,
  onRollback,
  onOpenExplorer,
}) => {
  const [subView, setSubView] = useState<ModSubView>("load_order");
  const [archiveFilter, setArchiveFilter] = useState<string>("all");
  const [installOpen, setInstallOpen] = useState(false);
  const [installPath, setInstallPath] = useState("");
  const [targetDir, setTargetDir] = useState(`${profile.game_dir}/mods`);
  const [confirmOriginal, setConfirmOriginal] = useState(false);
  const [busy, setBusy] = useState(false);

  const sortedMods = useMemo(
    () => [...mods].sort((a, b) => a.load_order - b.load_order),
    [mods]
  );

  const enabledCount = sortedMods.filter((m) => m.enabled).length;
  const disabledCount = sortedMods.length - enabledCount;

  const visibleMods = useMemo(() => {
    const q = searchText.trim().toLowerCase();
    return sortedMods.filter((m) => {
      if (q && !m.name.toLowerCase().includes(q) && !m.description.toLowerCase().includes(q)) {
        return false;
      }
      if (archiveFilter !== "all") {
        const archiveBase = archiveFilter.split("/").pop()?.toLowerCase() ?? "";
        if (!m.description.toLowerCase().includes(archiveBase) && !m.package_dir.toLowerCase().includes(archiveBase)) {
          return false;
        }
      }
      return true;
    });
  }, [sortedMods, searchText, archiveFilter]);

  const moveMod = async (index: number, delta: -1 | 1) => {
    const nextIdx = index + delta;
    if (nextIdx < 0 || nextIdx >= sortedMods.length) return;
    const ids = sortedMods.map((m) => m.id);
    const [item] = ids.splice(index, 1);
    ids.splice(nextIdx, 0, item);
    await onReorderMods(ids);
  };

  const handleDeployClick = async () => {
    const normTarget = targetDir.trim().replace(/[\\/]+$/, "").toLowerCase();
    const normGame = profile.game_dir.trim().replace(/[\\/]+$/, "").toLowerCase();
    if (normTarget === normGame) {
      setConfirmOriginal(true);
      return;
    }
    setBusy(true);
    try {
      await onDeploy(targetDir.trim(), false);
    } finally {
      setBusy(false);
    }
  };

  const handleInstallSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!installPath.trim()) return;
    setBusy(true);
    try {
      await onInstallModPackage(installPath.trim());
      setInstallOpen(false);
      setInstallPath("");
    } finally {
      setBusy(false);
    }
  };

  const latestReceipt = receipts[0] ?? null;

  const getModBadge = (mod: InstalledMod): { label: string; cls: string } => {
    if (!mod.enabled && mod.description.toLowerCase().includes("blocked")) {
      return { label: "Refused", cls: "pill-red" };
    }
    const matchingConflict = preflight?.conflicts.find((c) =>
      c.mods.some((name) => name.toLowerCase() === mod.name.toLowerCase())
    );
    if (matchingConflict) {
      return matchingConflict.resolution === "auto_merge_structural"
        ? { label: "Auto-Merge", cls: "pill-green" }
        : { label: "Last Mod Wins", cls: "pill-amber" };
    }
    return { label: "No Conflict", cls: "pill-neutral" };
  };

  const getArchiveForMod = (mod: InstalledMod): string => {
    const hit = preflight?.archives.find((a) => {
      const base = a.archive.split("/").pop()?.toLowerCase() ?? "";
      return base && mod.description.toLowerCase().includes(base);
    });
    if (hit) return hit.archive.split("/").pop() ?? hit.archive;
    const m = mod.description.match(/([a-z0-9_]+\.rpf)/i);
    return m ? m[1] : "auto";
  };

  return (
    <>
      <div className={`workbench mods-layout ${rightPaneOpen ? "" : "no-right"}`}>
        {/* Left Sidebar */}
        <aside className="pane-sidebar" aria-label="Mod workspace navigation">
          <div className="pane-sidebar-scroll">
            <section className="sidebar-section">
              <div className="sidebar-section-header">
                <span>Mod Manager</span>
                <span className="mono tabular">{mods.length}</span>
              </div>
              <button
                type="button"
                className={`sidebar-item ${subView === "load_order" ? "active" : ""}`}
                onClick={() => setSubView("load_order")}
              >
                <span className="sidebar-item-main">
                  <Layers size={14} color="var(--accent)" />
                  <span>Load Order</span>
                </span>
                <span className="mono tabular" style={{ fontSize: 11, color: "var(--accent)" }}>
                  {enabledCount}
                </span>
              </button>
              <button type="button" className="sidebar-item" onClick={onOpenExplorer}>
                <span className="sidebar-item-main">
                  <FolderGit2 size={14} color="var(--subtle)" />
                  <span>mods/workspace/</span>
                </span>
              </button>
              <button
                type="button"
                className={`sidebar-item ${subView === "snapshots" ? "active" : ""}`}
                onClick={() => setSubView("snapshots")}
              >
                <span className="sidebar-item-main">
                  <History size={14} color="var(--subtle)" />
                  <span>Rollback Snapshots</span>
                </span>
                <span className="mono tabular" style={{ fontSize: 11, color: "var(--subtle)" }}>
                  {receipts.length}
                </span>
              </button>
            </section>

            <section className="sidebar-section">
              <div className="sidebar-section-header">
                <span>Target Archives</span>
              </div>
              <button
                type="button"
                className={`sidebar-item ${archiveFilter === "all" ? "active" : ""}`}
                onClick={() => setArchiveFilter("all")}
              >
                <span className="sidebar-item-main">
                  <span className="status-dot dot-accent" />
                  <span>All Archives</span>
                </span>
                <span className="mono tabular" style={{ fontSize: 11 }}>
                  {preflight?.archives.length ?? 0}
                </span>
              </button>
              {(preflight?.archives ?? []).map((arch) => {
                const dot =
                  arch.mode === "in_place_signed"
                    ? "dot-green"
                    : arch.mode === "full_rebuild"
                      ? "dot-amber"
                      : "dot-red";
                return (
                  <button
                    key={arch.archive}
                    type="button"
                    className={`sidebar-item ${archiveFilter === arch.archive ? "active" : ""}`}
                    onClick={() => setArchiveFilter(arch.archive)}
                  >
                    <span className="sidebar-item-main">
                      <span className={`status-dot ${dot}`} />
                      <span className="truncate">{arch.archive.split("/").pop()}</span>
                    </span>
                    <span className="mono tabular" style={{ fontSize: 11, color: "var(--subtle)" }}>
                      {arch.patch_count}
                    </span>
                  </button>
                );
              })}
            </section>
          </div>

          <div className="pane-sidebar-footer">
            <div className="sidebar-summary-card">
              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", fontSize: 11.5 }}>
                <span style={{ fontWeight: 500, color: "var(--text)" }}>Active Profile</span>
                <span className="mono" style={{ color: "var(--accent)" }}>RPF9</span>
              </div>
              <span className="mono truncate" style={{ fontSize: 11, color: "var(--muted)" }}>
                {profile.name}
              </span>
            </div>
          </div>
        </aside>

        {/* Center Pane */}
        <main className="pane-center">
          <div className="pane-center-header">
            <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
              <h1 style={{ margin: 0, fontSize: 15.5, fontWeight: 600 }}>
                {subView === "load_order" ? "Mod Load Order" : "Rollback Snapshots"}
              </h1>
              {subView === "load_order" && (
                <span className="pill pill-neutral pill-mono">
                  {enabledCount} enabled · {disabledCount} disabled
                </span>
              )}
            </div>
            <button type="button" className="btn btn-primary" onClick={() => setInstallOpen(true)}>
              <FolderPlus size={14} />
              <span>Install Mod (Folder/Zip)</span>
            </button>
          </div>

          <div className="pane-center-scroll">
            {subView === "load_order" ? (
              <>
                <div className="mod-grid-row mod-grid-header">
                  <span>Order</span>
                  <span>Mod Package</span>
                  <span>Target Archive</span>
                  <span>Resolution</span>
                  <span style={{ textAlign: "right" }}>Active</span>
                </div>

                {visibleMods.length === 0 ? (
                  <div className="empty-state">
                    <Layers size={26} color="var(--subtle)" />
                    <span>No mods match this filter.</span>
                  </div>
                ) : (
                  visibleMods.map((mod) => {
                    const realIdx = sortedMods.findIndex((m) => m.id === mod.id);
                    const badge = getModBadge(mod);
                    return (
                      <div key={mod.id} className="mod-grid-row mod-row">
                        <div style={{ display: "flex", alignItems: "center", gap: 4 }}>
                          <span className="mono tabular" style={{ width: 20, fontSize: 12, color: "var(--muted)" }}>
                            {String(realIdx + 1).padStart(2, "0")}
                          </span>
                          <div style={{ display: "flex", flexDirection: "column" }}>
                            <button
                              type="button"
                              className="btn-icon"
                              style={{ width: 20, height: 15 }}
                              disabled={realIdx <= 0}
                              onClick={() => moveMod(realIdx, -1)}
                              aria-label="Move mod up"
                            >
                              <ChevronUp size={13} />
                            </button>
                            <button
                              type="button"
                              className="btn-icon"
                              style={{ width: 20, height: 15 }}
                              disabled={realIdx >= sortedMods.length - 1}
                              onClick={() => moveMod(realIdx, 1)}
                              aria-label="Move mod down"
                            >
                              <ChevronDown size={13} />
                            </button>
                          </div>
                        </div>

                        <div style={{ minWidth: 0 }}>
                          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                            <span
                              className="truncate"
                              style={{
                                fontSize: 13,
                                fontWeight: 500,
                                color: mod.enabled ? "var(--text)" : "var(--muted)",
                              }}
                            >
                              {mod.name}
                            </span>
                            <span className="mono" style={{ fontSize: 11, color: "var(--subtle)", flexShrink: 0 }}>
                              v{mod.version}
                            </span>
                          </div>
                          <div className="truncate" style={{ fontSize: 11.5, color: "var(--muted)" }}>
                            {mod.description}
                          </div>
                        </div>

                        <div style={{ minWidth: 0 }}>
                          <span className="pill pill-neutral pill-mono truncate" style={{ maxWidth: "100%" }}>
                            {getArchiveForMod(mod)}
                          </span>
                        </div>

                        <div>
                          <span className={`pill ${badge.cls}`}>{badge.label}</span>
                        </div>

                        <div style={{ display: "flex", justifyContent: "flex-end" }}>
                          <button
                            type="button"
                            role="switch"
                            aria-checked={mod.enabled}
                            aria-label={`Toggle ${mod.name}`}
                            className="switch"
                            onClick={() => onToggleMod(mod.id, !mod.enabled)}
                          >
                            <span className="switch-knob" />
                          </button>
                        </div>
                      </div>
                    );
                  })
                )}
              </>
            ) : (
              <div style={{ padding: 18, display: "flex", flexDirection: "column", gap: 10 }}>
                {receipts.length === 0 ? (
                  <div className="empty-state">
                    <History size={26} color="var(--subtle)" />
                    <span>No deployment snapshots yet.</span>
                  </div>
                ) : (
                  receipts.map((r) => (
                    <div key={r.id} className="card" style={{ padding: 14 }}>
                      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 12 }}>
                        <div>
                          <strong className="mono" style={{ fontSize: 12.5 }}>{r.id}</strong>
                          <div style={{ fontSize: 11.5, color: "var(--muted)" }}>
                            {new Date(r.deployed_at).toLocaleString()} · {r.written_files.length} archive(s) written
                          </div>
                        </div>
                        <button type="button" className="btn btn-secondary btn-sm" onClick={() => onRollback(r.id)}>
                          <History size={12} /> Rollback
                        </button>
                      </div>
                      <div className="mono" style={{ fontSize: 11, color: "var(--subtle)" }}>
                        Target: {r.target_dir}
                      </div>
                      <div style={{ display: "flex", flexWrap: "wrap", gap: 5 }}>
                        {r.mods_included.map((name) => (
                          <span key={name} className="pill pill-neutral" style={{ fontSize: 11 }}>
                            {name}
                          </span>
                        ))}
                      </div>
                    </div>
                  ))
                )}
              </div>
            )}
          </div>
        </main>

        {/* Right Pre-Flight Check Panel */}
        {rightPaneOpen && (
          <aside className="pane-right" aria-label="Pre-Flight Check panel">
            <div className="pane-right-scroll">
              <div style={{ display: "flex", alignItems: "flex-start", justifyContent: "space-between", gap: 8 }}>
                <div>
                  <div style={{ fontSize: 11.5, color: "var(--muted)", fontWeight: 500 }}>Deployment</div>
                  <h2 style={{ margin: 0, fontSize: 15, fontWeight: 600 }}>Pre-Flight Check</h2>
                </div>
                <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                  <button
                    type="button"
                    className="btn-icon"
                    title="Refresh pre-flight check"
                    onClick={onRefreshPreflight}
                  >
                    <RefreshCw size={13} />
                  </button>
                  <span className={`pill ${preflight?.ok !== false ? "pill-green" : "pill-red"}`}>
                    <span className={`status-dot ${preflight?.ok !== false ? "dot-green" : "dot-red"}`} />
                    <span>{preflight?.ok !== false ? "Ready" : "Blocked"}</span>
                  </span>
                </div>
              </div>

              {preflight && preflight.errors.length > 0 && (
                <div className="alert-banner alert-red" style={{ fontSize: 11.5, padding: "8px 10px" }}>
                  <div style={{ display: "flex", gap: 7, alignItems: "flex-start" }}>
                    <AlertTriangle size={14} color="var(--red)" style={{ flexShrink: 0, marginTop: 1 }} />
                    <span>{preflight.errors[0]}</span>
                  </div>
                </div>
              )}

              {/* Per-Archive Status */}
              <section style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                <div style={{ display: "flex", justifyContent: "space-between", fontSize: 11.5 }}>
                  <span style={{ fontWeight: 600, color: "var(--muted)" }}>Per-Archive Status</span>
                  <span className="mono tabular" style={{ color: "var(--subtle)" }}>
                    {preflight?.archives.length ?? 0} archives
                  </span>
                </div>
                <div className="kv-card">
                  {(preflight?.archives ?? []).map((arch) => {
                    const pill =
                      arch.mode === "in_place_signed"
                        ? { cls: "pill-green", label: "In-Place Signed" }
                        : arch.mode === "full_rebuild"
                          ? { cls: "pill-amber", label: "Full Rebuild" }
                          : { cls: "pill-red", label: "Refused" };
                    return (
                      <div key={arch.archive} className="kv-row" title={arch.refusals.join("\n") || undefined}>
                        <span className="mono truncate" style={{ fontSize: 11.5 }}>
                          {arch.archive.split("/").pop()}
                        </span>
                        <span className={`pill ${pill.cls}`} style={{ padding: "1px 7px", fontSize: 11 }}>
                          {pill.label}
                        </span>
                      </div>
                    );
                  })}
                </div>
              </section>

              {/* Conflict Resolution */}
              <section style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                <div style={{ display: "flex", justifyContent: "space-between", fontSize: 11.5 }}>
                  <span style={{ fontWeight: 600, color: "var(--muted)" }}>Conflict Resolution</span>
                  <span className="mono tabular" style={{ color: "var(--subtle)" }}>
                    {preflight?.conflicts.length ?? 0} entries
                  </span>
                </div>
                <div className="kv-card">
                  {(preflight?.conflicts ?? []).length === 0 ? (
                    <div className="kv-row">
                      <span style={{ color: "var(--muted)" }}>No entry conflicts detected.</span>
                    </div>
                  ) : (
                    (preflight?.conflicts ?? []).map((c, idx) => (
                      <div
                        key={`${c.archive}-${c.entry_path}-${idx}`}
                        style={{
                          padding: "8px 12px",
                          borderBottom: "1px solid var(--border-subtle)",
                          display: "flex",
                          flexDirection: "column",
                          gap: 4,
                        }}
                      >
                        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
                          <span className="mono truncate" style={{ fontSize: 11.5 }}>{c.entry_path}</span>
                          <span
                            className={`pill ${c.resolution === "auto_merge_structural" ? "pill-green" : "pill-amber"}`}
                            style={{ padding: "1px 6px", fontSize: 10.5 }}
                          >
                            {c.resolution === "auto_merge_structural" ? "Auto-Merge" : "Last Mod Wins"}
                          </span>
                        </div>
                        <span style={{ fontSize: 11, color: "var(--muted)" }} className="truncate">
                          {c.mods.join(" vs ")} · {c.archive.split("/").pop()}
                        </span>
                      </div>
                    ))
                  )}
                </div>
              </section>

              <div className="form-field">
                <label className="form-label" htmlFor="deploy-target-dir">Deploy Target Directory</label>
                <input
                  id="deploy-target-dir"
                  className="text-input mono"
                  style={{ fontSize: 11.5 }}
                  value={targetDir}
                  onChange={(e) => setTargetDir(e.target.value)}
                />
              </div>
            </div>

            <div className="pane-right-footer">
              <button
                type="button"
                className="btn btn-primary btn-full"
                disabled={busy || preflight?.ok === false || !targetDir.trim()}
                onClick={handleDeployClick}
              >
                <Rocket size={14} />
                <span>Deploy</span>
              </button>

              <button
                type="button"
                className="btn btn-secondary btn-full"
                disabled={busy || !latestReceipt}
                onClick={() => latestReceipt && onRollback(latestReceipt.id)}
              >
                <History size={14} />
                <span>1-Click Rollback</span>
              </button>

              <div className="mono" style={{ fontSize: 10.5, color: "var(--subtle)", textAlign: "center" }}>
                Snapshot: {latestReceipt ? latestReceipt.id : "none yet"}
              </div>
            </div>
          </aside>
        )}
      </div>

      {installOpen && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Install mod package">
          <form className="modal-card" onSubmit={handleInstallSubmit}>
            <div className="modal-header">
              <strong>Install Mod Package (Folder or .zip)</strong>
              <button type="button" className="btn-icon" onClick={() => setInstallOpen(false)}>
                <X size={16} />
              </button>
            </div>
            <div className="modal-body">
              <p style={{ margin: 0, fontSize: 12.5, color: "var(--muted)" }}>
                Enter the path to a mod folder containing <span className="mono">mod.toml</span> or a packaged <span className="mono">.zip</span> archive.
              </p>
              <div className="form-field">
                <label className="form-label" htmlFor="install-pkg-path">Package Path</label>
                <input
                  id="install-pkg-path"
                  className="text-input mono"
                  value={installPath}
                  onChange={(e) => setInstallPath(e.target.value)}
                  placeholder="/path/to/my_mod_v1.zip"
                  autoFocus
                />
              </div>
            </div>
            <div className="modal-footer">
              <button type="button" className="btn btn-secondary" onClick={() => setInstallOpen(false)}>
                Cancel
              </button>
              <button type="submit" className="btn btn-primary" disabled={busy || !installPath.trim()}>
                Install
              </button>
            </div>
          </form>
        </div>
      )}

      {confirmOriginal && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Confirm mutating original game files">
          <div className="modal-card">
            <div className="modal-header">
              <strong style={{ color: "var(--amber)" }}>Confirm Mutating Original Directory</strong>
              <button type="button" className="btn-icon" onClick={() => setConfirmOriginal(false)}>
                <X size={16} />
              </button>
            </div>
            <div className="modal-body">
              <p style={{ margin: 0, fontSize: 13 }}>
                The selected deploy target matches your original game installation directory:
              </p>
              <div className="mono" style={{ padding: "8px 10px", background: "var(--bg)", borderRadius: 6, fontSize: 11.5 }}>
                {targetDir}
              </div>
              <p style={{ margin: 0, fontSize: 12, color: "var(--muted)" }}>
                ViceVI will create verified SHA-256 backups before writing. Do you want to proceed?
              </p>
            </div>
            <div className="modal-footer">
              <button type="button" className="btn btn-secondary" onClick={() => setConfirmOriginal(false)}>
                Cancel
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={async () => {
                  setConfirmOriginal(false);
                  setBusy(true);
                  try {
                    await onDeploy(targetDir.trim(), true);
                  } finally {
                    setBusy(false);
                  }
                }}
              >
                Backup &amp; Deploy
              </button>
            </div>
          </div>
        </div>
      )}
    </>
  );
};
