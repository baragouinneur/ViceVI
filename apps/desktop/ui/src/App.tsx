import React, { Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { X } from "lucide-react";
import { pickFileDialog, pickFolderDialog, saveFileDialog } from "./api/dialogs";
import { isTauriRuntime, setPreviewSandboxMode, viceviApi } from "./api/vicevi";
import { ArchiveInspectModal, type ArchiveInspectTab } from "./components/ArchiveInspectModal";
import { DiffCompareModal, type DiffTarget } from "./components/DiffCompareModal";
import { ExplorerEmptyState } from "./components/ExplorerEmptyState";
import { ExplorerView, type SearchFilters } from "./components/ExplorerView";
import { HarvestModal } from "./components/HarvestModal";
import { MenuBar } from "./components/MenuBar";
import { ModManagerView } from "./components/ModManagerView";
import { NativeModImportModal } from "./components/NativeModImportModal";
import { OnboardingView } from "./components/OnboardingView";
import { RetailDiagnosticModal } from "./components/RetailDiagnosticModal";
import { SettingsModal } from "./components/SettingsModal";
import { StatusBar } from "./components/StatusBar";
import { TopToolbar } from "./components/TopToolbar";
import { archiveBookmarkKey, useBookmarks, type BookmarkItem } from "./hooks/useBookmarks";
import { useI18n } from "./i18n";
import type {
  AppView,
  ArchiveRow,
  AssetPreview,
  BatchExtractProgress,
  BreadcrumbSegment,
  ChangeSetState,
  DeployPreflight,
  DeployReceipt,
  DeployTargetMode,
  DetectedInstallation,
  EntryRow,
  EntrySortField,
  ExplorerLocation,
  GameProfile,
  HarvestProgress,
  IndexProgress,
  InstalledMod,
  KeySourceStatus,
  PendingUpdate,
  PlatformKind,
  ProfileValidation,
  SearchResultPage,
  SortDir,
  StudioTextureLink,
  TextureMipPreview,
} from "./types/vicevi";
import { triggerDownloadBase64 } from "./utils/format";
import {
  LOOSE_FILES_ARCHIVE,
  parentFolderPath,
  UNRESOLVED_FOLDER_SEGMENT,
} from "./utils/virtualTree";
import viceviLogo from "./assets/vicevi-logo.png";

const LazyVehicleStudioModal = React.lazy(() =>
  import("./components/VehicleStudioModal").then((m) => ({ default: m.VehicleStudioModal }))
);

interface ToastMessage {
  id: number;
  kind: "success" | "error" | "warn";
  text: string;
}

const PAGE_SIZE = 2000;
const SEARCH_PAGE_SIZE = 250;
const AUTO_UPDATE_STORAGE_KEY = "vicevi.autoUpdate";
const RESEARCH_MODE_STORAGE_KEY = "vicevi.researchMode";
const EMPTY_SEARCH_FILTERS: SearchFilters = { extension: "", assetKind: "", specCoverage: "" };

export function App() {
  const previewMode = !isTauriRuntime();
  const { t } = useI18n();

  const [view, setView] = useState<AppView>("onboarding");
  const [profiles, setProfiles] = useState<GameProfile[]>([]);
  const [activeProfile, setActiveProfile] = useState<GameProfile | null>(null);
  const [keySourceStatus, setKeySourceStatus] = useState<KeySourceStatus | null>(null);
  const [validations, setValidations] = useState<Record<string, ProfileValidation>>({});
  const [detected, setDetected] = useState<DetectedInstallation[]>([]);

  const [archives, setArchives] = useState<ArchiveRow[]>([]);
  const [selectedArchivePath, setSelectedArchivePath] = useState<string | null>(null);
  const [currentFolderPath, setCurrentFolderPath] = useState("");
  const [navHistory, setNavHistory] = useState<ExplorerLocation[]>([]);
  const [historyIndex, setHistoryIndex] = useState(-1);

  const [entries, setEntries] = useState<EntryRow[]>([]);
  const [totalInArchive, setTotalInArchive] = useState(0);
  const [hasMore, setHasMore] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [sortBy, setSortBy] = useState<EntrySortField>("name");
  const [sortDir, setSortDir] = useState<SortDir>("asc");

  const [searchText, setSearchText] = useState("");
  const [searchFilters, setSearchFilters] = useState<SearchFilters>(EMPTY_SEARCH_FILTERS);
  const [searchResult, setSearchResult] = useState<SearchResultPage | null>(null);
  const [searchHasMore, setSearchHasMore] = useState(false);
  const [selectedEntry, setSelectedEntry] = useState<EntryRow | null>(null);
  const [selectedEntryIds, setSelectedEntryIds] = useState<Set<number>>(new Set());
  const lastClickedEntryIdRef = useRef<number | null>(null);

  const [preview, setPreview] = useState<AssetPreview | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);

  const [viewMode, setViewMode] = useState<"list" | "grid">("list");
  const [rightPaneOpen, setRightPaneOpen] = useState(true);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsInitialFocus, setSettingsInitialFocus] = useState<"dict" | "updates" | null>(null);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [aboutOpen, setAboutOpen] = useState(false);
  const [diffTarget, setDiffTarget] = useState<DiffTarget | null>(null);
  const [inspectTarget, setInspectTarget] = useState<{ archivePath: string; tab: ArchiveInspectTab } | null>(null);
  const [expandedModelOpen, setExpandedModelOpen] = useState(false);
  const [nativeImportOpen, setNativeImportOpen] = useState(false);
  const [externalStudioTarget, setExternalStudioTarget] = useState<{
    sourcePath: string;
    itemId: string;
    displayName: string;
  } | null>(null);
  const [deployMode, setDeployMode] = useState<DeployTargetMode>("rpf9_rebuild");
  const [previewLod, setPreviewLod] = useState(0);
  const [installModSignal, setInstallModSignal] = useState(0);
  const [exportModSignal, setExportModSignal] = useState(0);
  const [maxNestedDepth, setMaxNestedDepth] = useState(8);
  const [dragActive, setDragActive] = useState(false);
  const [droppedDictPath, setDroppedDictPath] = useState<string | null>(null);

  const pendingBookmarkEntryRef = useRef<string | null>(null);
  const [requestedTextureIndex, setRequestedTextureIndex] = useState<number | null>(null);
  const [requestedTextureNonce, setRequestedTextureNonce] = useState(0);
  const pendingTextureJumpRef = useRef<{ key: string; offset: number; index: number } | null>(null);
  const skipNextAutoSelectArchiveRef = useRef<string | null>(null);
  const {
    favorites,
    recents,
    isFavorite,
    toggleFavorite,
    removeFavorite,
    recordRecent,
  } = useBookmarks(activeProfile?.id ?? null);

  const activeTextureIndexRef = useRef(0);
  const textureAutoResizeRef = useRef(false);
  const activeAudioStreamRef = useRef(0);

  const [progress, setProgress] = useState<IndexProgress | null>(null);
  const [harvestOpen, setHarvestOpen] = useState(false);
  const [retailDiagOpen, setRetailDiagOpen] = useState(false);
  const [harvestProgress, setHarvestProgress] = useState<HarvestProgress | null>(null);
  const [batchProgress, setBatchProgress] = useState<BatchExtractProgress | null>(null);
  const [editState, setEditState] = useState<ChangeSetState>({
    edit_mode_enabled: false,
    changes: [],
  });
  const [mods, setMods] = useState<InstalledMod[]>([]);
  const [preflight, setPreflight] = useState<DeployPreflight | null>(null);
  const [receipts, setReceipts] = useState<DeployReceipt[]>([]);
  const [toasts, setToasts] = useState<ToastMessage[]>([]);
  const [autoUpdateEnabled, setAutoUpdateEnabled] = useState<boolean>(() => {
    try {
      const saved = window.localStorage.getItem(AUTO_UPDATE_STORAGE_KEY);
      return saved === null ? true : saved === "true";
    } catch {
      return true;
    }
  });
  const [researchMode, setResearchMode] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem(RESEARCH_MODE_STORAGE_KEY) === "true";
    } catch {
      return false;
    }
  });
  const [pendingUpdate, setPendingUpdate] = useState<PendingUpdate | null>(null);
  const [applyingUpdate, setApplyingUpdate] = useState(false);

  const pushToast = useCallback((kind: ToastMessage["kind"], text: string) => {
    const id = Date.now() + Math.random();
    setToasts((prev) => [...prev.slice(-3), { id, kind, text }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((item) => item.id !== id));
    }, 4500);
  }, []);

  const refreshKeySourceStatus = useCallback(async (profileId: string) => {
    try {
      const status = await viceviApi.getKeySourceStatus(profileId);
      setKeySourceStatus(status);
    } catch {
      setKeySourceStatus(null);
    }
  }, []);

  const openSettings = useCallback((focus: "dict" | "updates" | null = null) => {
    setSettingsInitialFocus(focus);
    setSettingsOpen(true);
  }, []);

  const handleToggleAutoUpdate = useCallback((enabled: boolean) => {
    setAutoUpdateEnabled(enabled);
    try {
      window.localStorage.setItem(AUTO_UPDATE_STORAGE_KEY, enabled ? "true" : "false");
    } catch {
      // ignore restricted storage
    }
  }, []);

  const handleToggleResearchMode = useCallback((enabled: boolean) => {
    setResearchMode(enabled);
    try {
      window.localStorage.setItem(RESEARCH_MODE_STORAGE_KEY, enabled ? "true" : "false");
    } catch {
      // ignore restricted storage
    }
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    void viceviApi
      .onHarvestProgress((profileId, prog) => {
        if (!activeProfile || profileId !== activeProfile.id) return;
        setHarvestProgress(prog);
        if (prog.finished && prog.entries_updated > 0 && selectedArchivePath) {
          void viceviApi
            .listArchiveEntriesPaged(
              activeProfile.id,
              selectedArchivePath,
              PAGE_SIZE,
              0,
              sortBy,
              sortDir
            )
            .then((page) => {
              setEntries(page.items);
              setTotalInArchive(page.total_in_archive);
              setHasMore(page.has_more);
            })
            .catch(() => {});
        }
      })
      .then((fn) => {
        unlisten = fn;
      });
    return () => {
      unlisten?.();
    };
  }, [activeProfile, selectedArchivePath, sortBy, sortDir]);

  const handleAutoCheckAndDownload = useCallback(async () => {
    const outcome = await viceviApi.autoCheckAndDownloadUpdate();
    if (outcome.pending) {
      setPendingUpdate(outcome.pending);
    } else if (outcome.status === "up_to_date") {
      setPendingUpdate(null);
    }
    return outcome;
  }, []);

  const handleApplyPendingUpdate = useCallback(async () => {
    if (!pendingUpdate || applyingUpdate) return;
    setApplyingUpdate(true);
    try {
      const res = await viceviApi.applyUpdateAndRestart(
        pendingUpdate.file_path,
        pendingUpdate.sha256
      );
      if (res.restarting) {
        pushToast("success", t("update.applyingToast"));
        if (!isTauriRuntime()) {
          window.setTimeout(() => setApplyingUpdate(false), 1200);
        }
      } else {
        pushToast("success", t("update.openedPkgToast"));
        setPendingUpdate(null);
        setApplyingUpdate(false);
      }
    } catch (err) {
      pushToast("error", `${t("update.applyFailedToast")} ${String(err)}`);
      setApplyingUpdate(false);
    }
  }, [pendingUpdate, applyingUpdate, pushToast, t]);

  const refreshProfileData = useCallback(
    async (profile: GameProfile) => {
      try {
        setMaxNestedDepth(profile.max_nested_depth ?? 8);
        const [archList, editWs, modList, pf, recList, status, keyStatus] = await Promise.all([
          viceviApi.listArchives(profile.id).catch(() => []),
          viceviApi.getEditWorkspace(profile.id).catch(() => ({ edit_mode_enabled: false, changes: [] })),
          viceviApi.listMods(profile.id).catch(() => []),
          viceviApi.checkDeploy(profile.id, deployMode).catch(() => null),
          viceviApi.listDeployReceipts(profile.id).catch(() => []),
          viceviApi.getIndexStatus(profile.id).catch(() => null),
          viceviApi.getKeySourceStatus(profile.id).catch(() => null),
        ]);
        setArchives(archList);
        setEditState(editWs);
        setMods(modList);
        setPreflight(pf);
        setReceipts(recList);
        setKeySourceStatus(keyStatus);
        if (status) setProgress(status);

        const defaultArch =
          archList.find((a) => a.virtual_path.endsWith("vehicles.rpf"))?.virtual_path ??
          archList[0]?.virtual_path ??
          null;
        setSelectedArchivePath(defaultArch);
        setCurrentFolderPath("");
        if (defaultArch) {
          setNavHistory([{ archivePath: defaultArch, folderPath: "" }]);
          setHistoryIndex(0);
        } else {
          setNavHistory([]);
          setHistoryIndex(-1);
        }
      } catch (err) {
        pushToast("error", `${t("toast.loadProfileFailed")} ${String(err)}`);
      }
    },
    [pushToast, t]
  );

  const loadProfilesAndDetect = useCallback(async () => {
    try {
      const [store, found] = await Promise.all([
        viceviApi.getProfiles(),
        viceviApi.detectInstallations().catch(() => []),
      ]);
      setProfiles(store.profiles);
      setDetected(found);

      const vMap: Record<string, ProfileValidation> = {};
      await Promise.all(
        store.profiles.map(async (p) => {
          vMap[p.id] = await viceviApi.validateProfile(p.id);
        })
      );
      setValidations(vMap);

      const active =
        store.profiles.find((p) => p.id === store.last_active_profile_id) ??
        store.profiles[0] ??
        null;
      if (active) {
        setActiveProfile(active);
        await refreshProfileData(active);
        if (isTauriRuntime() && vMap[active.id]?.status === "valid") {
          setView("explorer");
        }
      } else {
        setActiveProfile(null);
        setKeySourceStatus(null);
      }
    } catch (err) {
      pushToast("error", `${t("toast.initFailed")} ${String(err)}`);
    }
  }, [pushToast, refreshProfileData, t]);

  useEffect(() => {
    void loadProfilesAndDetect();
    let unlistenIdx: (() => void) | undefined;
    let unlistenBatch: (() => void) | undefined;
    viceviApi
      .onIndexProgress((p) => setProgress(p))
      .then((fn) => {
        unlistenIdx = fn;
      })
      .catch(() => {});
    viceviApi
      .onBatchExtractProgress((bp) => {
        setBatchProgress(bp);
        if (bp.done >= bp.total) {
          window.setTimeout(() => setBatchProgress(null), 1600);
        }
      })
      .then((fn) => {
        unlistenBatch = fn;
      })
      .catch(() => {});
    return () => {
      unlistenIdx?.();
      unlistenBatch?.();
    };
  }, [loadProfilesAndDetect]);

  useEffect(() => {
    let active = true;
    let unlistenUpdate: (() => void) | undefined;

    viceviApi
      .onUpdateReady((pending) => {
        if (active) setPendingUpdate(pending);
      })
      .then((fn) => {
        unlistenUpdate = fn;
      })
      .catch(() => {});

    viceviApi
      .getPendingUpdate()
      .then((pending) => {
        if (active && pending) setPendingUpdate(pending);
      })
      .catch(() => {});

    let timer: number | undefined;
    if (autoUpdateEnabled) {
      const delayMs = isTauriRuntime() ? 3000 : 200;
      timer = window.setTimeout(() => {
        viceviApi
          .autoCheckAndDownloadUpdate()
          .then((outcome) => {
            if (!active) return;
            if (outcome.pending) {
              setPendingUpdate(outcome.pending);
            } else if (outcome.status === "up_to_date") {
              setPendingUpdate(null);
            }
          })
          .catch(() => {
            // Silent failure on startup
          });
      }, delayMs);
    }

    return () => {
      active = false;
      if (timer !== undefined) window.clearTimeout(timer);
      unlistenUpdate?.();
    };
  }, [autoUpdateEnabled]);

  useEffect(() => {
    if (!activeProfile || !selectedArchivePath) {
      setEntries([]);
      setTotalInArchive(0);
      setHasMore(false);
      setSelectedEntry(null);
      setSelectedEntryIds(new Set());
      setPreview(null);
      return;
    }
    let cancelled = false;
    viceviApi
      .listArchiveEntriesPaged(activeProfile.id, selectedArchivePath, PAGE_SIZE, 0, sortBy, sortDir)
      .then((page) => {
        if (cancelled) return;
        setEntries(page.items);
        setTotalInArchive(page.total_in_archive);
        setHasMore(page.has_more);
        if (skipNextAutoSelectArchiveRef.current === selectedArchivePath) {
          skipNextAutoSelectArchiveRef.current = null;
          return;
        }
        const first = page.items[0] ?? null;
        setSelectedEntry(first);
        setSelectedEntryIds(first ? new Set([first.id]) : new Set());
        lastClickedEntryIdRef.current = first?.id ?? null;
      })
      .catch((err) => {
        if (!cancelled) pushToast("error", `${t("toast.entryLoadFailed")} ${String(err)}`);
      });
    return () => {
      cancelled = true;
    };
  }, [activeProfile, selectedArchivePath, sortBy, sortDir, pushToast, t]);

  const handleLoadMore = useCallback(async () => {
    if (!activeProfile || !selectedArchivePath || loadingMore || !hasMore) return;
    setLoadingMore(true);
    try {
      const page = await viceviApi.listArchiveEntriesPaged(
        activeProfile.id,
        selectedArchivePath,
        PAGE_SIZE,
        entries.length,
        sortBy,
        sortDir
      );
      setEntries((prev) => [...prev, ...page.items]);
      setTotalInArchive(page.total_in_archive);
      setHasMore(page.has_more);
    } catch (err) {
      pushToast("error", `${t("toast.entryLoadFailed")} ${String(err)}`);
    } finally {
      setLoadingMore(false);
    }
  }, [activeProfile, selectedArchivePath, loadingMore, hasMore, entries.length, sortBy, sortDir, pushToast, t]);

  const handleChangeSort = useCallback((field: EntrySortField) => {
    setSortBy((prevField) => {
      if (prevField === field) {
        setSortDir((d) => (d === "asc" ? "desc" : "asc"));
        return prevField;
      }
      setSortDir("asc");
      return field;
    });
  }, []);

  const loadPreview = useCallback(
    async (entry: EntryRow | null, hexOffset = 0, textureOffset?: number, lodIndex = 0) => {
      if (!activeProfile || !entry) {
        setPreview(null);
        return;
      }
      setPreviewLoading(true);
      try {
        const res = await viceviApi.previewEntry(
          activeProfile.id,
          entry.archive_path,
          entry.name64_hex,
          entry.type_id,
          hexOffset,
          false,
          textureOffset,
          textureOffset !== undefined ? 64 : undefined,
          lodIndex
        );
        setPreview(res);
      } catch (err) {
        pushToast("error", `${t("toast.previewFailed")} ${String(err)}`);
        setPreview(null);
      } finally {
        setPreviewLoading(false);
      }
    },
    [activeProfile, pushToast, t]
  );

  useEffect(() => {
    const key = selectedEntry
      ? `${selectedEntry.archive_path}::${selectedEntry.name64_hex}::${selectedEntry.type_id}`
      : null;
    if (selectedEntry && pendingTextureJumpRef.current && pendingTextureJumpRef.current.key === key) {
      const pending = pendingTextureJumpRef.current;
      pendingTextureJumpRef.current = null;
      setPreviewLod(0);
      void loadPreview(selectedEntry, 0, pending.offset, 0);
      setRequestedTextureIndex(pending.index);
      setRequestedTextureNonce((n) => n + 1);
      return;
    }
    setPreviewLod(0);
    setRequestedTextureIndex(null);
    void loadPreview(selectedEntry, 0, undefined, 0);
  }, [selectedEntry, loadPreview]);

  const navigateLocation = useCallback(
    (archivePath: string, folderPath: string) => {
      const cleanFolder = folderPath.replace(/\\/g, "/").replace(/^\/+|\/+$/g, "");
      setSearchResult(null);
      setSearchHasMore(false);
      setSelectedArchivePath(archivePath);
      setCurrentFolderPath(cleanFolder);
      if (archivePath !== selectedArchivePath) {
        const label =
          archivePath === LOOSE_FILES_ARCHIVE
            ? t("explorer.looseFilesLabel")
            : archivePath.split("/").pop() || archivePath;
        recordRecent({
          key: archiveBookmarkKey(archivePath),
          kind: "archive",
          label,
          archivePath,
        });
      }
      setNavHistory((prevHist) => {
        const nextHist = prevHist.slice(0, historyIndex + 1);
        const top = nextHist[nextHist.length - 1];
        if (!top || top.archivePath !== archivePath || top.folderPath !== cleanFolder) {
          nextHist.push({ archivePath, folderPath: cleanFolder });
          setHistoryIndex(nextHist.length - 1);
        }
        return nextHist;
      });
    },
    [historyIndex, recordRecent, selectedArchivePath, t]
  );

  const navigateArchive = useCallback(
    (virtualPath: string) => {
      navigateLocation(virtualPath, "");
    },
    [navigateLocation]
  );

  const handleNavigateFolder = useCallback(
    (folderPath: string) => {
      if (!selectedArchivePath) return;
      navigateLocation(selectedArchivePath, folderPath);
    },
    [navigateLocation, selectedArchivePath]
  );

  const handleBack = useCallback(() => {
    if (historyIndex > 0) {
      const ni = historyIndex - 1;
      const loc = navHistory[ni];
      setHistoryIndex(ni);
      setSearchResult(null);
      setSearchHasMore(false);
      setSelectedArchivePath(loc.archivePath);
      setCurrentFolderPath(loc.folderPath);
    }
  }, [historyIndex, navHistory]);

  const handleForward = useCallback(() => {
    if (historyIndex >= 0 && historyIndex < navHistory.length - 1) {
      const ni = historyIndex + 1;
      const loc = navHistory[ni];
      setHistoryIndex(ni);
      setSearchResult(null);
      setSearchHasMore(false);
      setSelectedArchivePath(loc.archivePath);
      setCurrentFolderPath(loc.folderPath);
    }
  }, [historyIndex, navHistory]);

  const handleUp = useCallback(() => {
    if (!selectedArchivePath) return;
    if (currentFolderPath !== "") {
      handleNavigateFolder(parentFolderPath(currentFolderPath));
      return;
    }
    if (selectedArchivePath === LOOSE_FILES_ARCHIVE) return;
    const parts = selectedArchivePath.split("/");
    for (let i = parts.length - 1; i >= 1; i -= 1) {
      const parent = parts.slice(0, i).join("/");
      const match = archives.find((a) => a.virtual_path === parent);
      if (match) {
        navigateArchive(match.virtual_path);
        return;
      }
    }
  }, [selectedArchivePath, currentFolderPath, handleNavigateFolder, archives, navigateArchive]);

  useEffect(() => {
    const targetHash = pendingBookmarkEntryRef.current;
    if (!targetHash || entries.length === 0) return;
    const found = entries.find((e) => e.name64_hex === targetHash);
    if (found) {
      pendingBookmarkEntryRef.current = null;
      setSelectedEntry(found);
      setSelectedEntryIds(new Set([found.id]));
    }
  }, [entries]);

  const handleOpenBookmark = useCallback(
    (item: BookmarkItem) => {
      setView("explorer");
      if (item.kind === "entry" && item.entryName64Hex) {
        if (selectedArchivePath === item.archivePath) {
          const found = entries.find((e) => e.name64_hex === item.entryName64Hex);
          if (found) {
            setSelectedEntry(found);
            setSelectedEntryIds(new Set([found.id]));
            return;
          }
        }
        pendingBookmarkEntryRef.current = item.entryName64Hex;
      }
      navigateArchive(item.archivePath);
    },
    [entries, navigateArchive, selectedArchivePath]
  );

  const handleRevealInOs = useCallback(
    async (
      targetKind: "game_dir" | "mods_dir" | "archive" | "staged",
      archivePath?: string,
      entryName64Hex?: string,
      typeId?: number
    ) => {
      if (!activeProfile) return;
      try {
        const path = await viceviApi.revealInFileManager(
          activeProfile.id,
          targetKind,
          archivePath,
          entryName64Hex,
          typeId
        );
        pushToast("success", `${t("toast.revealed")} ${path}`);
      } catch (err) {
        pushToast("error", `${t("toast.revealFailed")} ${String(err)}`);
      }
    },
    [activeProfile, pushToast, t]
  );

  const handleCopyText = useCallback(
    async (value: string, label: string) => {
      try {
        await navigator.clipboard.writeText(value);
        pushToast("success", `${t("toast.copied")} ${label}: ${value}`);
      } catch {
        pushToast("warn", `${label}: ${value}`);
      }
    },
    [pushToast, t]
  );

  const handleOpenProfile = useCallback(
    async (profileId: string) => {
      try {
        setPreviewSandboxMode(false);
        const prof = await viceviApi.setActiveProfile(profileId);
        setActiveProfile(prof);
        await refreshProfileData(prof);
        setView("explorer");
        pushToast("success", `${t("toast.openedProfile")} ${prof.name}`);
      } catch (err) {
        pushToast("error", String(err));
      }
    },
    [refreshProfileData, pushToast, t]
  );

  const handleAddProfile = useCallback(
    async (name: string, gameDir: string, platform: PlatformKind) => {
      try {
        setPreviewSandboxMode(false);
        const prof = await viceviApi.addProfile(name, gameDir, platform);
        await loadProfilesAndDetect();
        setActiveProfile(prof);
        await refreshProfileData(prof);
        setView("explorer");
        pushToast("success", `${t("toast.addedProfile")} ${prof.name}`);
      } catch (err) {
        pushToast("error", String(err));
      }
    },
    [loadProfilesAndDetect, refreshProfileData, pushToast, t]
  );

  const handleRemoveProfile = useCallback(
    async (profileId: string, deleteData: boolean) => {
      try {
        await viceviApi.removeProfile(profileId, deleteData);
        pushToast("success", t("toast.profileDeleted"));
        await loadProfilesAndDetect();
      } catch (err) {
        pushToast("error", String(err));
      }
    },
    [loadProfilesAndDetect, pushToast, t]
  );

  const handleSaveProfileSettings = useCallback(
    async (settings: {
      externalTablesPath: string | null;
      externalKeysPath: string | null;
      bcpackTablesPath?: string | null;
      maxNestedDepth: number;
    }) => {
      if (!activeProfile) return;
      const updated = await viceviApi.updateProfileSettings(
        activeProfile.id,
        settings.externalTablesPath,
        settings.externalKeysPath,
        settings.maxNestedDepth,
        settings.bcpackTablesPath
      );
      setProfiles((prev) => prev.map((p) => (p.id === updated.id ? updated : p)));
      setActiveProfile(updated);
      setMaxNestedDepth(updated.max_nested_depth ?? settings.maxNestedDepth);
      await refreshKeySourceStatus(updated.id);
      pushToast("success", t("settings.settingsSaved"));
    },
    [activeProfile, refreshKeySourceStatus, pushToast, t]
  );

  const handleLoadBcpackTables = useCallback(async () => {
    if (!activeProfile) return;
    const chosen = await pickFileDialog("bcpack-tables.bin", [
      { name: "BCPack Tables", extensions: ["bin"] },
    ]);
    if (!chosen) return;
    try {
      const status = await viceviApi.setBcpackTablesPath(activeProfile.id, chosen);
      setKeySourceStatus(status);
      const updated: GameProfile = {
        ...activeProfile,
        bcpack_tables_path: chosen,
      };
      setProfiles((prev) => prev.map((p) => (p.id === updated.id ? updated : p)));
      setActiveProfile(updated);
      pushToast("success", t("toast.bcpackLoaded"));
      if (selectedEntry) {
        await loadPreview(selectedEntry, 0);
      }
    } catch (err) {
      pushToast("error", `${t("toast.bcpackFailed")} ${String(err)}`);
    }
  }, [activeProfile, selectedEntry, loadPreview, pushToast, t]);

  const handleSelectGameFolder = useCallback(async () => {
    const folder = await pickFolderDialog(t("menu.openGameFolder"));
    if (!folder) return;
    try {
      const seg = folder.split(/[\\/]/).filter(Boolean).pop() ?? "Installation";
      const prof = await viceviApi.addProfile(`GTA VI — ${seg}`, folder);
      await loadProfilesAndDetect();
      setActiveProfile(prof);
      setView("explorer");
      pushToast("success", t("toast.mountedScan"));
      await viceviApi.startIndex(prof.id, false, maxNestedDepth);
      await refreshProfileData(prof);
    } catch (err) {
      pushToast("error", `${t("toast.openFolderFailed")} ${String(err)}`);
    }
  }, [loadProfilesAndDetect, maxNestedDepth, refreshProfileData, pushToast, t]);

  const handleSkipOnboarding = useCallback(async () => {
    setActiveProfile(null);
    setKeySourceStatus(null);
    setArchives([]);
    setEntries([]);
    setSelectedEntry(null);
    setSelectedEntryIds(new Set());
    setPreview(null);
    setView("explorer");
    pushToast("warn", t("toast.noFolderWarn"));
  }, [pushToast, t]);

  const handleLaunchDevSandbox = useCallback(
    async (customDir?: string, reset = false) => {
      setPreviewSandboxMode(false);
      try {
        const prof = await viceviApi.launchDevSandbox(customDir, reset);
        await loadProfilesAndDetect();
        setActiveProfile(prof);
        await refreshProfileData(prof);
        setView("explorer");
        pushToast("success", t("toast.sandboxReady"));
      } catch (err) {
        pushToast("error", `${t("toast.sandboxFailed")} ${String(err)}`);
      }
    },
    [loadProfilesAndDetect, refreshProfileData, pushToast, t]
  );

  const handleRelinkProfile = useCallback(
    async (profileId: string, newDir: string) => {
      try {
        const updated = await viceviApi.relinkProfile(profileId, newDir);
        const v = await viceviApi.validateProfile(updated.id);
        setProfiles((prev) => prev.map((p) => (p.id === updated.id ? updated : p)));
        setValidations((prev) => ({ ...prev, [updated.id]: v }));
        if (activeProfile?.id === updated.id) {
          setActiveProfile(updated);
          await refreshKeySourceStatus(updated.id);
        }
        pushToast("success", `${t("toast.relinked")} ${newDir}`);
      } catch (err) {
        pushToast("error", String(err));
      }
    },
    [activeProfile, refreshKeySourceStatus, pushToast, t]
  );

  const handleStartIndex = useCallback(
    async (fullReindex = false) => {
      if (!activeProfile) return;
      try {
        const final = await viceviApi.startIndex(activeProfile.id, fullReindex, maxNestedDepth);
        setProgress(final);
        const archList = await viceviApi.listArchives(activeProfile.id);
        setArchives(archList);
        pushToast("success", `${t("toast.indexed")}: ${final.entries_indexed} / ${final.archives_done}`);
      } catch (err) {
        pushToast("error", `${t("toast.indexFailed")} ${String(err)}`);
      }
    },
    [activeProfile, maxNestedDepth, pushToast, t]
  );

  const runSearch = useCallback(
    async (offset = 0, filtersOverride?: SearchFilters) => {
      if (!activeProfile || view !== "explorer") return;
      const activeFilters = filtersOverride ?? searchFilters;
      const hasFilters = Boolean(
        activeFilters.extension.trim() || activeFilters.assetKind || activeFilters.specCoverage
      );
      if (!searchText.trim() && !hasFilters) {
        setSearchResult(null);
        setSearchHasMore(false);
        return;
      }
      if (offset > 0) setLoadingMore(true);
      try {
        const res = await viceviApi.searchEntries(activeProfile.id, {
          text: searchText.trim(),
          extension: activeFilters.extension.trim() || null,
          asset_kind: activeFilters.assetKind || null,
          spec_coverage: activeFilters.specCoverage || null,
          limit: SEARCH_PAGE_SIZE,
          offset,
          sort_by: sortBy,
          sort_dir: sortDir,
        });
        setSearchHasMore(res.items.length >= SEARCH_PAGE_SIZE);
        if (offset > 0) {
          setSearchResult((prev) =>
            prev
              ? {
                  ...res,
                  items: [...prev.items, ...res.items],
                  total_returned: prev.items.length + res.items.length,
                }
              : res
          );
        } else {
          setSearchResult(res);
          const first = res.items[0] ?? null;
          setSelectedEntry(first);
          setSelectedEntryIds(first ? new Set([first.id]) : new Set());
        }
      } catch (err) {
        pushToast("error", `${t("toast.searchFailed")} ${String(err)}`);
      } finally {
        if (offset > 0) setLoadingMore(false);
      }
    },
    [activeProfile, view, searchText, searchFilters, sortBy, sortDir, pushToast, t]
  );

  const handleSearchSubmit = useCallback(() => {
    void runSearch(0);
  }, [runSearch]);

  const handleToggleEditMode = useCallback(async () => {
    if (!activeProfile) return;
    const next = !editState.edit_mode_enabled;
    try {
      const ws = await viceviApi.setEditMode(activeProfile.id, next);
      setEditState(ws);
      pushToast(next ? "warn" : "success", next ? t("toast.editOn") : t("toast.editOff"));
    } catch (err) {
      pushToast("error", String(err));
    }
  }, [activeProfile, editState.edit_mode_enabled, pushToast, t]);

  const handleSelectEntry = useCallback(
    (entry: EntryRow, opts?: { ctrl?: boolean; shift?: boolean; visible?: EntryRow[] }) => {
      setSelectedEntry(entry);
      if (opts?.shift && opts.visible && lastClickedEntryIdRef.current !== null) {
        const idxA = opts.visible.findIndex((e) => e.id === lastClickedEntryIdRef.current);
        const idxB = opts.visible.findIndex((e) => e.id === entry.id);
        if (idxA !== -1 && idxB !== -1) {
          const [lo, hi] = idxA < idxB ? [idxA, idxB] : [idxB, idxA];
          setSelectedEntryIds((prev) => {
            const next = new Set(prev);
            for (let i = lo; i <= hi; i += 1) next.add(opts.visible![i].id);
            return next;
          });
          return;
        }
      }
      if (opts?.ctrl) {
        setSelectedEntryIds((prev) => {
          const next = new Set(prev);
          if (next.has(entry.id)) next.delete(entry.id);
          else next.add(entry.id);
          return next;
        });
        lastClickedEntryIdRef.current = entry.id;
        return;
      }
      setSelectedEntryIds(new Set([entry.id]));
      lastClickedEntryIdRef.current = entry.id;
    },
    []
  );

  const handleToggleSelectAll = useCallback((visible: EntryRow[]) => {
    setSelectedEntryIds((prev) => {
      const allSelected = visible.length > 0 && visible.every((e) => prev.has(e.id));
      if (allSelected) return new Set();
      return new Set(visible.map((e) => e.id));
    });
  }, []);

  const handleBatchExtract = useCallback(
    async (itemsToExtract: EntryRow[]) => {
      if (!activeProfile || itemsToExtract.length === 0) return;
      const destDir = await pickFolderDialog(
        t("explorer.extractSelected"),
        `${activeProfile.game_dir}/extracted`
      );
      if (!destDir) return;
      try {
        const res = await viceviApi.batchExtractEntries(
          activeProfile.id,
          itemsToExtract.map((e) => ({
            archive_virtual_path: e.archive_path,
            entry_name64_hex: e.name64_hex,
            type_id: e.type_id,
            relative_path: e.display_name,
          })),
          destDir
        );
        if (res.errors.length > 0) {
          pushToast(
            "warn",
            `${t("toast.extracted")} ${res.extracted}/${itemsToExtract.length} (${res.errors.length})`
          );
        } else {
          pushToast("success", `${t("toast.extracted")} ${res.extracted} → ${res.dest_dir}`);
        }
      } catch (err) {
        pushToast("error", `${t("toast.batchFailed")} ${String(err)}`);
      }
    },
    [activeProfile, pushToast, t]
  );

  const handleExtract = useCallback(async () => {
    if (!activeProfile) return;
    const pool = searchResult ? searchResult.items : entries;
    const multi = pool.filter((e) => selectedEntryIds.has(e.id));
    if (multi.length > 1) {
      await handleBatchExtract(multi);
      return;
    }
    if (!selectedEntry) return;
    try {
      const chosen = await saveFileDialog(
        selectedEntry.display_name,
        `${activeProfile.game_dir}/extracted/${selectedEntry.display_name}`
      );
      if (!chosen) return;
      const res = await viceviApi.extractEntryToFile(
        activeProfile.id,
        selectedEntry.archive_path,
        selectedEntry.name64_hex,
        selectedEntry.type_id,
        chosen
      );
      pushToast("success", `${t("toast.extracted")} ${selectedEntry.display_name} (${res.bytes_written} B)`);
    } catch (err) {
      pushToast("error", `${t("toast.extractFailed")} ${String(err)}`);
    }
  }, [activeProfile, searchResult, entries, selectedEntryIds, selectedEntry, handleBatchExtract, pushToast, t]);

  const handleExportTextureDds = useCallback(
    async (textureIndex: number) => {
      if (!activeProfile || !selectedEntry) return;
      try {
        const bin = await viceviApi.exportTextureDds(
          activeProfile.id,
          selectedEntry.archive_path,
          selectedEntry.name64_hex,
          selectedEntry.type_id,
          textureIndex
        );
        triggerDownloadBase64(bin.data_base64, bin.filename, bin.mime);
        pushToast("success", `${t("toast.exportedDds")} ${bin.filename}`);
      } catch (err) {
        pushToast("error", `${t("toast.ddsFailed")} ${String(err)}`);
      }
    },
    [activeProfile, selectedEntry, pushToast, t]
  );

  const handleReplaceTexture = useCallback(
    async (textureIndex: number, sourceFilePath: string, allowAutoResize: boolean) => {
      if (!activeProfile || !selectedEntry) return;
      try {
        const res = await viceviApi.stageTextureReplace(
          activeProfile.id,
          selectedEntry.archive_path,
          selectedEntry.display_name,
          selectedEntry.name64_hex,
          selectedEntry.type_id,
          textureIndex,
          sourceFilePath,
          allowAutoResize
        );
        setEditState(await viceviApi.getEditWorkspace(activeProfile.id));
        await loadPreview(selectedEntry, 0);
        pushToast(res.auto_enabled_edit_mode ? "warn" : "success", res.auto_enabled_edit_mode ? t("toast.stagedAuto") : t("toast.stagedOk"));
        if (res.warning) pushToast("warn", res.warning);
      } catch (err) {
        pushToast("error", String(err));
      }
    },
    [activeProfile, selectedEntry, loadPreview, pushToast, t]
  );

  const handleLoadTextureMip = useCallback(
    async (textureIndex: number, mipLevel: number): Promise<TextureMipPreview> => {
      if (!activeProfile || !selectedEntry) {
        throw new Error("No entry selected");
      }
      return viceviApi.previewTextureMip(
        activeProfile.id,
        selectedEntry.archive_path,
        selectedEntry.name64_hex,
        selectedEntry.type_id,
        textureIndex,
        mipLevel,
        false
      );
    },
    [activeProfile, selectedEntry]
  );

  const handleExportAllTextures = useCallback(
    async (format: "png" | "dds") => {
      if (!activeProfile || !selectedEntry) return;
      const destDir = await pickFolderDialog(t("tex.exportAllTitle"));
      if (!destDir) return;
      try {
        const res = await viceviApi.exportAllTextures(
          activeProfile.id,
          selectedEntry.archive_path,
          selectedEntry.name64_hex,
          selectedEntry.type_id,
          format,
          destDir
        );
        pushToast(
          res.failed > 0 ? "warn" : "success",
          `${t("toast.exportAllDone")} ${res.exported} (${res.failed} err)`
        );
      } catch (err) {
        pushToast("error", `${t("toast.ddsFailed")} ${String(err)}`);
      }
    },
    [activeProfile, selectedEntry, pushToast, t]
  );

  const handleAddZtdTexture = useCallback(
    async (
      name: string,
      sourceFilePath: string,
      targetDxgi?: number,
      generateMips?: boolean
    ) => {
      if (!activeProfile || !selectedEntry) return;
      try {
        const res = await viceviApi.stageZtdAddTexture(
          activeProfile.id,
          selectedEntry.archive_path,
          selectedEntry.display_name,
          selectedEntry.name64_hex,
          selectedEntry.type_id,
          name,
          sourceFilePath,
          targetDxgi,
          generateMips ?? false
        );
        setEditState(await viceviApi.getEditWorkspace(activeProfile.id));
        await loadPreview(selectedEntry, 0);
        pushToast(
          res.auto_enabled_edit_mode ? "warn" : "success",
          res.auto_enabled_edit_mode ? t("toast.stagedAuto") : t("toast.stagedOk")
        );
        if (res.warning) pushToast("warn", res.warning);
      } catch (err) {
        pushToast("error", String(err));
      }
    },
    [activeProfile, selectedEntry, loadPreview, pushToast, t]
  );

  const handleRemoveZtdTexture = useCallback(
    async (textureIndex: number) => {
      if (!activeProfile || !selectedEntry) return;
      try {
        const res = await viceviApi.stageZtdRemoveTexture(
          activeProfile.id,
          selectedEntry.archive_path,
          selectedEntry.display_name,
          selectedEntry.name64_hex,
          selectedEntry.type_id,
          textureIndex
        );
        setEditState(await viceviApi.getEditWorkspace(activeProfile.id));
        await loadPreview(selectedEntry, 0);
        pushToast(
          res.auto_enabled_edit_mode ? "warn" : "success",
          res.auto_enabled_edit_mode ? t("toast.stagedAuto") : t("toast.stagedOk")
        );
        if (res.warning) pushToast("warn", res.warning);
      } catch (err) {
        pushToast("error", String(err));
      }
    },
    [activeProfile, selectedEntry, loadPreview, pushToast, t]
  );

  const handleJumpToLinkedTexture = useCallback(
    async (link: StudioTextureLink) => {
      if (!activeProfile || !link.archive_path || !link.entry_name64_hex) return;
      try {
        const target = await viceviApi.findEntry(
          activeProfile.id,
          link.archive_path,
          link.entry_name64_hex,
          link.entry_type_id
        );
        if (!target) {
          pushToast("warn", t("toast.textureLinkNotFound"));
          return;
        }
        const texIdx = link.texture_index ?? 0;
        const pageOffset = Math.floor(texIdx / 64) * 64;
        const key = `${target.archive_path}::${target.name64_hex}::${target.type_id}`;
        setExpandedModelOpen(false);
        setView("explorer");
        setRightPaneOpen(true);

        const isAlreadySelected =
          selectedEntry &&
          selectedEntry.archive_path === target.archive_path &&
          selectedEntry.name64_hex === target.name64_hex &&
          selectedEntry.type_id === target.type_id;

        if (isAlreadySelected) {
          void loadPreview(target, 0, pageOffset, 0);
          setRequestedTextureIndex(texIdx);
          setRequestedTextureNonce((n) => n + 1);
        } else {
          pendingTextureJumpRef.current = { key, offset: pageOffset, index: texIdx };
          if (selectedArchivePath !== target.archive_path) {
            skipNextAutoSelectArchiveRef.current = target.archive_path;
            navigateArchive(target.archive_path);
          }
          setSelectedEntry(target);
          setSelectedEntryIds(new Set([target.id]));
        }
      } catch (err) {
        pushToast("error", String(err));
      }
    },
    [activeProfile, selectedEntry, selectedArchivePath, loadPreview, navigateArchive, pushToast, t]
  );

  const handleReplaceLinkedTexture = useCallback(
    async (link: StudioTextureLink): Promise<boolean> => {
      if (!activeProfile || !link.archive_path || !link.entry_name64_hex) return false;
      const sourceFile = await pickFileDialog(t("studio.replaceTexture"), [
        { name: "Textures", extensions: ["png", "dds"] },
      ]);
      if (!sourceFile) return false;
      try {
        const res = await viceviApi.stageTextureReplace(
          activeProfile.id,
          link.archive_path,
          link.entry_display_name ?? link.texture_name,
          link.entry_name64_hex,
          link.entry_type_id ?? 5,
          link.texture_index ?? 0,
          sourceFile,
          true
        );
        setEditState(await viceviApi.getEditWorkspace(activeProfile.id));
        pushToast(
          res.auto_enabled_edit_mode ? "warn" : "success",
          res.auto_enabled_edit_mode ? t("toast.stagedAuto") : t("toast.stagedOk")
        );
        if (res.warning) pushToast("warn", res.warning);
        return true;
      } catch (err) {
        pushToast("error", String(err));
        return false;
      }
    },
    [activeProfile, pushToast, t]
  );

  const handleExportAllAudioStreams = useCallback(async () => {
    if (!activeProfile || !selectedEntry) return;
    const destDir = await pickFolderDialog(t("audio.exportAllTitle"));
    if (!destDir) return;
    try {
      const res = await viceviApi.exportAllAudioStreams(
        activeProfile.id,
        selectedEntry.archive_path,
        selectedEntry.name64_hex,
        selectedEntry.type_id,
        destDir
      );
      pushToast(
        res.failed > 0 ? "warn" : "success",
        `${t("toast.exportAllAudioDone")} ${res.exported} (${res.failed} err${res.skipped > 0 ? `, ${res.skipped} skip` : ""})`
      );
    } catch (err) {
      pushToast("error", `${t("toast.exportAllAudioFailed")} ${String(err)}`);
    }
  }, [activeProfile, selectedEntry, pushToast, t]);

  const handleReplaceAudioWav = useCallback(
    async (streamIndex: number, wavFilePath: string) => {
      if (!activeProfile || !selectedEntry) return;
      try {
        const res = await viceviApi.stageAudioReplace(
          activeProfile.id,
          selectedEntry.archive_path,
          selectedEntry.display_name,
          selectedEntry.name64_hex,
          selectedEntry.type_id,
          streamIndex,
          wavFilePath
        );
        setEditState(await viceviApi.getEditWorkspace(activeProfile.id));
        await loadPreview(selectedEntry, 0);
        pushToast(res.auto_enabled_edit_mode ? "warn" : "success", res.auto_enabled_edit_mode ? t("toast.stagedAuto") : t("toast.stagedOk"));
      } catch (err) {
        pushToast("error", String(err));
      }
    },
    [activeProfile, selectedEntry, loadPreview, pushToast, t]
  );

  const handleReplaceRawBin = useCallback(
    async (binFilePath: string) => {
      if (!activeProfile || !selectedEntry) return;
      try {
        const res = await viceviApi.stageRawReplace(
          activeProfile.id,
          selectedEntry.archive_path,
          selectedEntry.display_name,
          selectedEntry.name64_hex,
          selectedEntry.type_id,
          binFilePath
        );
        setEditState(await viceviApi.getEditWorkspace(activeProfile.id));
        await loadPreview(selectedEntry, 0);
        pushToast(res.auto_enabled_edit_mode ? "warn" : "success", res.auto_enabled_edit_mode ? t("toast.stagedAuto") : t("toast.stagedOk"));
      } catch (err) {
        pushToast("error", String(err));
      }
    },
    [activeProfile, selectedEntry, loadPreview, pushToast, t]
  );

  const handleStageTextEdit = async (newText: string) => {
    if (!activeProfile || !selectedEntry) return;
    try {
      await viceviApi.stageTextEdit(
        activeProfile.id,
        selectedEntry.archive_path,
        selectedEntry.display_name,
        selectedEntry.name64_hex,
        selectedEntry.type_id,
        newText
      );
      const ws = await viceviApi.getEditWorkspace(activeProfile.id);
      setEditState(ws);
      await loadPreview(selectedEntry, 0);
      pushToast("success", t("toast.stagedOk"));
    } catch (err) {
      pushToast("error", String(err));
    }
  };

  const handleRevertChange = async (archiveRelPath: string, changeId: string) => {
    if (!activeProfile) return;
    try {
      await viceviApi.revertStagedChange(activeProfile.id, archiveRelPath, changeId);
      setEditState(await viceviApi.getEditWorkspace(activeProfile.id));
      await loadPreview(selectedEntry, 0);
      pushToast("success", t("toast.reverted"));
    } catch (err) {
      pushToast("error", String(err));
    }
  };

  const handleRevertAll = useCallback(async () => {
    if (!activeProfile) return;
    try {
      const ws = await viceviApi.revertAllStagedChanges(activeProfile.id);
      setEditState(ws);
      await loadPreview(selectedEntry, 0);
      pushToast("success", t("toast.revertedAll"));
    } catch (err) {
      pushToast("error", String(err));
    }
  }, [activeProfile, loadPreview, selectedEntry, pushToast, t]);

  const handleExportAsMod = async (
    modName: string,
    version: string,
    description: string,
    outDir: string,
    installIntoManager: boolean,
    preferStructural: boolean
  ) => {
    if (!activeProfile) return;
    try {
      const res = await viceviApi.exportStagedAsMod(
        activeProfile.id,
        modName,
        version,
        description,
        outDir,
        installIntoManager,
        preferStructural
      );
      setMods(await viceviApi.listMods(activeProfile.id));
      setPreflight(await viceviApi.checkDeploy(activeProfile.id, deployMode));
      pushToast(
        "success",
        `${t("toast.exportedMod")} ${res.out_dir} (${res.structural_patches} ${t("explorer.structuralCount")}, ${res.binary_patches} ${t("explorer.binaryCount")})`
      );
    } catch (err) {
      pushToast("error", String(err));
    }
  };

  const handleRenameLabel = async (newLabel: string) => {
    if (!activeProfile || !selectedEntry) return;
    try {
      await viceviApi.setCustomLabel(
        activeProfile.id,
        selectedEntry.name64_hex,
        selectedEntry.joaat_hex,
        newLabel
      );
      setEntries((prev) =>
        prev.map((e) =>
          e.id === selectedEntry.id
            ? { ...e, display_name: newLabel, name_source: "custom_label" }
            : e
        )
      );
      setSelectedEntry((prev) =>
        prev ? { ...prev, display_name: newLabel, name_source: "custom_label" } : null
      );
      pushToast("success", `${t("toast.savedLabel")} ${newLabel}`);
    } catch (err) {
      pushToast("error", String(err));
    }
  };

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const inInput =
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable);
      const ctrl = e.ctrlKey || e.metaKey;
      const modalOpen =
        shortcutsOpen ||
        aboutOpen ||
        expandedModelOpen ||
        settingsOpen ||
        !!diffTarget ||
        !!inspectTarget ||
        harvestOpen ||
        retailDiagOpen ||
        nativeImportOpen ||
        !!externalStudioTarget;

      if (e.key === "Escape") {
        if (shortcutsOpen) {
          e.preventDefault();
          setShortcutsOpen(false);
        } else if (aboutOpen) {
          e.preventDefault();
          setAboutOpen(false);
        } else if (expandedModelOpen) {
          e.preventDefault();
          setExpandedModelOpen(false);
        }
        return;
      }

      if (!inInput && !modalOpen && view === "explorer" && activeProfile) {
        if (e.altKey && e.key === "ArrowLeft") {
          e.preventDefault();
          handleBack();
          return;
        }
        if (e.altKey && e.key === "ArrowRight") {
          e.preventDefault();
          handleForward();
          return;
        }
        if ((e.altKey && e.key === "ArrowUp") || (e.key === "Backspace" && !ctrl && !e.shiftKey)) {
          e.preventDefault();
          handleUp();
          return;
        }
      }

      if (ctrl && e.key.toLowerCase() === "o") {
        e.preventDefault();
        void handleSelectGameFolder();
      } else if (ctrl && e.shiftKey && e.key.toLowerCase() === "p") {
        e.preventDefault();
        openSettings(null);
      } else if (ctrl && e.key === ",") {
        e.preventDefault();
        openSettings(null);
      } else if (e.key === "F6" && activeProfile) {
        e.preventDefault();
        void handleToggleEditMode();
      } else if (e.key === "F5" && activeProfile) {
        e.preventDefault();
        void handleStartIndex(false);
      } else if (ctrl && e.key === "1") {
        e.preventDefault();
        setView("explorer");
      } else if (ctrl && e.key === "2" && activeProfile) {
        e.preventDefault();
        setView("mods");
      } else if (ctrl && e.key.toLowerCase() === "i" && activeProfile) {
        e.preventDefault();
        setRightPaneOpen((v) => !v);
      } else if (ctrl && e.key.toLowerCase() === "a" && !inInput && view === "explorer" && activeProfile) {
        e.preventDefault();
        const pool = searchResult ? searchResult.items : entries;
        setSelectedEntryIds(new Set(pool.map((x) => x.id)));
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    activeProfile,
    view,
    searchResult,
    entries,
    shortcutsOpen,
    aboutOpen,
    expandedModelOpen,
    settingsOpen,
    diffTarget,
    inspectTarget,
    harvestOpen,
    retailDiagOpen,
    nativeImportOpen,
    externalStudioTarget,
    handleBack,
    handleForward,
    handleUp,
    handleSelectGameFolder,
    handleToggleEditMode,
    handleStartIndex,
    openSettings,
  ]);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent(async (event) => {
        if (event.payload.type === "over" || event.payload.type === "enter") {
          setDragActive(true);
        } else if (event.payload.type === "leave") {
          setDragActive(false);
        } else if (event.payload.type === "drop") {
          setDragActive(false);
          const dropped = event.payload.paths?.[0];
          if (!dropped || !activeProfile) return;
          const lower = dropped.toLowerCase();
          if (lower.endsWith(".zip")) {
            try {
              const mod = await viceviApi.installModPackage(activeProfile.id, dropped);
              setMods(await viceviApi.listMods(activeProfile.id));
              setPreflight(await viceviApi.checkDeploy(activeProfile.id, deployMode));
              pushToast("success", `${t("toast.installedMod")} ${mod.name}`);
            } catch (err) {
              pushToast("error", String(err));
            }
          } else if (
            lower.endsWith(".txt") ||
            lower.endsWith(".csv") ||
            lower.endsWith(".tsv") ||
            lower.endsWith(".gz")
          ) {
            setDroppedDictPath(dropped);
            try {
              const stats = await viceviApi.importNameDictionary(activeProfile.id, dropped);
              pushToast("success", `${t("toast.dictImported")} (+${stats.entries_added}, ${stats.entries_updated ?? 0})`);
            } catch (err) {
              pushToast("error", `${t("toast.dictFailed")} ${String(err)}`);
            }
          } else if ((lower.endsWith(".png") || lower.endsWith(".dds")) && preview?.payload.type === "textures") {
            await handleReplaceTexture(
              activeTextureIndexRef.current,
              dropped,
              textureAutoResizeRef.current
            );
          } else if (lower.endsWith(".wav") && preview?.payload.type === "audio") {
            await handleReplaceAudioWav(activeAudioStreamRef.current, dropped);
          }
        }
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      unlisten?.();
    };
  }, [activeProfile, preview, handleReplaceTexture, handleReplaceAudioWav, pushToast, t]);

  const breadcrumbs = useMemo<BreadcrumbSegment[]>(() => {
    if (!activeProfile) return [];
    if (view === "mods") {
      return [
        { label: "mods", kind: "folder", archivePath: "", folderPath: "" },
        { label: "load_order.json", kind: "folder", archivePath: "", folderPath: "" },
      ];
    }
    if (!selectedArchivePath) return [];
    const segs: BreadcrumbSegment[] = [];
    if (selectedArchivePath === LOOSE_FILES_ARCHIVE) {
      segs.push({
        label: t("explorer.looseFilesLabel"),
        kind: "loose",
        archivePath: LOOSE_FILES_ARCHIVE,
        folderPath: "",
      });
    } else {
      const archParts = selectedArchivePath.split("/");
      archParts.forEach((part, idx) => {
        const subArch = archParts.slice(0, idx + 1).join("/");
        segs.push({
          label: part,
          kind: "archive",
          archivePath: subArch,
          folderPath: "",
        });
      });
    }
    if (currentFolderPath) {
      const folderParts = currentFolderPath.split("/").filter(Boolean);
      folderParts.forEach((part, idx) => {
        const subFolder = folderParts.slice(0, idx + 1).join("/");
        const isUnres = part === UNRESOLVED_FOLDER_SEGMENT;
        segs.push({
          label: isUnres ? t("explorer.unresolvedFolder") : part,
          kind: isUnres ? "unresolved" : "folder",
          archivePath: selectedArchivePath,
          folderPath: subFolder,
        });
      });
    }
    return segs;
  }, [activeProfile, view, selectedArchivePath, currentFolderPath, t]);

  const handleNavigateBreadcrumb = useCallback(
    (idx: number) => {
      if (view !== "explorer") return;
      const seg = breadcrumbs[idx];
      if (!seg) return;
      if (seg.kind === "loose") {
        navigateLocation(LOOSE_FILES_ARCHIVE, "");
        return;
      }
      if (seg.kind === "folder" || seg.kind === "unresolved") {
        navigateLocation(seg.archivePath, seg.folderPath);
        return;
      }
      const match = archives.find((a) => a.virtual_path === seg.archivePath);
      if (match) {
        navigateLocation(match.virtual_path, "");
      } else {
        setSearchResult(null);
        setSearchHasMore(false);
        setCurrentFolderPath("");
      }
    },
    [view, breadcrumbs, archives, navigateLocation]
  );

  const canUp = useMemo(() => {
    if (!selectedArchivePath) return false;
    if (currentFolderPath !== "") return true;
    if (selectedArchivePath === LOOSE_FILES_ARCHIVE || !selectedArchivePath.includes("/")) return false;
    const parts = selectedArchivePath.split("/");
    for (let i = parts.length - 1; i >= 1; i -= 1) {
      if (archives.some((a) => a.virtual_path === parts.slice(0, i).join("/"))) return true;
    }
    return false;
  }, [selectedArchivePath, currentFolderPath, archives]);

  const canBack = historyIndex > 0;
  const canForward = historyIndex >= 0 && historyIndex < navHistory.length - 1;
  const enabledModsCount = useMemo(() => mods.filter((m) => m.enabled).length, [mods]);

  return (
    <div
      className="app-shell"
      data-edit-mode={editState.edit_mode_enabled ? "true" : "false"}
    >
      <MenuBar
        view={view}
        hasProfile={!!activeProfile}
        editMode={editState.edit_mode_enabled}
        hasStagedChanges={editState.changes.length > 0}
        hasSelection={selectedEntryIds.size > 0}
        viewMode={viewMode}
        rightPaneOpen={rightPaneOpen}
        canBack={canBack}
        canForward={canForward}
        canUp={canUp}
        pendingUpdate={pendingUpdate}
        applyingUpdate={applyingUpdate}
        onApplyPendingUpdate={() => void handleApplyPendingUpdate()}
        onOpenGameFolder={() => void handleSelectGameFolder()}
        onManageProfiles={() => openSettings(null)}
        onLaunchDevSandbox={() => void handleLaunchDevSandbox()}
        onExportModPackage={() => {
          setView("explorer");
          setExportModSignal((n) => n + 1);
        }}
        onOpenSettings={() => openSettings(null)}
        onExitApp={() => void viceviApi.exitApp()}
        onToggleEditMode={() => void handleToggleEditMode()}
        onRevertAllStaged={() => void handleRevertAll()}
        onSelectAll={() => {
          const pool = searchResult ? searchResult.items : entries;
          setSelectedEntryIds(new Set(pool.map((x) => x.id)));
        }}
        onClearSelection={() => setSelectedEntryIds(new Set())}
        onChangeView={setView}
        onToggleViewMode={() => setViewMode((m) => (m === "list" ? "grid" : "list"))}
        onToggleRightPane={() => setRightPaneOpen((v) => !v)}
        onBack={handleBack}
        onForward={handleForward}
        onUp={handleUp}
        onRefreshIndex={() => void handleStartIndex(false)}
        onImportHashDict={() => openSettings("dict")}
        onOpenHarvester={() => setHarvestOpen(true)}
        onOpenRetailDiagnostic={() => setRetailDiagOpen(true)}
        onOpenNativeImport={() => setNativeImportOpen(true)}
        onVerifyArchiveIntegrity={() => {
          const arch =
            selectedArchivePath && selectedArchivePath !== LOOSE_FILES_ARCHIVE
              ? selectedArchivePath
              : archives.find((a) => a.virtual_path !== LOOSE_FILES_ARCHIVE)?.virtual_path;
          if (arch) setInspectTarget({ archivePath: arch, tab: "integrity" });
        }}
        onVerifyPreFlight={() => {
          if (!activeProfile) return;
          setView("mods");
          viceviApi
            .checkDeploy(activeProfile.id, deployMode)
            .then((pf) => {
              setPreflight(pf);
              pushToast(pf.ok ? "success" : "warn", pf.ok ? t("toast.preflightOk") : t("toast.preflightIssues"));
            })
            .catch((err) => pushToast("error", String(err)));
        }}
        onOpenShortcuts={() => setShortcutsOpen(true)}
        onCheckForUpdates={() => openSettings("updates")}
        onOpenAbout={() => setAboutOpen(true)}
      />

      <TopToolbar
        view={view}
        onChangeView={setView}
        activeProfile={activeProfile}
        activeModsCount={enabledModsCount}
        breadcrumbs={breadcrumbs}
        onNavigateBreadcrumb={handleNavigateBreadcrumb}
        canBack={canBack}
        canForward={canForward}
        canUp={canUp}
        onBack={handleBack}
        onForward={handleForward}
        onUp={handleUp}
        viewMode={viewMode}
        onChangeViewMode={setViewMode}
        searchText={searchText}
        onSearchChange={(val) => {
          setSearchText(val);
          if (!val.trim() && !searchFilters.extension && !searchFilters.assetKind && !searchFilters.specCoverage) {
            setSearchResult(null);
            setSearchHasMore(false);
          }
        }}
        onSearchSubmit={handleSearchSubmit}
        onExtract={() => void handleExtract()}
        extractDisabled={!selectedEntry && selectedEntryIds.size === 0}
        selectedCount={selectedEntryIds.size}
        onOpenInstallMod={() => setInstallModSignal((n) => n + 1)}
        onOpenNativeImport={() => setNativeImportOpen(true)}
        editMode={editState.edit_mode_enabled}
        onToggleEditMode={() => void handleToggleEditMode()}
        rightPaneOpen={rightPaneOpen}
        onToggleRightPane={() => setRightPaneOpen((v) => !v)}
        onOpenSettings={() => openSettings(null)}
        onSkipToExplorer={() => void handleSkipOnboarding()}
        hasPendingUpdate={!!pendingUpdate}
      />

      {view === "onboarding" && (
        <OnboardingView
          profiles={profiles}
          validations={validations}
          detected={detected}
          activeProfileId={activeProfile?.id ?? null}
          onRescan={() => void loadProfilesAndDetect()}
          onOpenProfile={handleOpenProfile}
          onAddProfile={handleAddProfile}
          onLaunchDevSandbox={handleLaunchDevSandbox}
          onSkip={handleSkipOnboarding}
          onRelinkProfile={handleRelinkProfile}
        />
      )}

      {view === "explorer" && !activeProfile && (
        <ExplorerEmptyState
          detected={detected}
          savedProfiles={profiles}
          onSelectGameFolder={() => void handleSelectGameFolder()}
          onLaunchDevSandbox={() => void handleLaunchDevSandbox()}
          onMountDetected={(inst) =>
            void handleAddProfile(`GTA VI — ${inst.source}`, inst.path, inst.platform)
          }
          onOpenSavedProfile={(id) => void handleOpenProfile(id)}
          onOpenSettings={() => openSettings(null)}
        />
      )}

      {view === "explorer" && activeProfile && (
        <ExplorerView
          profile={activeProfile}
          archives={archives}
          selectedArchivePath={selectedArchivePath}
          currentFolderPath={currentFolderPath}
          onSelectArchive={navigateArchive}
          onNavigateFolder={handleNavigateFolder}
          onUp={handleUp}
          entries={entries}
          totalInArchive={totalInArchive}
          hasMore={hasMore}
          loadingMore={loadingMore}
          onLoadMore={() => void handleLoadMore()}
          sortBy={sortBy}
          sortDir={sortDir}
          onChangeSort={handleChangeSort}
          searchResult={searchResult}
          searchFilters={searchFilters}
          onChangeSearchFilters={setSearchFilters}
          onApplySearchFilters={() => void runSearch(0)}
          onLoadMoreSearch={() => void runSearch(searchResult?.items.length ?? 0)}
          searchHasMore={searchHasMore}
          onClearSearch={() => {
            setSearchResult(null);
            setSearchHasMore(false);
            setSearchText("");
            setSearchFilters(EMPTY_SEARCH_FILTERS);
          }}
          selectedEntry={selectedEntry}
          selectedEntryIds={selectedEntryIds}
          onSelectEntry={handleSelectEntry}
          onToggleSelectAll={handleToggleSelectAll}
          onBatchExtract={(list) => void handleBatchExtract(list)}
          preview={preview}
          previewLoading={previewLoading}
          viewMode={viewMode}
          rightPaneOpen={rightPaneOpen}
          editState={editState}
          dragActive={dragActive}
          exportSignal={exportModSignal}
          favorites={favorites}
          recents={recents}
          isFavorite={isFavorite}
          onToggleFavorite={(item) => {
            const added = toggleFavorite(item);
            pushToast("success", added ? `${t("toast.pinned")} ${item.label}` : `${t("toast.unpinned")} ${item.label}`);
          }}
          onRemoveFavorite={removeFavorite}
          onOpenBookmark={handleOpenBookmark}
          onOpenDiff={(target) => setDiffTarget(target)}
          onInspectArchive={(archivePath, tab) => setInspectTarget({ archivePath, tab })}
          onRevealInOs={(kind, archPath, hash, tid) => void handleRevealInOs(kind, archPath, hash, tid)}
          onCopyText={(val, lbl) => void handleCopyText(val, lbl)}
          onExtract={() => void handleExtract()}
          onRenameLabel={handleRenameLabel}
          onStageTextEdit={handleStageTextEdit}
          onExportTextureDds={handleExportTextureDds}
          onExportAllTextures={handleExportAllTextures}
          onLoadTextureMip={handleLoadTextureMip}
          onReplaceTexture={handleReplaceTexture}
          onAddZtdTexture={handleAddZtdTexture}
          onRemoveZtdTexture={handleRemoveZtdTexture}
          onPageTextures={(newOff) => void loadPreview(selectedEntry, 0, newOff)}
          onReplaceAudioWav={handleReplaceAudioWav}
          onReplaceRawBin={handleReplaceRawBin}
          onActiveTextureIndexChange={(idx) => {
            activeTextureIndexRef.current = idx;
          }}
          onTextureAutoResizeChange={(enabled) => {
            textureAutoResizeRef.current = enabled;
          }}
          onActiveAudioStreamChange={(idx) => {
            activeAudioStreamRef.current = idx;
          }}
          onRevertChange={handleRevertChange}
          onRevertAll={handleRevertAll}
          onExportAsMod={handleExportAsMod}
          onPageHex={(off) => void loadPreview(selectedEntry, off)}
          onExportAudioStream={async (streamIdx) => {
            if (!selectedEntry) throw new Error("No entry selected");
            return viceviApi.exportAudioStream(
              activeProfile.id,
              selectedEntry.archive_path,
              selectedEntry.name64_hex,
              selectedEntry.type_id,
              streamIdx
            );
          }}
          onOpenExpandedModel={() => setExpandedModelOpen(true)}
          activeLod={previewLod}
          onSelectLod={(lod) => {
            setPreviewLod(lod);
            void loadPreview(selectedEntry, 0, undefined, lod);
          }}
          onOpenModManager={() => setView("mods")}
          onReindex={() => void handleStartIndex(true)}
          researchMode={researchMode}
          onLoadBcpackTables={handleLoadBcpackTables}
          requestedTextureIndex={requestedTextureIndex}
          requestedTextureNonce={requestedTextureNonce}
          onExportAllAudioStreams={handleExportAllAudioStreams}
          onOpenHarvester={() => setHarvestOpen(true)}
        />
      )}

      {view === "mods" && activeProfile && (
        <ModManagerView
          profile={activeProfile}
          mods={mods}
          preflight={preflight}
          receipts={receipts}
          searchText={searchText}
          rightPaneOpen={rightPaneOpen}
          installSignal={installModSignal}
          deployMode={deployMode}
          onDeployModeChange={(nextMode) => {
            setDeployMode(nextMode);
            viceviApi
              .checkDeploy(activeProfile.id, nextMode)
              .then((pf) => setPreflight(pf))
              .catch((err) => pushToast("error", String(err)));
          }}
          onOpenNativeImport={() => setNativeImportOpen(true)}
          onToggleMod={async (modId, enabled) => {
            try {
              await viceviApi.setModEnabled(activeProfile.id, modId, enabled);
              setMods(await viceviApi.listMods(activeProfile.id));
              setPreflight(await viceviApi.checkDeploy(activeProfile.id, deployMode));
            } catch (err) {
              pushToast("error", String(err));
            }
          }}
          onReorderMods={async (orderedIds) => {
            try {
              const next = await viceviApi.reorderMods(activeProfile.id, orderedIds);
              setMods(next);
              setPreflight(await viceviApi.checkDeploy(activeProfile.id, deployMode));
            } catch (err) {
              pushToast("error", String(err));
            }
          }}
          onUninstallMod={async (modId) => {
            try {
              await viceviApi.uninstallMod(activeProfile.id, modId);
              setMods(await viceviApi.listMods(activeProfile.id));
              setPreflight(await viceviApi.checkDeploy(activeProfile.id, deployMode));
              pushToast("success", t("toast.uninstalledMod"));
            } catch (err) {
              pushToast("error", String(err));
            }
          }}
          onInstallModPackage={async (pkgPath) => {
            try {
              const mod = await viceviApi.installModPackage(activeProfile.id, pkgPath);
              setMods(await viceviApi.listMods(activeProfile.id));
              setPreflight(await viceviApi.checkDeploy(activeProfile.id, deployMode));
              pushToast("success", `${t("toast.installedMod")} ${mod.name}`);
            } catch (err) {
              pushToast("error", String(err));
            }
          }}
          onRefreshPreflight={async () => {
            try {
              const pf = await viceviApi.checkDeploy(activeProfile.id, deployMode);
              setPreflight(pf);
              pushToast(pf.ok ? "success" : "warn", pf.ok ? t("toast.preflightOk") : t("toast.preflightIssues"));
            } catch (err) {
              pushToast("error", String(err));
            }
          }}
          onRefreshMods={async () => {
            setMods(await viceviApi.listMods(activeProfile.id));
          }}
          onDeploy={async (targetDir, confirmOriginal, reencryptCtr, reencryptToc, modeOverride) => {
            try {
              const effectiveMode = modeOverride ?? deployMode;
              const rec = await viceviApi.deployMods(
                activeProfile.id,
                targetDir,
                confirmOriginal,
                reencryptCtr,
                reencryptToc,
                effectiveMode
              );
              setReceipts(await viceviApi.listDeployReceipts(activeProfile.id));
              pushToast("success", `${t("toast.deployed")} #${rec.id}`);
            } catch (err) {
              pushToast("error", `${t("toast.deployRefused")} ${String(err)}`);
            }
          }}
          onRollback={async (receiptId) => {
            try {
              await viceviApi.rollbackDeploy(activeProfile.id, receiptId);
              setReceipts(await viceviApi.listDeployReceipts(activeProfile.id));
              pushToast("success", `${t("toast.rolledBack")} #${receiptId}`);
            } catch (err) {
              pushToast("error", String(err));
            }
          }}
          onOpenExplorer={() => setView("explorer")}
          onToast={pushToast}
        />
      )}

      <StatusBar
        activeProfile={activeProfile}
        keySourceStatus={keySourceStatus}
        archivesCount={archives.length}
        progress={progress}
        batchProgress={batchProgress}
        onPause={() => activeProfile && void viceviApi.pauseIndex(activeProfile.id)}
        onResume={() => activeProfile && void viceviApi.resumeIndex(activeProfile.id)}
        onCancel={() => activeProfile && void viceviApi.cancelIndex(activeProfile.id)}
        onReindex={() => void handleStartIndex(true)}
        onOpenProfilesInSettings={() => openSettings(null)}
        selectedLabel={
          selectedEntryIds.size > 1
            ? `${selectedEntryIds.size} ${t("status.entriesSelected")}`
            : selectedEntry?.display_name ?? null
        }
        selectedSize={selectedEntryIds.size > 1 ? null : selectedEntry?.decoded_size ?? null}
        editMode={editState.edit_mode_enabled}
        isPreviewMode={previewMode}
        isOnboarding={view === "onboarding"}
        detectedCount={profiles.length + detected.length}
        researchMode={researchMode}
        onOpenResearchSettings={() => openSettings(null)}
      />

      {settingsOpen && (
        <SettingsModal
          profiles={profiles}
          activeProfile={activeProfile}
          validations={validations}
          keySourceStatus={keySourceStatus}
          maxNestedDepth={maxNestedDepth}
          onChangeMaxNestedDepth={setMaxNestedDepth}
          onClose={() => {
            setSettingsOpen(false);
            setSettingsInitialFocus(null);
          }}
          onSelectProfile={async (id) => {
            await handleOpenProfile(id);
            setSettingsOpen(false);
            setSettingsInitialFocus(null);
          }}
          onAddProfile={handleAddProfile}
          onRelinkProfile={handleRelinkProfile}
          onRemoveProfile={handleRemoveProfile}
          onSaveProfileSettings={handleSaveProfileSettings}
          onLaunchDevSandbox={async () => {
            await handleLaunchDevSandbox();
            setSettingsOpen(false);
            setSettingsInitialFocus(null);
          }}
          onImportDictionary={async (path) => {
            if (!activeProfile) throw new Error(t("onboarding.noneSelected"));
            try {
              const stats = await viceviApi.importNameDictionary(activeProfile.id, path);
              pushToast("success", `${t("toast.dictImported")} (+${stats.entries_added}, ${stats.entries_updated ?? 0})`);
              if (selectedArchivePath) {
                const page = await viceviApi.listArchiveEntriesPaged(
                  activeProfile.id,
                  selectedArchivePath,
                  PAGE_SIZE,
                  0,
                  sortBy,
                  sortDir
                );
                setEntries(page.items);
                setTotalInArchive(page.total_in_archive);
                setHasMore(page.has_more);
              }
              return stats;
            } catch (err) {
              pushToast("error", `${t("toast.dictFailed")} ${String(err)}`);
              throw err;
            }
          }}
          onFullReindex={() => void handleStartIndex(true)}
          onCheckForUpdates={(repo) => viceviApi.checkForUpdates(repo)}
          onOpenReleaseUrl={async (url) => {
            try {
              await viceviApi.openReleaseUrl(url);
            } catch (err) {
              pushToast("error", `${t("toast.openUrlFailed")} ${String(err)}`);
            }
          }}
          autoUpdateEnabled={autoUpdateEnabled}
          onToggleAutoUpdate={handleToggleAutoUpdate}
          pendingUpdate={pendingUpdate}
          applyingUpdate={applyingUpdate}
          onAutoCheckAndDownload={handleAutoCheckAndDownload}
          onApplyPendingUpdate={handleApplyPendingUpdate}
          droppedDictPath={droppedDictPath}
          initialFocus={settingsInitialFocus}
          researchMode={researchMode}
          onToggleResearchMode={handleToggleResearchMode}
          onOpenHarvester={() => setHarvestOpen(true)}
          onOpenRetailDiagnostic={() => setRetailDiagOpen(true)}
        />
      )}

      {shortcutsOpen && (
        <div
          className="modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-label={t("shortcuts.title")}
          onClick={(e) => {
            if (e.target === e.currentTarget) setShortcutsOpen(false);
          }}
        >
          <div className="modal-card" style={{ width: 440 }}>
            <div className="modal-header">
              <strong>{t("shortcuts.title")}</strong>
              <button
                type="button"
                className="btn-icon btn-icon-sm"
                onClick={() => setShortcutsOpen(false)}
                aria-label={t("common.close")}
              >
                <X size={14} />
              </button>
            </div>
            <div className="modal-body" style={{ gap: 6 }}>
              {[
                [t("shortcuts.openFolder"), "Ctrl+O"],
                [t("shortcuts.settings"), "Ctrl+,"],
                [t("shortcuts.profiles"), "Ctrl+Shift+P"],
                [t("shortcuts.search"), "Ctrl+K"],
                [t("shortcuts.editMode"), "F6"],
                [t("shortcuts.reindex"), "F5"],
                [t("shortcuts.switchViews"), "Ctrl+1 / Ctrl+2"],
                [t("shortcuts.inspector"), "Ctrl+I"],
                [t("shortcuts.selectAll"), "Ctrl+A"],
                [t("shortcuts.navHistory"), "Alt+← / Alt+→"],
                [t("shortcuts.navUp"), "Backspace / Alt+↑"],
                [t("shortcuts.quickPreview"), "Space"],
                [t("shortcuts.findReplace"), "Ctrl+F / Ctrl+H"],
              ].map(([label, key]) => (
                <div key={label} className="kv-row" style={{ padding: "5px 2px" }}>
                  <span style={{ fontSize: 12.5 }}>{label}</span>
                  <span className="kbd">{key}</span>
                </div>
              ))}
            </div>
            <div className="modal-footer">
              <button type="button" className="btn btn-primary" onClick={() => setShortcutsOpen(false)}>
                {t("common.done")}
              </button>
            </div>
          </div>
        </div>
      )}

      {aboutOpen && (
        <div
          className="modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-label={t("about.title")}
          onClick={(e) => {
            if (e.target === e.currentTarget) setAboutOpen(false);
          }}
        >
          <div className="modal-card" style={{ width: 420 }}>
            <div className="modal-header">
              <strong>{t("about.title")}</strong>
              <button
                type="button"
                className="btn-icon btn-icon-sm"
                onClick={() => setAboutOpen(false)}
                aria-label={t("common.close")}
              >
                <X size={14} />
              </button>
            </div>
            <div className="modal-body" style={{ gap: 10 }}>
              <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                <img src={viceviLogo} alt="ViceVI logo" className="brand-logo brand-logo-lg" />
                <div>
                  <strong style={{ fontSize: 15, display: "block" }}>ViceVI v{__APP_VERSION__}</strong>
                  <span className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
                    {t("about.subtitle")}
                  </span>
                </div>
              </div>
              <p style={{ margin: 0, fontSize: 12.5, color: "var(--muted)", lineHeight: 1.55 }}>
                {t("about.body")}
              </p>
            </div>
            <div className="modal-footer">
              <button type="button" className="btn btn-primary" onClick={() => setAboutOpen(false)}>
                {t("common.close")}
              </button>
            </div>
          </div>
        </div>
      )}

      {diffTarget && activeProfile && (
        <DiffCompareModal
          profileId={activeProfile.id}
          target={diffTarget}
          onClose={() => setDiffTarget(null)}
        />
      )}

      {inspectTarget && activeProfile && (
        <ArchiveInspectModal
          profileId={activeProfile.id}
          archiveVirtualPath={inspectTarget.archivePath}
          initialTab={inspectTarget.tab}
          researchMode={researchMode}
          onClose={() => setInspectTarget(null)}
        />
      )}

      {activeProfile && (
        <>
          <HarvestModal
            open={harvestOpen}
            profileId={activeProfile.id}
            progress={harvestProgress}
            onProgressUpdate={setHarvestProgress}
            onClose={() => setHarvestOpen(false)}
            onToast={pushToast}
          />
          <RetailDiagnosticModal
            open={retailDiagOpen}
            profileId={activeProfile.id}
            profileName={activeProfile.name}
            onClose={() => setRetailDiagOpen(false)}
            onLoadBcpackTables={handleLoadBcpackTables}
          />
        </>
      )}

      {nativeImportOpen && activeProfile && (
        <NativeModImportModal
          profileId={activeProfile.id}
          onClose={() => setNativeImportOpen(false)}
          onPreviewExternal3d={(sourcePath, itemId, displayName) =>
            setExternalStudioTarget({ sourcePath, itemId, displayName })
          }
          onStagedSuccess={async () => {
            setNativeImportOpen(false);
            try {
              setEditState(await viceviApi.getEditWorkspace(activeProfile.id));
            } catch {
              // ignore transient refresh error
            }
          }}
          onModInstalled={async () => {
            setNativeImportOpen(false);
            try {
              setMods(await viceviApi.listMods(activeProfile.id));
              setPreflight(await viceviApi.checkDeploy(activeProfile.id, deployMode));
            } catch {
              // ignore transient refresh error
            }
            setView("mods");
          }}
          onToast={pushToast}
        />
      )}

      {expandedModelOpen && activeProfile && selectedEntry && (
        <Suspense
          fallback={
            <div className="modal-backdrop">
              <div className="modal-card" style={{ padding: 32 }}>
                <span className="mono">{t("inspector.loading3d")}</span>
              </div>
            </div>
          }
        >
          <LazyVehicleStudioModal
            profileId={activeProfile.id}
            entry={selectedEntry}
            initialLod={previewLod}
            onClose={() => setExpandedModelOpen(false)}
            onLoadBcpackTables={handleLoadBcpackTables}
            onInspectTexture={handleJumpToLinkedTexture}
            onReplaceTextureLink={handleReplaceLinkedTexture}
            onToast={pushToast}
          />
        </Suspense>
      )}

      {externalStudioTarget && activeProfile && (
        <Suspense
          fallback={
            <div className="modal-backdrop" style={{ zIndex: 1100 }}>
              <div className="modal-card" style={{ padding: 32 }}>
                <span className="mono">{t("inspector.loading3d")}</span>
              </div>
            </div>
          }
        >
          <LazyVehicleStudioModal
            profileId={activeProfile.id}
            externalSource={externalStudioTarget}
            initialLod={0}
            onClose={() => setExternalStudioTarget(null)}
            onLoadBcpackTables={handleLoadBcpackTables}
            onToast={pushToast}
          />
        </Suspense>
      )}

      {toasts.length > 0 && (
        <div className="toast-stack" aria-live="polite">
          {toasts.map((toast) => (
            <div key={toast.id} className="toast">
              <span
                className={`status-dot ${
                  toast.kind === "success" ? "dot-green" : toast.kind === "warn" ? "dot-amber" : "dot-red"
                }`}
              />
              <span style={{ flex: 1 }}>{toast.text}</span>
              <button
                type="button"
                className="btn-icon"
                style={{ width: 20, height: 20 }}
                aria-label={t("common.close")}
                onClick={() => setToasts((p) => p.filter((x) => x.id !== toast.id))}
              >
                <X size={12} />
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
