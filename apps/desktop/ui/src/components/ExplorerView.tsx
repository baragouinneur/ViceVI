import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Archive,
  ArrowDown,
  ArrowUp,
  Box,
  ChevronDown,
  ChevronRight,
  Clock,
  Code2,
  Copy,
  Download,
  Edit2,
  ExternalLink,
  Eye,
  FileQuestion,
  FileSearch,
  Folder,
  FolderOpen,
  GitCompareArrows,
  Hash,
  Image as ImageIcon,
  Layers,
  List,
  Lock,
  PackagePlus,
  RefreshCw,
  ShieldCheck,
  Star,
  Table2,
  Undo2,
  Upload,
  Volume2,
  X,
} from "lucide-react";
import { pickFileDialog, pickFolderDialog } from "../api/dialogs";
import { viceviApi } from "../api/vicevi";
import { archiveBookmarkKey, entryBookmarkKey, type BookmarkItem } from "../hooks/useBookmarks";
import { useI18n } from "../i18n";
import type {
  ArchiveRow,
  AssetKind,
  AssetPreview,
  ChangeSetState,
  EntryRow,
  EntrySortField,
  EntryThumbnail,
  ExportedAudioStream,
  GameProfile,
  SearchResultPage,
  SortDir,
  TextureMipPreview,
} from "../types/vicevi";
import {
  assetKindShort,
  coverageLabel,
  formatBytes,
  storageFormLabel,
} from "../utils/format";
import {
  buildVirtualFolderView,
  entryBaseName,
  LOOSE_FILES_ARCHIVE,
  parentFolderPath,
  UNRESOLVED_FOLDER_SEGMENT,
  type FolderViewMode,
  type VirtualFolderItem,
} from "../utils/virtualTree";
import type { ArchiveInspectTab } from "./ArchiveInspectModal";
import { ContextMenu, type ContextMenuEntry } from "./ContextMenu";
import type { DiffTarget } from "./DiffCompareModal";
import { GridEntryCard } from "./GridEntryCard";
import { InspectorPane } from "./InspectorPane";

export type CategoryFilter = "all" | "vehicles" | "textures" | "models" | "audio" | "metadata" | "raw";

const ROW_HEIGHT = 34;
const OVERSCAN = 12;
const GRID_PAGE_SIZE = 120;
const MAX_CONCURRENT_THUMBS = 3;
const FOLDER_MODE_STORAGE_KEY = "vicevi.explorerFolderMode";
const GROUP_UNRESOLVED_STORAGE_KEY = "vicevi.explorerGroupUnresolved";

export interface SearchFilters {
  extension: string;
  assetKind: string;
  specCoverage: string;
}

