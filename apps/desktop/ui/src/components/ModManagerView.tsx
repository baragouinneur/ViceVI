import React, { useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  CheckSquare,
  ChevronDown,
  ChevronUp,
  Download,
  FileEdit,
  FolderGit2,
  FolderOpen,
  GitMerge,
  GripVertical,
  History,
  Layers,
  ListOrdered,
  Package,
  PackagePlus,
  Plus,
  RefreshCw,
  Rocket,
  Save,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { pickFileDialog, pickFolderDialog } from "../api/dialogs";
import { viceviApi } from "../api/vicevi";
import { useI18n } from "../i18n";
import type {
  DeployPreflight,
  DeployReceipt,
  DeployTargetMode,
  GameProfile,
  InstalledMod,
  ModPreset,
} from "../types/vicevi";
import { ModEditorModal } from "./ModEditorModal";

type ModSubView = "installed" | "load_order" | "receipts" | "conflicts";

interface ModManagerViewProps {
  profile: GameProfile;
  mods: InstalledMod[];
  preflight: DeployPreflight | null;
  receipts: DeployReceipt[];
  searchText: string;
  rightPaneOpen: boolean;
  installSignal?: number;
  deployMode?: DeployTargetMode;
  onDeployModeChange?: (mode: DeployTargetMode) => void;
  onOpenNativeImport?: () => void;
  onToggleMod: (modId: string, enabled: boolean) => Promise<void>;
  onReorderMods: (orderedIds: string[]) => Promise<void>;
  onUninstallMod: (modId: string) => Promise<void>;
  onInstallModPackage: (packagePath: string) => Promise<void>;
  onRefreshPreflight: () => Promise<void>;
  onRefreshMods?: () => Promise<void>;
  onDeploy: (
    targetDir: string,
    confirmOriginalMutation: boolean,
    reencryptCtr?: boolean,
    reencryptToc?: boolean,
    deployMode?: DeployTargetMode
  ) => Promise<void>;
  onRollback: (receiptId: string) => Promise<void>;
  onOpenExplorer: () => void;
  onToast?: (kind: "success" | "error" | "warn", text: string) => void;
}

export const ModManagerView: React.FC<ModManagerViewProps> = ({
  profile,
  mods,
  preflight,
  receipts,
  searchText,
  rightPaneOpen,
  installSignal = 0,
  deployMode = "rpf9_rebuild",
  onDeployModeChange,
  onOpenNativeImport,
  onToggleMod,
  onReorderMods,
  onUninstallMod,
  onInstallModPackage,
  onRefreshPreflight,
  onRefreshMods,
  onDeploy,
  onRollback,
  onOpenExplorer,
  onToast,
}) => {
  const { t } = useI18n();
  const notify = (kind: "success" | "error" | "warn", text: string) => {
    onToast?.(kind, text);
  };
  const [subView, setSubView] = useState<ModSubView>("installed");
  const [archiveFilter, setArchiveFilter] = useState<string>("all");
  const [installOpen, setInstallOpen] = useState(false);
  const [installPath, setInstallPath] = useState("");
  const [targetDir, setTargetDir] = useState(`${profile.game_dir}/mods`);
  const [confirmOriginal, setConfirmOriginal] = useState(false);
  const [reencryptCtr, setReencryptCtr] = useState(false);
  const [reencryptToc, setReencryptToc] = useState(false);
  const [uninstallTarget, setUninstallTarget] = useState<InstalledMod | null>(null);
  const [busy, setBusy] = useState(false);

  const [presets, setPresets] = useState<ModPreset[]>([]);
  const [presetName, setPresetName] = useState("");
  const [editorOpen, setEditorOpen] = useState(false);
  const [editingModId, setEditingModId] = useState<string | null>(null);
  const [dragModId, setDragModId] = useState<string | null>(null);

  const loadPresets = async () => {
    try {
      const list = await viceviApi.listModPresets(profile.id);
      setPresets(list);
    } catch {
      setPresets([]);
    }
  };

  useEffect(() => {
    setTargetDir(`${profile.game_dir}/mods`);
    setArchiveFilter("all");
    void loadPresets();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [profile.id, profile.game_dir]);

  useEffect(() => {
    if (installSignal > 0) {
      setInstallOpen(true);
    }
  }, [installSignal]);

  useEffect(() => {
    if (!installOpen && !confirmOriginal && !uninstallTarget) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        setInstallOpen(false);
        setConfirmOriginal(false);
        setUninstallTarget(null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [installOpen, confirmOriginal, uninstallTarget]);

  const sortedMods = useMemo(
    () => [...mods].sort((a, b) => a.load_order - b.load_order),
    [mods]
  );

  const enabledCount = sortedMods.filter((m) => m.enabled).length;
  const conflictsCount = preflight?.conflicts.length ?? 0;

  const safeCount = (preflight?.archives ?? []).filter(
    (a) =>
      a.mode === "in_place_signed" ||
      a.mode === "loose_ttpf" ||
      a.mode === "loose_files" ||
      a.mode === "vise_loose" ||
      a.mode === "openrage_loose"
  ).length;
  const rebuildCount = (preflight?.archives ?? []).filter((a) => a.mode === "full_rebuild").length;
  const refusedCount = (preflight?.archives ?? []).filter((a) => a.mode === "refused").length;

  const refusedArchives = useMemo(
    () => new Set((preflight?.archives ?? []).filter((a) => a.mode === "refused").map((a) => a.archive.toLowerCase())),
    [preflight]
  );

  const getModArchives = (mod: InstalledMod): string[] => {
    if (mod.target_archives && mod.target_archives.length > 0) {
      return mod.target_archives;
    }
    return [];
  };

  const visibleMods = useMemo(() => {
    const q = searchText.trim().toLowerCase();
    return sortedMods.filter((m) => {
      if (q && !m.name.toLowerCase().includes(q) && !m.description.toLowerCase().includes(q)) {
        return false;
      }
      if (archiveFilter !== "all") {
        const want = archiveFilter.toLowerCase();
        const wantBase = want.split("/").pop() ?? want;
        const targets = m.target_archives ?? [];
        const hit = targets.some((ta) => {
          const low = ta.toLowerCase();
          return low === want || (low.split("/").pop() ?? low) === wantBase;
        });
        if (!hit) return false;
      }
      if (subView === "conflicts") {
        const hasConflict = preflight?.conflicts.some((c) =>
          c.mods.some((name) => name.toLowerCase() === m.name.toLowerCase())
        );
        const hitsRefused = (m.target_archives ?? []).some((ta) => refusedArchives.has(ta.toLowerCase()));
        return !!hasConflict || hitsRefused;
      }
      return true;
    });
  }, [sortedMods, searchText, archiveFilter, subView, preflight, refusedArchives]);

  const moveMod = async (index: number, delta: -1 | 1) => {
    const nextIdx = index + delta;
    if (nextIdx < 0 || nextIdx >= sortedMods.length) return;
    const ids = sortedMods.map((m) => m.id);
    const [item] = ids.splice(index, 1);
    ids.splice(nextIdx, 0, item);
    await onReorderMods(ids);
  };

  const handleDropOnMod = async (targetModId: string) => {
    if (!dragModId || dragModId === targetModId) {
      setDragModId(null);
      return;
    }
    const ids = sortedMods.map((m) => m.id);
    const fromIdx = ids.indexOf(dragModId);
    const toIdx = ids.indexOf(targetModId);
    if (fromIdx < 0 || toIdx < 0) {
      setDragModId(null);
      return;
    }
    const [item] = ids.splice(fromIdx, 1);
    ids.splice(toIdx, 0, item);
    setDragModId(null);
    await onReorderMods(ids);
  };

  const handleSavePreset = async () => {
    const name = presetName.trim();
    if (!name) {
      notify("warn", t("presets.nameRequired"));
      return;
    }
    try {
      await viceviApi.saveModPreset(profile.id, null, name, "");
      setPresetName("");
      await loadPresets();
      notify("success", `${t("presets.saved")} ${name}`);
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleApplyPreset = async (presetId: string) => {
    try {
      const res = await viceviApi.applyModPreset(profile.id, presetId);
      await onRefreshMods?.();
      await onRefreshPreflight();
      if (res.missing_mods.length > 0) {
        notify("warn", `${t("presets.missingMods")} ${res.missing_mods.join(", ")}`);
      } else {
        notify("success", `${t("presets.applied")} (${res.applied_count})`);
      }
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleDeletePreset = async (presetId: string) => {
    try {
      await viceviApi.deleteModPreset(profile.id, presetId);
      await loadPresets();
      notify("success", t("presets.deleted"));
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleExportPreset = async (preset: ModPreset) => {
    try {
      const json = await viceviApi.exportModPreset(profile.id, preset.id);
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(json);
      }
      notify("success", `${t("presets.exported")} ${preset.name}`);
    } catch (err) {
      notify("error", String(err));
    }
  };

  const handleImportPreset = async () => {
    const raw = window.prompt(t("presets.importPrompt"));
    if (!raw?.trim()) return;
    try {
      const imported = await viceviApi.importModPreset(profile.id, raw);
      await loadPresets();
      notify("success", `${t("presets.imported")} ${imported.name}`);
    } catch (err) {
      notify("error", String(err));
    }
  };

  const isPureLoose = deployMode === "vise_loose" || deployMode === "openrage_loose";

  const handleDeployClick = async () => {
    const normTarget = targetDir.trim().replace(/[\\/]+$/, "").toLowerCase();
    const normGame = profile.game_dir.trim().replace(/[\\/]+$/, "").toLowerCase();
    if (normTarget === normGame && !isPureLoose) {
      setConfirmOriginal(true);
      return;
    }
    setBusy(true);
    try {
      await onDeploy(targetDir.trim(), false, reencryptCtr, reencryptToc, deployMode);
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

  // Backend appends receipts chronologically; latest receipt is the last element.
  const latestReceipt = receipts[receipts.length - 1] ?? null;

  const getModBadge = (mod: InstalledMod): { label: string; cls: string; dot?: string; refused?: boolean } => {
    if (!mod.enabled) {
      return { label: t("mods.badgeDisabled"), cls: "pill-neutral" };
    }
    const hitsRefused = (mod.target_archives ?? []).some((ta) => refusedArchives.has(ta.toLowerCase()));
    if (hitsRefused) {
      return { label: t("mods.badgeRefused"), cls: "pill-red", dot: "dot-red", refused: true };
    }
    const matchingConflict = preflight?.conflicts.find((c) =>
      c.mods.some((name) => name.toLowerCase() === mod.name.toLowerCase())
    );
    if (matchingConflict) {
      return matchingConflict.resolution === "auto_merge_structural"
        ? { label: t("mods.badgeAutoMerge"), cls: "pill-green", dot: "dot-green" }
        : { label: t("mods.badgeConflict"), cls: "pill-amber", dot: "dot-amber" };
    }
    return { label: t("mods.badgeReady"), cls: "pill-green", dot: "dot-green" };
  };

  return (
    <>
      <div className={`workbench mods-layout ${rightPaneOpen ? "" : "no-right"}`}>
        <aside className="pane-sidebar" aria-label={t("mods.views")}>
          <div className="pane-sidebar-scroll">
            <section className="sidebar-section">
              <div className="sidebar-section-header">
                <span>{t("mods.views")}</span>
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
                  <span>{t("mods.installedMods")}</span>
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
                  <span>{t("mods.loadOrder")}</span>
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
                  <span>{t("mods.deployReceipts")}</span>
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
                  <span>{t("mods.conflicts")}</span>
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
                  <span>{t("toolbar.explorer")}</span>
                </span>
              </button>
            </section>

            <section className="sidebar-section">
              <div className="sidebar-section-header">
                <span>{t("presets.title")}</span>
                <button
                  type="button"
                  className="btn-icon btn-icon-bare"
                  title={t("presets.import")}
                  aria-label={t("presets.import")}
                  onClick={() => void handleImportPreset()}
                >
                  <Upload size={11} />
                </button>
              </div>
              <div style={{ display: "flex", gap: 4, marginBottom: 6 }}>
                <input
                  className="text-input"
                  style={{ flex: 1, fontSize: 11, padding: "4px 6px" }}
                  value={presetName}
                  onChange={(e) => setPresetName(e.target.value)}
                  placeholder={t("presets.namePlaceholder")}
                />
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  title={t("presets.saveCurrent")}
                  aria-label={t("presets.saveCurrent")}
                  onClick={() => void handleSavePreset()}
                >
                  <Save size={11} />
                </button>
              </div>
              {presets.length === 0 ? (
                <span style={{ fontSize: 11, color: "var(--subtle)", padding: "2px 4px" }}>
                  {t("presets.empty")}
                </span>
              ) : (
                presets.map((p) => (
                  <div
                    key={p.id}
                    style={{
                      display: "flex",
                      alignItems: "center",
                      gap: 4,
                      padding: "3px 4px",
                      borderRadius: 4,
                    }}
                  >
                    <button
                      type="button"
                      className="sidebar-item"
                      style={{ flex: 1, padding: "3px 6px", fontSize: 11.5 }}
                      onClick={() => void handleApplyPreset(p.id)}
                      title={t("presets.apply")}
                    >
                      <span className="truncate">{p.name}</span>
                      <span className="mono" style={{ fontSize: 10, color: "var(--subtle)" }}>
                        {p.entries.length}
                      </span>
                    </button>
                    <button
                      type="button"
                      className="btn-icon btn-icon-bare"
                      title={t("presets.export")}
                      aria-label={`${t("presets.export")} ${p.name}`}
                      onClick={() => void handleExportPreset(p)}
                    >
                      <Download size={11} />
                    </button>
                    <button
                      type="button"
                      className="btn-icon btn-icon-bare btn-danger-ghost"
                      title={t("presets.delete")}
                      aria-label={`${t("presets.delete")} ${p.name}`}
                      onClick={() => void handleDeletePreset(p.id)}
                    >
                      <Trash2 size={11} />
                    </button>
                  </div>
                ))
              )}
            </section>

            <section className="sidebar-section">
              <div className="sidebar-section-header">
                <span>{t("mods.archiveCoverage")}</span>
                {archiveFilter !== "all" && (
                  <button
                    type="button"
                    style={{ fontSize: 10, color: "var(--accent)", textTransform: "none", letterSpacing: 0 }}
                    onClick={() => setArchiveFilter("all")}
                  >
                    {t("common.reset")}
                  </button>
                )}
              </div>
              {(preflight?.archives ?? []).length === 0 ? (
                <span style={{ fontSize: 11.5, color: "var(--subtle)", padding: "2px 4px" }}>
                  {t("mods.noTargetArchives")}
                </span>
              ) : (
                (preflight?.archives ?? []).map((arch) => {
                  const statusColor =
                    arch.mode === "in_place_signed" ||
                    arch.mode === "loose_ttpf" ||
                    arch.mode === "loose_files" ||
                    arch.mode === "vise_loose" ||
                    arch.mode === "openrage_loose"
                      ? "var(--green)"
                      : arch.mode === "full_rebuild"
                        ? "var(--amber)"
                        : "var(--red)";
                  const suffix = arch.mode === "refused" ? t("mods.refused") : `${arch.patch_count} ${t("mods.patches")}`;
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
                  {t("mods.targetMirror")}
                </span>
                <span className="status-dot dot-accent" style={{ width: 6, height: 6 }} />
              </div>
              <span className="mono truncate" style={{ fontSize: 10.5, color: "var(--muted)" }} title={targetDir}>
                {targetDir}
              </span>
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 6, fontSize: 10.5, marginTop: 2 }}>
                <span className="mono truncate" style={{ color: "var(--subtle)" }}>{profile.name}</span>
                <span className="mono" style={{ color: "var(--green)", fontWeight: 500, whiteSpace: "nowrap", flexShrink: 0 }}>
                  {t("mods.sandboxSafe")}
                </span>
              </div>
            </div>
          </div>
        </aside>

        <main className="pane-center">
          <div className="pane-center-header">
            <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
              <h1 style={{ margin: 0, fontSize: 15, fontWeight: 600 }}>
                {subView === "receipts"
                  ? `${t("mods.deployReceipts")} (${receipts.length})`
                  : subView === "conflicts"
                    ? `${t("mods.conflicts")} (${visibleMods.length})`
                    : `${t("mods.installedMods")} (${mods.length})`}
              </h1>
              {subView !== "receipts" && (
                <span className="pill pill-neutral pill-mono">
                  {enabledCount} {t("mods.activeCount")}
                </span>
              )}
            </div>
            <div style={{ display: "flex", gap: 6 }}>
              {onOpenNativeImport && (
                <button
                  type="button"
                  className="btn btn-primary btn-sm"
                  onClick={onOpenNativeImport}
                >
                  <PackagePlus size={12} />
                  <span>{t("nativeImport.openBtn")}</span>
                </button>
              )}
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                onClick={() => {
                  setEditingModId(null);
                  setEditorOpen(true);
                }}
              >
                <Plus size={12} />
                <span>{t("modEditor.newBtn")}</span>
              </button>
              <button type="button" className="btn btn-secondary btn-sm" onClick={onRefreshPreflight}>
                <CheckSquare size={12} color="var(--accent)" />
                <span>{t("mods.checkPreFlight")}</span>
              </button>
            </div>
          </div>

          <div className="pane-center-scroll">
            {subView !== "receipts" ? (
              <>
                <div className="mod-grid-row mod-grid-header">
                  <span>{t("mods.order")}</span>
                  <span>{t("mods.nameAndAuthor")}</span>
                  <span>{t("mods.affectedArchives")}</span>
                  <span>{t("mods.status")}</span>
                  <span style={{ textAlign: "right" }}>{t("mods.actions")}</span>
                </div>

                {visibleMods.length === 0 ? (
                  <div className="empty-state">
                    <Layers size={26} color="var(--subtle)" />
                    <span>{t("mods.noModsMatch")}</span>
                  </div>
                ) : (
                  visibleMods.map((mod) => {
                    const realIdx = sortedMods.findIndex((m) => m.id === mod.id);
                    const badge = getModBadge(mod);
                    const archives = getModArchives(mod);
                    const patchCount = mod.patch_count ?? 0;
                    const addonCount = mod.addon_count ?? 0;

                    return (
                      <div
                        key={mod.id}
                        className="mod-grid-row mod-row"
                        draggable
                        onDragStart={() => setDragModId(mod.id)}
                        onDragOver={(e) => e.preventDefault()}
                        onDrop={() => void handleDropOnMod(mod.id)}
                        data-testid={`mod-row-${mod.id}`}
                        style={dragModId === mod.id ? { opacity: 0.5 } : undefined}
                      >
                        <div style={{ display: "flex", alignItems: "center", gap: 4 }}>
                          <GripVertical size={12} color="var(--subtle)" style={{ cursor: "grab" }} />
                          <span className="mono tabular" style={{ width: 20, fontSize: 11.5, color: "var(--muted)" }}>
                            {String(realIdx + 1).padStart(2, "0")}
                          </span>
                          <div style={{ display: "flex", flexDirection: "column" }}>
                            <button
                              type="button"
                              className="btn-icon btn-icon-bare"
                              style={{ width: 18, height: 14 }}
                              disabled={realIdx <= 0}
                              onClick={() => moveMod(realIdx, -1)}
                              aria-label={t("mods.moveUp")}
                            >
                              <ChevronUp size={12} />
                            </button>
                            <button
                              type="button"
                              className="btn-icon btn-icon-bare"
                              style={{ width: 18, height: 14 }}
                              disabled={realIdx >= sortedMods.length - 1}
                              onClick={() => moveMod(realIdx, 1)}
                              aria-label={t("mods.moveDown")}
                            >
                              <ChevronDown size={12} />
                            </button>
                          </div>
                        </div>

                        <div style={{ minWidth: 0 }}>
                          <div style={{ display: "flex", alignItems: "center", gap: 7, flexWrap: "wrap" }}>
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
                            {mod.mode === "addon" && (
                              <span className="pill pill-accent pill-mono" style={{ fontSize: 10, padding: "0 5px" }}>
                                {t("mods.modeAddonBadge")}
                              </span>
                            )}
                            {mod.mode === "hybrid" && (
                              <span className="pill pill-amber pill-mono" style={{ fontSize: 10, padding: "0 5px" }}>
                                {t("mods.modeHybridBadge")}
                              </span>
                            )}
                            {patchCount > 0 && (
                              <span className="pill pill-neutral pill-mono" style={{ fontSize: 10, padding: "0 5px" }}>
                                {patchCount} {t("mods.patches")}
                              </span>
                            )}
                            {addonCount > 0 && (
                              <span className="pill pill-green pill-mono" style={{ fontSize: 10, padding: "0 5px" }}>
                                +{addonCount} {t("mods.addonFilesShort")}
                              </span>
                            )}
                          </div>
                          <div className="truncate" style={{ fontSize: 11.5, color: "var(--muted)" }}>
                            {mod.description}
                          </div>
                        </div>

                        <div style={{ display: "flex", flexWrap: "wrap", gap: 4, minWidth: 0 }}>
                          {archives.length > 0 ? (
                            archives.map((archPath) => (
                              <span
                                key={archPath}
                                className={`pill pill-mono truncate ${badge.refused ? "pill-red" : "pill-neutral"}`}
                                style={{ maxWidth: "100%", fontSize: 10.5 }}
                                title={archPath}
                              >
                                {archPath.split("/").pop()}
                              </span>
                            ))
                          ) : (
                            <span className="mono" style={{ fontSize: 11, color: "var(--subtle)" }}>—</span>
                          )}
                        </div>

                        <div>
                          <span className={`pill ${badge.cls}`}>
                            {badge.dot && <span className={`status-dot ${badge.dot}`} style={{ width: 6, height: 6 }} />}
                            <span>{badge.label}</span>
                          </span>
                        </div>

                        <div style={{ display: "flex", justifyContent: "flex-end", alignItems: "center", gap: 8 }}>
                          <button
                            type="button"
                            className="btn-icon btn-icon-sm"
                            title={t("modEditor.editBtn")}
                            aria-label={`${t("modEditor.editBtn")} ${mod.name}`}
                            onClick={() => {
                              setEditingModId(mod.id);
                              setEditorOpen(true);
                            }}
                          >
                            <FileEdit size={12} />
                          </button>
                          <button
                            type="button"
                            role="switch"
                            aria-checked={mod.enabled}
                            aria-label={`${mod.name}`}
                            className="switch"
                            onClick={() => onToggleMod(mod.id, !mod.enabled)}
                          >
                            <span className="switch-knob" />
                          </button>
                          <button
                            type="button"
                            className="btn-icon btn-icon-sm btn-danger-ghost"
                            title={t("mods.uninstall")}
                            aria-label={`${t("mods.uninstall")} ${mod.name}`}
                            onClick={() => setUninstallTarget(mod)}
                          >
                            <Trash2 size={12} />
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
                    <span>{t("mods.noReceipts")}</span>
                  </div>
                ) : (
                  [...receipts].reverse().map((r) => (
                    <div key={r.id} className="card" style={{ padding: 14 }}>
                      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 12 }}>
                        <div>
                          <strong className="mono" style={{ fontSize: 12.5 }}>{r.id}</strong>
                          <div style={{ fontSize: 11.5, color: "var(--muted)" }}>
                            {new Date(r.deployed_at).toLocaleString()} · {r.written_files.length} {t("mods.archivesWritten")}
                          </div>
                        </div>
                        <button type="button" className="btn btn-secondary btn-sm" onClick={() => onRollback(r.id)}>
                          <History size={12} /> {t("mods.rollback")}
                        </button>
                      </div>
                      <div className="mono" style={{ fontSize: 11, color: "var(--subtle)" }}>
                        {t("mods.targetLabel")} {r.target_dir}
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

        {rightPaneOpen && (
          <aside className="pane-right" aria-label={t("mods.preFlightTitle")}>
            <div className="pane-right-scroll">
              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
                  <h2 style={{ margin: 0, fontSize: 15, fontWeight: 600 }}>{t("mods.preFlightTitle")}</h2>
                  <button
                    type="button"
                    className="btn-icon btn-icon-bare"
                    style={{ width: 24, height: 24 }}
                    title={t("mods.checkPreFlight")}
                    aria-label={t("mods.checkPreFlight")}
                    onClick={onRefreshPreflight}
                  >
                    <RefreshCw size={13} />
                  </button>
                </div>
                <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                  <span className="pill pill-green pill-mono">{safeCount} {t("mods.safe")}</span>
                  <span className="pill pill-amber pill-mono">{rebuildCount} {t("mods.rebuild")}</span>
                  <span className="pill pill-red pill-mono">{refusedCount} {t("mods.refused")}</span>
                </div>
              </div>

              {preflight && preflight.errors.length > 0 && (
                <div className="alert-banner alert-red" style={{ fontSize: 11.5, padding: "8px 10px", flexDirection: "column", alignItems: "stretch", gap: 5 }}>
                  {preflight.errors.map((err, idx) => (
                    <div key={idx} style={{ display: "flex", gap: 7, alignItems: "flex-start" }}>
                      <AlertTriangle size={13} color="var(--red)" style={{ flexShrink: 0, marginTop: 1 }} />
                      <span>{err}</span>
                    </div>
                  ))}
                </div>
              )}

              <section style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <span className="sidebar-section-header" style={{ padding: 0 }}>{t("mods.archiveDeployModes")}</span>
                {(preflight?.archives ?? []).map((arch) => {
                  const pill =
                    arch.mode === "in_place_signed"
                      ? { cls: "pill-green", label: "in_place_signed", desc: t("mods.modeInPlaceDesc") }
                      : arch.mode === "loose_ttpf"
                        ? { cls: "pill-green", label: "loose_ttpf", desc: t("mods.modeLooseTtpfDesc") }
                        : arch.mode === "loose_files"
                          ? { cls: "pill-green", label: "loose_files", desc: t("mods.modeLooseFilesDesc") }
                          : arch.mode === "vise_loose" || arch.mode === "openrage_loose"
                            ? { cls: "pill-green", label: arch.mode, desc: t("mods.modeLooseDesc") }
                            : arch.mode === "full_rebuild"
                              ? { cls: "pill-amber", label: "full_rebuild", desc: t("mods.modeRebuildDesc") }
                              : { cls: "pill-red", label: "refused", desc: t("mods.modeRefusedDesc") };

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
                      {arch.mode === "refused" && arch.refusals.length > 0 ? (
                        <ul style={{ margin: 0, paddingLeft: 16, display: "flex", flexDirection: "column", gap: 2 }}>
                          {arch.refusals.map((r, i) => (
                            <li key={i} style={{ fontSize: 11, color: "var(--red)", lineHeight: 1.4 }}>
                              {r}
                            </li>
                          ))}
                        </ul>
                      ) : (
                        <span style={{ fontSize: 11, color: arch.mode === "refused" ? "var(--red)" : "var(--muted)", lineHeight: 1.4 }}>
                          {pill.desc}
                        </span>
                      )}
                    </div>
                  );
                })}
              </section>

              <section style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <span className="sidebar-section-header" style={{ padding: 0 }}>{t("mods.conflictResolution")}</span>
                {(preflight?.conflicts ?? []).length === 0 ? (
                  <div className="preflight-card">
                    <span style={{ fontSize: 11.5, color: "var(--muted)" }}>{t("mods.noConflicts")}</span>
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
              <div className="form-field" style={{ gap: 5 }}>
                <span className="form-label">{t("mods.deployModeLabel")}</span>
                <div className="deploy-mode-grid" role="radiogroup" aria-label={t("mods.deployModeLabel")}>
                  {(
                    [
                      { id: "rpf9_rebuild", label: t("mods.deployModeRpf9") },
                      { id: "vise_loose", label: t("mods.deployModeVise") },
                      { id: "openrage_loose", label: t("mods.deployModeOpenRage") },
                      { id: "hybrid", label: t("mods.deployModeHybrid") },
                    ] as const
                  ).map((opt) => (
                    <button
                      key={opt.id}
                      type="button"
                      role="radio"
                      aria-checked={deployMode === opt.id}
                      className={`deploy-mode-btn ${deployMode === opt.id ? "active" : ""}`}
                      onClick={() => onDeployModeChange?.(opt.id)}
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
                <span className="mono" style={{ fontSize: 10.5, color: "var(--subtle)" }}>
                  {deployMode === "vise_loose"
                    ? "mods/stream/<file> (RSC8) + mods/<mount>/"
                    : deployMode === "openrage_loose"
                      ? "mods/<mod>/data/<device>/ + mod.json"
                      : deployMode === "hybrid"
                        ? "RPF9 rebuild ([[patch]]) + mods/stream/ ([[addon]])"
                        : "RPF9 rebuild (in-place / full rebuild)"}
                </span>
              </div>

              <div className="form-field" style={{ gap: 4 }}>
                <label className="form-label" htmlFor="deploy-target-dir">{t("mods.deployTarget")}</label>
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
                      const chosen = await pickFolderDialog(t("mods.deployTarget"), targetDir);
                      if (chosen) setTargetDir(chosen);
                    }}
                    title={t("common.browse")}
                    aria-label={t("common.browse")}
                  >
                    <FolderOpen size={12} />
                  </button>
                </div>
              </div>

              <div
                style={{
                  display: "flex",
                  flexDirection: "column",
                  gap: 4,
                  fontSize: 11,
                  opacity: isPureLoose ? 0.45 : 1,
                }}
              >
                <label style={{ display: "flex", alignItems: "center", gap: 6 }}>
                  <input
                    type="checkbox"
                    disabled={isPureLoose}
                    checked={reencryptCtr}
                    onChange={(e) => setReencryptCtr(e.target.checked)}
                  />
                  <span>{t("mods.reencryptCtr")}</span>
                </label>
                <label style={{ display: "flex", alignItems: "center", gap: 6 }}>
                  <input
                    type="checkbox"
                    disabled={isPureLoose}
                    checked={reencryptToc}
                    onChange={(e) => setReencryptToc(e.target.checked)}
                  />
                  <span>{t("mods.reencryptToc")}</span>
                </label>
              </div>

              <button
                type="button"
                className="btn btn-primary btn-full"
                disabled={busy || preflight?.ok === false || !targetDir.trim()}
                onClick={handleDeployClick}
              >
                <Rocket size={13} />
                <span>{t("mods.deployMods")}</span>
              </button>

              <div className="receipt-card">
                <div style={{ display: "flex", flexDirection: "column", gap: 2, minWidth: 0 }}>
                  <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                    <span style={{ fontSize: 11.5, fontWeight: 500, color: "var(--text)" }}>
                      {t("mods.lastReceipt")}
                    </span>
                    {latestReceipt?.deploy_mode && (
                      <span className="pill pill-neutral pill-mono" style={{ fontSize: 9.5, padding: "0 5px" }}>
                        {latestReceipt.deploy_mode}
                      </span>
                    )}
                  </div>
                  <span className="mono truncate" style={{ fontSize: 10.5, color: "var(--subtle)" }} data-testid="latest-receipt-id">
                    {latestReceipt ? `#${latestReceipt.id}` : t("mods.noSnapshot")}
                  </span>
                </div>
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  disabled={busy || !latestReceipt}
                  onClick={() => latestReceipt && onRollback(latestReceipt.id)}
                >
                  {t("mods.rollback")}
                </button>
              </div>
            </div>
          </aside>
        )}
      </div>

      {installOpen && (
        <div
          className="modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-label={t("mods.installTitle")}
          onClick={(e) => {
            if (e.target === e.currentTarget) setInstallOpen(false);
          }}
        >
          <form className="modal-card" onSubmit={handleInstallSubmit}>
            <div className="modal-header">
              <strong>{t("mods.installTitle")}</strong>
              <button
                type="button"
                className="btn-icon btn-icon-bare"
                onClick={() => setInstallOpen(false)}
                aria-label={t("common.close")}
              >
                <X size={16} />
              </button>
            </div>
            <div className="modal-body">
              <p style={{ margin: 0, fontSize: 12.5, color: "var(--muted)" }}>
                {t("mods.installDesc")}
              </p>
              <div className="form-field">
                <label className="form-label" htmlFor="install-pkg-path">{t("mods.packagePath")}</label>
                <div style={{ display: "flex", gap: 6 }}>
                  <input
                    id="install-pkg-path"
                    className="text-input mono"
                    style={{ flex: 1 }}
                    value={installPath}
                    onChange={(e) => setInstallPath(e.target.value)}
                    placeholder={t("mods.packagePlaceholder")}
                    autoFocus
                  />
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    onClick={async () => {
                      const file = await pickFileDialog(t("mods.browseZip"), [
                        { name: "Mod Archive (.zip)", extensions: ["zip"] },
                      ]);
                      if (file) setInstallPath(file);
                    }}
                  >
                    {t("mods.browseZip")}
                  </button>
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    onClick={async () => {
                      const folder = await pickFolderDialog(t("mods.folder"));
                      if (folder) setInstallPath(folder);
                    }}
                  >
                    {t("mods.folder")}
                  </button>
                </div>
              </div>
            </div>
            <div className="modal-footer">
              <button type="button" className="btn btn-secondary" onClick={() => setInstallOpen(false)}>
                {t("common.cancel")}
              </button>
              <button type="submit" className="btn btn-primary" disabled={busy || !installPath.trim()}>
                {t("common.install")}
              </button>
            </div>
          </form>
        </div>
      )}

      {confirmOriginal && (
        <div
          className="modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-label={t("mods.confirmOriginalTitle")}
          onClick={(e) => {
            if (e.target === e.currentTarget) setConfirmOriginal(false);
          }}
        >
          <div className="modal-card">
            <div className="modal-header">
              <strong style={{ color: "var(--amber)" }}>{t("mods.confirmOriginalTitle")}</strong>
              <button
                type="button"
                className="btn-icon btn-icon-bare"
                onClick={() => setConfirmOriginal(false)}
                aria-label={t("common.close")}
              >
                <X size={16} />
              </button>
            </div>
            <div className="modal-body">
              <p style={{ margin: 0, fontSize: 13 }}>{t("mods.confirmOriginalBody")}</p>
              <div className="mono" style={{ padding: "8px 10px", background: "var(--bg)", borderRadius: 6, fontSize: 11.5 }}>
                {targetDir}
              </div>
              <p style={{ margin: 0, fontSize: 12, color: "var(--muted)" }}>
                {t("mods.confirmOriginalBackup")}
              </p>
            </div>
            <div className="modal-footer">
              <button type="button" className="btn btn-secondary" onClick={() => setConfirmOriginal(false)}>
                {t("common.cancel")}
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={async () => {
                  setConfirmOriginal(false);
                  setBusy(true);
                  try {
                    await onDeploy(targetDir.trim(), true, reencryptCtr, reencryptToc, deployMode);
                  } finally {
                    setBusy(false);
                  }
                }}
              >
                {t("mods.backupAndDeploy")}
              </button>
            </div>
          </div>
        </div>
      )}

      {uninstallTarget && (
        <div
          className="modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-label={t("mods.uninstallConfirmTitle")}
          onClick={(e) => {
            if (e.target === e.currentTarget) setUninstallTarget(null);
          }}
        >
          <div className="modal-card">
            <div className="modal-header">
              <strong style={{ color: "var(--red)" }}>{t("mods.uninstallConfirmTitle")}</strong>
              <button
                type="button"
                className="btn-icon btn-icon-bare"
                onClick={() => setUninstallTarget(null)}
                aria-label={t("common.close")}
              >
                <X size={16} />
              </button>
            </div>
            <div className="modal-body">
              <p style={{ margin: 0, fontSize: 13 }}>
                <strong>{uninstallTarget.name}</strong> (v{uninstallTarget.version})
              </p>
              <p style={{ margin: 0, fontSize: 12, color: "var(--muted)" }}>
                {t("mods.uninstallConfirmBody")}
              </p>
            </div>
            <div className="modal-footer">
              <button type="button" className="btn btn-secondary" onClick={() => setUninstallTarget(null)}>
                {t("common.cancel")}
              </button>
              <button
                type="button"
                className="btn btn-danger-ghost"
                disabled={busy}
                onClick={async () => {
                  const id = uninstallTarget.id;
                  setUninstallTarget(null);
                  setBusy(true);
                  try {
                    await onUninstallMod(id);
                  } finally {
                    setBusy(false);
                  }
                }}
              >
                <Trash2 size={12} /> {t("mods.uninstall")}
              </button>
            </div>
          </div>
        </div>
      )}

      <ModEditorModal
        open={editorOpen}
        profileId={profile.id}
        editingModId={editingModId}
        onClose={() => setEditorOpen(false)}
        onSaved={async () => {
          await onRefreshMods?.();
          await onRefreshPreflight();
        }}
        onToast={notify}
      />
    </>
  );
};
