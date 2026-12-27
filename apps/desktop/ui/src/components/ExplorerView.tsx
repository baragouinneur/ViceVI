import React, { useMemo, useState } from "react";
import {
  AlertTriangle,
  Archive,
  Box,
  ChevronDown,
  ChevronRight,
  Code2,
  FileQuestion,
  FolderOpen,
  Image as ImageIcon,
  Layers,
  Lock,
  PackagePlus,
  RefreshCw,
  ShieldCheck,
  Undo2,
  Volume2,
  X,
} from "lucide-react";
import type {
  ArchiveRow,
  AssetKind,
  AssetPreview,
  ChangeSetState,
  EntryRow,
  ExportedAudioStream,
  GameProfile,
  SearchResultPage,
} from "../types/vicevi";
import {
  assetKindShort,
  coverageLabel,
  formatBytes,
  storageFormLabel,
} from "../utils/format";
import { InspectorPane } from "./InspectorPane";

export type CategoryFilter = "all" | "textures" | "models" | "audio" | "metadata" | "raw";

interface ExplorerViewProps {
  profile: GameProfile;
  archives: ArchiveRow[];
  selectedArchivePath: string | null;
  onSelectArchive: (virtualPath: string) => void;
  entries: EntryRow[];
  searchResult: SearchResultPage | null;
  onClearSearch: () => void;
  selectedEntry: EntryRow | null;
  onSelectEntry: (entry: EntryRow) => void;
  preview: AssetPreview | null;
  previewLoading: boolean;
  viewMode: "list" | "grid";
  rightPaneOpen: boolean;
  editState: ChangeSetState;
  onExtract: () => void;
  onRenameLabel: (newLabel: string) => Promise<void>;
  onStageTextEdit: (newText: string) => Promise<void>;
  onRevertChange: (archiveRelPath: string, changeId: string) => Promise<void>;
  onRevertAll: () => Promise<void>;
  onExportAsMod: (
    modName: string,
    version: string,
    description: string,
    outDir: string,
    installIntoManager: boolean
  ) => Promise<void>;
  onPageHex: (newOffset: number) => void;
  onExportAudioStream: (streamIndex: number) => Promise<ExportedAudioStream>;
  onOpenExpandedModel: () => void;
  onOpenModManager: () => void;
  onReindex: () => void;
}

function EntryIcon({ kind, className }: { kind: AssetKind; className?: string }) {
  switch (kind) {
    case "archive":
      return <Archive size={15} className={className} color="var(--accent)" />;
    case "texture_dict":
    case "texture_store":
      return <ImageIcon size={15} className={className} color="var(--purple)" />;
    case "drawable":
    case "drawable_dict":
    case "fragment":
      return <Box size={15} className={className} color="var(--accent)" />;
    case "audio_awc":
      return <Volume2 size={15} className={className} color="var(--green)" />;
    case "metadata_psin":
    case "metadata_rbf0":
    case "text_table":
    case "xml_text":
      return <Code2 size={15} className={className} color="var(--green)" />;
    default:
      return <FileQuestion size={15} className={className} color="var(--amber)" />;
  }
}

function matchesCategory(entry: EntryRow, cat: CategoryFilter): boolean {
  switch (cat) {
    case "all":
      return true;
    case "textures":
      return entry.asset_kind === "texture_dict" || entry.asset_kind === "texture_store";
    case "models":
      return entry.asset_kind === "drawable" || entry.asset_kind === "drawable_dict" || entry.asset_kind === "fragment";
    case "audio":
      return entry.asset_kind === "audio_awc";
    case "metadata":
      return (
        entry.asset_kind === "metadata_psin" ||
        entry.asset_kind === "metadata_rbf0" ||
        entry.asset_kind === "text_table" ||
        entry.asset_kind === "xml_text"
      );
    case "raw":
      return entry.spec_coverage === "unverified_raw";
  }
}

interface ArchiveTreeNode {
  key: string;
  label: string;
  archive?: ArchiveRow;
  children: ArchiveTreeNode[];
}

