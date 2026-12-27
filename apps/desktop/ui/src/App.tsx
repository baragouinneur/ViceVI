import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { X } from "lucide-react";
import { pickFolderDialog, saveFileDialog } from "./api/dialogs";
import { isTauriRuntime, setPreviewSandboxMode, viceviApi } from "./api/vicevi";
import { DiffCompareModal, type DiffTarget } from "./components/DiffCompareModal";
import { ExplorerEmptyState } from "./components/ExplorerEmptyState";
import { ExplorerView } from "./components/ExplorerView";
import { ModelInspector } from "./components/inspector/ModelInspector";
import { MenuBar } from "./components/MenuBar";
import { ModManagerView } from "./components/ModManagerView";
import { OnboardingView } from "./components/OnboardingView";
import { SettingsModal } from "./components/SettingsModal";
import { StatusBar } from "./components/StatusBar";
import { TopToolbar } from "./components/TopToolbar";
import { archiveBookmarkKey, useBookmarks, type BookmarkItem } from "./hooks/useBookmarks";
import type {
  AppView,
  ArchiveRow,
  AssetPreview,
  BatchExtractProgress,
  ChangeSetState,
  DeployPreflight,
  DeployReceipt,
  DetectedInstallation,
  EntryRow,
  EntrySortField,
  GameProfile,
  IndexProgress,
  InstalledMod,
  PendingUpdate,
  PlatformKind,
  ProfileValidation,
  SearchResultPage,
  SortDir,
} from "./types/vicevi";
import { triggerDownloadBase64 } from "./utils/format";
import { useI18n } from "./i18n";
import viceviLogo from "./assets/vicevi-logo.png";

interface ToastMessage {
  id: number;
  kind: "success" | "error" | "warn";
  text: string;
}

const PAGE_SIZE = 500;
const AUTO_UPDATE_STORAGE_KEY = "vicevi.autoUpdate";

