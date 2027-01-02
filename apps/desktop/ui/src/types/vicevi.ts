export type PlatformKind = "xbox_series" | "ps5" | "pc_future" | "synthetic_demo";

export type ProfileStatus = "valid" | "missing_executable" | "moved_or_missing" | "no_archives";

export type IndexState = "idle" | "running" | "paused" | "cancelled" | "completed" | "failed";

export type AssetKind =
  | "archive"
  | "texture_dict"
  | "texture_store"
  | "drawable"
  | "drawable_dict"
  | "fragment"
  | "metadata_psin"
  | "metadata_rbf0"
  | "text_table"
  | "xml_text"
  | "audio_awc"
  | "video_bk2"
  | "script"
  | "shader"
  | "collision"
  | "map_data"
  | "unknown";

export type SpecCoverage = "verified" | "partial" | "unverified_raw";

export interface DetectedInstallation {
  path: string;
  platform: PlatformKind;
  executable: string | null;
  rpf_count: number;
  source: string;
}

export interface GameProfile {
  id: string;
  name: string;
  game_dir: string;
  platform: PlatformKind;
  exe_path: string | null;
  external_tables_path: string | null;
  external_keys_path: string | null;
  bcpack_tables_path?: string | null;
  max_nested_depth?: number;
  created_at: string;
  last_opened_at: string;
  last_indexed_at: string | null;
}

export interface ProfileValidation {
  profile_id: string;
  status: ProfileStatus;
  message: string;
  rpf_count: number;
  exe_found: boolean;
}

export interface ProfileStoreData {
  last_active_profile_id: string | null;
  profiles: GameProfile[];
}

export interface IndexProgress {
  profile_id: string;
  state: IndexState;
  phase: string;
  current_archive: string | null;
  archives_done: number;
  archives_total: number;
  archives_skipped_unchanged: number;
  archives_failed: number;
  entries_indexed: number;
  bytes_scanned: number;
  bytes_total: number;
  eta_seconds: number | null;
  warnings: string[];
}

export interface ArchiveRow {
  id: number;
  virtual_path: string;
  disk_path: string;
  parent_archive_id: number | null;
  file_size: number;
  mtime_ns: number;
  header_fingerprint: string;
  toc_encrypted: boolean;
  entry_count: number;
  status: string;
  error_message: string | null;
}

export interface EntryRow {
  id: number;
  archive_id: number;
  archive_path: string;
  entry_index: number;
  virtual_path: string;
  display_name: string;
  extension: string | null;
  name64_hex: string;
  joaat_hex: string | null;
  type_id: number;
  asset_kind: AssetKind;
  spec_coverage: SpecCoverage;
  storage_form: string;
  stored_size: number;
  decoded_size: number;
  is_encrypted: boolean;
  is_nested_rpf: boolean;
  name_source: string;
}

export interface SearchQuery {
  text: string;
  extension?: string | null;
  asset_kind?: string | null;
  spec_coverage?: string | null;
  limit?: number;
  offset?: number;
  sort_by?: EntrySortField;
  sort_dir?: SortDir;
}

export interface SearchResultPage {
  items: EntryRow[];
  total_returned: number;
  used_fuzzy_fallback: boolean;
}

export interface TexturePreviewItem {
  name: string;
  hash_hex: string;
  width: number;
  height: number;
  mips: number;
  dxgi: number;
  format_name: string;
  tile_mode: number;
  png_base64: string | null;
  note: string | null;
}

export interface TextTableEntry {
  hash: number;
  hash_hex: string;
  text: string;
}

export interface ModelSummary {
  drawable_count: number;
  primitive_count: number;
  vertex_count: number;
  triangle_count: number;
  aabb_min: [number, number, number];
  aabb_max: [number, number, number];
  names: string[];
  lod_count?: number;
  bone_count?: number;
  material_count?: number;
  is_vehicle?: boolean;
  has_hi_variant?: boolean;
  bcpack_missing?: boolean;
  is_collision?: boolean;
  collision_shape_count?: number;
}

export interface PsinResolutionStats {
  total_hashes: number;
  resolved_hashes: number;
  auto_harvested_now: number;
}

export interface AwcStreamSummary {
  index: number;
  id: number;
  codec_name: string;
  codec_id: number;
  sample_rate: number;
  samples: number;
  duration_secs: number;
  export_ext: string;
  waveform_peaks: number[];
}

export interface RawInspection {
  total_size: number;
  sha256: string;
  magic_ascii: string;
  magic_hex: string;
  entropy_bits_per_byte: number;
  page_offset: number;
  page_len: number;
  hex_lines: string[];
  reason: string;
}