function buildArchiveTree(archives: ArchiveRow[]): ArchiveTreeNode[] {
  const root: ArchiveTreeNode[] = [];
  const map = new Map<string, ArchiveTreeNode>();
  for (const arch of archives) {
    const parts = arch.virtual_path.split("/");
    let curList = root;
    let prefix = "";
    parts.forEach((seg, idx) => {
      prefix = prefix ? `${prefix}/${seg}` : seg;
      let node = map.get(prefix);
      if (!node) {
        node = { key: prefix, label: seg, children: [] };
        map.set(prefix, node);
        curList.push(node);
      }
      if (idx === parts.length - 1) {
        node.archive = arch;
      }
      curList = node.children;
    });
  }
  return root;
}

export const ExplorerView: React.FC<ExplorerViewProps> = ({
  profile,
  archives,
  selectedArchivePath,
  onSelectArchive,
  entries,
  searchResult,
  onClearSearch,
  selectedEntry,
  onSelectEntry,
  preview,
  previewLoading,
  viewMode,
  rightPaneOpen,
  editState,
  onExtract,
  onRenameLabel,
  onStageTextEdit,
  onRevertChange,
  onRevertAll,
  onExportAsMod,
  onPageHex,
  onExportAudioStream,
  onOpenExpandedModel,
  onOpenModManager,
  onReindex,
}) => {
  const [category, setCategory] = useState<CategoryFilter>("all");
  const [collapsedDirs, setCollapsedDirs] = useState<Record<string, boolean>>({});
  const [drawerOpen, setDrawerOpen] = useState(true);
  const [exportOpen, setExportOpen] = useState(false);
  const [modName, setModName] = useState("My ViceVI Edit Pack");
  const [modVersion, setModVersion] = useState("1.0.0");
  const [modDesc, setModDesc] = useState("");
  const [modOutDir, setModOutDir] = useState(`${profile.game_dir}/mods/exported-mod`);
  const [autoInstall, setAutoInstall] = useState(true);
  const [exportBusy, setExportBusy] = useState(false);

  const editMode = editState.edit_mode_enabled;
  const stagedByArchive = useMemo(() => {
    const s = new Set<string>();
    for (const ch of editState.changes) s.add(ch.archive_rel_path);
    return s;
  }, [editState.changes]);

  const stagedKeys = useMemo(() => {
    const s = new Set<string>();
    for (const ch of editState.changes) s.add(`${ch.archive_rel_path}::${ch.entry_name64_hex}`);
    return s;
  }, [editState.changes]);

  const baseEntries = searchResult ? searchResult.items : entries;
  const visibleEntries = useMemo(
    () => baseEntries.filter((e) => matchesCategory(e, category)),
    [baseEntries, category]
  );

  const counts = useMemo(
    () => ({
      all: baseEntries.length,
      textures: baseEntries.filter((e) => matchesCategory(e, "textures")).length,
      models: baseEntries.filter((e) => matchesCategory(e, "models")).length,
      audio: baseEntries.filter((e) => matchesCategory(e, "audio")).length,
      metadata: baseEntries.filter((e) => matchesCategory(e, "metadata")).length,
      raw: baseEntries.filter((e) => matchesCategory(e, "raw")).length,
    }),
    [baseEntries]
  );

  const tree = useMemo(() => buildArchiveTree(archives), [archives]);
  const activeArchive = archives.find((a) => a.virtual_path === selectedArchivePath) ?? null;

  const renderTree = (nodes: ArchiveTreeNode[]): React.ReactNode =>
    nodes.map((node) => {
      const hasChildren = node.children.length > 0;
      const isCollapsed = !!collapsedDirs[node.key];
      const isSelected = node.archive?.virtual_path === selectedArchivePath && !searchResult;
      const isBad = node.archive && node.archive.status !== "ok";
      const hasStaged = node.archive && stagedByArchive.has(node.archive.virtual_path);

      return (
        <div key={node.key} style={{ display: "flex", flexDirection: "column", gap: 2 }}>
          <button
            type="button"
            className={`sidebar-item ${isSelected ? "active" : ""}`}
            onClick={() => {
              if (node.archive) {
                onSelectArchive(node.archive.virtual_path);
              } else if (hasChildren) {
                setCollapsedDirs((p) => ({ ...p, [node.key]: !p[node.key] }));
              }
            }}
            title={node.archive?.error_message ?? node.key}
          >
            <span className="sidebar-item-main">
              {hasChildren ? (
                <span
                  onClick={(e) => {
                    e.stopPropagation();
                    setCollapsedDirs((p) => ({ ...p, [node.key]: !p[node.key] }));
                  }}
                  style={{ display: "inline-flex", flexShrink: 0 }}
                >
                  {isCollapsed ? <ChevronRight size={13} /> : <ChevronDown size={13} />}
                </span>
              ) : (
                <span style={{ width: 13, flexShrink: 0 }} />
              )}
              {node.archive ? (
                <Archive
                  size={14}
                  color={isBad ? "var(--red)" : isSelected ? "var(--accent)" : "var(--muted)"}
                  style={{ flexShrink: 0 }}
                />
              ) : (
                <FolderOpen size={14} color="var(--accent)" style={{ flexShrink: 0 }} />
              )}
              <span className="truncate">{node.label}</span>
            </span>
            <span style={{ display: "inline-flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
              {node.archive?.toc_encrypted && <Lock size={11} color="var(--subtle)" />}
              {isBad && <AlertTriangle size={11} color="var(--red)" />}
              {node.archive && node.archive.entry_count > 0 && (
                <span className="mono tabular" style={{ fontSize: 10.5, color: "var(--subtle)" }}>
                  {node.archive.entry_count}
                </span>
              )}
              {node.archive && (
                <span
                  className={`status-dot ${
                    isSelected
                      ? "dot-accent"
                      : isBad
                        ? "dot-red"
                        : hasStaged
                          ? "dot-accent"
                          : node.archive.toc_encrypted
                            ? "dot-amber"
                            : "dot-green"
                  }`}
                  style={{ width: 6, height: 6 }}
                  title={hasStaged ? "Contains staged edits" : node.archive.status}
                />
              )}
            </span>
          </button>
          {hasChildren && !isCollapsed && <div className="tree-children">{renderTree(node.children)}</div>}
        </div>
      );
    });

  const handleExportSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setExportBusy(true);
    try {
      await onExportAsMod(modName.trim(), modVersion.trim() || "1.0.0", modDesc.trim(), modOutDir.trim(), autoInstall);
      setExportOpen(false);
    } finally {
      setExportBusy(false);
    }
  };

  const showDrawer = (editMode || editState.changes.length > 0) && drawerOpen;

  return (
    <>
      {editMode && (
        <div className="sandbox-banner" id="edit-mode-banner">
          <div className="sandbox-banner-left">
            <ShieldCheck size={14} color="var(--accent)" style={{ flexShrink: 0 }} />
            <span>
              <strong style={{ color: "var(--accent)" }}>Edit Mode Active</strong> — Originals untouched. Mirrored writes go to{" "}
              <span
                className="sandbox-banner-path"
                style={{
                  background: "var(--bg)",
                  border: "1px solid var(--border)",
                  padding: "1px 6px",
                  borderRadius: 4,
                }}
              >
                mods/workspace/
              </span>
            </span>
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: 8, flexShrink: 0 }}>
            <button
              type="button"
              className="pill pill-accent pill-mono"
              aria-expanded={showDrawer}
              onClick={() => setDrawerOpen((v) => !v)}
              style={{ cursor: "pointer", padding: "3px 9px" }}
            >
              {editState.changes.length} staged {editState.changes.length === 1 ? "change" : "changes"}
            </button>
            <button
              type="button"
              className="btn btn-secondary btn-sm"
              disabled={editState.changes.length === 0}
              onClick={() => setExportOpen(true)}
            >
              <PackagePlus size={12} />
              <span>Export mod.toml</span>
            </button>
          </div>
        </div>
      )}

      <div className={`workbench ${rightPaneOpen ? "" : "no-right"}`}>
        {/* Left Sidebar (Screens 02-06) */}
        <aside className="pane-sidebar" aria-label="Archives and categories">
          <div className="pane-sidebar-scroll">
            <section className="sidebar-section">
              <div className="sidebar-section-header">
                <span>Asset Filter</span>
              </div>
              <div className="asset-filter-grid" role="group" aria-label="Asset kind filter">
                {(
                  [
                    ["all", "All"],
                    ["textures", "Textures"],
                    ["models", "Models"],
                    ["audio", "Audio"],
                    ["metadata", "Metadata"],
                  ] as const
                ).map(([id, label]) => (
                  <button
                    key={id}
                    type="button"
                    className={`asset-filter-btn ${category === id ? "active" : ""}`}
                    onClick={() => setCategory(id)}
                    title={`${label} (${counts[id]})`}
                  >
                    {label}
                  </button>
                ))}
                <button
                  type="button"
                  className="asset-filter-btn"
                  onClick={onOpenModManager}
                  title="Open Mod Manager"
                >
                  Mods
                </button>
              </div>
            </section>

            <section className="sidebar-section">
              <div className="sidebar-section-header">
                <span>VFS Archives</span>
                <span className="mono tabular">{archives.length} RPF</span>
              </div>
              {tree.length > 0 ? (
                renderTree(tree)
              ) : (
                <div style={{ padding: "8px", fontSize: 12, color: "var(--subtle)" }}>
                  No indexed archives yet.
                </div>
              )}
            </section>
          </div>

          <div className="pane-sidebar-footer">
            <div className="sidebar-summary-card">
              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
                <span style={{ color: "var(--muted)" }}>Archives Mounted</span>
                <span className="mono tabular" style={{ color: "var(--text)", fontWeight: 600 }}>
                  {archives.length}
                </span>
              </div>
              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
                <span style={{ color: "var(--muted)" }}>
                  {editMode ? "Staged Changes" : "Indexed Entries"}
                </span>
                <span className="mono tabular" style={{ color: "var(--accent)", fontWeight: 600 }}>
                  {editMode
                    ? editState.changes.length
                    : archives.reduce((acc, a) => acc + (a.entry_count || 0), 0) || baseEntries.length}
                </span>
              </div>
            </div>
          </div>
        </aside>

        {/* Center Pane: File List / Grid + Staged Drawer */}
        <main className="pane-center">
          <div className="pane-center-header">
            <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
              <h1 style={{ margin: 0, fontSize: 15, fontWeight: 600, letterSpacing: "-0.01em" }} className="truncate">
                {searchResult ? "Global Search Results" : activeArchive ? activeArchive.virtual_path.split("/").pop() : "Select an Archive"}
              </h1>
              <span className="pill pill-neutral pill-mono">
                {visibleEntries.length} {visibleEntries.length === 1 ? "entry" : "entries"}
              </span>
              {activeArchive && !searchResult && (
                <span
                  className={`pill ${
                    activeArchive.status !== "ok"
                      ? "pill-red"
                      : editMode
                        ? "pill-accent"
                        : "pill-green"
                  }`}
                >
                  <span
                    className={`status-dot ${
                      activeArchive.status !== "ok"
                        ? "dot-red"
                        : editMode
                          ? "dot-accent"
                          : "dot-green"
                    }`}
                  />
                  <span>
                    {activeArchive.status !== "ok"
                      ? activeArchive.status
                      : editMode
                        ? "Overlay Mounted"
                        : "Mounted"}
                  </span>
                </span>
              )}
              {searchResult?.used_fuzzy_fallback && (
                <span className="pill pill-amber">Fuzzy match</span>
              )}
            </div>

            <div style={{ display: "flex", alignItems: "center", gap: 8, flexShrink: 0 }}>
              {searchResult && (
                <button type="button" className="btn btn-secondary btn-sm" onClick={onClearSearch}>
                  <X size={12} /> Clear
                </button>
              )}
              <button type="button" className="btn btn-secondary btn-sm" onClick={onReindex}>
                <RefreshCw size={12} /> Reindex
              </button>
            </div>
          </div>

          <div className="pane-center-scroll">
            {activeArchive?.status !== "ok" && activeArchive?.error_message && !searchResult && (
              <div className="alert-banner alert-red" style={{ margin: 16 }}>
                <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                  <AlertTriangle size={16} color="var(--red)" />
                  <span>
                    Archive isolated safely: <span className="mono">{activeArchive.error_message}</span>
                  </span>
                </div>
              </div>
            )}

            {visibleEntries.length === 0 ? (
              <div className="empty-state" style={{ marginTop: 40 }}>
                <Archive size={26} color="var(--subtle)" />
                <span style={{ fontSize: 13, fontWeight: 500, color: "var(--text)" }}>No entries match</span>
                <span style={{ fontSize: 12 }}>Select another archive or clear your category/search filters.</span>
              </div>
            ) : viewMode === "list" ? (
              <table className="entry-table">
                <thead>
                  <tr>
                    <th>Name</th>
                    <th>Kind</th>
                    <th>Coverage</th>
                    <th>Storage</th>
                    <th className="right">Stored / Decoded</th>
                    <th>Name Source</th>
                  </tr>
                </thead>
                <tbody>
                  {visibleEntries.map((entry) => {
                    const isSelected = selectedEntry?.id === entry.id;
                    const isStaged = stagedKeys.has(`${entry.archive_path}::${entry.name64_hex}`);
                    const covClass =
                      entry.spec_coverage === "verified"
                        ? "pill-green"
                        : entry.spec_coverage === "partial"
                          ? "pill-amber"
                          : "pill-red";

                    return (
                      <tr
                        key={`${entry.archive_path}-${entry.id}`}
                        className={isSelected ? "selected" : ""}
                        aria-selected={isSelected}
                        onClick={() => onSelectEntry(entry)}
                      >
                        <td>
                          <div className="entry-name-cell">
                            <EntryIcon kind={entry.asset_kind} className="row-icon" />
                            <span className="truncate" style={{ fontWeight: isSelected ? 600 : 400 }}>
                              {entry.display_name}
                            </span>
                            {isStaged && (
                              <span className="pill pill-accent pill-mono pill-row-override" style={{ padding: "0 5px", fontSize: 10 }}>
                                M
                              </span>
                            )}
                            {entry.is_encrypted && <Lock size={11} className="row-muted" />}
                          </div>
                        </td>
                        <td className="mono row-muted" style={{ fontSize: 11.5 }}>
                          {assetKindShort(entry.asset_kind, entry.extension)}
                        </td>
                        <td>
                          <span className={`pill ${covClass} pill-row-override`} style={{ padding: "1px 6px", fontSize: 10.5 }}>
                            {coverageLabel(entry.spec_coverage)}
                          </span>
                        </td>
                        <td className="row-muted" style={{ fontSize: 11.5 }}>
                          {storageFormLabel(entry.storage_form)}
                        </td>
                        <td className="mono tabular right" style={{ fontSize: 11 }}>
                          {formatBytes(entry.stored_size)} / {formatBytes(entry.decoded_size)}
                        </td>
                        <td className="mono row-muted" style={{ fontSize: 11 }}>
                          {entry.name_source}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            ) : (
              <div className="entry-grid">
                {visibleEntries.map((entry) => {
                  const isSelected = selectedEntry?.id === entry.id;
                  return (
                    <button
                      key={`${entry.archive_path}-${entry.id}`}
                      type="button"
                      className={`entry-card ${isSelected ? "selected" : ""}`}
                      onClick={() => onSelectEntry(entry)}
                    >
                      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", width: "100%" }}>
                        <EntryIcon kind={entry.asset_kind} />
                        <span className="mono" style={{ fontSize: 10.5 }}>
                          {assetKindShort(entry.asset_kind, entry.extension)}
                        </span>
                      </div>
                      <span className="truncate" style={{ fontSize: 12.5, fontWeight: 500, width: "100%" }}>
                        {entry.display_name}
                      </span>
                      <div style={{ display: "flex", justifyContent: "space-between", width: "100%", fontSize: 11 }} className="mono tabular row-muted">
                        <span>{coverageLabel(entry.spec_coverage)}</span>
                        <span>{formatBytes(entry.decoded_size)}</span>
                      </div>
                    </button>
                  );
                })}
              </div>
            )}
          </div>

          {showDrawer && (
            <section className="staged-drawer" id="staged-drawer" aria-label="Staged Changes">
              <div className="staged-drawer-header">
                <div style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0 }}>
                  <Layers size={14} color="var(--accent)" />
                  <strong style={{ fontSize: 12.5 }}>Staged Changeset Drawer</strong>
                  <span className="pill pill-neutral pill-mono" style={{ color: "var(--accent)" }}>
                    {editState.changes.length} {editState.changes.length === 1 ? "file" : "files"}
                  </span>
                </div>

                <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                  <button
                    type="button"
                    className="btn btn-danger-ghost btn-sm"
                    disabled={editState.changes.length === 0}
                    onClick={onRevertAll}
                  >
                    <Undo2 size={12} /> Revert All
                  </button>
                  <button
                    type="button"
                    className="btn btn-primary btn-sm"
                    disabled={editState.changes.length === 0}
                    onClick={() => setExportOpen(true)}
                  >
                    <PackagePlus size={12} /> Export Mod Package
                  </button>
                </div>
              </div>

              {editState.changes.length === 0 ? (
                <div style={{ padding: "14px 16px", fontSize: 12, color: "var(--muted)" }}>
                  No staged edits yet. Open an editable XML/JSON/GXT entry and click <strong>Edit in Sandbox</strong>.
                </div>
              ) : (
                <ul className="staged-list">
                  {editState.changes.map((ch) => (
                    <li key={`${ch.archive_rel_path}-${ch.id}`} className="staged-item">
                      <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
                        <span className="pill pill-accent pill-mono" style={{ padding: "1px 6px", fontSize: 10 }}>
                          Modified
                        </span>
                        <div style={{ minWidth: 0, display: "flex", alignItems: "baseline", gap: 8 }}>
                          <span style={{ fontWeight: 500, fontSize: 12 }}>{ch.entry_path}</span>
                          <span className="mono truncate" style={{ fontSize: 11, color: "var(--subtle)" }}>
                            {ch.archive_rel_path} · {formatBytes(ch.new_size)}
                          </span>
                        </div>
                      </div>
                      <button
                        type="button"
                        className="btn btn-danger-ghost btn-sm"
                        onClick={() => onRevertChange(ch.archive_rel_path, ch.id)}
                      >
                        <Undo2 size={12} /> Revert
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </section>
          )}
        </main>

        {/* Right Inspector Pane */}
        {rightPaneOpen && (
          <InspectorPane
            entry={selectedEntry}
            preview={preview}
            loading={previewLoading}
            editMode={editMode}
            onExtract={onExtract}
            onRenameLabel={onRenameLabel}
            onStageTextEdit={onStageTextEdit}
            onPageHex={onPageHex}
            onExportAudioStream={onExportAudioStream}
            onOpenExpandedModel={onOpenExpandedModel}
            onOpenModManager={onOpenModManager}
          />
        )}
      </div>

      {exportOpen && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Export staged changes as mod">
          <form className="modal-card" onSubmit={handleExportSubmit}>
            <div className="modal-header">
              <strong>Export Staged Changes as mod.toml Package</strong>
              <button type="button" className="btn-icon" onClick={() => setExportOpen(false)}>
                <X size={16} />
              </button>
            </div>
            <div className="modal-body">
              <div className="form-field">
                <label className="form-label" htmlFor="exp-mod-name">Mod Name</label>
                <input id="exp-mod-name" className="text-input" value={modName} onChange={(e) => setModName(e.target.value)} required />
              </div>
              <div className="form-field">
                <label className="form-label" htmlFor="exp-mod-ver">Version</label>
                <input id="exp-mod-ver" className="text-input mono" value={modVersion} onChange={(e) => setModVersion(e.target.value)} />
              </div>
              <div className="form-field">
                <label className="form-label" htmlFor="exp-mod-desc">Description</label>
                <input id="exp-mod-desc" className="text-input" value={modDesc} onChange={(e) => setModDesc(e.target.value)} placeholder="Optional summary" />
              </div>
              <div className="form-field">
                <label className="form-label" htmlFor="exp-mod-dir">Output Folder</label>
                <input id="exp-mod-dir" className="text-input mono" value={modOutDir} onChange={(e) => setModOutDir(e.target.value)} required />
              </div>
              <label style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12.5 }}>
                <input type="checkbox" checked={autoInstall} onChange={(e) => setAutoInstall(e.target.checked)} />
                Install directly into Mod Manager after export
              </label>
            </div>
            <div className="modal-footer">
              <button type="button" className="btn btn-secondary" onClick={() => setExportOpen(false)}>Cancel</button>
              <button type="submit" className="btn btn-primary" disabled={exportBusy || !modName.trim()}>
                <PackagePlus size={13} /> Export Package
              </button>
            </div>
          </form>
        </div>
      )}
    </>
  );
};
