import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  ApplyPresetResult,
  ApplyUpdateResult,
  ArchiveHeaderInfo,
  ArchiveRow,
  AssetPreview,
  AutoUpdateOutcome,
  BatchExtractItem,
  BatchExtractProgress,
  BatchExtractResult,
  ChangeSetState,
  DeployPreflight,
  DeployReceipt,
  DetectedInstallation,
  EntryListPage,
  EntryRow,
  EntrySortField,
  ExportedAudioStream,
  ExportedBinary,
  ExportAllAudioResult,
  ExportAllTexturesResult,
  ExportModResult,
  ExtractResult,
  GameProfile,
  HarvestProgress,
  ImportNameDictionaryStats,
  IndexProgress,
  InstalledMod,
  KeySourceStatus,
  ModManifest,
  ModPatch,
  ModPreset,
  PatchPreviewResult,
  PendingUpdate,
  PlatformKind,
  ProfileStoreData,
  ProfileValidation,
  ResearchReport,
  RetailDiagnosticReport,
  SearchQuery,
  SearchResultPage,
  SortDir,
  StagedChange,
  StageReplaceResult,
  TextureMipPreview,
  UpdateCheckResult,
  VehicleExportOptions,
  VehicleStudioPayload,
  VerifiedUpdateDownload,
  VerifyReport,
} from "../types/vicevi";
import { previewMock } from "./previewMock";

let forcePreviewSandbox = false;

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function isUsingPreviewSandbox(): boolean {
  return forcePreviewSandbox || !isTauriRuntime();
}

export function setPreviewSandboxMode(enabled: boolean): void {
  forcePreviewSandbox = enabled;
}

