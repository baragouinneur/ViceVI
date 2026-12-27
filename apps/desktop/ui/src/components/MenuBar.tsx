import React, { useEffect, useRef, useState } from "react";
import type { AppView } from "../types/vicevi";

export type MenuKey = "File" | "Edit" | "View" | "Tools" | "Help";

interface MenuItemSpec {
  label: string;
  shortcut?: string;
  disabled?: boolean;
  onClick?: () => void;
  separator?: false;
}

interface MenuSepSpec {
  separator: true;
}

type MenuEntry = MenuItemSpec | MenuSepSpec;

interface MenuBarProps {
  view: AppView;
  hasProfile: boolean;
  editMode: boolean;
  hasStagedChanges: boolean;
  hasSelection: boolean;
  viewMode: "list" | "grid";
  rightPaneOpen: boolean;
  onOpenGameFolder: () => void;
  onManageProfiles: () => void;
  onLaunchDevSandbox: () => void;
  onExportModPackage: () => void;
  onOpenSettings: () => void;
  onExitApp: () => void;
  onToggleEditMode: () => void;
  onRevertAllStaged: () => void;
  onSelectAll: () => void;
  onClearSelection: () => void;
  onChangeView: (view: AppView) => void;
  onToggleViewMode: () => void;
  onToggleRightPane: () => void;
  onRefreshIndex: () => void;
  onOpenShortcuts: () => void;
  onCheckForUpdates: () => void;
  onOpenAbout: () => void;
}

export const MenuBar: React.FC<MenuBarProps> = ({
  view,
  hasProfile,
  editMode,
  hasStagedChanges,
  hasSelection,
  viewMode,
  rightPaneOpen,
  onOpenGameFolder,
  onManageProfiles,
  onLaunchDevSandbox,
  onExportModPackage,
  onOpenSettings,
  onExitApp,
  onToggleEditMode,
  onRevertAllStaged,
  onSelectAll,
  onClearSelection,
  onChangeView,
  onToggleViewMode,
  onToggleRightPane,
  onRefreshIndex,
  onOpenShortcuts,
  onCheckForUpdates,
  onOpenAbout,
}) => {
  const [openMenu, setOpenMenu] = useState<MenuKey | null>(null);
  const barRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!openMenu) return;
    const onPointerDown = (e: MouseEvent) => {
      if (barRef.current && !barRef.current.contains(e.target as Node)) {
        setOpenMenu(null);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpenMenu(null);
    };
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [openMenu]);

  const menus: Record<MenuKey, MenuEntry[]> = {
    File: [
      { label: "Open Game Folder…", shortcut: "Ctrl+O", onClick: onOpenGameFolder },
      { label: "Manage Profiles…", shortcut: "Ctrl+Shift+P", onClick: onManageProfiles },
      { label: "Launch Dev Sandbox", onClick: onLaunchDevSandbox },
      { separator: true },
      {
        label: "Export Mod Package…",
        disabled: !hasProfile || !hasStagedChanges,
        onClick: onExportModPackage,
      },
      { label: "Settings…", shortcut: "Ctrl+,", onClick: onOpenSettings },
      { separator: true },
      { label: "Exit", shortcut: "Alt+F4", onClick: onExitApp },
    ],
    Edit: [
      {
        label: editMode ? "Disable Edit Mode (Read-Only)" : "Enable Edit Mode (Sandbox)",
        shortcut: "F6",
        disabled: !hasProfile,
        onClick: onToggleEditMode,
      },
      {
        label: "Revert All Staged Changes",
        disabled: !hasProfile || !hasStagedChanges,
        onClick: onRevertAllStaged,
      },
      { separator: true },
      {
        label: "Select All Entries",
        shortcut: "Ctrl+A",
        disabled: !hasProfile || view !== "explorer",
        onClick: onSelectAll,
      },
      {
        label: "Clear Selection",
        disabled: !hasSelection,
        onClick: onClearSelection,
      },
    ],
    View: [
      {
        label: "RPF9 Explorer",
        shortcut: "Ctrl+1",
        onClick: () => onChangeView("explorer"),
      },
      {
        label: "Mod Manager",
        shortcut: "Ctrl+2",
        disabled: !hasProfile,
        onClick: () => onChangeView("mods"),
      },
      { separator: true },
      {
        label: viewMode === "list" ? "Switch to Grid View" : "Switch to List View",
        disabled: !hasProfile || view !== "explorer",
        onClick: onToggleViewMode,
      },
      {
        label: rightPaneOpen ? "Hide Inspector / Pre-Flight" : "Show Inspector / Pre-Flight",
        shortcut: "Ctrl+I",
        disabled: !hasProfile,
        onClick: onToggleRightPane,
      },
      { separator: true },
      {
        label: "Rescan & Refresh Index",
        shortcut: "F5",
        disabled: !hasProfile,
        onClick: onRefreshIndex,
      },
    ],
    Tools: [
      { label: "Hash Dictionaries…", onClick: onOpenSettings },
      {
        label: "Pre-Flight Conflict Check",
        disabled: !hasProfile,
        onClick: () => onChangeView("mods"),
      },
      {
        label: "Full Reindex Archives",
        disabled: !hasProfile,
        onClick: onRefreshIndex,
      },
      { separator: true },
      { label: "Settings & Profiles…", shortcut: "Ctrl+,", onClick: onOpenSettings },
    ],
    Help: [
      { label: "Keyboard Shortcuts", onClick: onOpenShortcuts },
      { label: "Check for Updates (SHA-256)", onClick: onCheckForUpdates },
      { separator: true },
      { label: "About ViceVI v0.2.0", onClick: onOpenAbout },
    ],
  };

  const keys: MenuKey[] = ["File", "Edit", "View", "Tools", "Help"];

  return (
    <div className="desktop-menubar" ref={barRef} role="menubar" aria-label="Application menu">
      <div className="menubar-items">
        {keys.map((key) => {
          const isOpen = openMenu === key;
          return (
            <div className="menubar-trigger" key={key}>
              <button
                type="button"
                role="menuitem"
                aria-haspopup="menu"
                aria-expanded={isOpen}
                className={`menubar-btn ${isOpen ? "open" : ""}`}
                onClick={() => setOpenMenu(isOpen ? null : key)}
                onMouseEnter={() => {
                  if (openMenu && openMenu !== key) setOpenMenu(key);
                }}
              >
                {key}
              </button>
              {isOpen && (
                <div className="menubar-dropdown" role="menu" aria-label={`${key} menu`}>
                  {menus[key].map((entry, idx) =>
                    entry.separator ? (
                      <div key={`sep-${idx}`} className="menubar-sep" role="separator" />
                    ) : (
                      <button
                        key={entry.label}
                        type="button"
                        role="menuitem"
                        className="menubar-option"
                        disabled={entry.disabled}
                        onClick={() => {
                          setOpenMenu(null);
                          entry.onClick?.();
                        }}
                      >
                        <span>{entry.label}</span>
                        {entry.shortcut && <span className="menubar-shortcut">{entry.shortcut}</span>}
                      </button>
                    )
                  )}
                </div>
              )}
            </div>
          );
        })}
      </div>

      <div className="menubar-right">
        {editMode ? (
          <span className="menubar-sandbox-pill">SANDBOX ACTIVE · mods/workspace/</span>
        ) : (
          <span className="menubar-hint">Ctrl+O Open · F6 Edit Mode · Ctrl+, Settings</span>
        )}
      </div>
    </div>
  );
};