export type PreviewPayload =
  | {
      type: "text";
      language: string;
      content: string;
      line_count: number;
      psin_stats?: PsinResolutionStats | null;
    }
  | { type: "text_table"; entries: TextTableEntry[]; groups: number; string_pages: number }
  | {
      type: "textures";
      textures: TexturePreviewItem[];
      total_textures?: number;
      offset?: number;
      bcpack_missing?: boolean;
    }
  | { type: "model"; summary: ModelSummary; glb_base64: string }
  | { type: "audio"; streams: AwcStreamSummary[] }
  | { type: "raw"; info: RawInspection };

export interface AssetPreview {
  kind: AssetKind;
  coverage: SpecCoverage;
  editable: boolean;
  summary: string;
  warnings?: string[];
  payload: PreviewPayload;
}

export type DeployTargetMode = "rpf9_rebuild" | "vise_loose" | "openrage_loose" | "hybrid";

export interface StagedChange {
  id: string;
  archive_rel_path: string;
  entry_path: string;
  entry_name64_hex: string;
  type_id: number;
  kind: string;
  base_sha256: string;
  staged_file: string;
  new_size: number;
  virtual_size?: number | null;
  updated_at: string;
}

export interface ChangeSetState {
  edit_mode_enabled: boolean;
  changes: StagedChange[];
}

export interface InstalledMod {
  id: string;
  name: string;
  version: string;
  description: string;
  package_dir: string;
  enabled: boolean;
  load_order: number;
  installed_at: string;
  target_archives?: string[];
  patch_count?: number;
  mode?: string | null;
  addon_count?: number;
}

export interface ConflictReport {
  archive: string;
  entry_path: string;
  mods: string[];
  resolution: "auto_merge_structural" | "last_mod_wins";
}

export interface DeployArchivePlan {
  archive: string;
  mode:
    | "in_place_signed"
    | "full_rebuild"
    | "vise_loose"
    | "openrage_loose"
    | "loose_files"
    | "loose_ttpf"
    | "refused";
  patch_count: number;
  refusals: string[];
}

export interface DeployPreflight {
  ok: boolean;
  archives: DeployArchivePlan[];
  conflicts: ConflictReport[];
  errors: string[];
  deploy_mode?: DeployTargetMode;
  addon_file_count?: number;
  loose_compatible?: boolean;
}

export interface DeployReceipt {
  id: string;
  deployed_at: string;
  target_dir: string;
  written_files: string[];
  backups: [string, string, string][];
  mods_included: string[];
  deploy_mode?: string | null;
}

export type EntrySortField = "name" | "kind" | "coverage" | "storage" | "size";
export type SortDir = "asc" | "desc";

export interface EntryListPage {
  items: EntryRow[];
  total_in_archive: number;
  has_more: boolean;
}

export interface StageReplaceResult {
  change: StagedChange;
  auto_enabled_edit_mode: boolean;
  warning: string | null;
}

export interface BatchExtractItem {
  archive_virtual_path: string;
  entry_name64_hex: string;
  type_id: number;
  relative_path: string;
}

export interface BatchExtractProgress {
  done: number;
  total: number;
  current_name: string;
  bytes_written: number;
  errors: string[];
}

export interface BatchExtractResult {
  extracted: number;
  bytes_written: number;
  dest_dir: string;
  errors: string[];
}

export interface ExportedBinary {
  filename: string;
  ext: string;
  mime: string;
  data_base64: string;
}

export interface ExtractResult {
  path: string;
  bytes_written: number;
}

export interface ExportedAudioStream {
  ext: string;
  mime: string;
  data_base64: string;
}

export interface ExportAllAudioResult {
  exported: number;
  failed: number;
  skipped: number;
  dest_dir: string;
  warnings: string[];
}

export interface ImportNameDictionaryStats {
  lines_read: number;
  entries_added: number;
  mismatched_hashes: number;
  entries_updated?: number;
}

export interface KeySourceStatus {
  source: string;
  has_decrypt_support: boolean;
  detail: string;
  bcpack_loaded?: boolean;
  bcpack_path?: string | null;
}

export interface VerifyIssue {
  severity: "error" | "warning" | string;
  scope: string;
  message: string;
}

export interface VerifyReport {
  archive: string;
  entry_count: number;
  nested_count: number;
  signature_status: "valid" | "invalid" | "unsigned" | "key_unavailable" | string;
  toc_encrypted: boolean;
  unknown_columns: string[];
  issues: VerifyIssue[];
}

