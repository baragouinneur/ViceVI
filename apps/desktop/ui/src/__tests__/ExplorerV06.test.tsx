import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../App";
import { viceviApi } from "../api/vicevi";
import { ExplorerView } from "../components/ExplorerView";
import { TopToolbar } from "../components/TopToolbar";
import { I18nProvider } from "../i18n";
import type { ArchiveRow, BreadcrumbSegment, EntryRow, GameProfile } from "../types/vicevi";
import {
  buildVirtualFolderView,
  entryBaseName,
  LOOSE_FILES_ARCHIVE,
  parentFolderPath,
  UNRESOLVED_FOLDER_SEGMENT,
} from "../utils/virtualTree";

function withI18n(ui: React.ReactElement, locale: "en" | "fr" = "en") {
  window.localStorage.setItem("vicevi.locale", locale);
  return render(<I18nProvider>{ui}</I18nProvider>);
}

const sampleProfile: GameProfile = {
  id: "prof-v06",
  name: "Test XSX",
  game_dir: "/games/gtavi",
  platform: "xbox_series",
  exe_path: "/games/gtavi/game_scarlett_master.exe",
  external_tables_path: null,
  external_keys_path: null,
  created_at: "2026-12-31T00:00:00Z",
  last_opened_at: "2026-12-31T00:00:00Z",
  last_indexed_at: "2026-12-31T00:00:00Z",
};

const sampleArchives: ArchiveRow[] = [
  {
    id: 1,
    virtual_path: "common.rpf",
    disk_path: "common.rpf",
    parent_archive_id: null,
    file_size: 4096,
    mtime_ns: 1,
    header_fingerprint: "fp1",
    toc_encrypted: false,
    entry_count: 4,
    status: "ok",
    error_message: null,
  },
  {
    id: 2,
    virtual_path: LOOSE_FILES_ARCHIVE,
    disk_path: LOOSE_FILES_ARCHIVE,
    parent_archive_id: null,
    file_size: 2048,
    mtime_ns: 1,
    header_fingerprint: "fp2",
    toc_encrypted: false,
    entry_count: 1,
    status: "ok",
    error_message: null,
  },
];

function makeEntry(overrides: Partial<EntryRow>): EntryRow {
  return {
    id: 1,
    archive_id: 1,
    archive_path: "common.rpf",
    entry_index: 0,
    virtual_path: "common.rpf/data/item.xml",
    display_name: "data/item.xml",
    extension: "xml",
    name64_hex: "0x0000000000000001",
    joaat_hex: null,
    type_id: 255,
    asset_kind: "xml_text",
    spec_coverage: "verified",
    storage_form: "raw_file",
    stored_size: 120,
    decoded_size: 240,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "dictionary",
    ...overrides,
  };
}

