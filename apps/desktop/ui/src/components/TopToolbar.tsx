import React, { useEffect, useRef } from "react";
import {
  ArrowRight,
  ArrowUp,
  ChevronLeft,
  ChevronRight,
  Download,
  FolderArchive,
  FolderPlus,
  Grid,
  Layers,
  List,
  PanelRight,
  Pencil,
  Search,
  Settings,
} from "lucide-react";
import type { AppView, GameProfile } from "../types/vicevi";

interface TopToolbarProps {
  view: AppView;
  onChangeView: (view: AppView) => void;
  activeProfile: GameProfile | null;
  activeModsCount?: number;
  breadcrumbs: string[];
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
  editMode: boolean;
  onToggleEditMode: () => void;
  rightPaneOpen: boolean;
  onToggleRightPane: () => void;
  onOpenSettings: () => void;
  onSkipToExplorer?: () => void;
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
  editMode,
  onToggleEditMode,
  rightPaneOpen,
  onToggleRightPane,
  onOpenSettings,
  onSkipToExplorer,
}) => {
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
          title="ViceVI v0.2.0"
        >
          <span className="brand-mark">VI</span>
          <span className="brand-name">ViceVI</span>
          <span className="brand-version">v0.2.0</span>
        </button>

        <div className="toolbar-divider" />

        {view === "onboarding" ? (
          <span className="setup-badge">
            <span className="status-dot dot-accent" style={{ width: 6, height: 6 }} />
            <span>First-Run Setup</span>
          </span>
        ) : (
          <div className="segmented segmented-tabs" role="tablist" aria-label="Workspace view">
            <button
              type="button"
              role="tab"
              aria-selected={view === "explorer"}
              className={`segmented-btn ${view === "explorer" ? "active" : ""}`}
              onClick={() => onChangeView("explorer")}
            >
              <FolderArchive size={13} />
              <span>Explorer</span>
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
              <span>Mods</span>
            </button>
          </div>
        )}

        {view === "mods" && activeProfile && (
          <div className="breadcrumb-nav" style={{ fontFamily: "var(--font-sans)", gap: 7 }}>
            <span className="status-dot dot-green" style={{ width: 7, height: 7 }} />
            <span style={{ fontSize: 12, fontWeight: 500, color: "var(--text)" }}>Load Order</span>
            <span style={{ color: "var(--subtle)" }}>·</span>
            <span className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
              {activeModsCount} Active {activeModsCount === 1 ? "Mod" : "Mods"}
            </span>
          </div>
        )}

        {view === "explorer" && (
          <>
            <div style={{ display: "inline-flex", alignItems: "center", gap: 3, flexShrink: 0 }}>
              <button
                type="button"
                className="btn-icon btn-icon-sm"
                aria-label="Navigate back"
                disabled={!hasProfile || !canBack}
                onClick={onBack}
              >
                <ChevronLeft size={14} />
              </button>
              <button
                type="button"
                className="btn-icon btn-icon-sm"
                aria-label="Navigate forward"
                disabled={!hasProfile || !canForward}
                onClick={onForward}
              >
                <ChevronRight size={14} />
              </button>
              <button
                type="button"
                className="btn-icon btn-icon-sm"
                aria-label="Enclosing archive"
                disabled={!hasProfile || !canUp}
                onClick={onUp}
              >
                <ArrowUp size={14} />
              </button>
            </div>

            {isEmptyExplorer ? (
              <nav className="breadcrumb-nav" aria-label="Archive path" style={{ color: "var(--subtle)" }}>
                <FolderArchive size={13} color="var(--subtle)" style={{ flexShrink: 0 }} />
                <span>No game folder selected</span>
              </nav>
            ) : breadcrumbs.length > 0 ? (
              <nav className="breadcrumb-nav" aria-label="Archive path">
                <FolderArchive size={13} color="var(--accent)" style={{ flexShrink: 0 }} />
                {breadcrumbs.map((seg, idx) => (
                  <React.Fragment key={`${seg}-${idx}`}>
                    {idx > 0 && <ChevronRight size={11} color="var(--subtle)" style={{ flexShrink: 0 }} />}
                    <button
                      type="button"
                      className={`breadcrumb-seg ${idx === breadcrumbs.length - 1 ? "current" : ""}`}
                      onClick={() => onNavigateBreadcrumb?.(idx)}
                    >
                      {seg}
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
                <span>Skip to Explorer</span>
                <ArrowRight size={13} />
              </button>
            )}
            <button
              type="button"
              className="btn-icon"
              aria-label="Settings and Profiles"
              title="Settings & Profiles (Ctrl+,)"
              onClick={onOpenSettings}
            >
              <Settings size={15} />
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
                  title="List view"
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
                  title="Grid view"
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
                placeholder={view === "mods" ? "Filter mods or hashes..." : "Search name, .ztd, 0x..."}
                value={searchText}
                onChange={(e) => onSearchChange(e.target.value)}
              />
              <span className="kbd">Ctrl+K</span>
            </form>

            {view === "mods" ? (
              <button type="button" className="btn btn-secondary" onClick={onOpenInstallMod}>
                <FolderPlus size={13} />
                <span>Install Mod</span>
              </button>
            ) : (
              <button
                type="button"
                className="btn btn-secondary"
                disabled={!hasProfile || extractDisabled}
                onClick={onExtract}
                title={selectedCount > 1 ? `Batch extract ${selectedCount} selected entries` : "Extract selected entry"}
              >
                <Download size={13} />
                <span>{selectedCount > 1 ? `Extract (${selectedCount})` : "Extract"}</span>
              </button>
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
              <span>Edit Mode</span>
            </button>

            <button
              type="button"
              className={`btn-icon ${rightPaneOpen && hasProfile ? "active" : ""}`}
              aria-label="Toggle right pane"
              disabled={!hasProfile}
              title={rightPaneOpen ? "Hide Inspector / Pre-Flight (Ctrl+I)" : "Show Inspector / Pre-Flight (Ctrl+I)"}
              onClick={onToggleRightPane}
            >
              <PanelRight size={15} />
            </button>

            <button
              type="button"
              className="btn-icon"
              aria-label="Settings and Profiles"
              title="Settings & Profiles (Ctrl+,)"
              onClick={onOpenSettings}
            >
              <Settings size={15} />
            </button>
          </>
        )}
      </div>
    </header>
  );
};