export interface ArchiveColumnInfo {
  hash_hex: string;
  name: string;
  value_count: number;
  stride: number;
  is_trailer: boolean;
  known: boolean;
}

export interface ArchiveHeaderInfo {
  archive_virtual_path: string;
  archive_id_hex: string;
  platform_tag_hex: string;
  front_size: number;
  toc_end: number;
  trailing_block_len: number;
  entry_count: number;
  nested_count: number;
  resource_count: number;
  encrypted_entry_count: number;
  column_count: number;
  trailer_column_count: number;
  index_width: number;
  flags: number;
  toc_cipher: number;
  toc_encrypted: boolean;
  type_set_hash_hex: string;
  types_present: number[];
  columns: ArchiveColumnInfo[];
  unknown_columns_hex: string[];
  unknown_columns_detail: RawColumnSample[];
  section_b_chunk_ids: number[];
  section_b_chunks: SectionBChunkSummary[];
  unpreserved_section_b_chunks: number[];
  signature_status: string;
  can_rebuild_safely: boolean;
  rebuild_refusals: string[];
}

export interface SectionBChunkSummary {
  id: number;
  offset: number;
  size: number;
  preserved: boolean;
  hex_sample: string;
}

export interface RawColumnSample {
  hash: number;
  value_count: number;
  stride: number;
  is_trailer: boolean;
  extra: number;
  hex_sample: string;
}

export interface HarvestProgress {
  phase: string;
  sources_scanned: number;
  sources_total: number;
  bytes_scanned: number;
  names_discovered: number;
  entries_updated: number;
  psin_hashes_resolved?: number;
  current_source: string | null;
  finished: boolean;
  cancelled: boolean;
  error: string | null;
}

export interface ModPresetEntry {
  mod_id: string;
  mod_name: string;
  enabled: boolean;
  load_order: number;
}

export interface ModPreset {
  id: string;
  name: string;
  description: string;
  created_at: string;
  updated_at: string;
  entries: ModPresetEntry[];
}

export interface ApplyPresetResult {
  preset_id: string;
  applied_count: number;
  missing_mods: string[];
}

export interface ModMeta {
  name: string;
  version: string;
  description: string;
  author: string;
  target_archive: string;
  mode?: string | null;
}

export type PatchOp =
  | { type: "text"; find: string; replace: string; count: number }
  | { type: "xml"; path: string; attr?: string | null; value: string; expect?: string | null }
  | { type: "json"; path: string; value: unknown; expect?: unknown }
  | { type: "gxt"; key: string; value: string; expect?: string | null }
  | { type: "bytes"; offset: number; expect: string; data: string };

export interface ModPatch {
  path: string;
  display_path?: string | null;
  archive?: string | null;
  type_id?: number | null;
  virtual_size?: number | null;
  base_sha256?: string | null;
  file?: string | null;
  op: PatchOp[];
}

export interface ModAddonFile {
  target_path: string;
  file: string;
  type_id?: number | null;
  virtual_size?: number | null;
  mount?: string | null;
}

export interface ModManifest {
  mod: ModMeta;
  patch: ModPatch[];
  addon?: ModAddonFile[];
}

export interface ExternalNativeItem {
  id: string;
  rel_path: string;
  display_name: string;
  ext: string;
  type_id: number;
  asset_kind: string;
  size: number;
  virtual_size?: number | null;
  has_rsc8: boolean;
  is_hi_variant: boolean;
  previewable_3d: boolean;
  source_container: "file" | "folder" | "zip" | "rpf" | string;
}

export interface SuggestedVehicleTarget {
  archive_path: string;
  entry_path: string;
  entry_name64_hex: string;
  type_id: number;
  display_name: string;
  stem: string;
  score: number;
}

export interface NativeReplaceMapping {
  item_id: string;
  target_archive_path: string;
  target_entry_path: string;
  target_name64_hex: string;
  target_type_id: number;
}

export interface ExternalSourceInspection {
  source_path: string;
  source_kind: "file" | "folder" | "zip" | "rpf" | string;
  source_label: string;
  items: ExternalNativeItem[];
  is_vehicle_pack: boolean;
  detected_stem?: string | null;
  suggested_targets: SuggestedVehicleTarget[];
  suggested_mappings: NativeReplaceMapping[];
  warnings: string[];
}

export interface NativeReplaceResult {
  action: string;
  applied_count: number;
  auto_enabled_edit_mode: boolean;
  staged_changes: StagedChange[];
  exported_mod_dir?: string | null;
  installed_mod?: InstalledMod | null;
}