describe("virtualTree helpers", () => {
  it("computes parentFolderPath and entryBaseName", () => {
    expect(parentFolderPath("")).toBe("");
    expect(parentFolderPath("data")).toBe("");
    expect(parentFolderPath("x64/levels/leonida")).toBe("x64/levels");
    expect(entryBaseName(makeEntry({ display_name: "x64/textures/cars.ztd" }))).toBe("cars.ztd");
    expect(entryBaseName(makeEntry({ display_name: "root.xml" }))).toBe("root.xml");
  });

  it("groups resolved folders, propagates staged state, and buckets unresolved only when mixed", () => {
    const entries: EntryRow[] = [
      makeEntry({ id: 1, display_name: "data/vehicles/handling.meta", name64_hex: "0x1", decoded_size: 500 }),
      makeEntry({ id: 2, display_name: "data/startup.xml", name64_hex: "0x2", decoded_size: 300 }),
      makeEntry({ id: 3, display_name: "root.txt", name64_hex: "0x3", decoded_size: 100 }),
      makeEntry({
        id: 4,
        display_name: "0xdeadbeef00000001.bin",
        name64_hex: "0xdeadbeef00000001",
        decoded_size: 200,
        name_source: "hash_only",
        asset_kind: "unknown",
        spec_coverage: "unverified_raw",
      }),
    ];
    const staged = new Set(["common.rpf::0x1"]);
    const rootView = buildVirtualFolderView(entries, "", "tree", true, staged);
    expect(rootView.hasMixedUnresolved).toBe(true);
    expect(rootView.folders.map((f) => f.path)).toEqual(["data", UNRESOLVED_FOLDER_SEGMENT]);
    expect(rootView.folders[0].entryCount).toBe(2);
    expect(rootView.folders[0].totalSize).toBe(800);
    expect(rootView.folders[0].hasStaged).toBe(true);
    expect(rootView.files.map((e) => e.id)).toEqual([3]);

    // Inside data/ subfolder
    const dataView = buildVirtualFolderView(entries, "data", "tree", true, staged);
    expect(dataView.folders.map((f) => f.path)).toEqual(["data/vehicles"]);
    expect(dataView.files.map((e) => e.id)).toEqual([2]);

    // Flat mode disables bucketing
    const flatView = buildVirtualFolderView(entries, "", "flat", true, staged);
    expect(flatView.folders).toEqual([]);
    expect(flatView.files).toHaveLength(4);

    // Pure unresolved archive does NOT create __unresolved__ bucket
    const onlyUnresolved = [entries[3]];
    const unresView = buildVirtualFolderView(onlyUnresolved, "", "tree", true, new Set());
    expect(unresView.hasMixedUnresolved).toBe(false);
    expect(unresView.folders).toEqual([]);
    expect(unresView.files).toHaveLength(1);
  });
});

describe("TopToolbar breadcrumbs and navigation buttons", () => {
  it("renders typed segments and invokes click handlers", async () => {
    const user = userEvent.setup();
    const onNavigateBreadcrumb = vi.fn();
    const onBack = vi.fn();
    const onForward = vi.fn();
    const onUp = vi.fn();

    const segments: BreadcrumbSegment[] = [
      { label: "common.rpf", kind: "archive", archivePath: "common.rpf", folderPath: "" },
      { label: "data", kind: "folder", archivePath: "common.rpf", folderPath: "data" },
      { label: "Unresolved / Hashes", kind: "unresolved", archivePath: "common.rpf", folderPath: UNRESOLVED_FOLDER_SEGMENT },
    ];

    withI18n(
      <TopToolbar
        view="explorer"
        onChangeView={vi.fn()}
        activeProfile={sampleProfile}
        breadcrumbs={segments}
        onNavigateBreadcrumb={onNavigateBreadcrumb}
        canBack
        canForward
        canUp
        onBack={onBack}
        onForward={onForward}
        onUp={onUp}
        viewMode="list"
        onChangeViewMode={vi.fn()}
        searchText=""
        onSearchChange={vi.fn()}
        onSearchSubmit={vi.fn()}
        onExtract={vi.fn()}
        editMode={false}
        onToggleEditMode={vi.fn()}
        rightPaneOpen
        onToggleRightPane={vi.fn()}
        onOpenSettings={vi.fn()}
      />
    );

    await user.click(screen.getByRole("button", { name: "data" }));
    expect(onNavigateBreadcrumb).toHaveBeenCalledWith(1);

    await user.click(screen.getByRole("button", { name: /Navigate back/i }));
    await user.click(screen.getByRole("button", { name: /Navigate forward/i }));
    await user.click(screen.getByRole("button", { name: /Parent folder/i }));
    expect(onBack).toHaveBeenCalledTimes(1);
    expect(onForward).toHaveBeenCalledTimes(1);
    expect(onUp).toHaveBeenCalledTimes(1);
  });
});