export const viceviApi = {
  // Discovery & Profiles
  detectInstallations: () =>
    !isUsingPreviewSandbox()
      ? invoke<DetectedInstallation[]>("detect_installations")
      : previewMock.detectInstallations(),

  getProfiles: () =>
    !isUsingPreviewSandbox()
      ? invoke<ProfileStoreData>("get_profiles")
      : previewMock.getProfiles(),

  createDemoProfile: (name: string, targetDir: string) =>
    !isUsingPreviewSandbox()
      ? invoke<GameProfile>("create_demo_profile", { name, targetDir })
      : previewMock.createDemoProfile(name, targetDir),

  launchDevSandbox: (targetDir?: string, reset = false) =>
    !isUsingPreviewSandbox()
      ? invoke<GameProfile>("launch_dev_sandbox", { targetDir: targetDir ?? null, reset })
      : previewMock.launchDevSandbox(targetDir, reset),

  addProfile: (name: string, gameDir: string, platform?: PlatformKind) =>
    !isUsingPreviewSandbox()
      ? invoke<GameProfile>("add_profile", { name, gameDir, platform: platform ?? null })
      : previewMock.addProfile(name, gameDir, platform),

  setActiveProfile: (idOrName: string) =>
    !isUsingPreviewSandbox()
      ? invoke<GameProfile>("set_active_profile", { idOrName })
      : previewMock.setActiveProfile(idOrName),

  validateProfile: (idOrName: string) =>
    !isUsingPreviewSandbox()
      ? invoke<ProfileValidation>("validate_profile", { idOrName })
      : previewMock.validateProfile(idOrName),

  relinkProfile: (idOrName: string, newDir: string) =>
    !isUsingPreviewSandbox()
      ? invoke<GameProfile>("relink_profile", { idOrName, newDir })
      : previewMock.relinkProfile(idOrName, newDir),

  removeProfile: (profileId: string, deleteData: boolean) =>
    !isUsingPreviewSandbox()
      ? invoke<boolean>("remove_profile", { profileId, deleteData })
      : previewMock.removeProfile(profileId, deleteData),

  updateProfileSettings: (
    profileId: string,
    externalTablesPath?: string | null,
    externalKeysPath?: string | null,
    maxNestedDepth?: number,
    bcpackTablesPath?: string | null
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<GameProfile>("update_profile_settings", {
          profileId,
          externalTablesPath:
            externalTablesPath === undefined ? null : (externalTablesPath ?? ""),
          externalKeysPath: externalKeysPath === undefined ? null : (externalKeysPath ?? ""),
          bcpackTablesPath: bcpackTablesPath === undefined ? null : (bcpackTablesPath ?? ""),
          maxNestedDepth: maxNestedDepth ?? null,
        })
      : previewMock.updateProfileSettings(
          profileId,
          externalTablesPath,
          externalKeysPath,
          maxNestedDepth,
          bcpackTablesPath
        ),

  setBcpackTablesPath: (profileId: string, path: string | null) =>
    !isUsingPreviewSandbox()
      ? invoke<KeySourceStatus>("set_bcpack_tables_path", {
          profileId,
          path: path ?? "",
        })
      : previewMock.setBcpackTablesPath(profileId, path),

  diagnoseRetailInstall: (profileId: string, maxArchives?: number) =>
    !isUsingPreviewSandbox()
      ? invoke<RetailDiagnosticReport>("diagnose_retail_install", {
          profileId,
          maxArchives: maxArchives ?? null,
        })
      : previewMock.diagnoseRetailInstall(profileId),

  getKeySourceStatus: (profileId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<KeySourceStatus>("get_key_source_status", { profileId })
      : previewMock.getKeySourceStatus(profileId),

  // Indexing
  startIndex: (profileId: string, fullReindex = false, maxNestedDepth = 8) =>
    !isUsingPreviewSandbox()
      ? invoke<IndexProgress>("start_index", { profileId, fullReindex, maxNestedDepth })
      : previewMock.startIndex(profileId, fullReindex),

  pauseIndex: (profileId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<void>("pause_index", { profileId })
      : previewMock.pauseIndex(),

  resumeIndex: (profileId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<void>("resume_index", { profileId })
      : previewMock.resumeIndex(),

  cancelIndex: (profileId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<void>("cancel_index", { profileId })
      : previewMock.cancelIndex(),

  getIndexStatus: (profileId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<IndexProgress>("get_index_status", { profileId })
      : previewMock.getIndexStatus(),

  onIndexProgress: (handler: (progress: IndexProgress) => void): Promise<UnlistenFn> =>
    !isUsingPreviewSandbox()
      ? listen<IndexProgress>("vicevi://index-progress", (e) => handler(e.payload))
      : previewMock.onIndexProgress(handler),

  // Browsing, Search, Names & Previews
  listArchives: (profileId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<ArchiveRow[]>("list_archives", { profileId })
      : previewMock.listArchives(),

  verifyArchiveIntegrity: (profileId: string, archiveVirtualPath: string, deep: boolean) =>
    !isUsingPreviewSandbox()
      ? invoke<VerifyReport>("verify_archive_integrity", {
          profileId,
          archiveVirtualPath,
          deep,
        })
      : previewMock.verifyArchiveIntegrity(profileId, archiveVirtualPath, deep),

  getArchiveInfo: (profileId: string, archiveVirtualPath: string) =>
    !isUsingPreviewSandbox()
      ? invoke<ArchiveHeaderInfo>("get_archive_info", {
          profileId,
          archiveVirtualPath,
        })
      : previewMock.getArchiveInfo(profileId, archiveVirtualPath),

  listArchiveEntries: (
    profileId: string,
    archiveVirtualPath: string,
    limit = 200,
    offset = 0
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<EntryRow[]>("list_archive_entries", {
          profileId,
          archiveVirtualPath,
          limit,
          offset,
        })
      : previewMock.listArchiveEntries(profileId, archiveVirtualPath),

  searchEntries: (profileId: string, query: SearchQuery) =>
    !isUsingPreviewSandbox()
      ? invoke<SearchResultPage>("search_entries", { profileId, query })
      : previewMock.searchEntries(profileId, query),

  previewEntry: (
    profileId: string,
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId: number,
    hexOffset = 0,
    bypassStaged = false,
    textureOffset?: number,
    textureLimit?: number,
    lodIndex?: number
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<AssetPreview>("preview_entry", {
          profileId,
          archiveVirtualPath,
          entryName64Hex,
          typeId,
          hexOffset,
          bypassStaged,
          textureOffset: textureOffset ?? null,
          textureLimit: textureLimit ?? null,
          lodIndex: lodIndex ?? null,
        })
      : previewMock.previewEntry(
          profileId,
          archiveVirtualPath,
          entryName64Hex,
          typeId,
          hexOffset,
          bypassStaged,
          textureOffset,
          textureLimit,
          lodIndex
        ),

  extractEntryToFile: (
    profileId: string,
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId: number,
    destPath: string
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<ExtractResult>("extract_entry_to_file", {
          profileId,
          archiveVirtualPath,
          entryName64Hex,
          typeId,
          destPath,
        })
      : previewMock.extractEntryToFile(profileId, archiveVirtualPath, entryName64Hex, typeId, destPath),

  exportAudioStream: (
    profileId: string,
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId: number,
    streamIndex: number
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<ExportedAudioStream>("export_audio_stream", {
          profileId,
          archiveVirtualPath,
          entryName64Hex,
          typeId,
          streamIndex,
        })
      : previewMock.exportAudioStream(),

  setCustomLabel: (profileId: string, hash64Hex: string, joaatHex: string | null, label: string) =>
    !isUsingPreviewSandbox()
      ? invoke<void>("set_custom_label", { profileId, hash64Hex, joaatHex, label })
      : previewMock.setCustomLabel(profileId, hash64Hex, joaatHex, label),

  importNameDictionary: (profileId: string, dictionaryPath: string) =>
    !isUsingPreviewSandbox()
      ? invoke<ImportNameDictionaryStats>("import_name_dictionary", { profileId, dictionaryPath })
      : previewMock.importNameDictionary(),

  // Edit Mode & ChangeSet
  getEditWorkspace: (profileId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<ChangeSetState>("get_edit_workspace", { profileId })
      : previewMock.getEditWorkspace(),

  setEditMode: (profileId: string, enabled: boolean) =>
    !isUsingPreviewSandbox()
      ? invoke<ChangeSetState>("set_edit_mode", { profileId, enabled })
      : previewMock.setEditMode(profileId, enabled),

  stageTextEdit: (
    profileId: string,
    archiveRelPath: string,
    entryPath: string,
    entryName64Hex: string,
    typeId: number,
    newText: string
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<StagedChange>("stage_text_edit", {
          profileId,
          archiveRelPath,
          entryPath,
          entryName64Hex,
          typeId,
          newText,
        })
      : previewMock.stageTextEdit(profileId, archiveRelPath, entryPath, entryName64Hex, typeId, newText),

  revertStagedChange: (profileId: string, archiveRelPath: string, changeId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<boolean>("revert_staged_change", { profileId, archiveRelPath, changeId })
      : previewMock.revertStagedChange(profileId, archiveRelPath, changeId),

  revertAllStagedChanges: (profileId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<ChangeSetState>("revert_all_staged_changes", { profileId })
      : previewMock.revertAllStagedChanges(),

  exportStagedAsMod: (
    profileId: string,
    modName: string,
    version: string,
    description: string,
    outDir: string,
    installIntoManager: boolean,
    preferStructural = true
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<ExportModResult>("export_staged_as_mod", {
          profileId,
          modName,
          version,
          description,
          outDir,
          installIntoManager,
          preferStructural,
        })
      : previewMock.exportStagedAsMod(
          profileId,
          modName,
          version,
          description,
          outDir,
          installIntoManager,
          preferStructural
        ),

  // Mod Manager
  listMods: (profileId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<InstalledMod[]>("list_mods", { profileId })
      : previewMock.listMods(),

  installModFolder: (profileId: string, folderPath: string) =>
    !isUsingPreviewSandbox()
      ? invoke<InstalledMod>("install_mod_folder", { profileId, folderPath })
      : previewMock.installModFolder(profileId, folderPath),

  installModPackage: (profileId: string, packagePath: string) =>
    !isUsingPreviewSandbox()
      ? invoke<InstalledMod>("install_mod_package", { profileId, packagePath })
      : previewMock.installModPackage(profileId, packagePath),

  setModEnabled: (profileId: string, modId: string, enabled: boolean) =>
    !isUsingPreviewSandbox()
      ? invoke<boolean>("set_mod_enabled", { profileId, modId, enabled })
      : previewMock.setModEnabled(profileId, modId, enabled),

  reorderMods: (profileId: string, orderedIds: string[]) =>
    !isUsingPreviewSandbox()
      ? invoke<InstalledMod[]>("reorder_mods", { profileId, orderedIds })
      : previewMock.reorderMods(profileId, orderedIds),

  uninstallMod: (profileId: string, modId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<boolean>("uninstall_mod", { profileId, modId })
      : previewMock.uninstallMod(profileId, modId),

  checkDeploy: (profileId: string, deployMode?: import("../types/vicevi").DeployTargetMode) =>
    !isUsingPreviewSandbox()
      ? invoke<DeployPreflight>("check_deploy", { profileId, deployMode: deployMode ?? null })
      : previewMock.checkDeploy(deployMode),

  deployMods: (
    profileId: string,
    targetDir: string,
    confirmOriginalMutation = false,
    reencryptCtr = false,
    reencryptToc = false,
    deployMode?: import("../types/vicevi").DeployTargetMode
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<DeployReceipt>("deploy_mods", {
          profileId,
          targetDir,
          confirmOriginalMutation,
          reencryptCtr,
          reencryptToc,
          deployMode: deployMode ?? null,
        })
      : previewMock.deployMods(profileId, targetDir, deployMode),

  listDeployReceipts: (profileId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<DeployReceipt[]>("list_deploy_receipts", { profileId })
      : previewMock.listDeployReceipts(),

  rollbackDeploy: (profileId: string, receiptId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<boolean>("rollback_deploy", { profileId, receiptId })
      : previewMock.rollbackDeploy(profileId, receiptId),

  // Updates (always uses real Tauri backend inside desktop shell)
  checkForUpdates: (repo?: string) =>
    isTauriRuntime()
      ? invoke<UpdateCheckResult>("check_for_updates", { repo: repo ?? null })
      : previewMock.checkForUpdates(repo),

  openReleaseUrl: (url: string) =>
    isTauriRuntime()
      ? invoke<void>("open_release_url", { url })
      : previewMock.openReleaseUrl(url),

  downloadAndVerifyUpdate: (downloadUrl: string, assetName: string, checksumsUrl: string) =>
    isTauriRuntime()
      ? invoke<VerifiedUpdateDownload>("download_and_verify_update", {
          downloadUrl,
          assetName,
          checksumsUrl,
        })
      : previewMock.downloadAndVerifyUpdate(assetName),

  launchVerifiedInstaller: (filePath: string, expectedSha256: string) =>
    isTauriRuntime()
      ? invoke<void>("launch_verified_installer", { filePath, expectedSha256 })
      : previewMock.launchVerifiedInstaller(),

  getPendingUpdate: () =>
    isTauriRuntime()
      ? invoke<PendingUpdate | null>("get_pending_update")
      : previewMock.getPendingUpdate(),

  autoCheckAndDownloadUpdate: () =>
    isTauriRuntime()
      ? invoke<AutoUpdateOutcome>("auto_check_and_download_update")
      : previewMock.autoCheckAndDownloadUpdate(),

  applyUpdateAndRestart: (filePath: string, expectedSha256: string) =>
    isTauriRuntime()
      ? invoke<ApplyUpdateResult>("apply_update_and_restart", { filePath, expectedSha256 })
      : previewMock.applyUpdateAndRestart(),

  onUpdateReady: (handler: (pending: PendingUpdate) => void): Promise<UnlistenFn> =>
    isTauriRuntime()
      ? listen<PendingUpdate>("vicevi://update-ready", (e) => handler(e.payload))
      : Promise.resolve(() => {}),

  // v0.2.0 Paged/Sorted Explorer, Batch Extract, Asset Replacement & App Exit
  listArchiveEntriesPaged: (
    profileId: string,
    archiveVirtualPath: string,
    limit = 500,
    offset = 0,
    sortBy: EntrySortField = "name",
    sortDir: SortDir = "asc"
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<EntryListPage>("list_archive_entries_paged", {
          profileId,
          archiveVirtualPath,
          limit,
          offset,
          sortBy,
          sortDir,
        })
      : previewMock.listArchiveEntriesPaged(profileId, archiveVirtualPath, limit, offset, sortBy, sortDir),

  exportTextureDds: (
    profileId: string,
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId: number,
    textureIndex: number
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<ExportedBinary>("export_texture_dds", {
          profileId,
          archiveVirtualPath,
          entryName64Hex,
          typeId,
          textureIndex,
        })
      : previewMock.exportTextureDds(),

  stageTextureReplace: (
    profileId: string,
    archiveRelPath: string,
    entryPath: string,
    entryName64Hex: string,
    typeId: number,
    textureIndex: number,
    sourceFilePath: string,
    allowAutoResize: boolean
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<StageReplaceResult>("stage_texture_replace", {
          profileId,
          archiveRelPath,
          entryPath,
          entryName64Hex,
          typeId,
          textureIndex,
          sourceFilePath,
          allowAutoResize,
        })
      : previewMock.stageAssetReplace(archiveRelPath, entryPath, entryName64Hex, typeId, "texture"),

  previewTextureMip: (
    profileId: string,
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId: number,
    textureIndex: number,
    mipLevel: number,
    bypassStaged = false
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<TextureMipPreview>("preview_texture_mip", {
          profileId,
          archiveVirtualPath,
          entryName64Hex,
          typeId,
          textureIndex,
          mipLevel,
          bypassStaged,
        })
      : previewMock.previewTextureMip(textureIndex, mipLevel),

  exportAllTextures: (
    profileId: string,
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId: number,
    format: "png" | "dds",
    destDir: string
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<ExportAllTexturesResult>("export_all_textures", {
          profileId,
          archiveVirtualPath,
          entryName64Hex,
          typeId,
          format,
          destDir,
        })
      : previewMock.exportAllTextures(format, destDir),

  stageZtdAddTexture: (
    profileId: string,
    archiveRelPath: string,
    entryPath: string,
    entryName64Hex: string,
    typeId: number,
    textureName: string,
    sourceFilePath: string,
    targetDxgi?: number,
    generateMips = false
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<StageReplaceResult>("stage_ztd_add_texture", {
          profileId,
          archiveRelPath,
          entryPath,
          entryName64Hex,
          typeId,
          textureName,
          sourceFilePath,
          targetDxgi: targetDxgi ?? null,
          generateMips,
        })
      : previewMock.stageAssetReplace(archiveRelPath, entryPath, entryName64Hex, typeId, "texture"),

  stageZtdRemoveTexture: (
    profileId: string,
    archiveRelPath: string,
    entryPath: string,
    entryName64Hex: string,
    typeId: number,
    textureIndex: number
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<StageReplaceResult>("stage_ztd_remove_texture", {
          profileId,
          archiveRelPath,
          entryPath,
          entryName64Hex,
          typeId,
          textureIndex,
        })
      : previewMock.stageAssetReplace(archiveRelPath, entryPath, entryName64Hex, typeId, "texture"),

  stageAudioReplace: (
    profileId: string,
    archiveRelPath: string,
    entryPath: string,
    entryName64Hex: string,
    typeId: number,
    streamIndex: number,
    wavFilePath: string
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<StageReplaceResult>("stage_audio_replace", {
          profileId,
          archiveRelPath,
          entryPath,
          entryName64Hex,
          typeId,
          streamIndex,
          wavFilePath,
        })
      : previewMock.stageAssetReplace(archiveRelPath, entryPath, entryName64Hex, typeId, "audio"),

  stageRawReplace: (
    profileId: string,
    archiveRelPath: string,
    entryPath: string,
    entryName64Hex: string,
    typeId: number,
    binFilePath: string
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<StageReplaceResult>("stage_raw_replace", {
          profileId,
          archiveRelPath,
          entryPath,
          entryName64Hex,
          typeId,
          binFilePath,
        })
      : previewMock.stageAssetReplace(archiveRelPath, entryPath, entryName64Hex, typeId, "raw"),

  batchExtractEntries: (profileId: string, items: BatchExtractItem[], destDir: string) =>
    !isUsingPreviewSandbox()
      ? invoke<BatchExtractResult>("batch_extract_entries", { profileId, items, destDir })
      : previewMock.batchExtractEntries(items, destDir),

  onBatchExtractProgress: (handler: (progress: BatchExtractProgress) => void): Promise<UnlistenFn> =>
    !isUsingPreviewSandbox()
      ? listen<BatchExtractProgress>("vicevi://batch-extract-progress", (e) => handler(e.payload))
      : Promise.resolve(() => {}),

  revealInFileManager: (
    profileId: string,
    targetKind: "game_dir" | "mods_dir" | "archive" | "staged",
    archiveVirtualPath?: string,
    entryName64Hex?: string,
    typeId?: number
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<string>("reveal_in_file_manager", {
          profileId,
          targetKind,
          archiveVirtualPath: archiveVirtualPath ?? null,
          entryName64Hex: entryName64Hex ?? null,
          typeId: typeId ?? null,
        })
      : previewMock.revealInFileManager(targetKind, archiveVirtualPath),

  // v0.4.5 Harvester, Presets, Manifest Editor, Patch Preview & Read-Only Research
  startHarvest: (profileId: string, scanExe: boolean, scanArchives: boolean) =>
    !isUsingPreviewSandbox()
      ? invoke<HarvestProgress>("start_harvest", { profileId, scanExe, scanArchives })
      : previewMock.startHarvest(profileId, scanExe, scanArchives),

  cancelHarvest: (profileId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<boolean>("cancel_harvest", { profileId })
      : previewMock.cancelHarvest(),

  exportHarvestedDictionary: (profileId: string, destPath: string, asTsv: boolean) =>
    !isUsingPreviewSandbox()
      ? invoke<number>("export_harvested_dictionary", { profileId, destPath, asTsv })
      : previewMock.exportHarvestedDictionary(destPath, asTsv),

  onHarvestProgress: (
    handler: (profileId: string, progress: HarvestProgress) => void
  ): Promise<UnlistenFn> =>
    !isUsingPreviewSandbox()
      ? listen<{ profile_id: string; progress: HarvestProgress }>("harvest-progress", (e) =>
          handler(e.payload.profile_id, e.payload.progress)
        )
      : previewMock.onHarvestProgress(handler),

  listModPresets: (profileId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<ModPreset[]>("list_mod_presets", { profileId })
      : previewMock.listModPresets(),

  saveModPreset: (profileId: string, presetId: string | null, name: string, description: string) =>
    !isUsingPreviewSandbox()
      ? invoke<ModPreset>("save_mod_preset", { profileId, presetId, name, description })
      : previewMock.saveModPreset(presetId, name, description),

  applyModPreset: (profileId: string, presetId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<ApplyPresetResult>("apply_mod_preset", { profileId, presetId })
      : previewMock.applyModPreset(presetId),

  deleteModPreset: (profileId: string, presetId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<boolean>("delete_mod_preset", { profileId, presetId })
      : previewMock.deleteModPreset(presetId),

  exportModPreset: (profileId: string, presetId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<string>("export_mod_preset", { profileId, presetId })
      : previewMock.exportModPreset(presetId),

  importModPreset: (profileId: string, jsonContent: string) =>
    !isUsingPreviewSandbox()
      ? invoke<ModPreset>("import_mod_preset", { profileId, jsonContent })
      : previewMock.importModPreset(jsonContent),

  readModManifest: (profileId: string, modId: string) =>
    !isUsingPreviewSandbox()
      ? invoke<ModManifest>("read_mod_manifest", { profileId, modId })
      : previewMock.readModManifest(modId),

  saveModManifest: (profileId: string, modId: string | null, manifest: ModManifest) =>
    !isUsingPreviewSandbox()
      ? invoke<InstalledMod>("save_mod_manifest", { profileId, modId, manifest })
      : previewMock.saveModManifest(modId, manifest),

  previewModPatch: (
    profileId: string,
    archiveVirtualPath: string,
    patch: ModPatch,
    modId?: string | null
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<PatchPreviewResult>("preview_mod_patch", {
          profileId,
          archiveVirtualPath,
          patch,
          modId: modId ?? null,
        })
      : previewMock.previewModPatch(archiveVirtualPath, patch),

  inspectEntryResearch: (
    profileId: string,
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId: number,
    assetKind: string
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<ResearchReport>("inspect_entry_research", {
          profileId,
          archiveVirtualPath,
          entryName64Hex,
          typeId,
          assetKind,
        })
      : previewMock.inspectEntryResearch(archiveVirtualPath, entryName64Hex, assetKind),

  loadVehicleStudio: (
    profileId: string,
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId: number,
    opts?: {
      lodIndex?: number;
      useHiVariant?: boolean;
      rimArchivePath?: string | null;
      rimName64Hex?: string | null;
      rimTypeId?: number | null;
    }
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<VehicleStudioPayload>("load_vehicle_studio", {
          profileId,
          archiveVirtualPath,
          entryName64Hex,
          typeId,
          lodIndex: opts?.lodIndex ?? null,
          useHiVariant: opts?.useHiVariant ?? null,
          rimArchivePath: opts?.rimArchivePath ?? null,
          rimName64Hex: opts?.rimName64Hex ?? null,
          rimTypeId: opts?.rimTypeId ?? null,
        })
      : previewMock.loadVehicleStudio(
          archiveVirtualPath,
          entryName64Hex,
          typeId,
          opts?.lodIndex ?? 0,
          opts?.useHiVariant ?? false,
          opts?.rimName64Hex ?? null
        ),

  exportVehicleGlb: (
    profileId: string,
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId: number,
    options: VehicleExportOptions,
    destPath?: string | null
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<ExportedBinary>("export_vehicle_glb", {
          profileId,
          archiveVirtualPath,
          entryName64Hex,
          typeId,
          options,
          destPath: destPath ?? null,
        })
      : previewMock.exportVehicleGlb(entryName64Hex, options),

  inspectExternalNativeSource: (profileId: string, sourcePath: string) =>
    !isUsingPreviewSandbox()
      ? invoke<import("../types/vicevi").ExternalSourceInspection>(
          "inspect_external_native_source",
          { profileId, sourcePath }
        )
      : previewMock.inspectExternalNativeSource(sourcePath),

  previewExternalNativeStudio: (
    profileId: string,
    sourcePath: string,
    itemId: string,
    lodIndex = 0
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<VehicleStudioPayload>("preview_external_native_studio", {
          profileId,
          sourcePath,
          itemId,
          lodIndex,
        })
      : previewMock.previewExternalNativeStudio(sourcePath, itemId, lodIndex),

  applyNativeReplacePack: (
    profileId: string,
    sourcePath: string,
    mappings: import("../types/vicevi").NativeReplaceMapping[],
    action: "stage" | "export_mod",
    opts?: {
      modName?: string;
      modVersion?: string;
      modDescription?: string;
      outDir?: string | null;
      installIntoManager?: boolean;
    }
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<import("../types/vicevi").NativeReplaceResult>("apply_native_replace_pack", {
          profileId,
          sourcePath,
          mappings,
          action,
          modName: opts?.modName ?? null,
          modVersion: opts?.modVersion ?? null,
          modDescription: opts?.modDescription ?? null,
          outDir: opts?.outDir ?? null,
          installIntoManager: opts?.installIntoManager ?? false,
        })
      : previewMock.applyNativeReplacePack(sourcePath, mappings, action, opts),

  createNativeAddonMod: (
    profileId: string,
    sourcePath: string,
    modName: string,
    version: string,
    description: string,
    mountFolder: string,
    itemIds: string[]
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<InstalledMod>("create_native_addon_mod", {
          profileId,
          sourcePath,
          modName,
          version,
          description,
          mountFolder,
          itemIds,
        })
      : previewMock.createNativeAddonMod(sourcePath, modName, version, description, mountFolder, itemIds),

  getEntryThumbnail: (
    profileId: string,
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId: number
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<import("../types/vicevi").EntryThumbnail>("get_entry_thumbnail", {
          profileId,
          archiveVirtualPath,
          entryName64Hex,
          typeId,
        })
      : previewMock.getEntryThumbnail(archiveVirtualPath, entryName64Hex, typeId),

  findEntry: (
    profileId: string,
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId?: number | null
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<EntryRow | null>("find_entry", {
          profileId,
          archiveVirtualPath,
          entryName64Hex,
          typeId: typeId ?? null,
        })
      : previewMock.findEntry(archiveVirtualPath, entryName64Hex, typeId ?? null),

  exportAllAudioStreams: (
    profileId: string,
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId: number,
    destDir: string
  ) =>
    !isUsingPreviewSandbox()
      ? invoke<ExportAllAudioResult>("export_all_audio_streams", {
          profileId,
          archiveVirtualPath,
          entryName64Hex,
          typeId,
          destDir,
        })
      : previewMock.exportAllAudioStreams(destDir),

  exitApp: () => (isTauriRuntime() ? invoke<void>("exit_app") : Promise.resolve()),
};
