import React, { useEffect, useRef } from "react";
import {
  ArrowUp,
  ChevronLeft,
  ChevronRight,
  Download,
  FolderArchive,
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
        </button>

        <div className="toolbar-divider" />

        <div className="segmented" role="tablist" aria-label="Workspace view">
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
            onClick={() => onChangeView("mods")}
          >
            <Layers size={13} />
            <span>Mods</span>
          </button>
        </div>

        {activeProfile && profiles.length > 0 && (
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
        )}

        {view === "explorer" && (
          <>
            <div style={{ display: "inline-flex", alignItems: "center", gap: 2, flexShrink: 0 }}>
              <button
                type="button"
                className="btn-icon"
                aria-label="Navigate back"
                disabled={!canBack}
                onClick={onBack}
              >
                <ChevronLeft size={16} />
              </button>
              <button
                type="button"
                className="btn-icon"
                aria-label="Navigate forward"
                disabled={!canForward}
                onClick={onForward}
              >
                <ChevronRight size={16} />
              </button>
              <button
                type="button"
                className="btn-icon"
                aria-label="Enclosing archive"
                disabled={!canUp}
                onClick={onUp}
              >
                <ArrowUp size={15} />
              </button>
            </div>

            {breadcrumbs.length > 0 && (
              <nav className="breadcrumb-nav" aria-label="Archive path">
                <FolderArchive size={13} color="var(--accent)" style={{ flexShrink: 0 }} />
                {breadcrumbs.map((seg, idx) => (
                  <React.Fragment key={`${seg}-${idx}`}>
                    {idx > 0 && <ChevronRight size={12} color="var(--subtle)" style={{ flexShrink: 0 }} />}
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
        {view === "explorer" && (
          <div className="segmented" role="group" aria-label="View mode">
            <button
              type="button"
              className="segmented-btn"
              aria-pressed={viewMode === "list"}
              onClick={() => onChangeViewMode("list")}
              title="List view"
            >
              <List size={13} />
              <span>List</span>
            </button>
            <button
              type="button"
              className="segmented-btn"
              aria-pressed={viewMode === "grid"}
              onClick={() => onChangeViewMode("grid")}
              title="Grid view"
            >
              <Grid size={13} />
              <span>Grid</span>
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
          <Search size={14} color="var(--muted)" style={{ flexShrink: 0 }} />
          <input
            ref={searchRef}
            type="search"
            className="search-input"
            aria-label="Global search"
            placeholder={view === "mods" ? "Search mods, .rpf..." : "Search name, .ztd, 0x..."}
            value={searchText}
            onChange={(e) => onSearchChange(e.target.value)}
          />
          <span className="kbd">⌘K</span>
        </form>

        <button
          type="button"
          className="btn btn-secondary"
          disabled={extractDisabled}
          onClick={onExtract}
        >
          <Download size={14} />
          <span>Extract</span>
        </button>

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
          className="btn-icon"
          aria-label="Settings and hash dictionaries"
          title="Settings & Hash Dictionaries"
          onClick={onOpenSettings}
        >
          <Settings size={15} />
        </button>

        <button
          type="button"
          className={`btn-icon ${rightPaneOpen ? "active" : ""}`}
          aria-label="Toggle right pane"
          title={rightPaneOpen ? "Hide Inspector / Pre-Flight" : "Show Inspector / Pre-Flight"}
          onClick={onToggleRightPane}
        >
          <PanelRight size={16} />
        </button>
      </div>
    </header>
  );
};