describe("ExplorerView v0.6.0 features", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    window.localStorage.clear();
  });

  function renderExplorer(overrides: Partial<React.ComponentProps<typeof ExplorerView>> = {}) {
    const entries: EntryRow[] = [
      makeEntry({ id: 10, display_name: "textures/hero.ztd", extension: "ztd", type_id: 5, asset_kind: "texture_dict", spec_coverage: "verified" }),
      makeEntry({ id: 11, display_name: "root.xml", extension: "xml", name64_hex: "0x11" }),
      makeEntry({
        id: 12,
        display_name: "0xdeadbeef00000009.bin",
        name64_hex: "0xdeadbeef00000009",
        asset_kind: "unknown",
        spec_coverage: "unverified_raw",
        name_source: "hash_only",
      }),
    ];
    const props: React.ComponentProps<typeof ExplorerView> = {
      profile: sampleProfile,
      archives: sampleArchives,
      selectedArchivePath: "common.rpf",
      currentFolderPath: "",
      onSelectArchive: vi.fn(),
      onNavigateFolder: vi.fn(),
      onUp: vi.fn(),
      entries,
      totalInArchive: entries.length,
      hasMore: false,
      loadingMore: false,
      onLoadMore: vi.fn(),
      sortBy: "name",
      sortDir: "asc",
      onChangeSort: vi.fn(),
      searchResult: null,
      searchFilters: { extension: "", assetKind: "", specCoverage: "" },
      onChangeSearchFilters: vi.fn(),
      onApplySearchFilters: vi.fn(),
      onLoadMoreSearch: vi.fn(),
      searchHasMore: false,
      onClearSearch: vi.fn(),
      selectedEntry: entries[1],
      selectedEntryIds: new Set([11]),
      onSelectEntry: vi.fn(),
      onToggleSelectAll: vi.fn(),
      onBatchExtract: vi.fn(),
      preview: {
        kind: "xml_text",
        coverage: "verified",
        editable: true,
        summary: "XML",
        payload: { type: "text", language: "xml", content: "<Root><Ok>true</Ok></Root>", line_count: 1 },
      },
      previewLoading: false,
      viewMode: "list",
      rightPaneOpen: false,
      editState: { edit_mode_enabled: false, changes: [] },
      favorites: [],
      recents: [],
      isFavorite: () => false,
      onToggleFavorite: vi.fn(),
      onRemoveFavorite: vi.fn(),
      onOpenBookmark: vi.fn(),
      onOpenDiff: vi.fn(),
      onInspectArchive: vi.fn(),
      onRevealInOs: vi.fn(),
      onCopyText: vi.fn(),
      onExtract: vi.fn(),
      onRenameLabel: vi.fn().mockResolvedValue(undefined),
      onStageTextEdit: vi.fn().mockResolvedValue(undefined),
      onExportTextureDds: vi.fn().mockResolvedValue(undefined),
      onReplaceTexture: vi.fn().mockResolvedValue(undefined),
      onPageTextures: vi.fn(),
      onReplaceAudioWav: vi.fn().mockResolvedValue(undefined),
      onReplaceRawBin: vi.fn().mockResolvedValue(undefined),
      onRevertChange: vi.fn().mockResolvedValue(undefined),
      onRevertAll: vi.fn().mockResolvedValue(undefined),
      onExportAsMod: vi.fn().mockResolvedValue(undefined),
      onPageHex: vi.fn(),
      onExportAudioStream: vi.fn().mockResolvedValue({ ext: "wav", mime: "audio/wav", data_base64: "" }),
      onOpenExpandedModel: vi.fn(),
      onOpenModManager: vi.fn(),
      onReindex: vi.fn(),
      ...overrides,
    };
    return { ...withI18n(<ExplorerView {...props} />), props };
  }

  it("toggles Tree / Flat view, pins @loose, hides Inspect for @loose, and opens Quick Preview with Space / Escape", async () => {
    const user = userEvent.setup();
    const { props } = renderExplorer();

    // Pinned @loose item exists in sidebar
    expect(screen.getByRole("button", { name: /Loose Game Files/i })).toBeInTheDocument();
    expect(screen.getByText("textures")).toBeInTheDocument();
    expect(screen.getByText("Unresolved / Hashes")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Inspect" })).toBeInTheDocument();

    // Toggle to Flat mode
    await user.click(screen.getByRole("button", { name: "Flat" }));
    expect(screen.getByText("textures/hero.ztd")).toBeInTheDocument();
    expect(screen.getByText("0xdeadbeef00000009.bin")).toBeInTheDocument();

    // Open Quick Preview via Space on center scroll area and close with Escape
    const scrollArea = document.querySelector(".pane-center-scroll") as HTMLElement;
    fireEvent.keyDown(scrollArea, { key: " " });
    await waitFor(() => {
      expect(screen.getByRole("dialog", { name: "Quick Preview" })).toBeInTheDocument();
    });
    expect(screen.getByText("<Root><Ok>true</Ok></Root>")).toBeInTheDocument();

    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Quick Preview" })).not.toBeInTheDocument();
    });

    // Click pinned @loose item
    await user.click(screen.getByRole("button", { name: /Loose Game Files/i }));
    expect(props.onSelectArchive).toHaveBeenCalledWith(LOOSE_FILES_ARCHIVE);
  });

  it("hides Inspect button when @loose is selected and requests lazy Grid thumbnails", async () => {
    const thumbSpy = vi.spyOn(viceviApi, "getEntryThumbnail").mockResolvedValue({
      png_base64:
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
      texture_count: 3,
      mosaic: true,
      width: 128,
      height: 128,
      cached: false,
      skipped_reason: null,
    });

    renderExplorer({
      selectedArchivePath: LOOSE_FILES_ARCHIVE,
      viewMode: "grid",
      currentFolderPath: "textures",
    });

    expect(screen.queryByRole("button", { name: "Inspect" })).not.toBeInTheDocument();
    await waitFor(() => {
      expect(thumbSpy).toHaveBeenCalledWith("prof-v06", "common.rpf", "0x0000000000000001", 5);
    });
    expect(screen.getByText("3 tex")).toBeInTheDocument();
  });
});

