import React, { useEffect, useRef } from "react";
import {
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
  User,
} from "lucide-react";
import type { AppView, GameProfile } from "../types/vicevi";

interface TopToolbarProps {
  view: AppView;
  onChangeView: (view: AppView) => void;
  profiles: GameProfile[];
  activeProfile: GameProfile | null;
  onSelectProfile: (id: string) => void;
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
  onOpenInstallMod?: () => void;
  editMode: boolean;
  onToggleEditMode: () => void;
  rightPaneOpen: boolean;
  onToggleRightPane: () => void;
  onOpenSettings: () => void;
}

export const TopToolbar: React.FC<TopToolbarProps> = ({
  view,
  onChangeView,
  profiles,
  activeProfile,
  onSelectProfile,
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
  onOpenInstallMod,
  editMode,
  onToggleEditMode,
  rightPaneOpen,
  onToggleRightPane,
  onOpenSettings,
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

  const canOpenWorkspace = !!activeProfile;

  return (
    <header className="top-toolbar">
      <div className="toolbar-left">
        <button
          type="button"
          className="brand-btn"
          onClick={() => onChangeView("onboarding")}
          title="Open Game Profiles / Onboarding"
        >
          <span className="brand-mark">VI</span>
          <span className="brand-name">ViceVI</span>
          <span className="brand-version">v0.1.5</span>
        </button>

        <div className="toolbar-divider" />

        <div className="segmented segmented-tabs" role="tablist" aria-label="Workspace view">
          <button
            type="button"
            role="tab"
            aria-selected={view === "onboarding"}
            className={`segmented-btn ${view === "onboarding" ? "active" : ""}`}
            onClick={() => onChangeView("onboarding")}
          >
            <User size={13} />
            <span>Profiles</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={view === "explorer"}
            className={`segmented-btn ${view === "explorer" ? "active" : ""}`}
            disabled={!canOpenWorkspace}
            onClick={() => canOpenWorkspace && onChangeView("explorer")}
          >
            <FolderArchive size={13} />
            <span>Explorer</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={view === "mods"}
            className={`segmented-btn ${view === "mods" ? "active" : ""}`}
            disabled={!canOpenWorkspace}
            onClick={() => canOpenWorkspace && onChangeView("mods")}
          >
            <Layers size={13} />
            <span>Mods</span>
          </button>
        </div>

        {view === "mods" && activeProfile && profiles.length > 0 && (
          <div style={{ display: "inline-flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
            <span className="status-dot dot-green" />
            <select
              className="select-compact"
              aria-label="Active game profile"
              value={activeProfile.id}
              onChange={(e) => onSelectProfile(e.target.value)}
            >
              {profiles.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
          </div>
        )}

        {view === "explorer" && (
          <>
            <div style={{ display: "inline-flex", alignItems: "center", gap: 3, flexShrink: 0 }}>
              <button
                type="button"
                className="btn-icon btn-icon-sm"
                aria-label="Navigate back"
                disabled={!canBack}
                onClick={onBack}
              >
                <ChevronLeft size={14} />
              </button>
              <button
                type="button"
                className="btn-icon btn-icon-sm"
                aria-label="Navigate forward"
                disabled={!canForward}
                onClick={onForward}
              >
                <ChevronRight size={14} />
              </button>
              <button
                type="button"
                className="btn-icon btn-icon-sm"
                aria-label="Enclosing archive"
                disabled={!canUp}
                onClick={onUp}
              >
                <ArrowUp size={14} />
              </button>
            </div>

            {breadcrumbs.length > 0 && (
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
            )}
          </>
        )}
      </div>

      <div className="toolbar-right">
        {view === "onboarding" ? (
          <button
            type="button"
            className="btn-icon"
            aria-label="Settings and hash dictionaries"
            title="Settings & Hash Dictionaries"
            disabled={!activeProfile}
            onClick={onOpenSettings}
          >
            <Settings size={15} />
          </button>
        ) : (
          <>
            {view === "explorer" && (
              <div className="segmented" role="group" aria-label="View mode">
                <button
                  type="button"
                  className="segmented-btn"
                  style={{ width: 24, padding: 0 }}
                  aria-pressed={viewMode === "list"}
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
                placeholder={view === "mods" ? "Filter mods or hashes..." : "Search name, .ztd, 0x..."}
                value={searchText}
                onChange={(e) => onSearchChange(e.target.value)}
              />
              <span className="kbd">⌘K</span>
            </form>

            {view === "mods" ? (
              <button
                type="button"
                className="btn btn-secondary"
                onClick={onOpenInstallMod}
              >
                <FolderPlus size={13} />
                <span>Install Mod</span>
              </button>
            ) : (
              <button
                type="button"
                className="btn btn-secondary"
                disabled={extractDisabled}
                onClick={onExtract}
              >
                <Download size={13} />
                <span>Extract</span>
              </button>
            )}

            {/* Canonical Edit Mode button: OFF = solid yellow fill, ON = yellow outline only */}
            <button
              type="button"
              id="btn-edit-mode"
              aria-pressed={editMode}
              className={`btn ${editMode ? "btn-outline-accent" : "btn-primary"}`}
              onClick={onToggleEditMode}
            >
              <Pencil size={13} />
              <span>Edit Mode</span>
            </button>

            <button
              type="button"
              className={`btn-icon ${rightPaneOpen ? "active" : ""}`}
              aria-label="Toggle right pane"
              title={rightPaneOpen ? "Hide Inspector / Pre-Flight" : "Show Inspector / Pre-Flight"}
              onClick={onToggleRightPane}
            >
              <PanelRight size={15} />
            </button>

            <button
              type="button"
              className="btn-icon"
              aria-label="Settings and hash dictionaries"
              title="Settings & Hash Dictionaries"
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
