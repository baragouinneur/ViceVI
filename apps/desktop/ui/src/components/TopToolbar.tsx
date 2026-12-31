import React, { useEffect, useRef } from "react";
import {
  ArrowRight,
  ArrowUp,
  ChevronLeft,
  ChevronRight,
  Download,
  FolderArchive,
  FolderOpen,
  FolderPlus,
  Grid,
  Hash,
  Layers,
  List,
  PackagePlus,
  PanelRight,
  Pencil,
  Search,
  Settings,
} from "lucide-react";
import { useI18n } from "../i18n";
import viceviLogo from "../assets/vicevi-logo.png";
import type { AppView, BreadcrumbSegment, GameProfile } from "../types/vicevi";

interface TopToolbarProps {
  view: AppView;
  onChangeView: (view: AppView) => void;
  activeProfile: GameProfile | null;
  activeModsCount?: number;
  breadcrumbs: BreadcrumbSegment[];
  onNavigateBreadcrumb?: (index: number) => void;
  canBack?: boolean;
  canForward?: boolean;
  canUp?: boolean;
  onBack?: () => void;
  onForward?: () => void;
  onUp?: () => void;
  viewMode: "list" | "grid";
  onChangeViewMode: (mode: "list" | "grid") => void;
  searchText: string;
  onSearchChange: (text: string) => void;
  onSearchSubmit: () => void;
  onExtract: () => void;
  extractDisabled?: boolean;
  selectedCount?: number;
  onOpenInstallMod?: () => void;
  onOpenNativeImport?: () => void;
  editMode: boolean;
  onToggleEditMode: () => void;
  rightPaneOpen: boolean;
  onToggleRightPane: () => void;
  onOpenSettings: () => void;
  onSkipToExplorer?: () => void;
  hasPendingUpdate?: boolean;
}

