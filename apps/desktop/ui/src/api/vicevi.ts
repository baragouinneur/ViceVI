import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  ArchiveRow,
  AssetPreview,
  ChangeSetState,
  DeployPreflight,
  DeployReceipt,
  DetectedInstallation,
  EntryRow,
  ExportedAudioStream,
  ExtractResult,
  GameProfile,
  ImportNameDictionaryStats,
  IndexProgress,
  InstalledMod,
  PlatformKind,
  ProfileStoreData,
  ProfileValidation,
  SearchQuery,
  SearchResultPage,
  StagedChange,
} from "../types/vicevi";
import { previewMock } from "./previewMock";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export const viceviApi = {
  // Discovery & Profiles
  detectInstallations: () =>
    isTauriRuntime()
      ? invoke<DetectedInstallation[]>("detect_installations")
      : previewMock.detectInstallations(),

  getProfiles: () =>
    isTauriRuntime() ? invoke<ProfileStoreData>("get_profiles") : previewMock.getProfiles(),

  createDemoProfile: (name: string, targetDir: string) =>
    isTauriRuntime()
      ? invoke<GameProfile>("create_demo_profile", { name, targetDir })
      : previewMock.createDemoProfile(name, targetDir),

  addProfile: (name: string, gameDir: string, platform?: PlatformKind) =>
    isTauriRuntime()
      ? invoke<GameProfile>("add_profile", { name, gameDir, platform: platform ?? null })
      : previewMock.addProfile(name, gameDir, platform),

  setActiveProfile: (idOrName: string) =>
    isTauriRuntime()
      ? invoke<GameProfile>("set_active_profile", { idOrName })
      : previewMock.setActiveProfile(idOrName),

  validateProfile: (idOrName: string) =>
    isTauriRuntime()
      ? invoke<ProfileValidation>("validate_profile", { idOrName })
      : previewMock.validateProfile(idOrName),

  relinkProfile: (idOrName: string, newDir: string) =>
    isTauriRuntime()
      ? invoke<GameProfile>("relink_profile", { idOrName, newDir })
      : previewMock.relinkProfile(idOrName, newDir),

  // Indexing
  startIndex: (profileId: string, fullReindex = false, maxNestedDepth = 8) =>
    isTauriRuntime()
      ? invoke<IndexProgress>("start_index", { profileId, fullReindex, maxNestedDepth })
      : previewMock.startIndex(profileId, fullReindex),

  pauseIndex: (profileId: string) =>
    isTauriRuntime() ? invoke<void>("pause_index", { profileId }) : previewMock.pauseIndex(),

  resumeIndex: (profileId: string) =>
    isTauriRuntime() ? invoke<void>("resume_index", { profileId }) : previewMock.resumeIndex(),

  cancelIndex: (profileId: string) =>
    isTauriRuntime() ? invoke<void>("cancel_index", { profileId }) : previewMock.cancelIndex(),

  getIndexStatus: (profileId: string) =>
    isTauriRuntime()
      ? invoke<IndexProgress>("get_index_status", { profileId })
      : previewMock.getIndexStatus(),

  onIndexProgress: (handler: (progress: IndexProgress) => void): Promise<UnlistenFn> =>
    isTauriRuntime()
      ? listen<IndexProgress>("vicevi://index-progress", (e) => handler(e.payload))
      : previewMock.onIndexProgress(handler),

  // Browsing, Search, Names & Previews
  listArchives: (profileId: string) =>
    isTauriRuntime()
      ? invoke<ArchiveRow[]>("list_archives", { profileId })
      : previewMock.listArchives(),

  listArchiveEntries: (
    profileId: string,
    archiveVirtualPath: string,
    limit = 200,
    offset = 0
  ) =>
    isTauriRuntime()
      ? invoke<EntryRow[]>("list_archive_entries", {
          profileId,
          archiveVirtualPath,
          limit,
          offset,
        })
      : previewMock.listArchiveEntries(profileId, archiveVirtualPath),

  searchEntries: (profileId: string, query: SearchQuery) =>
    isTauriRuntime()
      ? invoke<SearchResultPage>("search_entries", { profileId, query })
      : previewMock.searchEntries(profileId, query),

  previewEntry: (
    profileId: string,
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId: number,
    hexOffset = 0
  ) =>
    isTauriRuntime()
      ? invoke<AssetPreview>("preview_entry", {
          profileId,
          archiveVirtualPath,
          entryName64Hex,
          typeId,
          hexOffset,
        })
      : previewMock.previewEntry(profileId, archiveVirtualPath, entryName64Hex, typeId, hexOffset),

  extractEntryToFile: (
    profileId: string,
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId: number,
    destPath: string
  ) =>
    isTauriRuntime()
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
    isTauriRuntime()
      ? invoke<ExportedAudioStream>("export_audio_stream", {
          profileId,
          archiveVirtualPath,
          entryName64Hex,
          typeId,
          streamIndex,
        })
      : previewMock.exportAudioStream(),

  setCustomLabel: (profileId: string, hash64Hex: string, joaatHex: string | null, label: string) =>
    isTauriRuntime()
      ? invoke<void>("set_custom_label", { profileId, hash64Hex, joaatHex, label })
      : previewMock.setCustomLabel(profileId, hash64Hex, joaatHex, label),

  importNameDictionary: (profileId: string, dictionaryPath: string) =>
    isTauriRuntime()
      ? invoke<ImportNameDictionaryStats>("import_name_dictionary", { profileId, dictionaryPath })
      : previewMock.importNameDictionary(),

  // Edit Mode & ChangeSet
  getEditWorkspace: (profileId: string) =>
    isTauriRuntime()
      ? invoke<ChangeSetState>("get_edit_workspace", { profileId })
      : previewMock.getEditWorkspace(),

  setEditMode: (profileId: string, enabled: boolean) =>
    isTauriRuntime()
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
    isTauriRuntime()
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
    isTauriRuntime()
      ? invoke<boolean>("revert_staged_change", { profileId, archiveRelPath, changeId })
      : previewMock.revertStagedChange(profileId, archiveRelPath, changeId),

  revertAllStagedChanges: (profileId: string) =>
    isTauriRuntime()
      ? invoke<ChangeSetState>("revert_all_staged_changes", { profileId })
      : previewMock.revertAllStagedChanges(),

  exportStagedAsMod: (
    profileId: string,
    modName: string,
    version: string,
    description: string,
    outDir: string,
    installIntoManager: boolean
  ) =>
    isTauriRuntime()
      ? invoke<string>("export_staged_as_mod", {
          profileId,
          modName,
          version,
          description,
          outDir,
          installIntoManager,
        })
      : previewMock.exportStagedAsMod(profileId, modName, version, description, outDir, installIntoManager),

  // Mod Manager
  listMods: (profileId: string) =>
    isTauriRuntime() ? invoke<InstalledMod[]>("list_mods", { profileId }) : previewMock.listMods(),

  installModFolder: (profileId: string, folderPath: string) =>
    isTauriRuntime()
      ? invoke<InstalledMod>("install_mod_folder", { profileId, folderPath })
      : previewMock.installModFolder(profileId, folderPath),

  installModPackage: (profileId: string, packagePath: string) =>
    isTauriRuntime()
      ? invoke<InstalledMod>("install_mod_package", { profileId, packagePath })
      : previewMock.installModPackage(profileId, packagePath),

  setModEnabled: (profileId: string, modId: string, enabled: boolean) =>
    isTauriRuntime()
      ? invoke<boolean>("set_mod_enabled", { profileId, modId, enabled })
      : previewMock.setModEnabled(profileId, modId, enabled),

  reorderMods: (profileId: string, orderedIds: string[]) =>
    isTauriRuntime()
      ? invoke<InstalledMod[]>("reorder_mods", { profileId, orderedIds })
      : previewMock.reorderMods(profileId, orderedIds),

  checkDeploy: (profileId: string) =>
    isTauriRuntime()
      ? invoke<DeployPreflight>("check_deploy", { profileId })
      : previewMock.checkDeploy(),

  deployMods: (profileId: string, targetDir: string, confirmOriginalMutation = false) =>
    isTauriRuntime()
      ? invoke<DeployReceipt>("deploy_mods", { profileId, targetDir, confirmOriginalMutation })
      : previewMock.deployMods(profileId, targetDir),

  listDeployReceipts: (profileId: string) =>
    isTauriRuntime()
      ? invoke<DeployReceipt[]>("list_deploy_receipts", { profileId })
      : previewMock.listDeployReceipts(),

  rollbackDeploy: (profileId: string, receiptId: string) =>
    isTauriRuntime()
      ? invoke<boolean>("rollback_deploy", { profileId, receiptId })
      : previewMock.rollbackDeploy(profileId, receiptId),
};