export interface PatchPreviewResult {
  ok: boolean;
  error: string | null;
  base_sha256: string;
  patched_sha256: string | null;
  before_text: string;
  after_text: string;
  byte_delta: number;
}

export interface ExportModResult {
  out_dir: string;
  total_patches: number;
  structural_patches: number;
  binary_patches: number;
}

export interface ResearchField {
  label: string;
  value: string;
}

export interface ResearchSection {
  title: string;
  summary: string;
  fields: ResearchField[];
  hex_sample: string | null;
}

export interface ResearchReport {
  format_id: string;
  confidence: string;
  read_only: boolean;
  byte_len: number;
  magic_hex: string;
  entropy: number;
  warnings: string[];
  sections: ResearchSection[];
  raw_strings: string[];
}

export type UpdateCheckStatus =
  | "up_to_date"
  | "update_available"
  | "not_configured"
  | "not_found"
  | "error";

export type InstallMode =
  | "windows_nsis"
  | "windows_msi"
  | "windows_portable"
  | "linux_app_image"
  | "linux_deb"
  | "linux_portable"
  | "macos_app"
  | "macos_portable";

export interface UpdateCheckResult {
  current_version: string;
  latest_version: string | null;
  update_available: boolean;
  status: UpdateCheckStatus;
  message: string;
  release_name: string | null;
  release_notes: string | null;
  published_at: string | null;
  release_url: string | null;
  download_url: string | null;
  download_name: string | null;
  checksums_url: string | null;
  is_official_repo: boolean;
  checked_repo: string | null;
  install_mode: InstallMode;
  auto_apply_supported: boolean;
}

export interface VerifiedUpdateDownload {
  file_path: string;
  file_name: string;
  sha256: string;
  bytes_written: number;
}

export interface PendingUpdate {
  version: string;
  current_version: string;
  file_path: string;
  file_name: string;
  sha256: string;
  bytes_written: number;
  install_mode: InstallMode;
  auto_apply_supported: boolean;
  release_notes: string | null;
  release_url: string | null;
  downloaded_at: string;
}

export type AutoUpdateStatus =
  | "ready"
  | "up_to_date"
  | "not_official_build"
  | "no_asset"
  | "busy"
  | "error";

export interface AutoUpdateOutcome {
  status: AutoUpdateStatus;
  message: string;
  install_mode: InstallMode;
  pending: PendingUpdate | null;
}

export interface ApplyUpdateResult {
  restarting: boolean;
  action: string;
  message: string;
}

export type AppView = "onboarding" | "explorer" | "mods";

export type DiagnosticStatus = "ready" | "partial" | "error";

export interface ExecutableDiagnostic {
  found: boolean;
  path: string | null;
  sha256: string | null;
  scan_ok: boolean;
  scan_error: string | null;
  decrypt_key_count: number;
  encrypt_key_count: number;
  rsa_key_count: number;
  decrypt_key_ids: string[];
  encrypt_key_ids: string[];
  candidate_table_sets: number;
  decrypt_tables_settled: boolean;
  encrypt_tables_settled: boolean;
}

export interface BcpackDiagnostic {
  found: boolean;
  path: string | null;
  valid: boolean;
  error: string | null;
}

export interface ArchiveDiagnosticSample {
  rel_path: string;
  opened: boolean;
  entry_count: number;
  toc_encrypted: boolean;
  toc_descriptor: number | null;
  rsa_status: string;
  ctr_sample_ok: boolean | null;
  zft_count: number;
  error: string | null;
}

export interface RetailDiagnosticReport {
  game_dir: string;
  platform: PlatformKind;
  overall_status: DiagnosticStatus;
  executable: ExecutableDiagnostic;
  bcpack: BcpackDiagnostic;
  archives_total: number;
  archives_opened: number;
  archives_failed: number;
  rsa_verified: number;
  rsa_failed: number;
  total_entries: number;
  encrypted_entries: number;
  zft_fragments_found: number;
  ttpf_stores_found: number;
  ttpf_with_bcpack: number;
  bcpack_sample_decode_ok: boolean | null;
  toc_descriptors_resolved: number[];
  encrypt_tables_settled: boolean;
  samples: ArchiveDiagnosticSample[];
  recommendations: string[];
}

export type TextureSourceKind = "embedded" | "companion_ztd" | "ttpf" | "fallback";

export type BoneCategory = "door" | "hood" | "trunk" | "wheel" | "extra" | "chassis" | "other";

export type PaintRecipe = "metallic" | "matte" | "pearlescent" | "chrome" | "two_tone" | "livery";

