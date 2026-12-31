import React, { useEffect, useMemo, useState } from "react";
import {
  Box,
  Car,
  FolderOpen,
  FileArchive,
  Layers,
  PackagePlus,
  RefreshCw,
  Search,
  Sparkles,
  Wrench,
  X,
} from "lucide-react";
import { pickFileDialog, pickFolderDialog } from "../api/dialogs";
import { viceviApi } from "../api/vicevi";
import { useI18n } from "../i18n";
import type {
  EntryRow,
  ExternalNativeItem,
  ExternalSourceInspection,
  InstalledMod,
  NativeReplaceMapping,
  NativeReplaceResult,
  SuggestedVehicleTarget,
} from "../types/vicevi";
import { formatBytes } from "../utils/format";

interface NativeModImportModalProps {
  profileId: string;
  onClose: () => void;
  onPreviewExternal3d: (sourcePath: string, itemId: string, displayName: string) => void;
  onStagedSuccess: (result: NativeReplaceResult) => void;
  onModInstalled: (mod: InstalledMod) => void;
  onToast?: (kind: "success" | "warn" | "error", text: string) => void;
}

type ImportModeTab = "replace" | "addon";

function stemOf(name: string): { stem: string; isHi: boolean } {
  const file = name.replace(/\\/g, "/").split("/").pop() ?? name;
  const dot = file.lastIndexOf(".");
  const raw = dot > 0 ? file.slice(0, dot) : file;
  const lower = raw.toLowerCase();
  const isHi = lower.endsWith("_hi") || lower.endsWith("+hi");
  const clean = lower
    .replace(/_hi$/, "")
    .replace(/\+hi$/, "")
    .replace(/_mid$/, "");
  return { stem: clean, isHi };
}

