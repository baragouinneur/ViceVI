import React, { useEffect, useRef, useState } from "react";
import { ArrowUpCircle, RefreshCw } from "lucide-react";
import { useI18n } from "../i18n";
import type { AppView, PendingUpdate } from "../types/vicevi";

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
  canBack?: boolean;
  canForward?: boolean;
  canUp?: boolean;
  pendingUpdate?: PendingUpdate | null;
  applyingUpdate?: boolean;
  onApplyPendingUpdate?: () => void;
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
  onBack?: () => void;
  onForward?: () => void;
  onUp?: () => void;
  onRefreshIndex: () => void;
  onImportHashDict?: () => void;
  onVerifyArchiveIntegrity?: () => void;
  onVerifyPreFlight?: () => void;
  onOpenHarvester?: () => void;
  onOpenRetailDiagnostic?: () => void;
  onOpenNativeImport?: () => void;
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
  canBack = false,
  canForward = false,
  canUp = false,
  pendingUpdate = null,
  applyingUpdate = false,
  onApplyPendingUpdate,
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
  onBack,
  onForward,
  onUp,
  onRefreshIndex,
  onImportHashDict,
  onVerifyArchiveIntegrity,
  onVerifyPreFlight,
  onOpenHarvester,
  onOpenRetailDiagnostic,
  onOpenNativeImport,
  onOpenShortcuts,
  onCheckForUpdates,
  onOpenAbout,
}) => {
  const { t } = useI18n();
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

  const topLabels: Record<MenuKey, string> = {
    File: t("menu.file"),
    Edit: t("menu.edit"),
    View: t("menu.view"),
    Tools: t("menu.tools"),
    Help: t("menu.help"),
  };

  const menus: Record<MenuKey, MenuEntry[]> = {
    File: [
      { label: t("menu.openGameFolder"), shortcut: "Ctrl+O", onClick: onOpenGameFolder },
      { label: t("menu.manageProfiles"), shortcut: "Ctrl+Shift+P", onClick: onManageProfiles },
      { label: t("menu.launchDevSandbox"), onClick: onLaunchDevSandbox },
      { separator: true },
      {
        label: t("menu.exportModPackage"),
        disabled: !hasProfile || !hasStagedChanges,
        onClick: onExportModPackage,
      },
      { label: t("menu.settings"), shortcut: "Ctrl+,", onClick: onOpenSettings },
      { separator: true },
      { label: t("menu.exit"), shortcut: "Alt+F4", onClick: onExitApp },
    ],
    Edit: [
      {
        label: editMode ? t("menu.disableEditMode") : t("menu.enableEditMode"),
        shortcut: "F6",
        disabled: !hasProfile,
        onClick: onToggleEditMode,
      },
      {
        label: t("menu.revertAllStaged"),
        disabled: !hasProfile || !hasStagedChanges,
        onClick: onRevertAllStaged,
      },
      { separator: true },
      {
        label: t("menu.selectAllVisible"),
        shortcut: "Ctrl+A",
        disabled: !hasProfile || view !== "explorer",
        onClick: onSelectAll,
      },
      {
        label: t("explorer.clear"),
        disabled: !hasSelection,
        onClick: onClearSelection,
      },
    ],
    View: [
      {
        label: t("menu.explorer"),
        shortcut: "Ctrl+1",
        onClick: () => onChangeView("explorer"),
      },
      {
        label: t("menu.modManager"),
        shortcut: "Ctrl+2",
        disabled: !hasProfile,
        onClick: () => onChangeView("mods"),
      },
      { separator: true },
      {
        label: t("toolbar.back"),
        shortcut: "Alt+←",
        disabled: !hasProfile || view !== "explorer" || !canBack || !onBack,
        onClick: onBack,
      },
      {
        label: t("toolbar.forward"),
        shortcut: "Alt+→",
        disabled: !hasProfile || view !== "explorer" || !canForward || !onForward,
        onClick: onForward,
      },
      {
        label: t("toolbar.up"),
        shortcut: "Backspace",
        disabled: !hasProfile || view !== "explorer" || !canUp || !onUp,
        onClick: onUp,
      },
      { separator: true },
      {
        label: viewMode === "list" ? t("menu.gridView") : t("menu.listView"),
        disabled: !hasProfile || view !== "explorer",
        onClick: onToggleViewMode,
      },
      {
        label: t("menu.toggleInspector"),
        shortcut: "Ctrl+I",
        disabled: !hasProfile,
        onClick: onToggleRightPane,
      },
      { separator: true },
      {
        label: t("menu.refreshReindex"),
        shortcut: "F5",
        disabled: !hasProfile,
        onClick: onRefreshIndex,
      },
    ],
    Tools: [
      {
        label: t("menu.importHashDict"),
        disabled: !hasProfile,
        onClick: onImportHashDict ?? onOpenSettings,
      },
      {
        label: t("menu.harvestNames"),
        disabled: !hasProfile || !onOpenHarvester,
        onClick: onOpenHarvester,
      },
      {
        label: t("menu.verifyArchiveIntegrity"),
        disabled: !hasProfile,
        onClick: onVerifyArchiveIntegrity,
      },
      {
        label: t("menu.verifyPreFlight"),
        disabled: !hasProfile,
        onClick: onVerifyPreFlight ?? (() => onChangeView("mods")),
      },
      {
        label: t("nativeImport.openBtn"),
        disabled: !hasProfile || !onOpenNativeImport,
        onClick: onOpenNativeImport,
      },
      {
        label: t("menu.retailDiagnostic"),
        disabled: !hasProfile || !onOpenRetailDiagnostic,
        onClick: onOpenRetailDiagnostic,
      },
      {
        label: t("menu.refreshReindex"),
        disabled: !hasProfile,
        onClick: onRefreshIndex,
      },
      { separator: true },
      { label: t("menu.settings"), shortcut: "Ctrl+,", onClick: onOpenSettings },
    ],
    Help: [
      { label: t("menu.shortcuts"), onClick: onOpenShortcuts },
      { label: t("menu.checkUpdates"), onClick: onCheckForUpdates },
      ...(pendingUpdate && onApplyPendingUpdate
        ? [
            {
              label: `${
                pendingUpdate.auto_apply_supported
                  ? t("update.restartFor")
                  : t("update.openPackageFor")
              } v${pendingUpdate.version}`,
              disabled: applyingUpdate,
              onClick: onApplyPendingUpdate,
            } as MenuEntry,
          ]
        : []),
      { separator: true },
      { label: `${t("menu.about")} v${__APP_VERSION__}`, onClick: onOpenAbout },
    ],
  };

  const keys: MenuKey[] = ["File", "Edit", "View", "Tools", "Help"];

  return (
    <div className="desktop-menubar" ref={barRef} role="menubar" aria-label={t("menu.ariaMenu")}>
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
                {topLabels[key]}
              </button>
              {isOpen && (
                <div className="menubar-dropdown" role="menu" aria-label={`${topLabels[key]} menu`}>
                  {menus[key].map((entry, idx) =>
                    entry.separator ? (
                      <div key={`sep-${idx}`} className="menubar-sep" role="separator" />
                    ) : (
                      <button
                        key={`${key}-${idx}`}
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
        {pendingUpdate && onApplyPendingUpdate && (
          <button
            type="button"
            id="btn-update-ready"
            className="menubar-update-pill"
            disabled={applyingUpdate}
            onClick={onApplyPendingUpdate}
            title={`${pendingUpdate.file_name} · SHA-256: ${pendingUpdate.sha256.slice(0, 16)}…`}
          >
            {applyingUpdate ? (
              <RefreshCw size={12} className="spin-icon" />
            ) : (
              <ArrowUpCircle size={12} />
            )}
            <span>
              {applyingUpdate
                ? t("update.applying")
                : `${
                    pendingUpdate.auto_apply_supported
                      ? t("update.restartFor")
                      : t("update.openPackageFor")
                  } v${pendingUpdate.version}`}
            </span>
          </button>
        )}
        {editMode ? (
          <span className="menubar-sandbox-pill">{t("menu.sandboxActive")}</span>
        ) : !pendingUpdate ? (
          <span className="menubar-hint">{t("menu.shortcutsHint")}</span>
        ) : null}
      </div>
    </div>
  );
};