export const TopToolbar: React.FC<TopToolbarProps> = ({
  view,
  onChangeView,
  activeProfile,
  activeModsCount = 0,
  breadcrumbs,
  onNavigateBreadcrumb,
  canBack = false,
  canForward = false,
  canUp = false,
  onBack,
  onForward,
  onUp,
  viewMode,
  onChangeViewMode,
  searchText,
  onSearchChange,
  onSearchSubmit,
  onExtract,
  extractDisabled = false,
  selectedCount = 0,
  onOpenInstallMod,
  onOpenNativeImport,
  editMode,
  onToggleEditMode,
  rightPaneOpen,
  onToggleRightPane,
  onOpenSettings,
  onSkipToExplorer,
  hasPendingUpdate = false,
}) => {
  const { t } = useI18n();
  const searchRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        searchRef.current?.focus();
        searchRef.current?.select();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const hasProfile = !!activeProfile;
  const isEmptyExplorer = view === "explorer" && !hasProfile;

  return (
    <header className="top-toolbar">
      <div className="toolbar-left">
        <button
          type="button"
          className="brand-btn"
          onClick={() => onChangeView("explorer")}
          title={`ViceVI v${__APP_VERSION__}`}
        >
          <img src={viceviLogo} alt="ViceVI logo" className="brand-logo" />
          <span className="brand-name">ViceVI</span>
          <span className="brand-version">v{__APP_VERSION__}</span>
        </button>

        <div className="toolbar-divider" />

        {view === "onboarding" ? (
          <span className="setup-badge">
            <span className="status-dot dot-accent" style={{ width: 6, height: 6 }} />
            <span>{t("toolbar.firstRunSetup")}</span>
          </span>
        ) : (
          <div className="segmented segmented-tabs" role="tablist" aria-label={t("toolbar.explorer")}>
            <button
              type="button"
              role="tab"
              aria-selected={view === "explorer"}
              className={`segmented-btn ${view === "explorer" ? "active" : ""}`}
              onClick={() => onChangeView("explorer")}
            >
              <FolderArchive size={13} />
              <span>{t("toolbar.explorer")}</span>
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={view === "mods"}
              className={`segmented-btn ${view === "mods" ? "active" : ""}`}
              disabled={!hasProfile}
              onClick={() => hasProfile && onChangeView("mods")}
            >
              <Layers size={13} />
              <span>{t("toolbar.mods")}</span>
            </button>
          </div>
        )}

        {view === "mods" && activeProfile && (
          <div className="breadcrumb-nav" style={{ fontFamily: "var(--font-sans)", gap: 7 }}>
            <span className="status-dot dot-green" style={{ width: 7, height: 7 }} />
            <span style={{ fontSize: 12, fontWeight: 500, color: "var(--text)" }}>{t("toolbar.loadOrder")}</span>
            <span style={{ color: "var(--subtle)" }}>·</span>
            <span className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
              {activeModsCount} {activeModsCount === 1 ? t("toolbar.activeMod") : t("toolbar.activeMods")}
            </span>
          </div>
        )}

        {view === "explorer" && (
          <>
            <div style={{ display: "inline-flex", alignItems: "center", gap: 3, flexShrink: 0 }}>
              <button
                type="button"
                className="btn-icon btn-icon-sm"
                aria-label={t("toolbar.back")}
                title={`${t("toolbar.back")} (Alt+←)`}
                disabled={!hasProfile || !canBack}
                onClick={onBack}
              >
                <ChevronLeft size={14} />
              </button>
              <button
                type="button"
                className="btn-icon btn-icon-sm"
                aria-label={t("toolbar.forward")}
                title={`${t("toolbar.forward")} (Alt+→)`}
                disabled={!hasProfile || !canForward}
                onClick={onForward}
              >
                <ChevronRight size={14} />
              </button>
              <button
                type="button"
                className="btn-icon btn-icon-sm"
                aria-label={t("toolbar.up")}
                title={`${t("toolbar.up")} (Backspace)`}
                disabled={!hasProfile || !canUp}
                onClick={onUp}
              >
                <ArrowUp size={14} />
              </button>
            </div>

            {isEmptyExplorer ? (
              <nav className="breadcrumb-nav" aria-label="Archive path" style={{ color: "var(--subtle)" }}>
                <FolderArchive size={13} color="var(--subtle)" style={{ flexShrink: 0 }} />
                <span>{t("toolbar.noGameFolder")}</span>
              </nav>
            ) : breadcrumbs.length > 0 ? (
              <nav className="breadcrumb-nav" aria-label="Archive path">
                {breadcrumbs.map((seg, idx) => (
                  <React.Fragment key={`${seg.archivePath}-${seg.folderPath}-${idx}`}>
                    {idx > 0 && <ChevronRight size={11} color="var(--subtle)" style={{ flexShrink: 0 }} />}
                    <button
                      type="button"
                      className={`breadcrumb-seg ${idx === breadcrumbs.length - 1 ? "current" : ""} ${seg.kind === "unresolved" ? "unresolved" : ""}`}
                      onClick={() => onNavigateBreadcrumb?.(idx)}
                      title={seg.folderPath ? `${seg.archivePath} :: ${seg.folderPath}` : seg.archivePath}
                    >
                      {seg.kind === "loose" && (
                        <FolderOpen size={12} color="var(--accent)" style={{ flexShrink: 0 }} />
                      )}
                      {seg.kind === "archive" && idx === 0 && (
                        <FolderArchive size={12} color="var(--accent)" style={{ flexShrink: 0 }} />
                      )}
                      {seg.kind === "unresolved" && (
                        <Hash size={11} color="var(--amber)" style={{ flexShrink: 0 }} />
                      )}
                      <span className="truncate">{seg.label}</span>
                    </button>
                  </React.Fragment>
                ))}
              </nav>
            ) : null}
          </>
        )}
      </div>

      <div className="toolbar-right">
        {view === "onboarding" ? (
          <>
            {onSkipToExplorer && (
              <button type="button" className="btn btn-secondary" onClick={onSkipToExplorer}>
                <span>{t("toolbar.skipToExplorer")}</span>
                <ArrowRight size={13} />
              </button>
            )}
            <button
              type="button"
              className="btn-icon settings-gear-btn"
              aria-label="Settings and Profiles"
              title={t("toolbar.settingsTitle")}
              onClick={onOpenSettings}
            >
              <Settings size={15} />
              {hasPendingUpdate && <span className="settings-update-dot" aria-hidden="true" />}
            </button>
          </>
        ) : (
          <>
            {view === "explorer" && (
              <div className="segmented" role="group" aria-label="View mode">
                <button
                  type="button"
                  className="segmented-btn"
                  style={{ width: 24, padding: 0 }}
                  aria-pressed={viewMode === "list"}
                  disabled={!hasProfile}
                  onClick={() => onChangeViewMode("list")}
                  title={t("menu.listView")}
                >
                  <List size={14} />
                </button>
                <button
                  type="button"
                  className="segmented-btn"
                  style={{ width: 24, padding: 0 }}
                  aria-pressed={viewMode === "grid"}
                  disabled={!hasProfile}
                  onClick={() => onChangeViewMode("grid")}
                  title={t("menu.gridView")}
                >
                  <Grid size={14} />
                </button>
              </div>
            )}

            <form
              className="search-box"
              role="search"
              style={isEmptyExplorer ? { opacity: 0.45 } : undefined}
              onSubmit={(e) => {
                e.preventDefault();
                onSearchSubmit();
              }}
            >
              <Search size={13} color="var(--muted)" style={{ flexShrink: 0 }} />
              <input
                ref={searchRef}
                type="search"
                className="search-input"
                aria-label="Global search"
                disabled={!hasProfile}
                placeholder={view === "mods" ? t("toolbar.searchMods") : t("toolbar.searchExplorer")}
                value={searchText}
                onChange={(e) => onSearchChange(e.target.value)}
              />
              <span className="kbd">Ctrl+K</span>
            </form>

            {view === "mods" ? (
              <div style={{ display: "flex", gap: 6 }}>
                {onOpenNativeImport && (
                  <button
                    type="button"
                    className="btn btn-secondary"
                    disabled={!hasProfile}
                    onClick={onOpenNativeImport}
                    title={t("nativeImport.title")}
                  >
                    <PackagePlus size={13} />
                    <span>{t("nativeImport.openBtn")}</span>
                  </button>
                )}
                <button type="button" className="btn btn-secondary" onClick={onOpenInstallMod}>
                  <FolderPlus size={13} />
                  <span>{t("toolbar.installMod")}</span>
                </button>
              </div>
            ) : (
              <div style={{ display: "flex", gap: 6 }}>
                {onOpenNativeImport && (
                  <button
                    type="button"
                    className="btn btn-secondary"
                    disabled={!hasProfile}
                    onClick={onOpenNativeImport}
                    title={t("nativeImport.title")}
                  >
                    <PackagePlus size={13} />
                    <span>{t("nativeImport.openBtn")}</span>
                  </button>
                )}
                <button
                  type="button"
                  className="btn btn-secondary"
                  disabled={!hasProfile || extractDisabled}
                  onClick={onExtract}
                  title={selectedCount > 1 ? `${t("explorer.extractSelected")} (${selectedCount})` : t("toolbar.extract")}
                >
                  <Download size={13} />
                  <span>{selectedCount > 1 ? `${t("toolbar.extract")} (${selectedCount})` : t("toolbar.extract")}</span>
                </button>
              </div>
            )}

            {/* Canonical Edit Mode button: OFF = solid yellow fill, ON = yellow outline only */}
            <button
              type="button"
              id="btn-edit-mode"
              aria-pressed={editMode}
              disabled={!hasProfile}
              className={`btn ${editMode ? "btn-outline-accent" : "btn-primary"}`}
              onClick={onToggleEditMode}
              title="Toggle Edit Mode sandbox (F6)"
            >
              <Pencil size={13} />
              <span>{t("toolbar.editMode")}</span>
            </button>

            <button
              type="button"
              className={`btn-icon ${rightPaneOpen && hasProfile ? "active" : ""}`}
              aria-label="Toggle right pane"
              disabled={!hasProfile}
              title={t("menu.toggleInspector")}
              onClick={onToggleRightPane}
            >
              <PanelRight size={15} />
            </button>

            <button
              type="button"
              className="btn-icon settings-gear-btn"
              aria-label="Settings and Profiles"
              title={t("toolbar.settingsTitle")}
              onClick={onOpenSettings}
            >
              <Settings size={15} />
              {hasPendingUpdate && <span className="settings-update-dot" aria-hidden="true" />}
            </button>
          </>
        )}
      </div>
    </header>
  );
};