export const NativeModImportModal: React.FC<NativeModImportModalProps> = ({
  profileId,
  onClose,
  onPreviewExternal3d,
  onStagedSuccess,
  onModInstalled,
  onToast,
}) => {
  const { t, locale } = useI18n();
  const [sourcePath, setSourcePath] = useState("");
  const [scanning, setScanning] = useState(false);
  const [applying, setApplying] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [inspection, setInspection] = useState<ExternalSourceInspection | null>(null);
  const [modeTab, setModeTab] = useState<ImportModeTab>("replace");

  // Replace Mode state
  const [targetSearch, setTargetSearch] = useState("");
  const [searchResults, setSearchResults] = useState<EntryRow[]>([]);
  const [selectedTarget, setSelectedTarget] = useState<SuggestedVehicleTarget | null>(null);
  const [mappings, setMappings] = useState<NativeReplaceMapping[]>([]);
  const [enabledItemIds, setEnabledItemIds] = useState<Set<string>>(new Set());
  const [showExportMod, setShowExportMod] = useState(false);
  const [replaceModName, setReplaceModName] = useState("");
  const [replaceModVersion, setReplaceModVersion] = useState("1.0.0");
  const [replaceModDesc, setReplaceModDesc] = useState("");

  // Add-on Mode state
  const [addonName, setAddonName] = useState("");
  const [addonVersion, setAddonVersion] = useState("1.0.0");
  const [addonDesc, setAddonDesc] = useState("");
  const [addonMount, setAddonMount] = useState("vehicles");
  const [addonSelectedIds, setAddonSelectedIds] = useState<Set<string>>(new Set());

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const itemById = useMemo(() => {
    const map = new Map<string, ExternalNativeItem>();
    for (const it of inspection?.items ?? []) {
      map.set(it.id, it);
    }
    return map;
  }, [inspection]);

  const rebuildMappingsForTarget = async (
    insp: ExternalSourceInspection,
    target: SuggestedVehicleTarget
  ) => {
    let entries: EntryRow[] = [];
    try {
      entries = await viceviApi.listArchiveEntries(profileId, target.archive_path, 500, 0);
    } catch {
      entries = [];
    }
    const next: NativeReplaceMapping[] = [];
    for (const item of insp.items) {
      let match: EntryRow | undefined;
      if (item.ext === "zft" || item.type_id === 3) {
        match =
          entries.find((e) => {
            const s = stemOf(e.display_name);
            return e.type_id === 3 && s.stem === target.stem && s.isHi === item.is_hi_variant;
          }) ??
          (item.is_hi_variant ? undefined : entries.find((e) => e.name64_hex === target.entry_name64_hex && e.type_id === target.type_id));
      } else if (item.ext === "ztd" || item.type_id === 5) {
        const itStem = stemOf(item.display_name);
        match =
          entries.find((e) => {
            const s = stemOf(e.display_name);
            return e.type_id === 5 && s.stem === itStem.stem && s.isHi === itStem.isHi;
          }) ??
          entries.find((e) => {
            const s = stemOf(e.display_name);
            return e.type_id === 5 && s.stem === target.stem;
          });
      } else if (item.display_name.toLowerCase().endsWith(".meta")) {
        const fn = item.display_name.toLowerCase();
        match = entries.find((e) => e.display_name.toLowerCase().endsWith(fn));
      } else if (item.ext === "zdr" || item.type_id === 2) {
        const itStem = stemOf(item.display_name);
        match = entries.find((e) => {
          const s = stemOf(e.display_name);
          return e.type_id === 2 && s.stem === itStem.stem;
        });
      }
      if (match) {
        next.push({
          item_id: item.id,
          target_archive_path: match.archive_path,
          target_entry_path: match.display_name,
          target_name64_hex: match.name64_hex,
          target_type_id: match.type_id,
        });
      }
    }
    if (next.length === 0 && insp.items.length > 0) {
      const first3d = insp.items.find((i) => i.previewable_3d) ?? insp.items[0];
      next.push({
        item_id: first3d.id,
        target_archive_path: target.archive_path,
        target_entry_path: target.entry_path,
        target_name64_hex: target.entry_name64_hex,
        target_type_id: target.type_id,
      });
    }
    setMappings(next);
    setEnabledItemIds(new Set(next.map((m) => m.item_id)));
  };

  const runScan = async (overridePath?: string) => {
    const p = (overridePath ?? sourcePath).trim();
    if (!p) return;
    setScanning(true);
    setError(null);
    try {
      const res = await viceviApi.inspectExternalNativeSource(profileId, p);
      setInspection(res);
      setSourcePath(res.source_path);
      setAddonSelectedIds(new Set(res.items.map((i) => i.id)));
      const defaultName = res.source_label.replace(/\.[^.]+$/, "").replace(/[_-]+/g, " ").trim();
      setAddonName(defaultName || "Custom Native Add-on");
      setReplaceModName(defaultName ? `${defaultName} Replace` : "Native Replace Pack");
      setAddonMount(res.is_vehicle_pack ? "vehicles" : "props");
      if (res.suggested_targets.length > 0) {
        setSelectedTarget(res.suggested_targets[0]);
      } else {
        setSelectedTarget(null);
      }
      setMappings(res.suggested_mappings);
      setEnabledItemIds(new Set(res.suggested_mappings.map((m) => m.item_id)));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setInspection(null);
    } finally {
      setScanning(false);
    }
  };

  const handlePickFile = async () => {
    const chosen = await pickFileDialog(t("nativeImport.pickFile"), [
      {
        name: "RAGE Native Assets",
        extensions: ["zft", "zdr", "zdd", "ztd", "rpf", "zip", "meta", "xml", "json", "awc"],
      },
    ]);
    if (chosen) {
      setSourcePath(chosen);
      await runScan(chosen);
    }
  };

  const handlePickFolder = async () => {
    const chosen = await pickFolderDialog(t("nativeImport.pickFolder"), sourcePath || undefined);
    if (chosen) {
      setSourcePath(chosen);
      await runScan(chosen);
    }
  };

  const handleTargetSearch = async (e: React.FormEvent) => {
    e.preventDefault();
    const q = targetSearch.trim();
    if (!q) return;
    try {
      const res = await viceviApi.searchEntries(profileId, {
        text: q,
        limit: 12,
        offset: 0,
      });
      setSearchResults(res.items);
    } catch (err) {
      onToast?.("error", String(err));
    }
  };

  const selectVanillaTarget = async (target: SuggestedVehicleTarget) => {
    setSelectedTarget(target);
    if (inspection) {
      await rebuildMappingsForTarget(inspection, target);
    }
  };

  const toggleMapping = (itemId: string) => {
    setEnabledItemIds((prev) => {
      const next = new Set(prev);
      if (next.has(itemId)) next.delete(itemId);
      else next.add(itemId);
      return next;
    });
  };

  const toggleAddonItem = (itemId: string) => {
    setAddonSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(itemId)) next.delete(itemId);
      else next.add(itemId);
      return next;
    });
  };

  const activeMappings = useMemo(
    () => mappings.filter((m) => enabledItemIds.has(m.item_id)),
    [mappings, enabledItemIds]
  );

  const handleApplyReplace = async (action: "stage" | "export_mod") => {
    if (!inspection || activeMappings.length === 0) return;
    setApplying(true);
    setError(null);
    try {
      const res = await viceviApi.applyNativeReplacePack(
        profileId,
        inspection.source_path,
        activeMappings,
        action,
        action === "export_mod"
          ? {
              modName: replaceModName.trim() || "Native Replace Pack",
              modVersion: replaceModVersion.trim() || "1.0.0",
              modDescription: replaceModDesc.trim(),
              installIntoManager: true,
            }
          : undefined
      );
      if (action === "stage") {
        onToast?.("success", `${t("nativeImport.stageSuccess")} (${res.applied_count})`);
        onStagedSuccess(res);
      } else if (res.installed_mod) {
        onToast?.("success", `${t("nativeImport.exportSuccess")} ${res.installed_mod.name}`);
        onModInstalled(res.installed_mod);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setApplying(false);
    }
  };

  const handleCreateAddon = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!inspection || addonSelectedIds.size === 0 || !addonName.trim()) return;
    setApplying(true);
    setError(null);
    try {
      const mod = await viceviApi.createNativeAddonMod(
        profileId,
        inspection.source_path,
        addonName.trim(),
        addonVersion.trim() || "1.0.0",
        addonDesc.trim(),
        addonMount.trim() || "vehicles",
        Array.from(addonSelectedIds)
      );
      onToast?.("success", `${t("nativeImport.addonSuccess")} ${mod.name}`);
      onModInstalled(mod);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setApplying(false);
    }
  };

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={t("nativeImport.title")}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-card modal-wide" style={{ maxWidth: 960 }}>
        <div className="modal-header">
          <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
            <span
              style={{
                width: 28,
                height: 28,
                borderRadius: 7,
                background: "var(--accent-soft)",
                border: "1px solid var(--accent-border)",
                color: "var(--accent)",
                display: "inline-flex",
                alignItems: "center",
                justifyContent: "center",
                flexShrink: 0,
              }}
            >
              <PackagePlus size={15} />
            </span>
            <div>
              <strong style={{ fontSize: 14.5, display: "block" }}>{t("nativeImport.title")}</strong>
              <span style={{ fontSize: 11, color: "var(--muted)" }}>{t("nativeImport.subtitle")}</span>
            </div>
          </div>
          <button
            type="button"
            className="btn-icon btn-icon-sm"
            onClick={onClose}
            aria-label={t("common.close")}
          >
            <X size={14} />
          </button>
        </div>

        <div className="modal-body" style={{ gap: 14 }}>
          {/* Step 1: Source Picker */}
          <div className="native-import-source-row">
            <input
              type="text"
              className="text-input mono"
              style={{ flex: 1, fontSize: 12 }}
              placeholder={t("nativeImport.sourcePlaceholder")}
              value={sourcePath}
              onChange={(e) => setSourcePath(e.target.value)}
            />
            <button type="button" className="btn btn-secondary btn-sm" onClick={handlePickFile}>
              <FileArchive size={13} />
              <span>{t("nativeImport.pickFile")}</span>
            </button>
            <button type="button" className="btn btn-secondary btn-sm" onClick={handlePickFolder}>
              <FolderOpen size={13} />
              <span>{t("nativeImport.pickFolder")}</span>
            </button>
            <button
              type="button"
              className="btn btn-primary btn-sm"
              disabled={scanning || !sourcePath.trim()}
              onClick={() => void runScan()}
            >
              <RefreshCw size={13} />
              <span>{scanning ? t("nativeImport.scanning") : t("nativeImport.scan")}</span>
            </button>
          </div>

          {error && <div className="alert-banner alert-red">{error}</div>}

          {!inspection ? (
            <div className="empty-state" style={{ padding: "36px 16px" }}>
              <Car size={28} color="var(--subtle)" />
              <span style={{ fontSize: 12.5, color: "var(--muted)", marginTop: 6 }}>
                {t("nativeImport.emptyHint")}
              </span>
            </div>
          ) : (
            <>
              {/* Discovered items header */}
              <div className="native-import-summary-bar">
                <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                  <span className="pill pill-accent pill-mono">
                    {inspection.source_kind.toUpperCase()}
                  </span>
                  <strong className="mono" style={{ fontSize: 12 }}>
                    {inspection.source_label}
                  </strong>
                  <span className="pill pill-neutral pill-mono">
                    {inspection.items.length} {t("nativeImport.itemsCount")}
                  </span>
                  {inspection.is_vehicle_pack && (
                    <span className="pill pill-green pill-mono">
                      <Car size={11} />
                      <span>{t("nativeImport.vehiclePackBadge")}</span>
                    </span>
                  )}
                </div>
                {inspection.detected_stem && (
                  <span className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
                    {t("nativeImport.detectedStem")}: {inspection.detected_stem}
                  </span>
                )}
              </div>

              {inspection.warnings.length > 0 && (
                <div className="alert-banner alert-amber" style={{ fontSize: 11.5 }}>
                  {inspection.warnings.join(" · ")}
                </div>
              )}

              {/* Asset list with pre-import 3D Studio preview */}
              <div className="native-import-item-list">
                {inspection.items.map((item) => (
                  <div className="native-import-item-row" key={item.id}>
                    <div style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0 }}>
                      <span
                        className={`pill pill-mono ${
                          item.type_id === 3
                            ? "pill-accent"
                            : item.type_id === 5
                              ? "pill-green"
                              : "pill-neutral"
                        }`}
                      >
                        {(item.ext || "bin").toUpperCase()}
                      </span>
                      <span className="mono truncate" style={{ fontSize: 12 }}>
                        {item.display_name}
                      </span>
                      {item.has_rsc8 && (
                        <span className="pill pill-amber pill-mono" style={{ fontSize: 10 }}>
                          RSC8
                        </span>
                      )}
                      {item.is_hi_variant && (
                        <span className="pill pill-neutral pill-mono" style={{ fontSize: 10 }}>
                          HI
                        </span>
                      )}
                    </div>
                    <div style={{ display: "flex", alignItems: "center", gap: 8, flexShrink: 0 }}>
                      <span className="mono" style={{ fontSize: 11, color: "var(--subtle)" }}>
                        {formatBytes(item.size, locale)}
                        {item.virtual_size ? ` · v=${item.virtual_size}` : ""}
                      </span>
                      {item.previewable_3d && (
                        <button
                          type="button"
                          className="btn btn-secondary btn-sm"
                          onClick={() =>
                            onPreviewExternal3d(
                              inspection.source_path,
                              item.id,
                              item.display_name
                            )
                          }
                        >
                          <Box size={12} />
                          <span>{t("nativeImport.preview3d")}</span>
                        </button>
                      )}
                    </div>
                  </div>
                ))}
              </div>

              {/* Mode Tabs: Replace vs Add-on */}
              <div className="segmented" role="tablist" aria-label={t("nativeImport.title")}>
                <button
                  type="button"
                  role="tab"
                  aria-selected={modeTab === "replace"}
                  className={`segmented-btn ${modeTab === "replace" ? "active" : ""}`}
                  onClick={() => setModeTab("replace")}
                >
                  <Wrench size={13} />
                  <span>{t("nativeImport.tabReplace")}</span>
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={modeTab === "addon"}
                  className={`segmented-btn ${modeTab === "addon" ? "active" : ""}`}
                  onClick={() => setModeTab("addon")}
                >
                  <Layers size={13} />
                  <span>{t("nativeImport.tabAddon")}</span>
                </button>
              </div>

              {modeTab === "replace" ? (
                <div className="native-import-panel">
                  <div className="form-field" style={{ gap: 6 }}>
                    <span className="form-label">{t("nativeImport.vanillaTarget")}</span>
                    {inspection.suggested_targets.length > 0 && (
                      <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                        {inspection.suggested_targets.slice(0, 8).map((tgt) => {
                          const active =
                            selectedTarget?.archive_path === tgt.archive_path &&
                            selectedTarget?.entry_name64_hex === tgt.entry_name64_hex;
                          return (
                            <button
                              key={`${tgt.archive_path}:${tgt.entry_name64_hex}`}
                              type="button"
                              className={`btn btn-sm ${active ? "btn-primary" : "btn-secondary"}`}
                              onClick={() => void selectVanillaTarget(tgt)}
                            >
                              <span className="mono">{tgt.stem}</span>
                            </button>
                          );
                        })}
                      </div>
                    )}
                    <form onSubmit={handleTargetSearch} style={{ display: "flex", gap: 6 }}>
                      <input
                        type="text"
                        className="text-input"
                        style={{ flex: 1, fontSize: 12 }}
                        placeholder={t("nativeImport.searchTargetPlaceholder")}
                        value={targetSearch}
                        onChange={(e) => setTargetSearch(e.target.value)}
                      />
                      <button type="submit" className="btn btn-secondary btn-sm">
                        <Search size={12} />
                        <span>{t("nativeImport.searchBtn")}</span>
                      </button>
                    </form>
                    {searchResults.length > 0 && (
                      <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                        {searchResults.slice(0, 8).map((row) => {
                          const { stem } = stemOf(row.display_name);
                          return (
                            <button
                              key={`${row.archive_path}:${row.name64_hex}`}
                              type="button"
                              className="btn btn-secondary btn-sm"
                              onClick={() =>
                                void selectVanillaTarget({
                                  archive_path: row.archive_path,
                                  entry_path: row.display_name,
                                  entry_name64_hex: row.name64_hex,
                                  type_id: row.type_id,
                                  display_name: row.display_name,
                                  stem,
                                  score: 100,
                                })
                              }
                            >
                              <span className="mono">{row.display_name}</span>
                            </button>
                          );
                        })}
                      </div>
                    )}
                  </div>

                  {/* Mapping table */}
                  <div className="native-import-mappings">
                    <span className="form-label">{t("nativeImport.slotMappings")}</span>
                    {mappings.length === 0 ? (
                      <div className="alert-banner alert-amber" style={{ fontSize: 11.5 }}>
                        {t("nativeImport.noMappingsHint")}
                      </div>
                    ) : (
                      mappings.map((m) => {
                        const item = itemById.get(m.item_id);
                        return (
                          <label className="native-import-map-row" key={`${m.item_id}:${m.target_name64_hex}`}>
                            <input
                              type="checkbox"
                              checked={enabledItemIds.has(m.item_id)}
                              onChange={() => toggleMapping(m.item_id)}
                            />
                            <span className="mono" style={{ fontSize: 11.5 }}>
                              {item?.display_name ?? m.item_id}
                            </span>
                            <span style={{ color: "var(--subtle)", fontSize: 11 }}>→</span>
                            <span className="mono truncate" style={{ fontSize: 11.5, color: "var(--accent)" }}>
                              {m.target_archive_path} / {m.target_entry_path}
                            </span>
                          </label>
                        );
                      })
                    )}
                  </div>

                  {/* Optional export-as-mod fields */}
                  {showExportMod && (
                    <div className="native-import-export-box">
                      <div style={{ display: "grid", gridTemplateColumns: "2fr 1fr", gap: 8 }}>
                        <label className="form-field">
                          <span className="form-label">{t("nativeImport.modName")}</span>
                          <input
                            className="text-input"
                            value={replaceModName}
                            onChange={(e) => setReplaceModName(e.target.value)}
                          />
                        </label>
                        <label className="form-field">
                          <span className="form-label">{t("nativeImport.modVersion")}</span>
                          <input
                            className="text-input mono"
                            value={replaceModVersion}
                            onChange={(e) => setReplaceModVersion(e.target.value)}
                          />
                        </label>
                      </div>
                      <label className="form-field">
                        <span className="form-label">{t("nativeImport.modDescription")}</span>
                        <input
                          className="text-input"
                          value={replaceModDesc}
                          onChange={(e) => setReplaceModDesc(e.target.value)}
                        />
                      </label>
                      <button
                        type="button"
                        className="btn btn-primary btn-sm"
                        disabled={applying || activeMappings.length === 0}
                        onClick={() => void handleApplyReplace("export_mod")}
                      >
                        <Sparkles size={13} />
                        <span>{t("nativeImport.exportInstallMod")}</span>
                      </button>
                    </div>
                  )}

                  <div style={{ display: "flex", gap: 8, justifyContent: "flex-end", flexWrap: "wrap" }}>
                    <button
                      type="button"
                      className="btn btn-secondary"
                      onClick={() => setShowExportMod((v) => !v)}
                    >
                      {t("nativeImport.toggleExportMod")}
                    </button>
                    <button
                      type="button"
                      className="btn btn-primary"
                      disabled={applying || activeMappings.length === 0}
                      onClick={() => void handleApplyReplace("stage")}
                    >
                      <Wrench size={13} />
                      <span>{t("nativeImport.stageInSandbox")}</span>
                    </button>
                  </div>
                </div>
              ) : (
                <form className="native-import-panel" onSubmit={handleCreateAddon}>
                  <div className="alert-banner alert-amber" style={{ fontSize: 11.5 }}>
                    {t("nativeImport.addonInfo")}
                  </div>
                  <div style={{ display: "grid", gridTemplateColumns: "2fr 1fr 1fr", gap: 8 }}>
                    <label className="form-field">
                      <span className="form-label">{t("nativeImport.modName")}</span>
                      <input
                        className="text-input"
                        required
                        value={addonName}
                        onChange={(e) => setAddonName(e.target.value)}
                      />
                    </label>
                    <label className="form-field">
                      <span className="form-label">{t("nativeImport.modVersion")}</span>
                      <input
                        className="text-input mono"
                        value={addonVersion}
                        onChange={(e) => setAddonVersion(e.target.value)}
                      />
                    </label>
                    <label className="form-field">
                      <span className="form-label">{t("nativeImport.mountFolder")}</span>
                      <input
                        className="text-input mono"
                        value={addonMount}
                        onChange={(e) => setAddonMount(e.target.value)}
                      />
                    </label>
                  </div>
                  <label className="form-field">
                    <span className="form-label">{t("nativeImport.modDescription")}</span>
                    <input
                      className="text-input"
                      value={addonDesc}
                      onChange={(e) => setAddonDesc(e.target.value)}
                    />
                  </label>

                  <div className="native-import-mappings">
                    <span className="form-label">{t("nativeImport.addonFiles")}</span>
                    {inspection.items.map((item) => (
                      <label className="native-import-map-row" key={`addon:${item.id}`}>
                        <input
                          type="checkbox"
                          checked={addonSelectedIds.has(item.id)}
                          onChange={() => toggleAddonItem(item.id)}
                        />
                        <span className="mono" style={{ fontSize: 11.5 }}>
                          {item.display_name}
                        </span>
                        <span className="mono" style={{ fontSize: 10.5, color: "var(--subtle)" }}>
                          → {item.type_id >= 2 && item.type_id <= 5 ? "mods/stream/" : `mods/${addonMount || "vehicles"}/`}
                        </span>
                      </label>
                    ))}
                  </div>

                  <div style={{ display: "flex", justifyContent: "flex-end" }}>
                    <button
                      type="submit"
                      className="btn btn-primary"
                      disabled={applying || addonSelectedIds.size === 0 || !addonName.trim()}
                    >
                      <PackagePlus size={13} />
                      <span>{t("nativeImport.createAddonMod")}</span>
                    </button>
                  </div>
                </form>
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );
};