export function App() {
  const [skipMode, setSkipMode] = useState(false);
  const previewMode = !isTauriRuntime() || skipMode;

  const [view, setView] = useState<AppView>("onboarding");
  const [profiles, setProfiles] = useState<GameProfile[]>([]);
  const [activeProfile, setActiveProfile] = useState<GameProfile | null>(null);
  const [validations, setValidations] = useState<Record<string, ProfileValidation>>({});
  const [detected, setDetected] = useState<DetectedInstallation[]>([]);

  const [archives, setArchives] = useState<ArchiveRow[]>([]);
  const [selectedArchivePath, setSelectedArchivePath] = useState<string | null>(null);
  const [archiveHistory, setArchiveHistory] = useState<string[]>([]);
  const [historyIndex, setHistoryIndex] = useState(-1);

  const [entries, setEntries] = useState<EntryRow[]>([]);
  const [totalInArchive, setTotalInArchive] = useState(0);
  const [hasMore, setHasMore] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [sortBy, setSortBy] = useState<EntrySortField>("name");
  const [sortDir, setSortDir] = useState<SortDir>("asc");

  const [searchText, setSearchText] = useState("");
  const [searchResult, setSearchResult] = useState<SearchResultPage | null>(null);
  const [selectedEntry, setSelectedEntry] = useState<EntryRow | null>(null);
  const [selectedEntryIds, setSelectedEntryIds] = useState<Set<number>>(new Set());
  const lastClickedEntryIdRef = useRef<number | null>(null);

  const [preview, setPreview] = useState<AssetPreview | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);

  const [viewMode, setViewMode] = useState<"list" | "grid">("list");
  const [rightPaneOpen, setRightPaneOpen] = useState(true);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [aboutOpen, setAboutOpen] = useState(false);
  const [diffTarget, setDiffTarget] = useState<DiffTarget | null>(null);
  const [expandedModelOpen, setExpandedModelOpen] = useState(false);
  const [installModSignal, setInstallModSignal] = useState(0);
  const [exportModSignal, setExportModSignal] = useState(0);
  const [maxNestedDepth, setMaxNestedDepth] = useState(8);
  const [dragActive, setDragActive] = useState(false);
  const [droppedDictPath, setDroppedDictPath] = useState<string | null>(null);

  const pendingBookmarkEntryRef = useRef<string | null>(null);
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
  const [batchProgress, setBatchProgress] = useState<BatchExtractProgress | null>(null);
  const [editState, setEditState] = useState<ChangeSetState>({
    edit_mode_enabled: false,
    changes: [],
  });
  const { t } = useI18n();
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
  const [pendingUpdate, setPendingUpdate] = useState<PendingUpdate | null>(null);
  const [applyingUpdate, setApplyingUpdate] = useState(false);

  const pushToast = useCallback((kind: ToastMessage["kind"], text: string) => {
    const id = Date.now() + Math.random();
    setToasts((prev) => [...prev.slice(-3), { id, kind, text }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((t) => t.id !== id));
    }, 4500);
  }, []);

  const handleToggleAutoUpdate = useCallback((enabled: boolean) => {
    setAutoUpdateEnabled(enabled);
    try {
      window.localStorage.setItem(AUTO_UPDATE_STORAGE_KEY, enabled ? "true" : "false");
    } catch {
      // ignore restricted storage
    }
  }, []);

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
        const [archList, editWs, modList, pf, recList, status] = await Promise.all([
          viceviApi.listArchives(profile.id).catch(() => []),
          viceviApi.getEditWorkspace(profile.id).catch(() => ({ edit_mode_enabled: false, changes: [] })),
          viceviApi.listMods(profile.id).catch(() => []),
          viceviApi.checkDeploy(profile.id).catch(() => null),
          viceviApi.listDeployReceipts(profile.id).catch(() => []),
          viceviApi.getIndexStatus(profile.id).catch(() => null),
        ]);
        setArchives(archList);
        setEditState(editWs);
        setMods(modList);
        setPreflight(pf);
        setReceipts(recList);
        if (status) setProgress(status);

        const defaultArch =
          archList.find((a) => a.virtual_path.endsWith("vehicles.rpf"))?.virtual_path ??
          archList[0]?.virtual_path ??
          null;
        setSelectedArchivePath(defaultArch);
        if (defaultArch) {
          setArchiveHistory([defaultArch]);
          setHistoryIndex(0);
        }
      } catch (err) {
        pushToast("error", `Failed loading profile data: ${String(err)}`);
      }
    },
    [pushToast]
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
      }
    } catch (err) {
      pushToast("error", `Initialization failed: ${String(err)}`);
    }
  }, [pushToast, refreshProfileData]);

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

  // Silent background auto-update check & ready listener (VS Code / Discord style)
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
            // Silent failure on startup (offline or dev build without official repo lock).
          });
      }, delayMs);
    }

    return () => {
      active = false;
      if (timer !== undefined) window.clearTimeout(timer);
      unlistenUpdate?.();
    };
  }, [autoUpdateEnabled]);

  // Load paged & sorted entries whenever selected archive or sort changes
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
        const first = page.items[0] ?? null;
        setSelectedEntry(first);
        setSelectedEntryIds(first ? new Set([first.id]) : new Set());
        lastClickedEntryIdRef.current = first?.id ?? null;
      })
      .catch((err) => {
        if (!cancelled) pushToast("error", `Entry load failed: ${String(err)}`);
      });
    return () => {
      cancelled = true;
    };
  }, [activeProfile, selectedArchivePath, sortBy, sortDir, pushToast]);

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
      pushToast("error", `Failed loading more entries: ${String(err)}`);
    } finally {
      setLoadingMore(false);
    }
  }, [activeProfile, selectedArchivePath, loadingMore, hasMore, entries.length, sortBy, sortDir, pushToast]);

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
    async (entry: EntryRow | null, hexOffset = 0) => {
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
          hexOffset
        );
        setPreview(res);
      } catch (err) {
        pushToast("error", `Preview failed: ${String(err)}`);
        setPreview(null);
      } finally {
        setPreviewLoading(false);
      }
    },
    [activeProfile, pushToast]
  );

  useEffect(() => {
    void loadPreview(selectedEntry, 0);
  }, [selectedEntry, loadPreview]);

  const navigateArchive = useCallback(
    (virtualPath: string) => {
      setSearchResult(null);
      setSelectedArchivePath(virtualPath);
      const label = virtualPath.split("/").pop() || virtualPath;
      recordRecent({
        key: archiveBookmarkKey(virtualPath),
        kind: "archive",
        label,
        archivePath: virtualPath,
      });
      setArchiveHistory((prevHist) => {
        const nextHist = prevHist.slice(0, historyIndex + 1);
        if (nextHist[nextHist.length - 1] !== virtualPath) {
          nextHist.push(virtualPath);
          setHistoryIndex(nextHist.length - 1);
        }
        return nextHist;
      });
    },
    [historyIndex, recordRecent]
  );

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
        pushToast("success", `Revealed: ${path}`);
      } catch (err) {
        pushToast("error", `Could not open OS file manager: ${String(err)}`);
      }
    },
    [activeProfile, pushToast]
  );

  const handleCopyText = useCallback(
    async (value: string, label: string) => {
      try {
        await navigator.clipboard.writeText(value);
        pushToast("success", `Copied ${label}: ${value}`);
      } catch {
        pushToast("warn", `${label}: ${value}`);
      }
    },
    [pushToast]
  );

  const handleOpenProfile = useCallback(
    async (profileId: string) => {
      try {
        setPreviewSandboxMode(false);
        setSkipMode(false);
        const prof = await viceviApi.setActiveProfile(profileId);
        setActiveProfile(prof);
        await refreshProfileData(prof);
        setView("explorer");
        pushToast("success", `Opened profile: ${prof.name}`);
      } catch (err) {
        pushToast("error", String(err));
      }
    },
    [refreshProfileData, pushToast]
  );

  const handleAddProfile = useCallback(
    async (name: string, gameDir: string, platform: PlatformKind) => {
      setPreviewSandboxMode(false);
      setSkipMode(false);
      const prof = await viceviApi.addProfile(name, gameDir, platform);
      await loadProfilesAndDetect();
      setActiveProfile(prof);
      await refreshProfileData(prof);
      setView("explorer");
      pushToast("success", `Added profile: ${prof.name}`);
    },
    [loadProfilesAndDetect, refreshProfileData, pushToast]
  );

  const handleSelectGameFolder = useCallback(async () => {
    const folder = await pickFolderDialog("Select GTA VI Game Installation Folder");
    if (!folder) return;
    try {
      const seg = folder.split(/[\\/]/).filter(Boolean).pop() ?? "Installation";
      const prof = await viceviApi.addProfile(`GTA VI — ${seg}`, folder);
      await loadProfilesAndDetect();
      setActiveProfile(prof);
      setView("explorer");
      pushToast("success", `Mounted ${prof.name} — starting archive scan…`);
      await viceviApi.startIndex(prof.id, false, maxNestedDepth);
      await refreshProfileData(prof);
    } catch (err) {
      pushToast("error", `Failed opening game folder: ${String(err)}`);
    }
  }, [loadProfilesAndDetect, maxNestedDepth, refreshProfileData, pushToast]);

  const handleSkipOnboarding = useCallback(async () => {
    setSkipMode(false);
    setActiveProfile(null);
    setArchives([]);
    setEntries([]);
    setSelectedEntry(null);
    setSelectedEntryIds(new Set());
    setPreview(null);
    setView("explorer");
    pushToast("warn", "No game folder selected — pick a folder or launch Dev Sandbox anytime.");
  }, [pushToast]);

  const handleLaunchDevSandbox = useCallback(
    async (customDir?: string, reset = false) => {
      setPreviewSandboxMode(false);
      setSkipMode(false);
      try {
        const prof = await viceviApi.launchDevSandbox(customDir, reset);
        await loadProfilesAndDetect();
        setActiveProfile(prof);
        await refreshProfileData(prof);
        setView("explorer");
        pushToast("success", "Dev Sandbox ready: 5 RPF9 archives + 2 auto-merge test mods indexed");
      } catch (err) {
        pushToast("error", `Dev Sandbox failed: ${String(err)}`);
      }
    },
    [loadProfilesAndDetect, refreshProfileData, pushToast]
  );

  const handleRelinkProfile = useCallback(
    async (profileId: string, newDir: string) => {
      const updated = await viceviApi.relinkProfile(profileId, newDir);
      const v = await viceviApi.validateProfile(updated.id);
      setProfiles((prev) => prev.map((p) => (p.id === updated.id ? updated : p)));
      setValidations((prev) => ({ ...prev, [updated.id]: v }));
      if (activeProfile?.id === updated.id) setActiveProfile(updated);
      pushToast("success", `Relinked folder to ${newDir}`);
    },
    [activeProfile, pushToast]
  );

  const handleStartIndex = useCallback(
    async (fullReindex = false) => {
      if (!activeProfile) return;
      try {
        const final = await viceviApi.startIndex(activeProfile.id, fullReindex, maxNestedDepth);
        setProgress(final);
        const archList = await viceviApi.listArchives(activeProfile.id);
        setArchives(archList);
        pushToast("success", `Indexed ${final.entries_indexed} entries across ${final.archives_done} archives`);
      } catch (err) {
        pushToast("error", `Indexing failed: ${String(err)}`);
      }
    },
    [activeProfile, maxNestedDepth, pushToast]
  );

  const handleSearchSubmit = useCallback(async () => {
    if (!activeProfile || view !== "explorer") return;
    if (!searchText.trim()) {
      setSearchResult(null);
      return;
    }
    try {
      const res = await viceviApi.searchEntries(activeProfile.id, {
        text: searchText.trim(),
        limit: 250,
        sort_by: sortBy,
        sort_dir: sortDir,
      });
      setSearchResult(res);
      const first = res.items[0] ?? null;
      setSelectedEntry(first);
      setSelectedEntryIds(first ? new Set([first.id]) : new Set());
    } catch (err) {
      pushToast("error", `Search failed: ${String(err)}`);
    }
  }, [activeProfile, view, searchText, sortBy, sortDir, pushToast]);

  const handleToggleEditMode = useCallback(async () => {
    if (!activeProfile) return;
    const next = !editState.edit_mode_enabled;
    try {
      const ws = await viceviApi.setEditMode(activeProfile.id, next);
      setEditState(ws);
      pushToast(
        next ? "warn" : "success",
        next ? "Edit Mode ON — safe sandbox (mods/workspace/)" : "Edit Mode OFF — Read-Only"
      );
    } catch (err) {
      pushToast("error", String(err));
    }
  }, [activeProfile, editState.edit_mode_enabled, pushToast]);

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
        `Choose Output Folder for ${itemsToExtract.length} Entries`,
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
            `Extracted ${res.extracted}/${itemsToExtract.length} entries (${res.errors.length} failed)`
          );
        } else {
          pushToast("success", `Extracted ${res.extracted} entries to ${res.dest_dir}`);
        }
      } catch (err) {
        pushToast("error", `Batch extract failed: ${String(err)}`);
      }
    },
    [activeProfile, pushToast]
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
        `Extract ${selectedEntry.display_name}`,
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
      pushToast("success", `Extracted ${selectedEntry.display_name} (${res.bytes_written} B)`);
    } catch (err) {
      pushToast("error", `Extract failed: ${String(err)}`);
    }
  }, [activeProfile, searchResult, entries, selectedEntryIds, selectedEntry, handleBatchExtract, pushToast]);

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
        pushToast("success", `Exported DX10 DDS: ${bin.filename}`);
      } catch (err) {
        pushToast("error", `DDS export failed: ${String(err)}`);
      }
    },
    [activeProfile, selectedEntry, pushToast]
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
        if (res.auto_enabled_edit_mode) {
          pushToast("warn", `Edit Mode enabled automatically — staged ${selectedEntry.display_name} in mods/workspace/`);
        } else {
          pushToast("success", `Staged texture replacement for ${selectedEntry.display_name}`);
        }
        if (res.warning) {
          pushToast("warn", res.warning);
        }
      } catch (err) {
        pushToast("error", String(err));
      }
    },
    [activeProfile, selectedEntry, loadPreview, pushToast]
  );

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
        if (res.auto_enabled_edit_mode) {
          pushToast("warn", `Edit Mode enabled automatically — staged WAV replacement in mods/workspace/`);
        } else {
          pushToast("success", `Staged audio stream replacement for ${selectedEntry.display_name}`);
        }
      } catch (err) {
        pushToast("error", String(err));
      }
    },
    [activeProfile, selectedEntry, loadPreview, pushToast]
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
        if (res.auto_enabled_edit_mode) {
          pushToast("warn", `Edit Mode enabled automatically — staged raw .bin in mods/workspace/`);
        } else {
          pushToast("success", `Staged raw binary replacement for ${selectedEntry.display_name}`);
        }
      } catch (err) {
        pushToast("error", String(err));
      }
    },
    [activeProfile, selectedEntry, loadPreview, pushToast]
  );

  const handleStageTextEdit = async (newText: string) => {
    if (!activeProfile || !selectedEntry) return;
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
    pushToast("success", `Staged ${selectedEntry.display_name} in mods/workspace/`);
  };

  const handleRevertChange = async (archiveRelPath: string, changeId: string) => {
    if (!activeProfile) return;
    await viceviApi.revertStagedChange(activeProfile.id, archiveRelPath, changeId);
    setEditState(await viceviApi.getEditWorkspace(activeProfile.id));
    await loadPreview(selectedEntry, 0);
    pushToast("success", "Reverted staged edit");
  };

  const handleRevertAll = useCallback(async () => {
    if (!activeProfile) return;
    const ws = await viceviApi.revertAllStagedChanges(activeProfile.id);
    setEditState(ws);
    await loadPreview(selectedEntry, 0);
    pushToast("success", "Cleared all staged edits");
  }, [activeProfile, loadPreview, selectedEntry, pushToast]);

  const handleExportAsMod = async (
    modName: string,
    version: string,
    description: string,
    outDir: string,
    installIntoManager: boolean
  ) => {
    if (!activeProfile) return;
    const dir = await viceviApi.exportStagedAsMod(
      activeProfile.id,
      modName,
      version,
      description,
      outDir,
      installIntoManager
    );
    setMods(await viceviApi.listMods(activeProfile.id));
    setPreflight(await viceviApi.checkDeploy(activeProfile.id));
    pushToast("success", `Exported mod package to ${dir}`);
  };

  const handleRenameLabel = async (newLabel: string) => {
    if (!activeProfile || !selectedEntry) return;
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
    pushToast("success", `Saved custom label: ${newLabel}`);
  };

  // Global desktop keyboard shortcuts
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const inInput =
        target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.isContentEditable);
      const ctrl = e.ctrlKey || e.metaKey;

      if (ctrl && e.key.toLowerCase() === "o") {
        e.preventDefault();
        void handleSelectGameFolder();
      } else if (ctrl && e.shiftKey && e.key.toLowerCase() === "p") {
        e.preventDefault();
        setSettingsOpen(true);
      } else if (ctrl && e.key === ",") {
        e.preventDefault();
        setSettingsOpen(true);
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
  }, [activeProfile, view, searchResult, entries, handleSelectGameFolder, handleToggleEditMode, handleStartIndex]);

  // Native Tauri OS Drag & Drop listener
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
              setPreflight(await viceviApi.checkDeploy(activeProfile.id));
              pushToast("success", `Installed mod from drop: ${mod.name}`);
            } catch (err) {
              pushToast("error", `Mod drop failed: ${String(err)}`);
            }
          } else if (lower.endsWith(".txt") || lower.endsWith(".csv")) {
            setDroppedDictPath(dropped);
            try {
              const stats = await viceviApi.importNameDictionary(activeProfile.id, dropped);
              pushToast("success", `Imported dictionary (+${stats.entries_added} hashes)`);
            } catch (err) {
              pushToast("error", `Dictionary import failed: ${String(err)}`);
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
  }, [activeProfile, preview, handleReplaceTexture, handleReplaceAudioWav, pushToast]);

  const breadcrumbs = useMemo(() => {
    if (!activeProfile) return [];
    if (view === "mods") return ["mods", "load_order.json"];
    if (!selectedArchivePath) return [];
    const segs = selectedArchivePath.split("/");
    return segs.length > 2 ? [segs[segs.length - 2], segs[segs.length - 1]] : segs;
  }, [activeProfile, view, selectedArchivePath]);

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
        pendingUpdate={pendingUpdate}
        applyingUpdate={applyingUpdate}
        onApplyPendingUpdate={() => void handleApplyPendingUpdate()}
        onOpenGameFolder={() => void handleSelectGameFolder()}
        onManageProfiles={() => setSettingsOpen(true)}
        onLaunchDevSandbox={() => void handleLaunchDevSandbox()}
        onExportModPackage={() => setExportModSignal((n) => n + 1)}
        onOpenSettings={() => setSettingsOpen(true)}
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
        onRefreshIndex={() => void handleStartIndex(false)}
        onOpenShortcuts={() => setShortcutsOpen(true)}
        onCheckForUpdates={() => setSettingsOpen(true)}
        onOpenAbout={() => setAboutOpen(true)}
      />

      <TopToolbar
        view={view}
        onChangeView={setView}
        activeProfile={activeProfile}
        activeModsCount={enabledModsCount}
        breadcrumbs={breadcrumbs}
        canBack={historyIndex > 0}
        canForward={historyIndex >= 0 && historyIndex < archiveHistory.length - 1}
        canUp={!!selectedArchivePath && selectedArchivePath.includes("/")}
        onBack={() => {
          if (historyIndex > 0) {
            const ni = historyIndex - 1;
            setHistoryIndex(ni);
            setSelectedArchivePath(archiveHistory[ni]);
          }
        }}
        onForward={() => {
          if (historyIndex < archiveHistory.length - 1) {
            const ni = historyIndex + 1;
            setHistoryIndex(ni);
            setSelectedArchivePath(archiveHistory[ni]);
          }
        }}
        onUp={() => {
          if (!selectedArchivePath) return;
          const parts = selectedArchivePath.split("/");
          if (parts.length > 1) {
            const parent = parts.slice(0, -1).join("/");
            const match = archives.find((a) => a.virtual_path === parent);
            if (match) navigateArchive(match.virtual_path);
          }
        }}
        viewMode={viewMode}
        onChangeViewMode={setViewMode}
        searchText={searchText}
        onSearchChange={(t) => {
          setSearchText(t);
          if (!t.trim()) setSearchResult(null);
        }}
        onSearchSubmit={handleSearchSubmit}
        onExtract={() => void handleExtract()}
        extractDisabled={!selectedEntry && selectedEntryIds.size === 0}
        selectedCount={selectedEntryIds.size}
        onOpenInstallMod={() => setInstallModSignal((n) => n + 1)}
        editMode={editState.edit_mode_enabled}
        onToggleEditMode={() => void handleToggleEditMode()}
        rightPaneOpen={rightPaneOpen}
        onToggleRightPane={() => setRightPaneOpen((v) => !v)}
        onOpenSettings={() => setSettingsOpen(true)}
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
          onOpenSettings={() => setSettingsOpen(true)}
        />
      )}

      {view === "explorer" && activeProfile && (
        <ExplorerView
          profile={activeProfile}
          archives={archives}
          selectedArchivePath={selectedArchivePath}
          onSelectArchive={navigateArchive}
          entries={entries}
          totalInArchive={totalInArchive}
          hasMore={hasMore}
          loadingMore={loadingMore}
          onLoadMore={() => void handleLoadMore()}
          sortBy={sortBy}
          sortDir={sortDir}
          onChangeSort={handleChangeSort}
          searchResult={searchResult}
          onClearSearch={() => {
            setSearchResult(null);
            setSearchText("");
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
            pushToast("success", added ? `Pinned to Favorites: ${item.label}` : `Removed from Favorites: ${item.label}`);
          }}
          onRemoveFavorite={removeFavorite}
          onOpenBookmark={handleOpenBookmark}
          onOpenDiff={(target) => setDiffTarget(target)}
          onRevealInOs={(kind, archPath, hash, tid) => void handleRevealInOs(kind, archPath, hash, tid)}
          onCopyText={(val, lbl) => void handleCopyText(val, lbl)}
          onExtract={() => void handleExtract()}
          onRenameLabel={handleRenameLabel}
          onStageTextEdit={handleStageTextEdit}
          onExportTextureDds={handleExportTextureDds}
          onReplaceTexture={handleReplaceTexture}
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
          onOpenModManager={() => setView("mods")}
          onReindex={() => void handleStartIndex(true)}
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
          onToggleMod={async (modId, enabled) => {
            await viceviApi.setModEnabled(activeProfile.id, modId, enabled);
            setMods(await viceviApi.listMods(activeProfile.id));
            setPreflight(await viceviApi.checkDeploy(activeProfile.id));
          }}
          onReorderMods={async (orderedIds) => {
            const next = await viceviApi.reorderMods(activeProfile.id, orderedIds);
            setMods(next);
            setPreflight(await viceviApi.checkDeploy(activeProfile.id));
          }}
          onInstallModPackage={async (pkgPath) => {
            try {
              const mod = await viceviApi.installModPackage(activeProfile.id, pkgPath);
              setMods(await viceviApi.listMods(activeProfile.id));
              setPreflight(await viceviApi.checkDeploy(activeProfile.id));
              pushToast("success", `Installed mod: ${mod.name}`);
            } catch (err) {
              pushToast("error", `Install failed: ${String(err)}`);
            }
          }}
          onRefreshPreflight={async () => {
            const pf = await viceviApi.checkDeploy(activeProfile.id);
            setPreflight(pf);
            pushToast(pf.ok ? "success" : "warn", pf.ok ? "Pre-flight passed" : "Pre-flight found issues");
          }}
          onDeploy={async (targetDir, confirmOriginal) => {
            try {
              const rec = await viceviApi.deployMods(activeProfile.id, targetDir, confirmOriginal);
              setReceipts(await viceviApi.listDeployReceipts(activeProfile.id));
              pushToast("success", `Deployed ${rec.written_files.length} archives (receipt #${rec.id})`);
            } catch (err) {
              pushToast("error", `Deploy refused: ${String(err)}`);
            }
          }}
          onRollback={async (receiptId) => {
            await viceviApi.rollbackDeploy(activeProfile.id, receiptId);
            setReceipts(await viceviApi.listDeployReceipts(activeProfile.id));
            pushToast("success", `Rolled back receipt #${receiptId}`);
          }}
          onOpenExplorer={() => setView("explorer")}
        />
      )}

      <StatusBar
        activeProfile={activeProfile}
        archivesCount={archives.length}
        progress={progress}
        batchProgress={batchProgress}
        onPause={() => activeProfile && void viceviApi.pauseIndex(activeProfile.id)}
        onResume={() => activeProfile && void viceviApi.resumeIndex(activeProfile.id)}
        onCancel={() => activeProfile && void viceviApi.cancelIndex(activeProfile.id)}
        onReindex={() => void handleStartIndex(true)}
        onOpenProfilesInSettings={() => setSettingsOpen(true)}
        selectedLabel={
          selectedEntryIds.size > 1
            ? `${selectedEntryIds.size} entries selected`
            : selectedEntry?.display_name ?? null
        }
        selectedSize={selectedEntryIds.size > 1 ? null : selectedEntry?.decoded_size ?? null}
        editMode={editState.edit_mode_enabled}
        isPreviewMode={previewMode}
        isOnboarding={view === "onboarding"}
        detectedCount={profiles.length + detected.length}
      />

      {settingsOpen && (
        <SettingsModal
          profiles={profiles}
          activeProfile={activeProfile}
          validations={validations}
          maxNestedDepth={maxNestedDepth}
          onChangeMaxNestedDepth={setMaxNestedDepth}
          onClose={() => setSettingsOpen(false)}
          onSelectProfile={async (id) => {
            await handleOpenProfile(id);
            setSettingsOpen(false);
          }}
          onAddProfile={handleAddProfile}
          onRelinkProfile={handleRelinkProfile}
          onLaunchDevSandbox={async () => {
            await handleLaunchDevSandbox();
            setSettingsOpen(false);
          }}
          onImportDictionary={async (path) => {
            if (!activeProfile) throw new Error("Select a game profile first.");
            const stats = await viceviApi.importNameDictionary(activeProfile.id, path);
            pushToast("success", `Imported +${stats.entries_added} hash names`);
            return stats;
          }}
          onFullReindex={() => void handleStartIndex(true)}
          onCheckForUpdates={(repo) => viceviApi.checkForUpdates(repo)}
          onOpenReleaseUrl={async (url) => {
            try {
              await viceviApi.openReleaseUrl(url);
            } catch (err) {
              pushToast("error", `Could not open release URL: ${String(err)}`);
            }
          }}
          onDownloadAndVerifyUpdate={async (dlUrl, assetName, sumsUrl) => {
            const res = await viceviApi.downloadAndVerifyUpdate(dlUrl, assetName, sumsUrl);
            pushToast("success", `Verified SHA-256 for ${res.file_name}`);
            return res;
          }}
          onLaunchVerifiedInstaller={async (filePath, expectedSha) => {
            try {
              await viceviApi.launchVerifiedInstaller(filePath, expectedSha);
              pushToast("success", "Installer launched after SHA-256 verification.");
            } catch (err) {
              pushToast("error", `Installer launch blocked: ${String(err)}`);
            }
          }}
          autoUpdateEnabled={autoUpdateEnabled}
          onToggleAutoUpdate={handleToggleAutoUpdate}
          pendingUpdate={pendingUpdate}
          applyingUpdate={applyingUpdate}
          onAutoCheckAndDownload={handleAutoCheckAndDownload}
          onApplyPendingUpdate={handleApplyPendingUpdate}
          droppedDictPath={droppedDictPath}
        />
      )}

      {shortcutsOpen && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Keyboard Shortcuts">
          <div className="modal-card" style={{ width: 440 }}>
            <div className="modal-header">
              <strong>Keyboard Shortcuts</strong>
              <button type="button" className="btn-icon btn-icon-sm" onClick={() => setShortcutsOpen(false)}>
                <X size={14} />
              </button>
            </div>
            <div className="modal-body" style={{ gap: 6 }}>
              {[
                ["Open Game Folder…", "Ctrl+O"],
                ["Manage Profiles / Settings", "Ctrl+,"],
                ["Switch / Manage Profiles", "Ctrl+Shift+P"],
                ["Global Search", "Ctrl+K"],
                ["Toggle Edit Mode (Sandbox)", "F6"],
                ["Refresh Archive Index", "F5"],
                ["Explorer / Mod Manager", "Ctrl+1 / Ctrl+2"],
                ["Toggle Inspector Pane", "Ctrl+I"],
                ["Select All Entries", "Ctrl+A"],
              ].map(([label, key]) => (
                <div key={label} className="kv-row" style={{ padding: "5px 2px" }}>
                  <span style={{ fontSize: 12.5 }}>{label}</span>
                  <span className="kbd">{key}</span>
                </div>
              ))}
            </div>
            <div className="modal-footer">
              <button type="button" className="btn btn-primary" onClick={() => setShortcutsOpen(false)}>
                Done
              </button>
            </div>
          </div>
        </div>
      )}

      {aboutOpen && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="About ViceVI">
          <div className="modal-card" style={{ width: 420 }}>
            <div className="modal-header">
              <strong>About ViceVI</strong>
              <button type="button" className="btn-icon btn-icon-sm" onClick={() => setAboutOpen(false)}>
                <X size={14} />
              </button>
            </div>
            <div className="modal-body" style={{ gap: 10 }}>
              <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                <img src={viceviLogo} alt="ViceVI logo" className="brand-logo brand-logo-lg" />
                <div>
                  <strong style={{ fontSize: 15, display: "block" }}>ViceVI v0.3.0</strong>
                  <span className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
                    GTA VI RPF9 / RAGE 9 Explorer &amp; Mod Studio
                  </span>
                </div>
              </div>
              <p style={{ margin: 0, fontSize: 12.5, color: "var(--muted)", lineHeight: 1.55 }}>
                Clean-room Rust + Tauri 2 desktop workbench with non-destructive Edit Mode sandboxing,
                right-click VFS workflow, visual Original vs Staged diffing, FR/EN localization,
                offline bundled typography, strict CSP, and SHA-256 verified updates.
              </p>
            </div>
            <div className="modal-footer">
              <button type="button" className="btn btn-primary" onClick={() => setAboutOpen(false)}>
                Close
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

      {expandedModelOpen && preview?.payload.type === "model" && selectedEntry && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="3D Model Viewport">
          <div className="modal-card modal-3d">
            <div className="modal-header">
              <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                <strong>{selectedEntry.display_name}</strong>
                <span className="pill pill-amber pill-mono">Read-Only 3D Viewport</span>
              </div>
              <button type="button" className="btn-icon" onClick={() => setExpandedModelOpen(false)}>
                <X size={16} />
              </button>
            </div>
            <div className="modal-body">
              <ModelInspector
                filename={selectedEntry.display_name}
                summary={preview.payload.summary}
                glbBase64={preview.payload.glb_base64}
                expanded
              />
            </div>
          </div>
        </div>
      )}

      {toasts.length > 0 && (
        <div className="toast-stack" aria-live="polite">
          {toasts.map((t) => (
            <div key={t.id} className="toast">
              <span
                className={`status-dot ${
                  t.kind === "success" ? "dot-green" : t.kind === "warn" ? "dot-amber" : "dot-red"
                }`}
              />
              <span style={{ flex: 1 }}>{t.text}</span>
              <button
                type="button"
                className="btn-icon"
                style={{ width: 20, height: 20 }}
                onClick={() => setToasts((p) => p.filter((x) => x.id !== t.id))}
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