export interface StudioBoneInfo {
  index: number;
  name: string;
  parent: number | null;
  category: BoneCategory;
  articulation_axis: string | null;
  min_angle_deg: number;
  max_angle_deg: number;
  default_angle_deg: number;
  local_pos: [number, number, number];
}

export interface StudioPartInfo {
  id: string;
  name: string;
  bone_name: string | null;
  category: BoneCategory;
  default_visible: boolean;
  triangle_count: number;
}

export type CollisionShapeKind =
  | "Sphere"
  | "Capsule"
  | "Box"
  | "Geometry"
  | "Bvh"
  | "Composite"
  | "Disc"
  | "Cylinder"
  | "AabbFallback";

export interface CollisionShapeSummary {
  index: number;
  kind: CollisionShapeKind;
  raw_type: number;
  aabb_min: [number, number, number];
  aabb_max: [number, number, number];
  radius: number;
  vertex_count: number;
  edge_count: number;
  child_count: number;
  is_aabb_fallback: boolean;
}

export interface CollisionOverlayData {
  source_name: string;
  bound_count: number;
  shape_count: number;
  vertex_count: number;
  edge_count: number;
  aabb_min: [number, number, number];
  aabb_max: [number, number, number];
  is_z_up: boolean;
  shapes: CollisionShapeSummary[];
  wireframe_segments: number[];
  wireframe_colors?: number[];
}

export interface StudioTextureLink {
  slot: string;
  source: TextureSourceKind;
  texture_name: string;
  archive_path: string | null;
  entry_name64_hex: string | null;
  entry_type_id: number | null;
  entry_display_name: string | null;
  texture_index: number | null;
  bcpack_blocked: boolean;
  editable: boolean;
}

export interface StudioMaterialInfo {
  index: number;
  name: string;
  role: string;
  diffuse_source: TextureSourceKind;
  normal_source: TextureSourceKind;
  roughness_source: TextureSourceKind;
  diffuse_name: string | null;
  bcpack_blocked: boolean;
  diffuse_link?: StudioTextureLink | null;
  normal_link?: StudioTextureLink | null;
  roughness_link?: StudioTextureLink | null;
}

export interface StudioLiveryInfo {
  id: string;
  name: string;
  png_base64: string;
}

export interface StudioRimInfo {
  id: string;
  name: string;
  archive_path: string;
  entry_name64_hex: string;
  type_id: number;
}

export interface TextureResolutionReport {
  embedded: number;
  companion_ztd: number;
  ttpf: number;
  fallback: number;
  bcpack_blocked: number;
}

export interface RimOverrideSpec {
  id: string;
  name: string;
  archive_path: string;
  entry_name64_hex: string;
  type_id: number;
}

export interface VehicleExportOptions {
  mode: "raw" | "assembled";
  lod_index: number;
  use_hi_variant: boolean;
  bone_angles_deg: Record<string, number>;
  hidden_parts: string[];
  paint_recipe: PaintRecipe;
  primary_hex: string;
  secondary_hex: string;
  pearlescent_hex: string;
  livery_id: string | null;
  rim_override: RimOverrideSpec | null;
}

export interface VehicleStudioPayload {
  summary: ModelSummary;
  glb_base64: string;
  available_lods: number[];
  active_lod: number;
  has_hi_variant: boolean;
  using_hi_variant: boolean;
  is_vehicle: boolean;
  bones: StudioBoneInfo[];
  parts: StudioPartInfo[];
  materials: StudioMaterialInfo[];
  liveries: StudioLiveryInfo[];
  available_rims: StudioRimInfo[];
  active_rim_id: string | null;
  bcpack_missing: boolean;
  bcpack_missing_count: number;
  texture_sources: TextureResolutionReport;
  collision?: CollisionOverlayData | null;
}

export interface EntryThumbnail {
  png_base64: string | null;
  texture_count: number;
  mosaic: boolean;
  width: number;
  height: number;
  cached: boolean;
  skipped_reason: string | null;
}

export interface ExplorerLocation {
  archivePath: string;
  folderPath: string;
}

export interface BreadcrumbSegment {
  label: string;
  kind: "archive" | "loose" | "folder" | "unresolved";
  archivePath: string;
  folderPath: string;
}

export interface TextureMipPreview {
  texture_index: number;
  mip_level: number;
  width: number;
  height: number;
  png_base64: string | null;
  note: string | null;
}

export interface ExportAllTexturesResult {
  exported: number;
  failed: number;
  bytes_written: number;
  dest_dir: string;
  errors: string[];
}
