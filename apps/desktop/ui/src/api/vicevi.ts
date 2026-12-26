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
  GameProfile,
  IndexProgress,
  InstalledMod,
  PlatformKind,
  ProfileStoreData,
  ProfileValidation,
  SearchQuery,
  SearchResultPage,
  StagedChange,
} from "../types/vicevi";

export const viceviApi = {
  // Discovery & Profiles
  detectInstallations: () => invoke<DetectedInstallation[]>("detect_installations"),
  getProfiles: () => invoke<ProfileStoreData>("get_profiles"),
  createDemoProfile: (name: string, targetDir: string) =>
    invoke<GameProfile>("create_demo_profile", { name, targetDir }),
  addProfile: (name: string, gameDir: string, platform?: PlatformKind) =>
    invoke<GameProfile>("add_profile", { name, gameDir, platform: platform ?? null }),
  setActiveProfile: (idOrName: string) =>
    invoke<GameProfile>("set_active_profile", { idOrName }),
  validateProfile: (idOrName: string) =>
    invoke<ProfileValidation>("validate_profile", { idOrName }),
  relinkProfile: (idOrName: string, newDir: string) =>
    invoke<GameProfile>("relink_profile", { idOrName, newDir }),

  // Indexing
  startIndex: (profileId: string, fullReindex = false, maxNestedDepth = 8) =>
    invoke<IndexProgress>("start_index", { profileId, fullReindex, maxNestedDepth }),
  pauseIndex: (profileId: string) => invoke<void>("pause_index", { profileId }),
  resumeIndex: (profileId: string) => invoke<void>("resume_index", { profileId }),
  cancelIndex: (profileId: string) => invoke<void>("cancel_index", { profileId }),
  getIndexStatus: (profileId: string) =>
    invoke<IndexProgress>("get_index_status", { profileId }),
  onIndexProgress: (handler: (progress: IndexProgress) => void): Promise<UnlistenFn> =>
    listen<IndexProgress>("vicevi://index-progress", (e) => handler(e.payload)),

  // Browsing, Search, Names & Previews
  listArchives: (profileId: string) => invoke<ArchiveRow[]>("list_archives", { profileId }),
  listArchiveEntries: (
    profileId: string,
    archiveVirtualPath: string,
    limit = 200,
    offset = 0
  ) =>
    invoke<EntryRow[]>("list_archive_entries", {
      profileId,
      archiveVirtualPath,
      limit,
      offset,
    }),
  searchEntries: (profileId: string, query: SearchQuery) =>
    invoke<SearchResultPage>("search_entries", { profileId, query }),
  previewEntry: (
    profileId: string,
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId: number,
    hexOffset = 0
  ) =>
    invoke<AssetPreview>("preview_entry", {
      profileId,
      archiveVirtualPath,
      entryName64Hex,
      typeId,
      hexOffset,
    }),
  setCustomLabel: (profileId: string, hash64Hex: string, joaatHex: string | null, label: string) =>
    invoke<void>("set_custom_label", { profileId, hash64Hex, joaatHex, label }),
  importNameDictionary: (profileId: string, dictionaryPath: string) =>
    invoke<{ lines_read: number; entries_added: number; mismatched_hashes: number }>(
      "import_name_dictionary",
      { profileId, dictionaryPath }
    ),

  // Edit Mode & ChangeSet
  getEditWorkspace: (profileId: string) =>
    invoke<ChangeSetState>("get_edit_workspace", { profileId }),
  setEditMode: (profileId: string, enabled: boolean) =>
    invoke<ChangeSetState>("set_edit_mode", { profileId, enabled }),
  stageTextEdit: (
    profileId: string,
    archiveRelPath: string,
    entryPath: string,
    entryName64Hex: string,
    typeId: number,
    newText: string
  ) =>
    invoke<StagedChange>("stage_text_edit", {
      profileId,
      archiveRelPath,
      entryPath,
      entryName64Hex,
      typeId,
      newText,
    }),
  revertStagedChange: (profileId: string, archiveRelPath: string, changeId: string) =>
    invoke<boolean>("revert_staged_change", { profileId, archiveRelPath, changeId }),

  // Mod Manager
  listMods: (profileId: string) => invoke<InstalledMod[]>("list_mods", { profileId }),
  installModFolder: (profileId: string, folderPath: string) =>
    invoke<InstalledMod>("install_mod_folder", { profileId, folderPath }),
  setModEnabled: (profileId: string, modId: string, enabled: boolean) =>
    invoke<boolean>("set_mod_enabled", { profileId, modId, enabled }),
  checkDeploy: (profileId: string) => invoke<DeployPreflight>("check_deploy", { profileId }),
  deployMods: (profileId: string, targetDir: string, confirmOriginalMutation = false) =>
    invoke<DeployReceipt>("deploy_mods", { profileId, targetDir, confirmOriginalMutation }),
  rollbackDeploy: (profileId: string, receiptId: string) =>
    invoke<boolean>("rollback_deploy", { profileId, receiptId }),
};