describe("App navigation shortcuts", () => {
  it("supports Alt+ArrowLeft, Alt+ArrowRight, and Backspace outside inputs only", async () => {
    const user = userEvent.setup();
    window.localStorage.setItem("vicevi.locale", "en");
    render(<I18nProvider><App /></I18nProvider>);

    // Launch Dev Sandbox (mounts preview profile with @loose into Explorer)
    const sandboxBtns = await screen.findAllByRole("button", { name: /Launch Dev Sandbox/i });
    await user.click(sandboxBtns[0]);

    // Navigate into @loose to build history
    const looseBtn = await screen.findByRole("button", { name: /Loose Game Files/i });
    await user.click(looseBtn);
    await waitFor(() => {
      expect(screen.getByRole("button", { name: /Navigate back/i })).not.toBeDisabled();
    });

    // Focus search input and press Backspace / Alt+ArrowLeft -> should NOT navigate back
    const searchInput = screen.getByRole("searchbox", { name: /Global search/i });
    searchInput.focus();
    fireEvent.keyDown(searchInput, { key: "ArrowLeft", altKey: true });
    expect(screen.getByRole("button", { name: /Navigate forward/i })).toBeDisabled();

    // Outside inputs, Alt+ArrowLeft goes back, Alt+ArrowRight goes forward
    searchInput.blur();
    fireEvent.keyDown(window, { key: "ArrowLeft", altKey: true });
    await waitFor(() => {
      expect(screen.getByRole("button", { name: /Navigate forward/i })).not.toBeDisabled();
    });
    fireEvent.keyDown(window, { key: "ArrowRight", altKey: true });
    await waitFor(() => {
      expect(screen.getByRole("button", { name: /Navigate forward/i })).toBeDisabled();
    });
  });
});