interface ExplorerViewProps {
  profile: GameProfile;
  archives: ArchiveRow[];
  selectedArchivePath: string | null;
  currentFolderPath?: string;
  onSelectArchive: (virtualPath: string) => void;
  onNavigateFolder?: (folderPath: string) => void;
  onUp?: () => void;
  entries: EntryRow[];
  totalInArchive: number;
  hasMore: boolean;
  loadingMore: boolean;
  onLoadMore: () => void;
  sortBy: EntrySortField;
  sortDir: SortDir;
  onChangeSort: (field: EntrySortField) => void;
  searchResult: SearchResultPage | null;
  searchFilters: SearchFilters;
  onChangeSearchFilters: (next: SearchFilters) => void;
  onApplySearchFilters: () => void;
  onLoadMoreSearch: () => void;
  searchHasMore: boolean;
  onClearSearch: () => void;
  selectedEntry: EntryRow | null;
  selectedEntryIds: Set<number>;
  onSelectEntry: (entry: EntryRow, opts?: { ctrl?: boolean; shift?: boolean; visible?: EntryRow[] }) => void;
  onToggleSelectAll: (visible: EntryRow[]) => void;
  onBatchExtract: (entriesToExtract: EntryRow[]) => void;
  preview: AssetPreview | null;
  previewLoading: boolean;
  viewMode: "list" | "grid";
  rightPaneOpen: boolean;
  editState: ChangeSetState;
  dragActive?: boolean;
  exportSignal?: number;
  favorites: BookmarkItem[];
  recents: BookmarkItem[];
  isFavorite: (key: string) => boolean;
  onToggleFavorite: (item: Omit<BookmarkItem, "updatedAt">) => void;
  onRemoveFavorite: (key: string) => void;
  onOpenBookmark: (item: BookmarkItem) => void;
  onOpenDiff: (target: DiffTarget) => void;
  onInspectArchive: (archivePath: string, tab: ArchiveInspectTab) => void;
  onRevealInOs: (
    targetKind: "game_dir" | "mods_dir" | "archive" | "staged",
    archivePath?: string,
    entryName64Hex?: string,
    typeId?: number
  ) => void;
  onCopyText: (value: string, label: string) => void;
  onExtract: () => void;
  onRenameLabel: (newLabel: string) => Promise<void>;
  onStageTextEdit: (newText: string) => Promise<void>;
  onExportTextureDds: (textureIndex: number) => Promise<void>;
  onExportAllTextures?: (format: "png" | "dds") => Promise<void>;
  onLoadTextureMip?: (textureIndex: number, mipLevel: number) => Promise<TextureMipPreview>;
  onReplaceTexture: (
    textureIndex: number,
    sourceFilePath: string,
    allowAutoResize: boolean
  ) => Promise<void>;
  onAddZtdTexture?: (
    name: string,
    sourceFilePath: string,
    targetDxgi?: number,
    generateMips?: boolean
  ) => Promise<void>;
  onRemoveZtdTexture?: (textureIndex: number) => Promise<void>;
  onPageTextures: (newOffset: number) => void;
  requestedTextureIndex?: number | null;
  requestedTextureNonce?: number;
  onReplaceAudioWav: (streamIndex: number, wavFilePath: string) => Promise<void>;
  onReplaceRawBin: (binFilePath: string) => Promise<void>;
  onActiveTextureIndexChange?: (idx: number) => void;
  onTextureAutoResizeChange?: (enabled: boolean) => void;
  onActiveAudioStreamChange?: (streamIndex: number) => void;
  onRevertChange: (archiveRelPath: string, changeId: string) => Promise<void>;
  onRevertAll: () => Promise<void>;
  onExportAsMod: (
    modName: string,
    version: string,
    description: string,
    outDir: string,
    installIntoManager: boolean,
    preferStructural: boolean
  ) => Promise<void>;
  researchMode?: boolean;
  onPageHex: (newOffset: number) => void;
  onExportAudioStream: (streamIndex: number) => Promise<ExportedAudioStream>;
  onExportAllAudioStreams?: () => Promise<void>;
  onOpenExpandedModel: () => void;
  activeLod?: number;
  onSelectLod?: (lod: number) => void;
  onOpenModManager: () => void;
  onOpenHarvester?: () => void;
  onReindex: () => void;
  onLoadBcpackTables?: () => Promise<void>;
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
    case "collision":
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

export function isVehicleEntry(entry: EntryRow): boolean {
  if (entry.asset_kind === "fragment") return true;
  if (
    entry.asset_kind === "drawable" ||
    entry.asset_kind === "drawable_dict" ||
    entry.asset_kind === "texture_dict"
  ) {
    const lower = `${entry.virtual_path} ${entry.display_name}`.toLowerCase();
    return (
      lower.includes("vehicle") ||
      lower.includes("vehshare") ||
      lower.includes("wheel") ||
      lower.includes("rim") ||
      lower.includes("coupe")
    );
  }
  return false;
}

function matchesCategory(entry: EntryRow, cat: CategoryFilter): boolean {
  switch (cat) {
    case "all":
      return true;
    case "vehicles":
      return isVehicleEntry(entry);
    case "textures":
      return entry.asset_kind === "texture_dict" || entry.asset_kind === "texture_store";
    case "models":
      return (
        entry.asset_kind === "drawable" ||
        entry.asset_kind === "drawable_dict" ||
        entry.asset_kind === "fragment" ||
        entry.asset_kind === "collision"
      );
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
  currentFolderPath = "",
  onSelectArchive,
  onNavigateFolder = () => {},
  onUp = () => {},
  entries,
  totalInArchive,
  hasMore,
  loadingMore,
  onLoadMore,
  sortBy,
  sortDir,
  onChangeSort,
  searchResult,
  searchFilters,
  onChangeSearchFilters,
  onApplySearchFilters,
  onLoadMoreSearch,
  searchHasMore,
  onClearSearch,
  selectedEntry,
  selectedEntryIds,
  onSelectEntry,
  onToggleSelectAll,
  onBatchExtract,
  preview,
  previewLoading,
  viewMode,
  rightPaneOpen,
  editState,
  dragActive = false,
  exportSignal = 0,
  favorites,
  recents,
  isFavorite,
  onToggleFavorite,
  onRemoveFavorite,
  onOpenBookmark,
  onOpenDiff,
  onInspectArchive,
  onRevealInOs,
  onCopyText,
  onExtract,
  onRenameLabel,
  onStageTextEdit,
  onExportTextureDds,
  onExportAllTextures,
  onLoadTextureMip,
  onReplaceTexture,
  onAddZtdTexture,
  onRemoveZtdTexture,
  onPageTextures,
  onReplaceAudioWav,
  onReplaceRawBin,
  onActiveTextureIndexChange,
  onTextureAutoResizeChange,
  onActiveAudioStreamChange,
  onRevertChange,
  onRevertAll,
  onExportAsMod,
  researchMode = false,
  onPageHex,
  onExportAudioStream,
  onOpenExpandedModel,
  activeLod,
  onSelectLod,
  onOpenModManager,
  onReindex,
  onLoadBcpackTables,
  requestedTextureIndex,
  requestedTextureNonce,
  onExportAllAudioStreams,
  onOpenHarvester,
}) => {
  const { t, locale } = useI18n();
  const [category, setCategory] = useState<CategoryFilter>("all");
  const [collapsedDirs, setCollapsedDirs] = useState<Record<string, boolean>>({});
  const [drawerOpen, setDrawerOpen] = useState(true);
  const [exportOpen, setExportOpen] = useState(false);
  const [modName, setModName] = useState("My ViceVI Edit Pack");
  const [modVersion, setModVersion] = useState("1.0.0");
  const [modDesc, setModDesc] = useState("");
  const [modOutDir, setModOutDir] = useState(`${profile.game_dir}/mods/exported-mod`);
  const [autoInstall, setAutoInstall] = useState(true);
  const [preferStructural, setPreferStructural] = useState(true);
  const [exportBusy, setExportBusy] = useState(false);
  const [renameSignal, setRenameSignal] = useState(0);
  const [gridLimit, setGridLimit] = useState(GRID_PAGE_SIZE);
  const [ctxMenu, setCtxMenu] = useState<{ x: number; y: number; items: ContextMenuEntry[] } | null>(null);
  const [folderMode, setFolderMode] = useState<FolderViewMode>(() => {
    try {
      return window.localStorage.getItem(FOLDER_MODE_STORAGE_KEY) === "flat" ? "flat" : "tree";
    } catch {
      return "tree";
    }
  });
  const [groupUnresolved, setGroupUnresolved] = useState<boolean>(() => {
    try {
      const saved = window.localStorage.getItem(GROUP_UNRESOLVED_STORAGE_KEY);
      return saved === null ? true : saved === "true";
    } catch {
      return true;
    }
  });
  const [thumbCache, setThumbCache] = useState<Record<string, EntryThumbnail | null>>({});
  const [quickPreviewOpen, setQuickPreviewOpen] = useState(false);
  const [quickTexIdx, setQuickTexIdx] = useState(0);

  const thumbQueueRef = useRef<Array<{ key: string; entry: EntryRow }>>([]);
  const thumbRequestedRef = useRef<Set<string>>(new Set());
  const thumbInFlightRef = useRef(0);
  const mountedRef = useRef(true);

  const scrollRef = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewportH, setViewportH] = useState(640);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    try {
      window.localStorage.setItem(FOLDER_MODE_STORAGE_KEY, folderMode);
    } catch {
      // ignore storage failure
    }
  }, [folderMode]);

  useEffect(() => {
    try {
      window.localStorage.setItem(GROUP_UNRESOLVED_STORAGE_KEY, groupUnresolved ? "true" : "false");
    } catch {
      // ignore storage failure
    }
  }, [groupUnresolved]);

  useEffect(() => {
    setModOutDir(`${profile.game_dir}/mods/exported-mod`);
    setThumbCache({});
    thumbRequestedRef.current.clear();
    thumbQueueRef.current = [];
  }, [profile.id, profile.game_dir]);

  useEffect(() => {
    setGridLimit(GRID_PAGE_SIZE);
  }, [selectedArchivePath, currentFolderPath, searchResult, category, folderMode]);

  useEffect(() => {
    setQuickTexIdx(0);
  }, [selectedEntry?.id, quickPreviewOpen]);

  useEffect(() => {
    if (exportSignal > 0 && editState.changes.length > 0) {
      setExportOpen(true);
    }
  }, [exportSignal, editState.changes.length]);

  useEffect(() => {
    if (!exportOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        setExportOpen(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [exportOpen]);

  useEffect(() => {
    if (!quickPreviewOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" || e.key === " ") {
        e.preventDefault();
        e.stopPropagation();
        setQuickPreviewOpen(false);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [quickPreviewOpen]);

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const updateHeight = () => setViewportH(el.clientHeight || 640);
    updateHeight();
    const ro = new ResizeObserver(updateHeight);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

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

  const stagedSigByKey = useMemo(() => {
    const m = new Map<string, string>();
    for (const ch of editState.changes) {
      m.set(`${ch.archive_rel_path}::${ch.entry_name64_hex}`, `${ch.updated_at}:${ch.new_size}`);
    }
    return m;
  }, [editState.changes]);

  const thumbKeyFor = React.useCallback(
    (entry: EntryRow) => {
      const sig = stagedSigByKey.get(`${entry.archive_path}::${entry.name64_hex}`) ?? "orig";
      return `${entry.archive_path}::${entry.name64_hex}::${entry.type_id}::${sig}`;
    },
    [stagedSigByKey]
  );

  const pumpThumbQueue = React.useCallback(() => {
    while (thumbInFlightRef.current < MAX_CONCURRENT_THUMBS && thumbQueueRef.current.length > 0) {
      const next = thumbQueueRef.current.shift()!;
      thumbInFlightRef.current += 1;
      void viceviApi
        .getEntryThumbnail(
          profile.id,
          next.entry.archive_path,
          next.entry.name64_hex,
          next.entry.type_id
        )
        .then((res) => {
          if (mountedRef.current) {
            setThumbCache((prev) => ({ ...prev, [next.key]: res }));
          }
        })
        .catch(() => {
          if (mountedRef.current) {
            setThumbCache((prev) => ({ ...prev, [next.key]: null }));
          }
        })
        .finally(() => {
          thumbInFlightRef.current -= 1;
          pumpThumbQueue();
        });
    }
  }, [profile.id]);

  const requestThumbnail = React.useCallback(
    (entry: EntryRow) => {
      const key = thumbKeyFor(entry);
      if (thumbRequestedRef.current.has(key)) return;
      thumbRequestedRef.current.add(key);
      thumbQueueRef.current.push({ key, entry });
      pumpThumbQueue();
    },
    [thumbKeyFor, pumpThumbQueue]
  );

  const baseEntries = searchResult ? searchResult.items : entries;
  const filteredEntries = useMemo(
    () => baseEntries.filter((e) => matchesCategory(e, category)),
    [baseEntries, category]
  );

  const effectiveFolderMode: FolderViewMode = searchResult || !selectedArchivePath ? "flat" : folderMode;
  const virtualView = useMemo(
    () =>
      buildVirtualFolderView(
        filteredEntries,
        searchResult ? "" : currentFolderPath,
        effectiveFolderMode,
        groupUnresolved,
        stagedKeys
      ),
    [filteredEntries, searchResult, currentFolderPath, effectiveFolderMode, groupUnresolved, stagedKeys]
  );

  const visibleEntries = effectiveFolderMode === "tree" ? virtualView.files : filteredEntries;
  const visibleFolders = effectiveFolderMode === "tree" ? virtualView.folders : [];
  const showParentRow = !searchResult && effectiveFolderMode === "tree" && currentFolderPath !== "";

  const counts = useMemo(
    () => ({
      all: baseEntries.length,
      vehicles: baseEntries.filter((e) => matchesCategory(e, "vehicles")).length,
      textures: baseEntries.filter((e) => matchesCategory(e, "textures")).length,
      models: baseEntries.filter((e) => matchesCategory(e, "models")).length,
      audio: baseEntries.filter((e) => matchesCategory(e, "audio")).length,
      metadata: baseEntries.filter((e) => matchesCategory(e, "metadata")).length,
      raw: baseEntries.filter((e) => matchesCategory(e, "raw")).length,
    }),
    [baseEntries]
  );

  const looseArchive = useMemo(
    () => archives.find((a) => a.virtual_path === LOOSE_FILES_ARCHIVE) ?? null,
    [archives]
  );
  const rpfArchives = useMemo(
    () => archives.filter((a) => a.virtual_path !== LOOSE_FILES_ARCHIVE),
    [archives]
  );
  const tree = useMemo(() => buildArchiveTree(rpfArchives), [rpfArchives]);
  const activeArchive = archives.find((a) => a.virtual_path === selectedArchivePath) ?? null;
  const isLooseView = selectedArchivePath === LOOSE_FILES_ARCHIVE;

  const selectedVisibleEntries = useMemo(
    () => visibleEntries.filter((e) => selectedEntryIds.has(e.id)),
    [visibleEntries, selectedEntryIds]
  );
  const allVisibleSelected =
    visibleEntries.length > 0 && selectedVisibleEntries.length === visibleEntries.length;

  const useVirtual = visibleEntries.length > 120;
  const startIdx = useVirtual ? Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN) : 0;
  const visibleCount = useVirtual ? Math.ceil(viewportH / ROW_HEIGHT) + OVERSCAN * 2 : visibleEntries.length;
  const endIdx = Math.min(visibleEntries.length, startIdx + visibleCount);
  const windowRows = useVirtual ? visibleEntries.slice(startIdx, endIdx) : visibleEntries;
  const topSpacerH = useVirtual ? startIdx * ROW_HEIGHT : 0;
  const bottomSpacerH = useVirtual ? Math.max(0, (visibleEntries.length - endIdx) * ROW_HEIGHT) : 0;

  const gridRows = visibleEntries.slice(0, gridLimit);

  const openNestedFromEntry = (entry: EntryRow) => {
    if (!entry.is_nested_rpf) return;
    const candidate = `${entry.archive_path}/${entry.display_name}`;
    const byExact = archives.find((a) => a.virtual_path === candidate);
    const byHash = archives.find(
      (a) =>
        a.virtual_path.startsWith(`${entry.archive_path}/`) &&
        a.virtual_path.toLowerCase().includes(entry.name64_hex.toLowerCase())
    );
    const byDisplay = archives.find(
      (a) =>
        a.virtual_path.startsWith(`${entry.archive_path}/`) &&
        a.virtual_path.toLowerCase().endsWith(entry.display_name.toLowerCase())
    );
    const target = byExact ?? byHash ?? byDisplay;
    if (target) {
      onSelectArchive(target.virtual_path);
    }
  };

  const handleListKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement | null;
    if (target && (target.tagName === "INPUT" || target.tagName === "SELECT" || target.tagName === "TEXTAREA")) {
      return;
    }
    if (e.key === "Backspace" && !searchResult) {
      e.preventDefault();
      onUp();
      return;
    }
    if (e.key === " " && selectedEntry) {
      e.preventDefault();
      setQuickPreviewOpen((open) => !open);
      return;
    }
    if (visibleEntries.length === 0) return;
    const curIdx = selectedEntry ? visibleEntries.findIndex((x) => x.id === selectedEntry.id) : -1;
    if (e.key === "ArrowDown") {
      e.preventDefault();
      const nextIdx = Math.min(visibleEntries.length - 1, curIdx + 1);
      const next = visibleEntries[nextIdx];
      onSelectEntry(next, { visible: visibleEntries });
      if (scrollRef.current && useVirtual) {
        const rowTop = nextIdx * ROW_HEIGHT;
        if (rowTop + ROW_HEIGHT > scrollRef.current.scrollTop + viewportH) {
          scrollRef.current.scrollTop = rowTop + ROW_HEIGHT - viewportH;
        }
      }
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      const prevIdx = Math.max(0, curIdx <= 0 ? 0 : curIdx - 1);
      const prev = visibleEntries[prevIdx];
      onSelectEntry(prev, { visible: visibleEntries });
      if (scrollRef.current && useVirtual) {
        const rowTop = prevIdx * ROW_HEIGHT;
        if (rowTop < scrollRef.current.scrollTop) {
          scrollRef.current.scrollTop = rowTop;
        }
      }
    } else if (e.key === "Enter" && selectedEntry?.is_nested_rpf) {
      e.preventDefault();
      openNestedFromEntry(selectedEntry);
    }
  };

  const renderSortButton = (field: EntrySortField, label: string) => {
    const active = sortBy === field;
    return (
      <button
        type="button"
        className={`sort-th-btn ${active ? "active" : ""}`}
        onClick={() => onChangeSort(field)}
      >
        <span>{label}</span>
        {active && (sortDir === "asc" ? <ArrowUp size={11} /> : <ArrowDown size={11} />)}
      </button>
    );
  };

  const openArchiveContextMenu = (e: React.MouseEvent, archive: ArchiveRow) => {
    e.preventDefault();
    e.stopPropagation();
    const key = archiveBookmarkKey(archive.virtual_path);
    const pinned = isFavorite(key);
    const label = archive.virtual_path.split("/").pop() || archive.virtual_path;
    const items: ContextMenuEntry[] = [
      {
        id: "verify-arch",
        label: t("ctx.verifyArchive"),
        icon: <FileSearch size={13} color="var(--accent)" />,
        accent: true,
        onClick: () => onInspectArchive(archive.virtual_path, "integrity"),
      },
      {
        id: "info-arch",
        label: t("ctx.archiveInfo"),
        icon: <Table2 size={13} />,
        onClick: () => onInspectArchive(archive.virtual_path, "info"),
      },
      { id: "sep-arch-0", separator: true },
      {
        id: "fav-arch",
        label: pinned ? t("ctx.unpinFavorite") : t("ctx.pinFavorite"),
        icon: <Star size={13} color={pinned ? "var(--accent)" : undefined} />,
        onClick: () =>
          onToggleFavorite({
            key,
            kind: "archive",
            label,
            archivePath: archive.virtual_path,
          }),
      },
      {
        id: "copy-arch-path",
        label: t("ctx.copyArchivePath"),
        icon: <Copy size={13} />,
        onClick: () => onCopyText(archive.virtual_path, t("ctx.copyArchivePath")),
      },
      { id: "sep-arch-1", separator: true },
      {
        id: "reindex-arch",
        label: t("ctx.reindexArchive"),
        icon: <RefreshCw size={13} />,
        shortcut: "F5",
        onClick: onReindex,
      },
      {
        id: "reveal-arch",
        label: t("ctx.revealArchive"),
        icon: <ExternalLink size={13} />,
        onClick: () => onRevealInOs("archive", archive.virtual_path),
      },
    ];
    setCtxMenu({ x: e.clientX, y: e.clientY, items });
  };

  const openEntryContextMenu = (e: React.MouseEvent, entry: EntryRow) => {
    e.preventDefault();
    e.stopPropagation();
    if (!selectedEntryIds.has(entry.id)) {
      onSelectEntry(entry, { visible: visibleEntries });
    }
    const isStaged = stagedKeys.has(`${entry.archive_path}::${entry.name64_hex}`);
    const favKey = entryBookmarkKey(entry.archive_path, entry.name64_hex);
    const pinned = isFavorite(favKey);
    const multiCount = selectedEntryIds.has(entry.id) ? selectedVisibleEntries.length : 1;
    const canQuickReplace =
      entry.asset_kind === "texture_dict" ||
      entry.asset_kind === "texture_store" ||
      entry.asset_kind === "audio_awc" ||
      entry.asset_kind === "unknown";

    const items: ContextMenuEntry[] = [
      multiCount > 1
        ? {
            id: "batch-extract",
            label: `${t("ctx.extractSelected")} (${multiCount})`,
            icon: <Download size={13} />,
            accent: true,
            onClick: () => onBatchExtract(selectedVisibleEntries),
          }
        : {
            id: "extract-one",
            label: t("ctx.extractEntry"),
            icon: <Download size={13} />,
            accent: true,
            onClick: onExtract,
          },
      ...(canQuickReplace
        ? [
            {
              id: "replace-sandbox",
              label: t("ctx.replaceSandbox"),
              icon: <Upload size={13} />,
              onClick: async () => {
                if (entry.asset_kind === "texture_dict" || entry.asset_kind === "texture_store") {
                  const chosen = await pickFileDialog(t("tex.replaceHint"), [
                    { name: "Textures", extensions: ["dds", "png"] },
                  ]);
                  if (chosen) await onReplaceTexture(0, chosen, false);
                } else if (entry.asset_kind === "audio_awc") {
                  const chosen = await pickFileDialog(t("audio.replaceHint"), [
                    { name: "WAV Audio", extensions: ["wav"] },
                  ]);
                  if (chosen) await onReplaceAudioWav(0, chosen);
                } else {
                  const chosen = await pickFileDialog(t("raw.stageReplace"), [
                    { name: "Binary Files", extensions: ["bin", "dat"] },
                  ]);
                  if (chosen) await onReplaceRawBin(chosen);
                }
              },
            },
          ]
        : []),
      ...(isStaged
        ? [
            {
              id: "compare-diff",
              label: t("ctx.compareStaged"),
              icon: <GitCompareArrows size={13} />,
              accent: true,
              onClick: () =>
                onOpenDiff({
                  archivePath: entry.archive_path,
                  entryPath: entry.display_name,
                  entryName64Hex: entry.name64_hex,
                  typeId: entry.type_id,
                }),
            },
          ]
        : []),
      { id: "sep-1", separator: true },
      {
        id: "copy-name",
        label: t("ctx.copyName"),
        icon: <Copy size={13} />,
        onClick: () => onCopyText(entry.display_name, t("ctx.copyName")),
      },
      {
        id: "copy-vpath",
        label: t("ctx.copyVirtualPath"),
        icon: <Copy size={13} />,
        onClick: () => onCopyText(`${entry.archive_path}::${entry.display_name}`, t("ctx.copyVirtualPath")),
      },
      {
        id: "copy-murmur3",
        label: t("ctx.copyMurmur3"),
        icon: <Hash size={13} />,
        onClick: () => onCopyText(entry.name64_hex, "Murmur3-64"),
      },
      ...(entry.joaat_hex
        ? [
            {
              id: "copy-joaat",
              label: t("ctx.copyJoaat"),
              icon: <Hash size={13} />,
              onClick: () => entry.joaat_hex && onCopyText(entry.joaat_hex, "JOAAT-32"),
            },
          ]
        : []),
      { id: "sep-2", separator: true },
      {
        id: "rename-label",
        label: t("ctx.renameLabel"),
        icon: <Edit2 size={13} />,
        onClick: () => {
          onSelectEntry(entry, { visible: visibleEntries });
          setRenameSignal((n) => n + 1);
        },
      },
      {
        id: "pin-fav",
        label: pinned ? t("ctx.unpinFavorite") : t("ctx.pinFavorite"),
        icon: <Star size={13} color={pinned ? "var(--accent)" : undefined} />,
        onClick: () =>
          onToggleFavorite({
            key: favKey,
            kind: "entry",
            label: entry.display_name,
            archivePath: entry.archive_path,
            entryName64Hex: entry.name64_hex,
            typeId: entry.type_id,
          }),
      },
      { id: "sep-3", separator: true },
      ...(isStaged
        ? [
            {
              id: "reveal-staged",
              label: t("ctx.revealStaged"),
              icon: <ExternalLink size={13} />,
              onClick: () => onRevealInOs("staged", entry.archive_path, entry.name64_hex, entry.type_id),
            },
          ]
        : []),
      {
        id: "quick-preview",
        label: t("explorer.quickPreview"),
        icon: <Eye size={13} />,
        shortcut: "Space",
        onClick: () => {
          onSelectEntry(entry, { visible: visibleEntries });
          setQuickPreviewOpen(true);
        },
      },
      {
        id: "reveal-archive",
        label: t("ctx.revealArchive"),
        icon: <ExternalLink size={13} />,
        onClick: () =>
          entry.archive_path === LOOSE_FILES_ARCHIVE
            ? onRevealInOs("archive", entry.archive_path, entry.name64_hex, entry.type_id)
            : onRevealInOs("archive", entry.archive_path),
      },
    ];
    setCtxMenu({ x: e.clientX, y: e.clientY, items });
  };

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
            onContextMenu={(e) => {
              if (node.archive) openArchiveContextMenu(e, node.archive);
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
                  title={hasStaged ? t("explorer.stagedChangesLabel") : node.archive.status}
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
      await onExportAsMod(
        modName.trim(),
        modVersion.trim() || "1.0.0",
        modDesc.trim(),
        modOutDir.trim(),
        autoInstall,
        preferStructural
      );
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
              <strong style={{ color: "var(--accent)" }}>{t("explorer.editModeActive")}</strong> — {t("explorer.editBannerDesc")}{" "}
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
              {editState.changes.length}{" "}
              {editState.changes.length === 1 ? t("explorer.stagedChange") : t("explorer.stagedChanges")}
            </button>
            <button
              type="button"
              className="btn btn-secondary btn-sm"
              disabled={editState.changes.length === 0}
              onClick={() => setExportOpen(true)}
            >
              <PackagePlus size={12} />
              <span>{t("explorer.exportModToml")}</span>
            </button>
          </div>
        </div>
      )}

      <div className={`workbench ${rightPaneOpen ? "" : "no-right"}`}>
        <aside className="pane-sidebar" aria-label={t("explorer.vfsArchives")}>
          <div className="pane-sidebar-scroll">
            <section className="sidebar-section">
              <div className="sidebar-section-header">
                <span>{t("explorer.assetFilter")}</span>
              </div>
              <div className="asset-filter-grid" role="group" aria-label={t("explorer.assetFilter")}>
                {(
                  [
                    ["all", t("explorer.filterAll")],
                    ["vehicles", t("explorer.filterVehicles")],
                    ["textures", t("explorer.filterTextures")],
                    ["models", t("explorer.filterModels")],
                    ["audio", t("explorer.filterAudio")],
                    ["metadata", t("explorer.filterMetadata")],
                    ["raw", t("explorer.filterRaw")],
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
              </div>
              <button
                type="button"
                className="sidebar-item"
                style={{ marginTop: 4 }}
                onClick={onOpenModManager}
                title={t("menu.modManager")}
              >
                <span className="sidebar-item-main">
                  <Layers size={13} color="var(--muted)" />
                  <span>{t("explorer.filterMods")}</span>
                </span>
              </button>
            </section>

            {favorites.length > 0 && (
              <section className="sidebar-section">
                <div className="sidebar-section-header">
                  <span>{t("explorer.favorites")}</span>
                  <span className="mono tabular">{favorites.length}</span>
                </div>
                {favorites.map((fav) => (
                  <div className="bookmark-row" key={fav.key}>
                    <button
                      type="button"
                      className="sidebar-item"
                      style={{ flex: 1, minWidth: 0 }}
                      onClick={() => onOpenBookmark(fav)}
                      title={fav.archivePath}
                    >
                      <span className="sidebar-item-main">
                        <Star size={12} color="var(--accent)" style={{ flexShrink: 0 }} />
                        <span className="truncate">{fav.label}</span>
                      </span>
                    </button>
                    <button
                      type="button"
                      className="bookmark-remove-btn"
                      onClick={() => onRemoveFavorite(fav.key)}
                      title={t("ctx.unpinFavorite")}
                      aria-label={t("ctx.unpinFavorite")}
                    >
                      <X size={11} />
                    </button>
                  </div>
                ))}
              </section>
            )}

            {recents.length > 0 && (
              <section className="sidebar-section">
                <div className="sidebar-section-header">
                  <span>{t("explorer.recent")}</span>
                  <span className="mono tabular">{recents.length}</span>
                </div>
                {recents.slice(0, 4).map((rec) => (
                  <button
                    key={rec.key}
                    type="button"
                    className="sidebar-item"
                    onClick={() => onOpenBookmark(rec)}
                    title={rec.archivePath}
                  >
                    <span className="sidebar-item-main">
                      <Clock size={12} color="var(--subtle)" style={{ flexShrink: 0 }} />
                      <span className="truncate">{rec.label}</span>
                    </span>
                  </button>
                ))}
              </section>
            )}

            <section className="sidebar-section">
              <div className="sidebar-section-header">
                <span>{t("explorer.vfsArchives")}</span>
                <span className="mono tabular">{rpfArchives.length} RPF</span>
              </div>
              {looseArchive && (
                <button
                  type="button"
                  className={`sidebar-item sidebar-loose-pin ${selectedArchivePath === LOOSE_FILES_ARCHIVE && !searchResult ? "active" : ""}`}
                  onClick={() => onSelectArchive(LOOSE_FILES_ARCHIVE)}
                  title={profile.game_dir}
                >
                  <span className="sidebar-item-main">
                    <FolderOpen size={14} color="var(--accent)" style={{ flexShrink: 0 }} />
                    <span className="truncate">{t("explorer.looseFilesLabel")}</span>
                  </span>
                  <span style={{ display: "inline-flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
                    {looseArchive.entry_count > 0 && (
                      <span className="mono tabular" style={{ fontSize: 10.5, color: "var(--subtle)" }}>
                        {looseArchive.entry_count}
                      </span>
                    )}
                    <span
                      className={`status-dot ${stagedByArchive.has(LOOSE_FILES_ARCHIVE) ? "dot-accent" : "dot-green"}`}
                      style={{ width: 6, height: 6 }}
                    />
                  </span>
                </button>
              )}
              {tree.length > 0 ? (
                renderTree(tree)
              ) : !looseArchive ? (
                <div style={{ padding: "8px", fontSize: 12, color: "var(--subtle)" }}>
                  {t("explorer.noIndexedArchives")}
                </div>
              ) : null}
            </section>
          </div>

          <div className="pane-sidebar-footer">
            <div className="sidebar-summary-card">
              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
                <span style={{ color: "var(--muted)" }}>{t("explorer.archivesMounted")}</span>
                <span className="mono tabular" style={{ color: "var(--text)", fontWeight: 600 }}>
                  {rpfArchives.length}
                </span>
              </div>
              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
                <span style={{ color: "var(--muted)" }}>
                  {editMode ? t("explorer.stagedChangesLabel") : t("explorer.indexedEntries")}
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

        <main className="pane-center">
          <div className="pane-center-header">
            <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
              <h1 style={{ margin: 0, fontSize: 15, fontWeight: 600, letterSpacing: "-0.01em" }} className="truncate">
                {searchResult
                  ? t("explorer.globalSearchResults")
                  : isLooseView
                    ? currentFolderPath
                      ? currentFolderPath.split("/").pop()
                      : t("explorer.looseFilesLabel")
                    : activeArchive
                      ? currentFolderPath === UNRESOLVED_FOLDER_SEGMENT
                        ? t("explorer.unresolvedFolder")
                        : currentFolderPath
                          ? currentFolderPath.split("/").pop()
                          : activeArchive.virtual_path.split("/").pop()
                      : t("explorer.selectArchive")}
              </h1>
              <span className="pill pill-neutral pill-mono">
                {searchResult
                  ? `${visibleEntries.length} ${t("explorer.searchResultsCount")}`
                  : effectiveFolderMode === "tree" && visibleFolders.length > 0
                    ? `${visibleFolders.length + visibleEntries.length} ${t("explorer.itemsCount")}`
                    : totalInArchive > entries.length
                      ? `${visibleEntries.length} / ${totalInArchive}`
                      : `${visibleEntries.length}`}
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
                      : isLooseView
                        ? t("explorer.looseMounted")
                        : editMode
                          ? t("explorer.overlayMounted")
                          : t("explorer.mounted")}
                  </span>
                </span>
              )}
              {searchResult?.used_fuzzy_fallback && (
                <span className="pill pill-amber">{t("explorer.fuzzy")}</span>
              )}
            </div>

            <div style={{ display: "flex", alignItems: "center", gap: 8, flexShrink: 0 }}>
              {!searchResult && activeArchive && (
                <div className="explorer-view-controls">
                  <div className="segmented" role="group" aria-label={t("explorer.treeView")}>
                    <button
                      type="button"
                      className={`segmented-btn ${folderMode === "tree" ? "active" : ""}`}
                      aria-pressed={folderMode === "tree"}
                      onClick={() => setFolderMode("tree")}
                      style={{ height: 22, padding: "0 7px", fontSize: 11, display: "inline-flex", alignItems: "center", gap: 4 }}
                    >
                      <Folder size={11} />
                      <span>{t("explorer.treeView")}</span>
                    </button>
                    <button
                      type="button"
                      className={`segmented-btn ${folderMode === "flat" ? "active" : ""}`}
                      aria-pressed={folderMode === "flat"}
                      onClick={() => setFolderMode("flat")}
                      style={{ height: 22, padding: "0 7px", fontSize: 11, display: "inline-flex", alignItems: "center", gap: 4 }}
                    >
                      <List size={11} />
                      <span>{t("explorer.flatView")}</span>
                    </button>
                  </div>
                  {folderMode === "tree" && virtualView.hasMixedUnresolved && (
                    <button
                      type="button"
                      className={`explorer-toggle-btn ${groupUnresolved ? "active" : ""}`}
                      aria-pressed={groupUnresolved}
                      onClick={() => setGroupUnresolved((v) => !v)}
                    >
                      <Hash size={11} />
                      <span>{t("explorer.groupUnresolved")}</span>
                    </button>
                  )}
                </div>
              )}
              {selectedVisibleEntries.length > 1 && (
                <button
                  type="button"
                  className="btn btn-primary btn-sm"
                  onClick={() => onBatchExtract(selectedVisibleEntries)}
                >
                  <Download size={12} />
                  <span>
                    {t("explorer.extractSelected")} ({selectedVisibleEntries.length})
                  </span>
                </button>
              )}
              {activeArchive && !searchResult && !isLooseView && (
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  onClick={() => onInspectArchive(activeArchive.virtual_path, "integrity")}
                >
                  <FileSearch size={12} /> {t("explorer.inspectArchive")}
                </button>
              )}
              {searchResult && (
                <button type="button" className="btn btn-secondary btn-sm" onClick={onClearSearch}>
                  <X size={12} /> {t("explorer.clear")}
                </button>
              )}
              <button type="button" className="btn btn-secondary btn-sm" onClick={onReindex}>
                <RefreshCw size={12} /> {t("explorer.reindex")}
              </button>
            </div>
          </div>

          {searchResult && (
            <div
              style={{
                padding: "7px 14px",
                borderBottom: "1px solid var(--border-subtle)",
                display: "flex",
                alignItems: "center",
                gap: 8,
                flexWrap: "wrap",
                background: "var(--surface)",
              }}
            >
              <input
                className="text-input mono"
                style={{ width: 150, padding: "4px 8px", fontSize: 11 }}
                placeholder={t("explorer.searchExtPlaceholder")}
                value={searchFilters.extension}
                onChange={(e) => onChangeSearchFilters({ ...searchFilters, extension: e.target.value })}
              />
              <select
                className="select-compact"
                value={searchFilters.assetKind}
                onChange={(e) => onChangeSearchFilters({ ...searchFilters, assetKind: e.target.value })}
              >
                <option value="">{t("explorer.searchKindAll")}</option>
                <option value="texture_dict">ZTD</option>
                <option value="texture_store">TTPF</option>
                <option value="drawable">ZDR</option>
                <option value="drawable_dict">ZDD</option>
                <option value="fragment">ZFT</option>
                <option value="audio_awc">AWC</option>
                <option value="metadata_psin">PSIN</option>
                <option value="metadata_rbf0">RBF0</option>
                <option value="text_table">GXT</option>
                <option value="xml_text">XML / TXT</option>
              </select>
              <select
                className="select-compact"
                value={searchFilters.specCoverage}
                onChange={(e) => onChangeSearchFilters({ ...searchFilters, specCoverage: e.target.value })}
              >
                <option value="">{t("explorer.searchCovAll")}</option>
                <option value="verified">{t("explorer.searchCovVerified")}</option>
                <option value="partial">{t("explorer.searchCovPartial")}</option>
                <option value="unverified_raw">{t("explorer.searchCovRaw")}</option>
              </select>
              <select
                className="select-compact"
                aria-label={t("explorer.sortBy")}
                value={sortBy}
                onChange={(e) => onChangeSort(e.target.value as EntrySortField)}
              >
                <option value="name">{t("explorer.colName")}</option>
                <option value="kind">{t("explorer.colKind")}</option>
                <option value="coverage">{t("explorer.colCoverage")}</option>
                <option value="storage">{t("explorer.colStorage")}</option>
                <option value="size">{t("explorer.colSize")}</option>
              </select>
              <button type="button" className="btn btn-primary btn-sm" onClick={onApplySearchFilters}>
                {t("explorer.searchApply")}
              </button>
            </div>
          )}

          <div
            className="pane-center-scroll"
            ref={scrollRef}
            tabIndex={0}
            onKeyDown={handleListKeyDown}
            onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}
          >
            {activeArchive?.status !== "ok" && activeArchive?.error_message && !searchResult && (
              <div className="alert-banner alert-red" style={{ margin: 16 }}>
                <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                  <AlertTriangle size={16} color="var(--red)" />
                  <span>
                    {t("explorer.isolatedWarning")} <span className="mono">{activeArchive.error_message}</span>
                  </span>
                </div>
              </div>
            )}

            {!showParentRow && visibleFolders.length === 0 && visibleEntries.length === 0 ? (
              <div className="empty-state" style={{ marginTop: 40 }}>
                <Archive size={26} color="var(--subtle)" />
                <span style={{ fontSize: 13, fontWeight: 500, color: "var(--text)" }}>{t("explorer.noEntriesMatch")}</span>
                <span style={{ fontSize: 12 }}>{t("explorer.noEntriesHint")}</span>
              </div>
            ) : viewMode === "list" ? (
              <>
                <table className="entry-table">
                  <thead>
                    <tr>
                      <th style={{ width: 28, paddingRight: 0 }}>
                        <input
                          type="checkbox"
                          className="entry-checkbox"
                          aria-label={t("menu.selectAllVisible")}
                          checked={allVisibleSelected}
                          onChange={() => onToggleSelectAll(visibleEntries)}
                        />
                      </th>
                      <th>{renderSortButton("name", t("explorer.colName"))}</th>
                      <th>{renderSortButton("kind", t("explorer.colKind"))}</th>
                      <th>{renderSortButton("coverage", t("explorer.colCoverage"))}</th>
                      <th>{renderSortButton("storage", t("explorer.colStorage"))}</th>
                      <th className="right">{renderSortButton("size", t("explorer.colSize"))}</th>
                      <th>{t("explorer.colSource")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {showParentRow && (
                      <tr
                        key="__parent__"
                        className="folder-row parent-row"
                        style={{ height: ROW_HEIGHT, cursor: "pointer" }}
                        tabIndex={0}
                        title={t("explorer.parentFolder")}
                        onClick={() => onNavigateFolder(parentFolderPath(currentFolderPath))}
                        onDoubleClick={() => onNavigateFolder(parentFolderPath(currentFolderPath))}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.preventDefault();
                            onNavigateFolder(parentFolderPath(currentFolderPath));
                          }
                        }}
                      >
                        <td style={{ width: 28, paddingRight: 0 }} />
                        <td>
                          <div className="entry-name-cell">
                            <FolderOpen size={15} color="var(--muted)" className="row-icon" />
                            <span className="mono">..</span>
                          </div>
                        </td>
                        <td className="mono row-muted" style={{ fontSize: 11.5 }}>{t("explorer.folderKind")}</td>
                        <td className="row-muted">—</td>
                        <td className="row-muted">—</td>
                        <td className="right row-muted">—</td>
                        <td className="row-muted">—</td>
                      </tr>
                    )}
                    {visibleFolders.map((folder: VirtualFolderItem) => {
                      const folderLabel = folder.isUnresolvedBucket
                        ? t("explorer.unresolvedFolder")
                        : folder.name;
                      return (
                        <tr
                          key={`folder-${folder.path}`}
                          className={`folder-row ${folder.isUnresolvedBucket ? "unresolved-row" : ""}`}
                          style={{ height: ROW_HEIGHT, cursor: "pointer" }}
                          tabIndex={0}
                          title={t("explorer.openFolderHint")}
                          onDoubleClick={() => onNavigateFolder(folder.path)}
                          onClick={(e) => {
                            if (e.detail >= 2) onNavigateFolder(folder.path);
                          }}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") {
                              e.preventDefault();
                              onNavigateFolder(folder.path);
                            }
                          }}
                        >
                          <td style={{ width: 28, paddingRight: 0 }} />
                          <td>
                            <div className="entry-name-cell">
                              {folder.isUnresolvedBucket ? (
                                <Hash size={15} color="var(--amber)" className="row-icon" />
                              ) : (
                                <Folder size={15} color="var(--accent)" className="row-icon" />
                              )}
                              <span className="truncate">{folderLabel}</span>
                              {folder.hasStaged && (
                                <span className="pill pill-accent pill-mono pill-row-override" style={{ padding: "0 5px", fontSize: 10 }}>
                                  M
                                </span>
                              )}
                            </div>
                          </td>
                          <td className="mono row-muted" style={{ fontSize: 11.5 }}>
                            {t("explorer.folderKind")}
                          </td>
                          <td className="row-muted" style={{ fontSize: 11 }}>
                            {folder.entryCount} {t("explorer.itemsCount")}
                          </td>
                          <td className="row-muted">—</td>
                          <td className="mono tabular right row-muted" style={{ fontSize: 11 }}>
                            {formatBytes(folder.totalSize, locale)}
                          </td>
                          <td className="mono row-muted" style={{ fontSize: 11 }}>
                            {folder.isUnresolvedBucket ? "hash" : "vfs"}
                          </td>
                        </tr>
                      );
                    })}
                    {topSpacerH > 0 && (
                      <tr aria-hidden="true">
                        <td colSpan={7} style={{ height: topSpacerH, padding: 0, border: 0 }} />
                      </tr>
                    )}
                    {windowRows.map((entry) => {
                      const isPrimarySelected = selectedEntry?.id === entry.id;
                      const isMultiChecked = selectedEntryIds.has(entry.id);
                      const isStaged = stagedKeys.has(`${entry.archive_path}::${entry.name64_hex}`);
                      const rowLabel = effectiveFolderMode === "tree" ? entryBaseName(entry) : entry.display_name;
                      const covClass =
                        entry.spec_coverage === "verified"
                          ? "pill-green"
                          : entry.spec_coverage === "partial"
                            ? "pill-amber"
                            : "pill-red";

                      return (
                        <tr
                          key={`${entry.archive_path}-${entry.id}`}
                          className={isPrimarySelected ? "selected" : isMultiChecked ? "multi-selected" : ""}
                          style={{ height: ROW_HEIGHT }}
                          aria-selected={isPrimarySelected || isMultiChecked}
                          title={entry.is_nested_rpf ? t("explorer.openNestedHint") : entry.display_name}
                          onClick={(e) =>
                            onSelectEntry(entry, {
                              ctrl: e.ctrlKey || e.metaKey,
                              shift: e.shiftKey,
                              visible: visibleEntries,
                            })
                          }
                          onDoubleClick={() => {
                            if (entry.is_nested_rpf) openNestedFromEntry(entry);
                          }}
                          onContextMenu={(e) => openEntryContextMenu(e, entry)}
                        >
                          <td
                            style={{ width: 28, paddingRight: 0 }}
                            onClick={(e) => {
                              e.stopPropagation();
                              onSelectEntry(entry, { ctrl: true, visible: visibleEntries });
                            }}
                          >
                            <input
                              type="checkbox"
                              className="entry-checkbox"
                              checked={isMultiChecked}
                              onChange={() => {}}
                              aria-label={entry.display_name}
                            />
                          </td>
                          <td>
                            <div className="entry-name-cell">
                              <EntryIcon kind={entry.asset_kind} className="row-icon" />
                              <span className="truncate" style={{ fontWeight: isPrimarySelected ? 600 : 400 }}>
                                {rowLabel}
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
                              {coverageLabel(entry.spec_coverage, locale)}
                            </span>
                          </td>
                          <td className="row-muted" style={{ fontSize: 11.5 }}>
                            {storageFormLabel(entry.storage_form, locale)}
                          </td>
                          <td
                            className="mono tabular right"
                            style={{ fontSize: 11 }}
                            title={`${formatBytes(entry.stored_size, locale)} / ${formatBytes(entry.decoded_size, locale)}`}
                          >
                            {formatBytes(entry.decoded_size, locale)}
                          </td>
                          <td className="mono row-muted" style={{ fontSize: 11 }}>
                            {entry.name_source}
                          </td>
                        </tr>
                      );
                    })}
                    {bottomSpacerH > 0 && (
                      <tr aria-hidden="true">
                        <td colSpan={7} style={{ height: bottomSpacerH, padding: 0, border: 0 }} />
                      </tr>
                    )}
                  </tbody>
                </table>
                {hasMore && !searchResult && (
                  <div style={{ padding: "12px 16px", display: "flex", justifyContent: "center" }}>
                    <button
                      type="button"
                      className="btn btn-secondary"
                      disabled={loadingMore}
                      onClick={onLoadMore}
                    >
                      {loadingMore
                        ? t("common.loading")
                        : `${t("explorer.loadMore")} (${entries.length} / ${totalInArchive})`}
                    </button>
                  </div>
                )}
                {searchResult && searchHasMore && (
                  <div style={{ padding: "12px 16px", display: "flex", justifyContent: "center" }}>
                    <button
                      type="button"
                      className="btn btn-secondary"
                      disabled={loadingMore}
                      onClick={onLoadMoreSearch}
                    >
                      {loadingMore ? t("common.loading") : t("explorer.loadMore")}
                    </button>
                  </div>
                )}
              </>
            ) : (
              <>
                <div className="entry-grid">
                  {showParentRow && (
                    <button
                      key="__parent__"
                      type="button"
                      className="entry-card folder-card"
                      title={t("explorer.parentFolder")}
                      onClick={() => onNavigateFolder(parentFolderPath(currentFolderPath))}
                    >
                      <div className="entry-card-thumb">
                        <div className="entry-card-thumb-fallback">
                          <FolderOpen size={28} color="var(--muted)" />
                        </div>
                      </div>
                      <span className="truncate entry-card-label mono">..</span>
                      <div className="entry-card-meta mono row-muted">
                        <span>{t("explorer.parentFolder")}</span>
                      </div>
                    </button>
                  )}
                  {visibleFolders.map((folder: VirtualFolderItem) => {
                    const folderLabel = folder.isUnresolvedBucket
                      ? t("explorer.unresolvedFolder")
                      : folder.name;
                    return (
                      <button
                        key={`folder-${folder.path}`}
                        type="button"
                        className={`entry-card folder-card ${folder.isUnresolvedBucket ? "unresolved-card" : ""}`}
                        title={t("explorer.openFolderHint")}
                        onClick={(e) => {
                          if (e.detail >= 2) onNavigateFolder(folder.path);
                        }}
                        onDoubleClick={() => onNavigateFolder(folder.path)}
                      >
                        <div className="entry-card-thumb">
                          <div className="entry-card-thumb-fallback">
                            {folder.isUnresolvedBucket ? (
                              <Hash size={28} color="var(--amber)" />
                            ) : (
                              <Folder size={28} color="var(--accent)" />
                            )}
                          </div>
                          {folder.hasStaged && (
                            <span className="entry-card-staged-badge pill pill-accent pill-mono">M</span>
                          )}
                          <span className="entry-card-ext-badge mono">
                            {folder.entryCount}
                          </span>
                        </div>
                        <span className="truncate entry-card-label">{folderLabel}</span>
                        <div className="entry-card-meta mono tabular row-muted">
                          <span>{t("explorer.folderKind")}</span>
                          <span>{formatBytes(folder.totalSize, locale)}</span>
                        </div>
                      </button>
                    );
                  })}
                  {gridRows.map((entry) => {
                    const isSelected = selectedEntry?.id === entry.id;
                    const isMultiChecked = selectedEntryIds.has(entry.id);
                    const isStaged = stagedKeys.has(`${entry.archive_path}::${entry.name64_hex}`);
                    const tKey = thumbKeyFor(entry);
                    const cardLabel = effectiveFolderMode === "tree" ? entryBaseName(entry) : entry.display_name;
                    return (
                      <GridEntryCard
                        key={`${entry.archive_path}-${entry.id}`}
                        entry={entry}
                        label={cardLabel}
                        isSelected={isSelected}
                        isMultiChecked={isMultiChecked}
                        isStaged={isStaged}
                        thumbnail={thumbCache[tKey]}
                        renderFallbackIcon={(kind) => <EntryIcon kind={kind} />}
                        onRequestThumbnail={requestThumbnail}
                        onSelect={(e) =>
                          onSelectEntry(entry, {
                            ctrl: e.ctrlKey || e.metaKey,
                            shift: e.shiftKey,
                            visible: visibleEntries,
                          })
                        }
                        onDoubleClick={() => {
                          if (entry.is_nested_rpf) openNestedFromEntry(entry);
                        }}
                        onContextMenu={(e) => openEntryContextMenu(e, entry)}
                        onQuickPreview={() => setQuickPreviewOpen(true)}
                      />
                    );
                  })}
                </div>
                {visibleEntries.length > gridLimit && (
                  <div style={{ padding: "12px 16px", display: "flex", justifyContent: "center" }}>
                    <button
                      type="button"
                      className="btn btn-secondary"
                      onClick={() => setGridLimit((n) => n + GRID_PAGE_SIZE)}
                    >
                      {t("explorer.showMoreGrid")} ({t("explorer.showingCount")} {gridRows.length} / {visibleEntries.length})
                    </button>
                  </div>
                )}
              </>
            )}
          </div>

          {showDrawer && (
            <section className="staged-drawer" id="staged-drawer" aria-label={t("explorer.stagedDrawer")}>
              <div className="staged-drawer-header">
                <div style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0 }}>
                  <Layers size={14} color="var(--accent)" />
                  <strong style={{ fontSize: 12.5 }}>{t("explorer.stagedDrawer")}</strong>
                  <span className="pill pill-neutral pill-mono" style={{ color: "var(--accent)" }}>
                    {editState.changes.length}
                  </span>
                </div>

                <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                  <button
                    type="button"
                    className="btn btn-danger-ghost btn-sm"
                    disabled={editState.changes.length === 0}
                    onClick={onRevertAll}
                  >
                    <Undo2 size={12} /> {t("explorer.revertAll")}
                  </button>
                  <button
                    type="button"
                    className="btn btn-primary btn-sm"
                    disabled={editState.changes.length === 0}
                    onClick={() => setExportOpen(true)}
                  >
                    <PackagePlus size={12} /> {t("explorer.exportModPackage")}
                  </button>
                </div>
              </div>

              {editState.changes.length === 0 ? (
                <div style={{ padding: "14px 16px", fontSize: 12, color: "var(--muted)" }}>
                  {t("explorer.noStagedChanges")}
                </div>
              ) : (
                <ul className="staged-list">
                  {editState.changes.map((ch) => (
                    <li key={`${ch.archive_rel_path}-${ch.id}`} className="staged-item">
                      <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
                        <span className="pill pill-accent pill-mono" style={{ padding: "1px 6px", fontSize: 10 }}>
                          {ch.kind === "text" ? t("explorer.editedBadge") : t("explorer.replacedBadge")}
                        </span>
                        <div style={{ minWidth: 0, display: "flex", alignItems: "baseline", gap: 8 }}>
                          <span style={{ fontWeight: 500, fontSize: 12 }}>{ch.entry_path}</span>
                          <span className="mono truncate" style={{ fontSize: 11, color: "var(--subtle)" }}>
                            {ch.archive_rel_path} · {formatBytes(ch.new_size, locale)}
                          </span>
                        </div>
                      </div>
                      <div style={{ display: "flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
                        <button
                          type="button"
                          className="btn btn-secondary btn-sm"
                          onClick={() =>
                            onOpenDiff({
                              archivePath: ch.archive_rel_path,
                              entryPath: ch.entry_path,
                              entryName64Hex: ch.entry_name64_hex,
                              typeId: ch.type_id,
                            })
                          }
                        >
                          <GitCompareArrows size={12} /> {t("explorer.compare")}
                        </button>
                        <button
                          type="button"
                          className="btn btn-danger-ghost btn-sm"
                          onClick={() => onRevertChange(ch.archive_rel_path, ch.id)}
                        >
                          <Undo2 size={12} /> {t("explorer.revert")}
                        </button>
                      </div>
                    </li>
                  ))}
                </ul>
              )}
            </section>
          )}
        </main>

        {rightPaneOpen && (
          <InspectorPane
            profileId={profile.id}
            entry={selectedEntry}
            preview={preview}
            loading={previewLoading}
            editMode={editMode}
            researchMode={researchMode}
            isStaged={
              !!selectedEntry &&
              stagedKeys.has(`${selectedEntry.archive_path}::${selectedEntry.name64_hex}`)
            }
            dragActive={dragActive}
            renameSignal={renameSignal}
            onExtract={onExtract}
            onOpenDiff={
              selectedEntry
                ? () =>
                    onOpenDiff({
                      archivePath: selectedEntry.archive_path,
                      entryPath: selectedEntry.display_name,
                      entryName64Hex: selectedEntry.name64_hex,
                      typeId: selectedEntry.type_id,
                    })
                : undefined
            }
            onRenameLabel={onRenameLabel}
            onStageTextEdit={onStageTextEdit}
            onExportTextureDds={onExportTextureDds}
            onExportAllTextures={onExportAllTextures}
            onLoadTextureMip={onLoadTextureMip}
            onReplaceTexture={onReplaceTexture}
            onAddZtdTexture={onAddZtdTexture}
            onRemoveZtdTexture={onRemoveZtdTexture}
            onPageTextures={onPageTextures}
            onReplaceAudioWav={onReplaceAudioWav}
            onReplaceRawBin={onReplaceRawBin}
            onActiveTextureIndexChange={onActiveTextureIndexChange}
            onTextureAutoResizeChange={onTextureAutoResizeChange}
            onActiveAudioStreamChange={onActiveAudioStreamChange}
            onPageHex={onPageHex}
            onExportAudioStream={onExportAudioStream}
            onOpenExpandedModel={onOpenExpandedModel}
            activeLod={activeLod}
            onSelectLod={onSelectLod}
            onOpenModManager={onOpenModManager}
            onLoadBcpackTables={onLoadBcpackTables}
            requestedTextureIndex={requestedTextureIndex}
            requestedTextureNonce={requestedTextureNonce}
            onExportAllAudioStreams={onExportAllAudioStreams}
            onOpenHarvester={onOpenHarvester}
          />
        )}
      </div>

      {ctxMenu && (
        <ContextMenu
          x={ctxMenu.x}
          y={ctxMenu.y}
          items={ctxMenu.items}
          onClose={() => setCtxMenu(null)}
        />
      )}

      {exportOpen && (
        <div
          className="modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-label={t("explorer.exportModalTitle")}
          onClick={(e) => {
            if (e.target === e.currentTarget) setExportOpen(false);
          }}
        >
          <form className="modal-card" onSubmit={handleExportSubmit}>
            <div className="modal-header">
              <strong>{t("explorer.exportModalTitle")}</strong>
              <button
                type="button"
                className="btn-icon"
                onClick={() => setExportOpen(false)}
                aria-label={t("common.close")}
              >
                <X size={16} />
              </button>
            </div>
            <div className="modal-body">
              <div className="form-field">
                <label className="form-label" htmlFor="exp-mod-name">{t("explorer.modName")}</label>
                <input id="exp-mod-name" className="text-input" value={modName} onChange={(e) => setModName(e.target.value)} required />
              </div>
              <div className="form-field">
                <label className="form-label" htmlFor="exp-mod-ver">{t("explorer.modVersion")}</label>
                <input id="exp-mod-ver" className="text-input mono" value={modVersion} onChange={(e) => setModVersion(e.target.value)} />
              </div>
              <div className="form-field">
                <label className="form-label" htmlFor="exp-mod-desc">{t("explorer.modDescription")}</label>
                <input id="exp-mod-desc" className="text-input" value={modDesc} onChange={(e) => setModDesc(e.target.value)} placeholder={t("explorer.modDescPlaceholder")} />
              </div>
              <div className="form-field">
                <label className="form-label" htmlFor="exp-mod-dir">{t("explorer.outputFolder")}</label>
                <div style={{ display: "flex", gap: 6 }}>
                  <input
                    id="exp-mod-dir"
                    className="text-input mono"
                    style={{ flex: 1 }}
                    value={modOutDir}
                    onChange={(e) => setModOutDir(e.target.value)}
                    required
                  />
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    onClick={async () => {
                      const chosen = await pickFolderDialog(t("explorer.outputFolder"), modOutDir);
                      if (chosen) setModOutDir(chosen);
                    }}
                  >
                    {t("settings.browse")}
                  </button>
                </div>
              </div>
              <label style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12.5 }}>
                <input
                  type="checkbox"
                  checked={preferStructural}
                  onChange={(e) => setPreferStructural(e.target.checked)}
                />
                {t("explorer.preferStructural")}
              </label>
              <label style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12.5 }}>
                <input type="checkbox" checked={autoInstall} onChange={(e) => setAutoInstall(e.target.checked)} />
                {t("explorer.autoInstallMod")}
              </label>
            </div>
            <div className="modal-footer">
              <button type="button" className="btn btn-secondary" onClick={() => setExportOpen(false)}>
                {t("settings.cancel")}
              </button>
              <button type="submit" className="btn btn-primary" disabled={exportBusy || !modName.trim()}>
                <PackagePlus size={13} /> {t("explorer.exportModPackage")}
              </button>
            </div>
          </form>
        </div>
      )}

      {quickPreviewOpen && selectedEntry && (
        <div
          className="modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-label={t("explorer.quickPreview")}
          onClick={(e) => {
            if (e.target === e.currentTarget) setQuickPreviewOpen(false);
          }}
        >
          <div className="modal-card quick-preview-card">
            <div className="modal-header">
              <div style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0 }}>
                <EntryIcon kind={selectedEntry.asset_kind} />
                <strong className="truncate">{selectedEntry.display_name}</strong>
                <span className="pill pill-neutral pill-mono">
                  {assetKindShort(selectedEntry.asset_kind, selectedEntry.extension)}
                </span>
              </div>
              <button
                type="button"
                className="btn-icon btn-icon-sm"
                onClick={() => setQuickPreviewOpen(false)}
                aria-label={t("common.close")}
              >
                <X size={14} />
              </button>
            </div>
            <div className="modal-body quick-preview-body">
              {previewLoading ? (
                <div className="quick-preview-stage">
                  <span className="mono">{t("common.loading")}</span>
                </div>
              ) : preview?.payload.type === "textures" && preview.payload.textures.length > 0 ? (
                <>
                  <div className="quick-preview-stage">
                    {(() => {
                      const texList = preview.payload.textures;
                      const safeIdx = Math.min(quickTexIdx, texList.length - 1);
                      const item = texList[safeIdx];
                      return item.png_base64 ? (
                        <img
                          src={`data:image/png;base64,${item.png_base64}`}
                          alt={item.name}
                          className="quick-preview-img"
                        />
                      ) : (
                        <span className="mono row-muted">{item.note ?? item.format_name}</span>
                      );
                    })()}
                  </div>
                  <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
                    <span className="mono row-muted" style={{ fontSize: 11.5 }}>
                      {preview.payload.textures[Math.min(quickTexIdx, preview.payload.textures.length - 1)].name} ·{" "}
                      {preview.payload.textures[Math.min(quickTexIdx, preview.payload.textures.length - 1)].width}×
                      {preview.payload.textures[Math.min(quickTexIdx, preview.payload.textures.length - 1)].height} ·{" "}
                      {preview.payload.textures[Math.min(quickTexIdx, preview.payload.textures.length - 1)].format_name}
                    </span>
                    {preview.payload.textures.length > 1 && (
                      <div style={{ display: "flex", gap: 6 }}>
                        <button
                          type="button"
                          className="btn btn-secondary btn-sm"
                          disabled={quickTexIdx <= 0}
                          onClick={() => setQuickTexIdx((i) => Math.max(0, i - 1))}
                        >
                          {t("common.prev")}
                        </button>
                        <button
                          type="button"
                          className="btn btn-secondary btn-sm"
                          disabled={quickTexIdx >= preview.payload.textures.length - 1}
                          onClick={() =>
                            setQuickTexIdx((i) =>
                              Math.min(
                                preview.payload.type === "textures" ? preview.payload.textures.length - 1 : 0,
                                i + 1
                              )
                            )
                          }
                        >
                          {t("common.next")}
                        </button>
                      </div>
                    )}
                  </div>
                </>
              ) : preview?.payload.type === "model" ? (
                <div className="quick-preview-stage" style={{ flexDirection: "column", gap: 10 }}>
                  <Box size={40} color="var(--accent)" />
                  <span className="mono" style={{ fontSize: 12 }}>
                    {preview.summary}
                  </span>
                  <button
                    type="button"
                    className="btn btn-primary btn-sm"
                    onClick={() => {
                      setQuickPreviewOpen(false);
                      onOpenExpandedModel();
                    }}
                  >
                    <Box size={13} /> {t("explorer.openInStudio")}
                  </button>
                </div>
              ) : preview?.payload.type === "text" ? (
                <pre className="quick-preview-pre">
                  {preview.payload.content.split(/\r?\n/).slice(0, 80).join("\n")}
                </pre>
              ) : preview?.payload.type === "text_table" ? (
                <pre className="quick-preview-pre">
                  {preview.payload.entries
                    .slice(0, 40)
                    .map((en) => `${en.hash_hex}  ${en.text}`)
                    .join("\n")}
                </pre>
              ) : preview?.payload.type === "audio" ? (
                <pre className="quick-preview-pre">
                  {preview.payload.streams
                    .map((st) => `#${st.index}  ${st.codec_name}  ${st.sample_rate} Hz  ${st.duration_secs.toFixed(2)}s`)
                    .join("\n")}
                </pre>
              ) : preview?.payload.type === "raw" ? (
                <pre className="quick-preview-pre">
                  {preview.payload.info.hex_lines.slice(0, 24).join("\n")}
                </pre>
              ) : (
                <div className="quick-preview-stage">
                  <EntryIcon kind={selectedEntry.asset_kind} />
                </div>
              )}
              <div style={{ display: "flex", justifyContent: "space-between", fontSize: 11.5 }} className="mono row-muted">
                <span>
                  {storageFormLabel(selectedEntry.storage_form, locale)} · {formatBytes(selectedEntry.decoded_size, locale)}
                </span>
                <span>{selectedEntry.name64_hex}</span>
              </div>
            </div>
            <div className="modal-footer">
              <button type="button" className="btn btn-secondary" onClick={onExtract}>
                <Download size={13} /> {t("toolbar.extract")}
              </button>
              <button type="button" className="btn btn-primary" onClick={() => setQuickPreviewOpen(false)}>
                {t("common.close")}
              </button>
            </div>
          </div>
        </div>
      )}
    </>
  );
};
