import React, { useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  CheckSquare,
  ChevronDown,
  ChevronUp,
  FolderGit2,
  FolderOpen,
  GitMerge,
  GripVertical,
  History,
  Layers,
  ListOrdered,
  Package,
  RefreshCw,
  Rocket,
  X,
} from "lucide-react";
import { pickFileDialog, pickFolderDialog } from "../api/dialogs";
import type {
  DeployPreflight,
  DeployReceipt,
  GameProfile,
  InstalledMod,
} from "../types/vicevi";

type ModSubView = "installed" | "load_order" | "receipts" | "conflicts";

interface ModManagerViewProps {
  profile: GameProfile;
  mods: InstalledMod[];
  preflight: DeployPreflight | null;
  receipts: DeployReceipt[];
  searchText: string;
  rightPaneOpen: boolean;
  installSignal?: number;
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
  installSignal = 0,
  onToggleMod,
  onReorderMods,
  onInstallModPackage,
  onRefreshPreflight,
  onDeploy,
  onRollback,
  onOpenExplorer,
}) => {
  const [subView, setSubView] = useState<ModSubView>("installed");
  const [archiveFilter, setArchiveFilter] = useState<string>("all");
  const [installOpen, setInstallOpen] = useState(false);
  const [installPath, setInstallPath] = useState("");
  const [targetDir, setTargetDir] = useState(`${profile.game_dir}/mods`);
  const [confirmOriginal, setConfirmOriginal] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (installSignal > 0) {
      setInstallOpen(true);
    }
  }, [installSignal]);

  const sortedMods = useMemo(
    () => [...mods].sort((a, b) => a.load_order - b.load_order),
    [mods]
  );

  const enabledCount = sortedMods.filter((m) => m.enabled).length;
  const conflictsCount = preflight?.conflicts.length ?? 0;

  const safeCount = (preflight?.archives ?? []).filter((a) => a.mode === "in_place_signed").length;
  const rebuildCount = (preflight?.archives ?? []).filter((a) => a.mode === "full_rebuild").length;
  const refusedCount = (preflight?.archives ?? []).filter((a) => a.mode === "refused").length;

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
      if (subView === "conflicts") {
        const hasConflict = preflight?.conflicts.some((c) =>
          c.mods.some((name) => name.toLowerCase() === m.name.toLowerCase())
        );
        return !!hasConflict || m.description.toLowerCase().includes("blocked");
      }
      return true;
    });
  }, [sortedMods, searchText, archiveFilter, subView, preflight]);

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

  const getModBadge = (mod: InstalledMod): { label: string; cls: string; dot?: string } => {
    if (!mod.enabled && mod.description.toLowerCase().includes("blocked")) {
      return { label: "Refused", cls: "pill-red", dot: "dot-red" };
    }
    if (!mod.enabled) {
      return { label: "Disabled", cls: "pill-neutral" };
    }
    const matchingConflict = preflight?.conflicts.find((c) =>
      c.mods.some((name) => name.toLowerCase() === mod.name.toLowerCase())
    );
    if (matchingConflict) {
      return matchingConflict.resolution === "auto_merge_structural"
        ? { label: "Auto-Merge", cls: "pill-green", dot: "dot-green" }
        : { label: "Conflict", cls: "pill-amber", dot: "dot-amber" };
    }
    return { label: "Ready", cls: "pill-green", dot: "dot-green" };
  };

  const getArchiveForMod = (mod: InstalledMod): string => {
    const hit = preflight?.archives.find((a) => {
      const base = a.archive.split("/").pop()?.toLowerCase() ?? "";
      return base && mod.description.toLowerCase().includes(base);
    });
    if (hit) return hit.archive.split("/").pop() ?? hit.archive;
    const m = mod.description.match(/([a-z0-9_]+\.rpf)/i);
    return m ? m[1] : "common.rpf";
  };

  return (
    <>
      <div className={`workbench mods-layout ${rightPaneOpen ? "" : "no-right"}`}>
        {/* Left Sidebar (Screen 07) */}
        <aside className="pane-sidebar" aria-label="Mod workspace navigation">
          <div className="pane-sidebar-scroll">
            <section className="sidebar-section">
              <div className="sidebar-section-header">
                <span>Mod Views</span>
              </div>
              <button
                type="button"
                className={`sidebar-item ${subView === "installed" ? "active" : ""}`}
                onClick={() => {
                  setSubView("installed");
                  setArchiveFilter("all");
                }}
              >
                <span className="sidebar-item-main">
                  <Package size={14} color={subView === "installed" ? "var(--accent)" : "var(--muted)"} />
                  <span>Installed Mods</span>
                </span>
                <span className="mono tabular" style={{ fontSize: 11, color: subView === "installed" ? "var(--accent)" : "var(--subtle)" }}>
                  {mods.length}
                </span>
              </button>
              <button
                type="button"
                className={`sidebar-item ${subView === "load_order" ? "active" : ""}`}
                onClick={() => setSubView("load_order")}
              >
                <span className="sidebar-item-main">
                  <ListOrdered size={14} color={subView === "load_order" ? "var(--accent)" : "var(--muted)"} />
                  <span>Load Order</span>
                </span>
                <span className="mono tabular" style={{ fontSize: 11, color: "var(--subtle)" }}>
                  {enabledCount}
                </span>
              </button>
              <button
                type="button"
                className={`sidebar-item ${subView === "receipts" ? "active" : ""}`}
                onClick={() => setSubView("receipts")}
              >
                <span className="sidebar-item-main">
                  <History size={14} color={subView === "receipts" ? "var(--accent)" : "var(--muted)"} />
                  <span>Deploy Receipts</span>
                </span>
                <span className="mono tabular" style={{ fontSize: 11, color: "var(--subtle)" }}>
                  {receipts.length}
                </span>
              </button>
              <button
                type="button"
                className={`sidebar-item ${subView === "conflicts" ? "active" : ""}`}
                onClick={() => setSubView("conflicts")}
              >
                <span className="sidebar-item-main">
                  <AlertTriangle size={14} color={conflictsCount > 0 ? "var(--amber)" : "var(--muted)"} />
                  <span>Conflicts</span>
                </span>
                {conflictsCount > 0 && (
                  <span className="pill pill-amber pill-mono" style={{ padding: "0 5px", fontSize: 10 }}>
                    {conflictsCount}
                  </span>
                )}
              </button>
              <button type="button" className="sidebar-item" onClick={onOpenExplorer}>
                <span className="sidebar-item-main">
                  <FolderGit2 size={14} color="var(--muted)" />
                  <span>mods/workspace/</span>
                </span>
              </button>
            </section>

            <section className="sidebar-section">
              <div className="sidebar-section-header">
                <span>Archive Coverage</span>
                {archiveFilter !== "all" && (
                  <button
                    type="button"
                    style={{ fontSize: 10, color: "var(--accent)", textTransform: "none", letterSpacing: 0 }}
                    onClick={() => setArchiveFilter("all")}
                  >
                    Reset
                  </button>
                )}
              </div>
              {(preflight?.archives ?? []).length === 0 ? (
                <span style={{ fontSize: 11.5, color: "var(--subtle)", padding: "2px 4px" }}>No target archives</span>
              ) : (
                (preflight?.archives ?? []).map((arch) => {
                  const statusColor =
                    arch.mode === "in_place_signed"
                      ? "var(--green)"
                      : arch.mode === "full_rebuild"
                        ? "var(--amber)"
                        : "var(--red)";
                  const suffix = arch.mode === "refused" ? "refused" : `${arch.patch_count} mods`;
                  return (
                    <button
                      key={arch.archive}
                      type="button"
                      className={`sidebar-item ${archiveFilter === arch.archive ? "active" : ""}`}
                      onClick={() => setArchiveFilter(archiveFilter === arch.archive ? "all" : arch.archive)}
                    >
                      <span className="mono truncate" style={{ fontSize: 11.5 }}>
                        {arch.archive.split("/").pop()}
                      </span>
                      <span className="mono tabular" style={{ fontSize: 10.5, color: statusColor, flexShrink: 0 }}>
                        {suffix}
                      </span>
                    </button>
                  );
                })
              )}
            </section>
          </div>

          <div className="pane-sidebar-footer">
            <div className="sidebar-summary-card">
              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 6 }}>
                <span style={{ fontWeight: 600, color: "var(--text)" }} className="truncate">
                  Target: ViceVI Mods Mirror
                </span>
                <span className="status-dot dot-accent" style={{ width: 6, height: 6 }} />
              </div>
              <span className="mono truncate" style={{ fontSize: 10.5, color: "var(--muted)" }}>
                mods/workspace/{profile.platform}
              </span>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 6, fontSize: 10.5, marginTop: 2 }}>
                <span className="mono truncate" style={{ color: "var(--subtle)" }}>{profile.name}</span>
                <span className="mono" style={{ color: "var(--green)", fontWeight: 500, whiteSpace: "nowrap", flexShrink: 0 }}>Sandbox Safe</span>
              </div>
            </div>
          </div>
        </aside>

        {/* Center Pane: Installed Mods Table (Screen 07) */}
        <main className="pane-center">
          <div className="pane-center-header">
            <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
              <h1 style={{ margin: 0, fontSize: 15, fontWeight: 600 }}>
                {subView === "receipts"
                  ? `Deploy Receipts (${receipts.length})`
                  : subView === "conflicts"
                    ? `Conflicting Mods (${visibleMods.length})`
                    : `Installed Mods (${mods.length})`}
              </h1>
              {subView !== "receipts" && (
                <span className="pill pill-neutral pill-mono">
                  {enabledCount} Active
                </span>
              )}
            </div>
            <button type="button" className="btn btn-secondary btn-sm" onClick={onRefreshPreflight}>
              <CheckSquare size={12} color="var(--accent)" />
              <span>Check Pre-Flight</span>
            </button>
          </div>

          <div className="pane-center-scroll">
            {subView !== "receipts" ? (
              <>
                <div className="mod-grid-row mod-grid-header">
                  <span>Order</span>
                  <span>Mod Name &amp; Author</span>
                  <span>Affected Archives</span>
                  <span>Status</span>
                  <span style={{ textAlign: "right" }}>Enabled</span>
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
                    const archiveName = getArchiveForMod(mod);
                    const isRefused = badge.label === "Refused";

                    return (
                      <div key={mod.id} className="mod-grid-row mod-row">
                        <div style={{ display: "flex", alignItems: "center", gap: 4 }}>
                          <GripVertical size={13} color="var(--subtle)" />
                          <span className="mono tabular" style={{ width: 18, fontSize: 11.5, color: "var(--muted)" }}>
                            {String(realIdx + 1).padStart(2, "0")}
                          </span>
                          <div style={{ display: "flex", flexDirection: "column" }}>
                            <button
                              type="button"
                              className="btn-icon btn-icon-bare"
                              style={{ width: 18, height: 14 }}
                              disabled={realIdx <= 0}
                              onClick={() => moveMod(realIdx, -1)}
                              aria-label="Move mod up"
                            >
                              <ChevronUp size={12} />
                            </button>
                            <button
                              type="button"
                              className="btn-icon btn-icon-bare"
                              style={{ width: 18, height: 14 }}
                              disabled={realIdx >= sortedMods.length - 1}
                              onClick={() => moveMod(realIdx, 1)}
                              aria-label="Move mod down"
                            >
                              <ChevronDown size={12} />
                            </button>
                          </div>
                        </div>

                        <div style={{ minWidth: 0 }}>
                          <div style={{ display: "flex", alignItems: "center", gap: 7 }}>
                            <span
                              className="truncate"
                              style={{
                                fontSize: 13,
                                fontWeight: 600,
                                color: mod.enabled ? "var(--text)" : "var(--muted)",
                              }}
                            >
                              {mod.name}
                            </span>
                            <span className="mono" style={{ fontSize: 10.5, color: "var(--subtle)", flexShrink: 0 }}>
                              v{mod.version}
                            </span>
                          </div>
                          <div className="truncate" style={{ fontSize: 11.5, color: "var(--muted)" }}>
                            {mod.description}
                          </div>
                        </div>

                        <div style={{ minWidth: 0 }}>
                          <span
                            className={`pill pill-mono truncate ${isRefused ? "pill-red" : "pill-neutral"}`}
                            style={{ maxWidth: "100%" }}
                          >
                            {archiveName}
                          </span>
                        </div>

                        <div>
                          <span className={`pill ${badge.cls}`}>
                            {badge.dot && <span className={`status-dot ${badge.dot}`} style={{ width: 6, height: 6 }} />}
                            <span>{badge.label}</span>
                          </span>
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
                          <History size={12} /> 1-Click Rollback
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

        {/* Right Pre-Flight Diagnostics Panel (Screen 07) */}
        {rightPaneOpen && (
          <aside className="pane-right" aria-label="Pre-Flight Diagnostics panel">
            <div className="pane-right-scroll">
              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
                  <h2 style={{ margin: 0, fontSize: 15, fontWeight: 600 }}>Pre-Flight Diagnostics</h2>
                  <button
                    type="button"
                    className="btn-icon btn-icon-bare"
                    style={{ width: 24, height: 24 }}
                    title="Refresh pre-flight check"
                    onClick={onRefreshPreflight}
                  >
                    <RefreshCw size={13} />
                  </button>
                </div>
                <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                  <span className="pill pill-green pill-mono">{safeCount} Safe</span>
                  <span className="pill pill-amber pill-mono">{rebuildCount} Rebuild</span>
                  <span className="pill pill-red pill-mono">{refusedCount} Refused</span>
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

              {/* Archive Deploy Modes */}
              <section style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <span className="sidebar-section-header" style={{ padding: 0 }}>Archive Deploy Modes</span>
                {(preflight?.archives ?? []).map((arch) => {
                  const pill =
                    arch.mode === "in_place_signed"
                      ? { cls: "pill-green", label: "in_place_signed", desc: "Direct sector patch with valid RAGE 9 signature." }
                      : arch.mode === "full_rebuild"
                        ? { cls: "pill-amber", label: "full_rebuild", desc: "TOC expansion required; staging full archive rebuild." }
                        : { cls: "pill-red", label: "refused", desc: arch.refusals[0] || "Encrypted RPF9 header — write-protected by platform key." };

                  return (
                    <div
                      key={arch.archive}
                      className={`preflight-card ${arch.mode === "refused" ? "refused" : ""}`}
                    >
                      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
                        <span className="mono truncate" style={{ fontSize: 12, fontWeight: 500 }}>
                          {arch.archive.split("/").pop()}
                        </span>
                        <span className={`pill pill-mono ${pill.cls}`}>{pill.label}</span>
                      </div>
                      <span style={{ fontSize: 11, color: arch.mode === "refused" ? "var(--red)" : "var(--muted)", lineHeight: 1.4 }}>
                        {pill.desc}
                      </span>
                    </div>
                  );
                })}
              </section>

              {/* Conflict Resolution */}
              <section style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <span className="sidebar-section-header" style={{ padding: 0 }}>Conflict Resolution</span>
                {(preflight?.conflicts ?? []).length === 0 ? (
                  <div className="preflight-card">
                    <span style={{ fontSize: 11.5, color: "var(--muted)" }}>No entry conflicts detected.</span>
                  </div>
                ) : (
                  (preflight?.conflicts ?? []).map((c, idx) => {
                    const isAuto = c.resolution === "auto_merge_structural";
                    return (
                      <div key={`${c.archive}-${c.entry_path}-${idx}`} className="preflight-card">
                        <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                          {isAuto ? (
                            <GitMerge size={13} color="var(--green)" style={{ flexShrink: 0 }} />
                          ) : (
                            <Layers size={13} color="var(--amber)" style={{ flexShrink: 0 }} />
                          )}
                          <span
                            className="mono truncate"
                            style={{ fontSize: 11, color: isAuto ? "var(--green)" : "var(--amber)", fontWeight: 500 }}
                          >
                            {c.resolution} ({c.entry_path.split("/").pop()})
                          </span>
                        </div>
                        <span style={{ fontSize: 11, color: "var(--muted)" }}>
                          {c.mods.join(" vs ")} · {c.archive.split("/").pop()}
                        </span>
                      </div>
                    );
                  })
                )}
              </section>
            </div>

            <div className="pane-right-footer">
              <div className="form-field" style={{ gap: 4 }}>
                <label className="form-label" htmlFor="deploy-target-dir">Deploy Target</label>
                <div style={{ display: "flex", gap: 6 }}>
                  <input
                    id="deploy-target-dir"
                    className="text-input mono"
                    style={{ flex: 1, fontSize: 11.5, padding: "6px 9px" }}
                    value={targetDir}
                    onChange={(e) => setTargetDir(e.target.value)}
                  />
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    onClick={async () => {
                      const chosen = await pickFolderDialog("Choose Mod Deploy Target Folder", targetDir);
                      if (chosen) setTargetDir(chosen);
                    }}
                    title="Browse deploy folder"
                  >
                    <FolderOpen size={12} />
                  </button>
                </div>
              </div>

              <button
                type="button"
                className="btn btn-primary btn-full"
                disabled={busy || preflight?.ok === false || !targetDir.trim()}
                onClick={handleDeployClick}
              >
                <Rocket size={13} />
                <span>Deploy Active Mods</span>
              </button>

              <div className="receipt-card">
                <div style={{ display: "flex", flexDirection: "column", gap: 1, minWidth: 0 }}>
                  <span style={{ fontSize: 11.5, fontWeight: 500, color: "var(--text)" }}>
                    Last Deployment Receipt
                  </span>
                  <span className="mono truncate" style={{ fontSize: 10.5, color: "var(--subtle)" }}>
                    {latestReceipt ? `#${latestReceipt.id}` : "No snapshot yet"}
                  </span>
                </div>
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  disabled={busy || !latestReceipt}
                  onClick={() => latestReceipt && onRollback(latestReceipt.id)}
                >
                  1-Click Rollback
                </button>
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
              <button type="button" className="btn-icon btn-icon-bare" onClick={() => setInstallOpen(false)}>
                <X size={16} />
              </button>
            </div>
            <div className="modal-body">
              <p style={{ margin: 0, fontSize: 12.5, color: "var(--muted)" }}>
                Select a <span className="mono">.zip</span> mod archive, a folder containing{" "}
                <span className="mono">mod.toml</span>, or drag &amp; drop a <span className="mono">.zip</span>{" "}
                file directly onto the Mod Manager.
              </p>
              <div className="form-field">
                <label className="form-label" htmlFor="install-pkg-path">Package Path</label>
                <div style={{ display: "flex", gap: 6 }}>
                  <input
                    id="install-pkg-path"
                    className="text-input mono"
                    style={{ flex: 1 }}
                    value={installPath}
                    onChange={(e) => setInstallPath(e.target.value)}
                    placeholder="C:\Mods\my_mod_v1.zip"
                    autoFocus
                  />
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    onClick={async () => {
                      const file = await pickFileDialog("Select Mod .zip Archive", [
                        { name: "Mod Archive (.zip)", extensions: ["zip"] },
                      ]);
                      if (file) setInstallPath(file);
                    }}
                  >
                    Browse .zip
                  </button>
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    onClick={async () => {
                      const folder = await pickFolderDialog("Select Mod Package Folder");
                      if (folder) setInstallPath(folder);
                    }}
                  >
                    Folder
                  </button>
                </div>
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
              <button type="button" className="btn-icon btn-icon-bare" onClick={() => setConfirmOriginal(false)}>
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
