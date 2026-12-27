import { useCallback, useEffect, useMemo, useState } from "react";
import { X } from "lucide-react";
import { isTauriRuntime, setPreviewSandboxMode, viceviApi } from "./api/vicevi";
import { ExplorerView } from "./components/ExplorerView";
import { ModelInspector } from "./components/inspector/ModelInspector";
import { ModManagerView } from "./components/ModManagerView";
import { OnboardingView } from "./components/OnboardingView";
import { SettingsModal } from "./components/SettingsModal";
import { StatusBar } from "./components/StatusBar";
import { TopToolbar } from "./components/TopToolbar";
import type {
  AppView,
  ArchiveRow,
  AssetPreview,
  ChangeSetState,
  DeployPreflight,
  DeployReceipt,
  DetectedInstallation,
  EntryRow,
  GameProfile,
  IndexProgress,
  InstalledMod,
  PlatformKind,
  ProfileValidation,
  SearchResultPage,
} from "./types/vicevi";

interface ToastMessage {
  id: number;
  kind: "success" | "error" | "warn";
  text: string;
}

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
  const [searchText, setSearchText] = useState("");
  const [searchResult, setSearchResult] = useState<SearchResultPage | null>(null);
  const [selectedEntry, setSelectedEntry] = useState<EntryRow | null>(null);
  const [preview, setPreview] = useState<AssetPreview | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);

  const [viewMode, setViewMode] = useState<"list" | "grid">("list");
  const [rightPaneOpen, setRightPaneOpen] = useState(true);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [expandedModelOpen, setExpandedModelOpen] = useState(false);
  const [maxNestedDepth, setMaxNestedDepth] = useState(8);

  const [progress, setProgress] = useState<IndexProgress | null>(null);
  const [editState, setEditState] = useState<ChangeSetState>({
    edit_mode_enabled: false,
    changes: [],
  });
  const [mods, setMods] = useState<InstalledMod[]>([]);
  const [preflight, setPreflight] = useState<DeployPreflight | null>(null);
  const [receipts, setReceipts] = useState<DeployReceipt[]>([]);
  const [toasts, setToasts] = useState<ToastMessage[]>([]);

  const pushToast = useCallback((kind: ToastMessage["kind"], text: string) => {
    const id = Date.now() + Math.random();
    setToasts((prev) => [...prev.slice(-3), { id, kind, text }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((t) => t.id !== id));
    }, 4200);
  }, []);

  const refreshProfileData = useCallback(async (profile: GameProfile) => {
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
  }, [pushToast]);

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
        // Stay on onboarding if running in browser preview so all screens are immediately discoverable?
        // Auto-open Explorer only when inside Tauri desktop shell with a valid last profile,
        // or keep Onboarding ready right after loading.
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
    let unlisten: (() => void) | undefined;
    viceviApi
      .onIndexProgress((p) => setProgress(p))
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      unlisten?.();
    };
  }, [loadProfilesAndDetect]);

  // Load entries whenever selected archive changes
  useEffect(() => {
    if (!activeProfile || !selectedArchivePath) {
      setEntries([]);
      setSelectedEntry(null);
      setPreview(null);
      return;
    }
    let cancelled = false;
    viceviApi
      .listArchiveEntries(activeProfile.id, selectedArchivePath, 500, 0)
      .then((rows) => {
        if (cancelled) return;
        setEntries(rows);
        setSelectedEntry(rows[0] ?? null);
      })
      .catch((err) => {
        if (!cancelled) pushToast("error", `Entry load failed: ${String(err)}`);
      });
    return () => {
      cancelled = true;
    };
  }, [activeProfile, selectedArchivePath, pushToast]);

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

  const navigateArchive = (virtualPath: string) => {
    setSearchResult(null);
    setSelectedArchivePath(virtualPath);
    const nextHist = archiveHistory.slice(0, historyIndex + 1);
    if (nextHist[nextHist.length - 1] !== virtualPath) {
      nextHist.push(virtualPath);
      setArchiveHistory(nextHist);
      setHistoryIndex(nextHist.length - 1);
    }
  };

  const handleOpenProfile = async (profileId: string) => {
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
  };

  const handleAddProfile = async (name: string, gameDir: string, platform: PlatformKind) => {
    setPreviewSandboxMode(false);
    setSkipMode(false);
    const prof = await viceviApi.addProfile(name, gameDir, platform);
    await loadProfilesAndDetect();
    setActiveProfile(prof);
    await refreshProfileData(prof);
    setView("explorer");
    pushToast("success", `Added profile: ${prof.name}`);
  };

  const handleCreateDemo = async (name: string, targetDir: string) => {
    setPreviewSandboxMode(false);
    setSkipMode(false);
    const prof = await viceviApi.createDemoProfile(name, targetDir);
    await viceviApi.startIndex(prof.id, true, maxNestedDepth);
    await loadProfilesAndDetect();
    setActiveProfile(prof);
    await refreshProfileData(prof);
    setView("explorer");
    pushToast("success", `Synthetic RPF9 workspace ready: ${prof.name}`);
  };

  const handleSkipOnboarding = async () => {
    setPreviewSandboxMode(true);
    setSkipMode(true);
    const store = await viceviApi.getProfiles();
    setProfiles(store.profiles);
    const prof =
      store.profiles.find((p) => p.id === store.last_active_profile_id) ??
      store.profiles[0] ??
      null;
    if (prof) {
      setActiveProfile(prof);
      await refreshProfileData(prof);
    }
    setView("explorer");
    pushToast("warn", "Skipped game folder selection — exploring built-in UI Preview");
  };

  const handleLaunchDevSandbox = async (customDir?: string, reset = false) => {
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
  };

  const handleRelinkProfile = async (profileId: string, newDir: string) => {
    const updated = await viceviApi.relinkProfile(profileId, newDir);
    const v = await viceviApi.validateProfile(updated.id);
    setProfiles((prev) => prev.map((p) => (p.id === updated.id ? updated : p)));
    setValidations((prev) => ({ ...prev, [updated.id]: v }));
    if (activeProfile?.id === updated.id) setActiveProfile(updated);
    pushToast("success", `Relinked folder to ${newDir}`);
  };

  const handleStartIndex = async (fullReindex = false) => {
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
  };

  const handleSearchSubmit = async () => {
    if (!activeProfile || view !== "explorer") return;
    if (!searchText.trim()) {
      setSearchResult(null);
      return;
    }
    try {
      const res = await viceviApi.searchEntries(activeProfile.id, {
        text: searchText.trim(),
        limit: 250,
      });
      setSearchResult(res);
      setSelectedEntry(res.items[0] ?? null);
    } catch (err) {
      pushToast("error", `Search failed: ${String(err)}`);
    }
  };

  const handleToggleEditMode = async () => {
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
  };

  const handleExtract = async () => {
    if (!activeProfile || !selectedEntry) return;
    try {
      const defaultDest = `${activeProfile.game_dir}/extracted/${selectedEntry.display_name}`;
      const res = await viceviApi.extractEntryToFile(
        activeProfile.id,
        selectedEntry.archive_path,
        selectedEntry.name64_hex,
        selectedEntry.type_id,
        defaultDest
      );
      pushToast("success", `Extracted ${selectedEntry.display_name} (${res.bytes_written} B)`);
    } catch (err) {
      pushToast("error", `Extract failed: ${String(err)}`);
    }
  };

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
    pushToast("success", "Reverted staged edit");
  };

  const handleRevertAll = async () => {
    if (!activeProfile) return;
    const ws = await viceviApi.revertAllStagedChanges(activeProfile.id);
    setEditState(ws);
    pushToast("success", "Cleared all staged edits");
  };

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

  const breadcrumbs = useMemo(() => {
    if (!activeProfile) return [];
    if (view === "mods") return ["mods", "load_order.json"];
    if (!selectedArchivePath) return [];
    const segs = selectedArchivePath.split("/");
    return segs.length > 2 ? [segs[segs.length - 2], segs[segs.length - 1]] : segs;
  }, [activeProfile, view, selectedArchivePath]);

  const modeLabel =
    view === "mods"
      ? `${editState.edit_mode_enabled ? "Edit Mode · " : ""}${
          preflight?.ok !== false ? "Pre-Flight Ready" : "Pre-Flight Blocked"
        }`
      : editState.edit_mode_enabled
        ? "Edit Mode (mods/workspace/)"
        : "Read-Only";

  const activeEditShift = view !== "onboarding" && !!activeProfile && editState.edit_mode_enabled;

  return (
    <div className="app-shell" data-edit-mode={activeEditShift ? "true" : "false"}>
      {view === "onboarding" || !activeProfile ? (
        <OnboardingView
          profiles={profiles}
          validations={validations}
          detected={detected}
          activeProfileId={activeProfile?.id ?? null}
          onRescan={loadProfilesAndDetect}
          onOpenProfile={handleOpenProfile}
          onAddProfile={handleAddProfile}
          onCreateDemo={handleCreateDemo}
          onLaunchDevSandbox={handleLaunchDevSandbox}
          onSkip={handleSkipOnboarding}
          onRelinkProfile={handleRelinkProfile}
        />
      ) : (
        <>
          <TopToolbar
            view={view}
            onChangeView={(nextView) => {
              if (nextView === "onboarding" && skipMode) {
                setPreviewSandboxMode(false);
                setSkipMode(false);
                void loadProfilesAndDetect();
              }
              setView(nextView);
            }}
            profiles={profiles}
            activeProfile={activeProfile}
            onSelectProfile={handleOpenProfile}
            breadcrumbs={breadcrumbs}
            onNavigateBreadcrumb={(idx) => {
              if (view === "explorer" && selectedArchivePath) {
                const segs = selectedArchivePath.split("/");
                const startIdx = Math.max(0, segs.length - breadcrumbs.length);
                const target = segs.slice(0, startIdx + idx + 1).join("/");
                const match = archives.find((a) => a.virtual_path === target);
                if (match) navigateArchive(match.virtual_path);
              }
            }}
            canBack={historyIndex > 0}
            canForward={historyIndex < archiveHistory.length - 1}
            canUp={!!selectedArchivePath?.includes("/")}
            onBack={() => {
              const ni = historyIndex - 1;
              if (ni >= 0) {
                setHistoryIndex(ni);
                setSelectedArchivePath(archiveHistory[ni]);
                setSearchResult(null);
              }
            }}
            onForward={() => {
              const ni = historyIndex + 1;
              if (ni < archiveHistory.length) {
                setHistoryIndex(ni);
                setSelectedArchivePath(archiveHistory[ni]);
                setSearchResult(null);
              }
            }}
            onUp={() => {
              if (!selectedArchivePath?.includes("/")) return;
              const parent = selectedArchivePath.split("/").slice(0, -1).join("/");
              const match = archives.find((a) => a.virtual_path === parent);
              if (match) navigateArchive(match.virtual_path);
            }}
            viewMode={viewMode}
            onChangeViewMode={setViewMode}
            searchText={searchText}
            onSearchChange={(val) => {
              setSearchText(val);
              if (!val.trim()) setSearchResult(null);
            }}
            onSearchSubmit={handleSearchSubmit}
            onExtract={handleExtract}
            extractDisabled={view !== "explorer" || !selectedEntry}
            editMode={editState.edit_mode_enabled}
            onToggleEditMode={handleToggleEditMode}
            rightPaneOpen={rightPaneOpen}
            onToggleRightPane={() => setRightPaneOpen((v) => !v)}
            onOpenSettings={() => setSettingsOpen(true)}
          />

          {view === "explorer" ? (
            <ExplorerView
              profile={activeProfile}
              archives={archives}
              selectedArchivePath={selectedArchivePath}
              onSelectArchive={navigateArchive}
              entries={entries}
              searchResult={searchResult}
              onClearSearch={() => {
                setSearchText("");
                setSearchResult(null);
              }}
              selectedEntry={selectedEntry}
              onSelectEntry={setSelectedEntry}
              preview={preview}
              previewLoading={previewLoading}
              viewMode={viewMode}
              rightPaneOpen={rightPaneOpen}
              editState={editState}
              onExtract={handleExtract}
              onRenameLabel={handleRenameLabel}
              onStageTextEdit={handleStageTextEdit}
              onRevertChange={handleRevertChange}
              onRevertAll={handleRevertAll}
              onExportAsMod={handleExportAsMod}
              onPageHex={(offset) => loadPreview(selectedEntry, offset)}
              onExportAudioStream={(idx) =>
                viceviApi.exportAudioStream(
                  activeProfile.id,
                  selectedEntry!.archive_path,
                  selectedEntry!.name64_hex,
                  selectedEntry!.type_id,
                  idx
                )
              }
              onOpenExpandedModel={() => setExpandedModelOpen(true)}
              onOpenModManager={() => setView("mods")}
              onReindex={() => handleStartIndex(true)}
            />
          ) : (
            <ModManagerView
              profile={activeProfile}
              mods={mods}
              preflight={preflight}
              receipts={receipts}
              searchText={searchText}
              rightPaneOpen={rightPaneOpen}
              onToggleMod={async (modId, enabled) => {
                await viceviApi.setModEnabled(activeProfile.id, modId, enabled);
                setMods(await viceviApi.listMods(activeProfile.id));
                setPreflight(await viceviApi.checkDeploy(activeProfile.id));
              }}
              onReorderMods={async (orderedIds) => {
                const updated = await viceviApi.reorderMods(activeProfile.id, orderedIds);
                setMods(updated);
                setPreflight(await viceviApi.checkDeploy(activeProfile.id));
              }}
              onInstallModPackage={async (pkgPath) => {
                const mod = await viceviApi.installModPackage(activeProfile.id, pkgPath);
                setMods(await viceviApi.listMods(activeProfile.id));
                setPreflight(await viceviApi.checkDeploy(activeProfile.id));
                pushToast("success", `Installed mod: ${mod.name}`);
              }}
              onRefreshPreflight={async () => {
                const pf = await viceviApi.checkDeploy(activeProfile.id);
                setPreflight(pf);
                pushToast(pf.ok ? "success" : "warn", pf.ok ? "Pre-flight check passed" : "Pre-flight reported issues");
              }}
              onDeploy={async (targetDir, confirmMut) => {
                const receipt = await viceviApi.deployMods(activeProfile.id, targetDir, confirmMut);
                setReceipts(await viceviApi.listDeployReceipts(activeProfile.id));
                pushToast("success", `Deployed ${receipt.mods_included.length} mod(s). Snapshot ${receipt.id} saved.`);
              }}
              onRollback={async (receiptId) => {
                await viceviApi.rollbackDeploy(activeProfile.id, receiptId);
                setReceipts(await viceviApi.listDeployReceipts(activeProfile.id));
                pushToast("success", `Rolled back snapshot ${receiptId}`);
              }}
              onOpenExplorer={() => setView("explorer")}
            />
          )}

          <StatusBar
            activeProfile={activeProfile}
            progress={progress}
            onPause={() => viceviApi.pauseIndex(activeProfile.id)}
            onResume={() => viceviApi.resumeIndex(activeProfile.id)}
            onCancel={() => viceviApi.cancelIndex(activeProfile.id)}
            onReindex={() => handleStartIndex(true)}
            selectedLabel={view === "explorer" ? selectedEntry?.display_name ?? null : `${mods.filter((m) => m.enabled).length} active mods`}
            selectedSize={view === "explorer" ? selectedEntry?.decoded_size ?? null : null}
            modeLabel={modeLabel}
            editMode={editState.edit_mode_enabled}
            isPreviewMode={previewMode}
          />
        </>
      )}

      {settingsOpen && activeProfile && (
        <SettingsModal
          profile={activeProfile}
          maxNestedDepth={maxNestedDepth}
          onChangeMaxNestedDepth={setMaxNestedDepth}
          onClose={() => setSettingsOpen(false)}
          onRelink={(newDir) => handleRelinkProfile(activeProfile.id, newDir)}
          onImportDictionary={(path) => viceviApi.importNameDictionary(activeProfile.id, path)}
          onFullReindex={() => handleStartIndex(true)}
          onCheckForUpdates={async (repo) => {
            const res = await viceviApi.checkForUpdates(repo);
            pushToast(
              res.status === "update_available"
                ? "warn"
                : res.status === "up_to_date"
                  ? "success"
                  : "error",
              res.message
            );
            return res;
          }}
          onOpenReleaseUrl={(url) => viceviApi.openReleaseUrl(url)}
        />
      )}

      {expandedModelOpen && preview?.payload.type === "model" && selectedEntry && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Expanded 3D model viewer">
          <div className="modal-card modal-wide">
            <div className="modal-header">
              <strong>3D Viewport — {selectedEntry.display_name}</strong>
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
            <div key={t.id} className={`toast ${t.kind}`}>
              <span
                className={`status-dot ${
                  t.kind === "success" ? "dot-green" : t.kind === "error" ? "dot-red" : "dot-amber"
                }`}
              />
              <span>{t.text}</span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
