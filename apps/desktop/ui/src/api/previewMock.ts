import type {
  ApplyPresetResult,
  ArchiveHeaderInfo,
  ArchiveRow,
  AssetPreview,
  ChangeSetState,
  DeployPreflight,
  DeployReceipt,
  DetectedInstallation,
  EntryRow,
  ExportedAudioStream,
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
  StagedChange,
  UpdateCheckResult,
  VehicleExportOptions,
  VehicleStudioPayload,
  VerifyReport,
} from "../types/vicevi";
import { bytesToBase64 } from "../utils/format";

/**
 * Clean-room in-memory simulator used ONLY when running the React UI in a standalone browser
 * (outside the Tauri 2 desktop shell). Zero copyrighted game assets or keys exist here.
 */

function isPreviewUpdateSimulated(): boolean {
  if (typeof window === "undefined") return false;
  try {
    if (new URLSearchParams(window.location.search).get("previewUpdate") === "1") return true;
    return window.localStorage.getItem("vicevi.previewMockUpdate") === "1";
  } catch {
    return false;
  }
}

function makeSimulatedPendingUpdate(): PendingUpdate {
  return {
    version: "0.4.6",
    current_version: __APP_VERSION__,
    file_path: "/cache/updates/ViceVI_0.4.6_x64-setup.exe",
    file_name: "ViceVI_0.4.6_x64-setup.exe",
    sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    bytes_written: 18_420_000,
    install_mode: "windows_nsis",
    auto_apply_supported: true,
    release_notes: "Silent background auto-updater stability fixes and faster RPF9 indexing.",
    release_url: "https://github.com/baragouinneur/ViceVI/releases/tag/v0.4.6",
    downloaded_at: "2026-12-27T18:00:00Z",
  };
}

function makeProceduralTexturePng(
  width: number,
  height: number,
  accentHex: string,
  secondaryHex: string,
  stripeLabel: string
): string | null {
  try {
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext("2d");
    if (!ctx) return null;

    const grad = ctx.createLinearGradient(0, 0, width, height);
    grad.addColorStop(0, "#18181b");
    grad.addColorStop(0.5, accentHex);
    grad.addColorStop(1, secondaryHex);
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, width, height);

    ctx.strokeStyle = "rgba(255,255,255,0.16)";
    ctx.lineWidth = 2;
    for (let x = 0; x <= width; x += width / 8) {
      ctx.beginPath();
      ctx.moveTo(x, 0);
      ctx.lineTo(x, height);
      ctx.stroke();
    }
    for (let y = 0; y <= height; y += height / 8) {
      ctx.beginPath();
      ctx.moveTo(0, y);
      ctx.lineTo(width, y);
      ctx.stroke();
    }

    // Add varying alpha corner so channel "A" preview is visually distinct.
    ctx.clearRect(width - 42, 0, 42, 42);
    ctx.fillStyle = "rgba(216,227,47,0.45)";
    ctx.fillRect(width - 42, 0, 42, 42);

    ctx.fillStyle = "rgba(0,0,0,0.55)";
    ctx.fillRect(0, height - 34, width, 34);
    ctx.fillStyle = "#F5F5F7";
    ctx.font = "600 13px monospace";
    ctx.fillText(stripeLabel, 10, height - 12);

    return canvas.toDataURL("image/png").split(",")[1] ?? null;
  } catch {
    return null;
  }
}

/** Generate a valid hierarchical glTF 2.0 (.glb) articulated sports coupe with named bone nodes. */
function makeSyntheticCarGlbBase64(hi = false, rimStyle: "stock" | "sport" | "deepdish" = "stock"): string {
  const verts: number[] = [];
  const norms: number[] = [];
  const uvs: number[] = [];
  const indices: number[] = [];

  type PrimSpec = { startIdx: number; count: number; mat: number; startV: number };
  function makePart() {
    const prims: PrimSpec[] = [];
    let curV = verts.length / 3;
    return {
      pushBox(cx: number, cy: number, cz: number, sx: number, sy: number, sz: number, mat: number) {
        const x0 = cx - sx / 2, x1 = cx + sx / 2;
        const y0 = cy - sy / 2, y1 = cy + sy / 2;
        const z0 = cz - sz / 2, z1 = cz + sz / 2;
        const faces: Array<{ p: [number, number, number][]; n: [number, number, number] }> = [
          { p: [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], n: [0, 0, 1] },
          { p: [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]], n: [0, 0, -1] },
          { p: [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]], n: [0, 1, 0] },
          { p: [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], n: [0, -1, 0] },
          { p: [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]], n: [1, 0, 0] },
          { p: [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]], n: [-1, 0, 0] },
        ];
        const startIdx = indices.length;
        const startV = curV;
        for (const f of faces) {
          const base = verts.length / 3;
          for (const pt of f.p) {
            verts.push(pt[0], pt[1], pt[2]);
            norms.push(f.n[0], f.n[1], f.n[2]);
          }
          uvs.push(0, 0, 1, 0, 1, 1, 0, 1);
          indices.push(base, base + 1, base + 2, base, base + 2, base + 3);
        }
        curV = verts.length / 3;
        prims.push({ startIdx, count: indices.length - startIdx, mat, startV });
      },
      prims,
    };
  }

  // Bone local spaces (Y-up directly for browser mock simplicity).
  const chassis = makePart();
  chassis.pushBox(0, 0.42, 0, 1.74, 0.36, 4.18, 0);
  chassis.pushBox(0, 0.88, -0.22, 1.42, 0.42, 1.62, 1); // glass
  chassis.pushBox(0, 1.12, -0.25, 1.28, 0.08, 1.38, 0); // roof
  chassis.pushBox(0, 0.24, 2.12, 1.80, 0.07, 0.22, 2); // splitter
  chassis.pushBox(0, 0.26, -2.10, 1.66, 0.14, 0.24, 2); // diffuser
  chassis.pushBox(-0.62, 0.52, 2.12, 0.34, 0.10, 0.08, 4); // headlight L
  chassis.pushBox(0.62, 0.52, 2.12, 0.34, 0.10, 0.08, 4); // headlight R
  chassis.pushBox(0, 0.56, -2.12, 1.44, 0.08, 0.06, 4); // rear lightbar
  if (hi) {
    chassis.pushBox(-0.46, 0.26, -2.22, 0.12, 0.10, 0.16, 2);
    chassis.pushBox(0.46, 0.26, -2.22, 0.12, 0.10, 0.16, 2);
  }

  const doorL = makePart();
  doorL.pushBox(0, 0, 0.52, 0.10, 0.42, 1.08, 0);
  if (hi) doorL.pushBox(-0.10, 0.22, 0.14, 0.16, 0.09, 0.12, 0);

  const doorR = makePart();
  doorR.pushBox(0, 0, 0.52, 0.10, 0.42, 1.08, 0);
  if (hi) doorR.pushBox(0.10, 0.22, 0.14, 0.16, 0.09, 0.12, 0);

  const bonnet = makePart();
  bonnet.pushBox(0, -0.04, 0.66, 1.32, 0.10, 1.28, 0);
  if (hi) bonnet.pushBox(0, 0.04, 0.62, 0.46, 0.05, 0.36, 2);

  const boot = makePart();
  boot.pushBox(0, -0.02, -0.38, 1.28, 0.10, 0.78, 0);

  const spoiler = makePart();
  spoiler.pushBox(0, 0.06, 0, 1.72, 0.05, 0.28, 2);
  spoiler.pushBox(-0.56, -0.06, 0, 0.06, 0.20, 0.16, 2);
  spoiler.pushBox(0.56, -0.06, 0, 0.06, 0.20, 0.16, 2);

  const extra1 = makePart();
  extra1.pushBox(0, 0, 0, 0.34, 0.12, 0.56, 2);

  const rimScale = rimStyle === "deepdish" ? 1.12 : rimStyle === "sport" ? 1.04 : 1.0;
  const wheelParts = [0, 1, 2, 3].map(() => {
    const wp = makePart();
    wp.pushBox(0, 0, 0, 0.26 * rimScale, 0.62, 0.62, 3);
    wp.pushBox(0, 0, 0, 0.28 * rimScale, 0.36 * rimScale, 0.36 * rimScale, 2);
    return wp;
  });

  const pos = new Float32Array(verts);
  const nrm = new Float32Array(norms);
  const uvArr = new Float32Array(uvs);
  const idx = new Uint16Array(indices);
  const posLen = pos.byteLength;
  const nrmLen = nrm.byteLength;
  const uvLen = uvArr.byteLength;
  const idxLen = idx.byteLength;
  const rawBinLen = posLen + nrmLen + uvLen + idxLen;
  const binLen = (rawBinLen + 3) & ~3;
  const bin = new Uint8Array(binLen);
  bin.set(new Uint8Array(pos.buffer), 0);
  bin.set(new Uint8Array(nrm.buffer), posLen);
  bin.set(new Uint8Array(uvArr.buffer), posLen + nrmLen);
  bin.set(new Uint8Array(idx.buffer), posLen + nrmLen + uvLen);

  const bufferViews = [
    { buffer: 0, byteOffset: 0, byteLength: posLen, target: 34962 },
    { buffer: 0, byteOffset: posLen, byteLength: nrmLen, target: 34962 },
    { buffer: 0, byteOffset: posLen + nrmLen, byteLength: uvLen, target: 34962 },
    { buffer: 0, byteOffset: posLen + nrmLen + uvLen, byteLength: idxLen, target: 34963 },
  ];
  const accessors: Array<Record<string, unknown>> = [
    { bufferView: 0, componentType: 5126, count: pos.length / 3, type: "VEC3", min: [-1.1, -0.5, -2.3], max: [1.1, 1.3, 2.3] },
    { bufferView: 1, componentType: 5126, count: nrm.length / 3, type: "VEC3" },
    { bufferView: 2, componentType: 5126, count: uvArr.length / 2, type: "VEC2" },
  ];
  const meshes: Array<Record<string, unknown>> = [];
  function pushMesh(name: string, prims: PrimSpec[]) {
    const outPrims = prims.map((p) => {
      const accIdx = accessors.length;
      accessors.push({ bufferView: 3, byteOffset: p.startIdx * 2, componentType: 5123, count: p.count, type: "SCALAR" });
      return { attributes: { POSITION: 0, NORMAL: 1, TEXCOORD_0: 2 }, indices: accIdx, material: p.mat };
    });
    const mIdx = meshes.length;
    meshes.push({ name, primitives: outPrims });
    return mIdx;
  }

  const mChassis = pushMesh("chassis", chassis.prims);
  const mDoorL = pushMesh("door_dside_f", doorL.prims);
  const mDoorR = pushMesh("door_pside_f", doorR.prims);
  const mBonnet = pushMesh("bonnet", bonnet.prims);
  const mBoot = pushMesh("boot", boot.prims);
  const mSpoiler = pushMesh("spoiler", spoiler.prims);
  const mExtra = pushMesh("extra_1", extra1.prims);
  const mW = wheelParts.map((wp, i) => pushMesh(`wheel_${i}`, wp.prims));

  const nodes = [
    { name: "bone::chassis", mesh: mChassis, children: [1, 2, 3, 4, 5, 6, 7, 8, 10], extras: { partId: "part_chassis", boneName: "chassis", category: "chassis" } },
    { name: "bone::wheel_lf", mesh: mW[0], translation: [-0.88, 0.31, 1.32], extras: { partId: "part_wheel_lf", boneName: "wheel_lf", category: "wheel" } },
    { name: "bone::wheel_rf", mesh: mW[1], translation: [0.88, 0.31, 1.32], extras: { partId: "part_wheel_rf", boneName: "wheel_rf", category: "wheel" } },
    { name: "bone::wheel_lr", mesh: mW[2], translation: [-0.90, 0.31, -1.30], extras: { partId: "part_wheel_lr", boneName: "wheel_lr", category: "wheel" } },
    { name: "bone::wheel_rr", mesh: mW[3], translation: [0.90, 0.31, -1.30], extras: { partId: "part_wheel_rr", boneName: "wheel_rr", category: "wheel" } },
    { name: "bone::door_dside_f", mesh: mDoorL, translation: [-0.88, 0.56, -0.52], extras: { partId: "part_door_dside_f", boneName: "door_dside_f", category: "door" } },
    { name: "bone::door_pside_f", mesh: mDoorR, translation: [0.88, 0.56, -0.52], extras: { partId: "part_door_pside_f", boneName: "door_pside_f", category: "door" } },
    { name: "bone::bonnet", mesh: mBonnet, translation: [0, 0.68, 0.72], extras: { partId: "part_bonnet", boneName: "bonnet", category: "hood" } },
    { name: "bone::boot", mesh: mBoot, translation: [0, 0.72, -1.24], children: [9], extras: { partId: "part_boot", boneName: "boot", category: "trunk" } },
    { name: "bone::spoiler", mesh: mSpoiler, translation: [0, 0.16, -0.66], extras: { partId: "part_spoiler", boneName: "spoiler", category: "extra" } },
    { name: "bone::extra_1", mesh: mExtra, translation: [0, 1.22, -0.10], extras: { partId: "part_extra_1", boneName: "extra_1", category: "extra" } },
  ];

  const jsonObj = {
    asset: { version: "2.0", generator: "ViceVI Synthetic Preview" },
    scene: 0,
    scenes: [{ nodes: [0] }],
    nodes,
    materials: [
      { name: "d0_shader0_paint", pbrMetallicRoughness: { baseColorFactor: [0.85, 0.89, 0.18, 1.0], metallicFactor: 0.72, roughnessFactor: 0.22 }, extras: { role: "paint", shaderIndex: 0 } },
      { name: "d0_shader1_glass", alphaMode: "BLEND", doubleSided: true, pbrMetallicRoughness: { baseColorFactor: [0.06, 0.08, 0.12, 0.48], metallicFactor: 0.15, roughnessFactor: 0.08 }, extras: { role: "glass", shaderIndex: 1 } },
      { name: "d0_shader2_trim", pbrMetallicRoughness: { baseColorFactor: [0.18, 0.19, 0.22, 1.0], metallicFactor: 0.48, roughnessFactor: 0.4 }, extras: { role: "trim", shaderIndex: 2 } },
      { name: "d0_shader3_wheel", pbrMetallicRoughness: { baseColorFactor: [0.12, 0.12, 0.14, 1.0], metallicFactor: 0.05, roughnessFactor: 0.82 }, extras: { role: "wheel", shaderIndex: 3 } },
      { name: "d0_shader4_emissive", emissiveFactor: [0.95, 0.22, 0.62], pbrMetallicRoughness: { baseColorFactor: [1.0, 0.32, 0.72, 1.0], metallicFactor: 0.0, roughnessFactor: 0.15 }, extras: { role: "emissive", shaderIndex: 4 } },
    ],
    meshes,
    buffers: [{ byteLength: binLen }],
    bufferViews,
    accessors,
  };

  const jsonStr = JSON.stringify(jsonObj);
  const enc = new TextEncoder().encode(jsonStr);
  const jsonPad = (enc.length + 3) & ~3;
  const jsonChunk = new Uint8Array(jsonPad);
  jsonChunk.fill(0x20);
  jsonChunk.set(enc, 0);

  const totalLen = 12 + 8 + jsonPad + 8 + binLen;
  const glb = new Uint8Array(totalLen);
  const dv = new DataView(glb.buffer);
  dv.setUint32(0, 0x46546c67, true);
  dv.setUint32(4, 2, true);
  dv.setUint32(8, totalLen, true);
  dv.setUint32(12, jsonPad, true);
  dv.setUint32(16, 0x4e4f534a, true);
  glb.set(jsonChunk, 20);
  dv.setUint32(20 + jsonPad, binLen, true);
  dv.setUint32(24 + jsonPad, 0x004e4942, true);
  glb.set(bin, 28 + jsonPad);
  return bytesToBase64(glb);
}

/** Generate a tiny playable PCM16 mono WAV clip (synthetic warm engine purr). */
function makeSyntheticWavBase64(freqHz: number, durationSecs: number): string {
  const rate = 22050;
  const samples = Math.floor(rate * durationSecs);
  const buf = new ArrayBuffer(44 + samples * 2);
  const dv = new DataView(buf);
  const writeStr = (off: number, s: string) => {
    for (let i = 0; i < s.length; i += 1) dv.setUint8(off + i, s.charCodeAt(i));
  };
  writeStr(0, "RIFF");
  dv.setUint32(4, 36 + samples * 2, true);
  writeStr(8, "WAVE");
  writeStr(12, "fmt ");
  dv.setUint32(16, 16, true);
  dv.setUint16(20, 1, true);
  dv.setUint16(22, 1, true);
  dv.setUint32(24, rate, true);
  dv.setUint32(28, rate * 2, true);
  dv.setUint16(32, 2, true);
  dv.setUint16(34, 16, true);
  writeStr(36, "data");
  dv.setUint32(40, samples * 2, true);
  for (let i = 0; i < samples; i += 1) {
    const t = i / rate;
    const env = Math.sin(Math.PI * Math.min(1, t / durationSecs));
    const wave =
      Math.sin(2 * Math.PI * freqHz * t) * 0.45 +
      Math.sin(2 * Math.PI * freqHz * 2 * t) * 0.25 +
      Math.sin(2 * Math.PI * freqHz * 0.5 * t) * 0.2;
    const s = Math.max(-1, Math.min(1, wave * env * 0.35));
    dv.setInt16(44 + i * 2, Math.floor(s * 32767), true);
  }
  return bytesToBase64(new Uint8Array(buf));
}

function makeHexLines(offset: number, length: number, seed: number): string[] {
  const lines: string[] = [];
  for (let row = 0; row < length; row += 16) {
    const addr = (offset + row).toString(16).padStart(8, "0");
    const hexParts: string[] = [];
    let ascii = "";
    for (let col = 0; col < 16; col += 1) {
      const i = offset + row + col;
      const b =
        i === 0 ? 0x39 : i === 1 ? 0x46 : i === 2 ? 0x50 : i === 3 ? 0x52 :
        (Math.imul(i + seed, 1103515245) + 12345) >>> 24 & 0xff;
      hexParts.push(b.toString(16).padStart(2, "0"));
      ascii += b >= 32 && b <= 126 ? String.fromCharCode(b) : ".";
    }
    lines.push(`${addr}  ${hexParts.slice(0, 8).join(" ")}  ${hexParts.slice(8).join(" ")}  |${ascii}|`);
  }
  return lines;
}

const initialProfiles: GameProfile[] = [
  {
    id: "prof-xsx",
    name: "Grand Theft Auto VI (XSX)",
    game_dir: "D:\\Consoles\\XSX\\GTAVI_Synthetic_Demo",
    platform: "xbox_series",
    exe_path: "D:\\Consoles\\XSX\\GTAVI_Synthetic_Demo\\game_scarlett_master.exe",
    external_tables_path: null,
    external_keys_path: null,
    created_at: "2026-12-20T10:00:00Z",
    last_opened_at: "2026-12-26T18:00:00Z",
    last_indexed_at: "2026-12-26T18:01:12Z",
  },
  {
    id: "prof-ps5",
    name: "Grand Theft Auto VI (PS5)",
    game_dir: "/Volumes/LeonidaNVMe/GTAVI_PS5",
    platform: "ps5",
    exe_path: "/Volumes/LeonidaNVMe/GTAVI_PS5/eboot.bin",
    external_tables_path: "/Volumes/Keys/tables.bin",
    external_keys_path: "/Volumes/Keys/keys.bin",
    created_at: "2026-12-22T14:20:00Z",
    last_opened_at: "2026-12-25T20:10:00Z",
    last_indexed_at: "2026-12-25T20:14:05Z",
  },
  {
    id: "prof-moved",
    name: "Grand Theft Auto VI (Backup Drive)",
    game_dir: "E:\\Consoles\\XSX\\GTAVI_Retail",
    platform: "xbox_series",
    exe_path: null,
    external_tables_path: null,
    external_keys_path: null,
    created_at: "2026-12-18T09:15:00Z",
    last_opened_at: "2026-12-18T09:15:00Z",
    last_indexed_at: null,
  },
];

const mockArchives: ArchiveRow[] = [
  {
    id: 1,
    virtual_path: "common.rpf",
    disk_path: "common.rpf",
    parent_archive_id: null,
    file_size: 84_932_608,
    mtime_ns: 1,
    header_fingerprint: "a1b2c3d4",
    toc_encrypted: true,
    entry_count: 5,
    status: "ok",
    error_message: null,
  },
  {
    id: 2,
    virtual_path: "common.rpf/nested_patch.rpf",
    disk_path: "common.rpf",
    parent_archive_id: 1,
    file_size: 1_240_064,
    mtime_ns: 1,
    header_fingerprint: "nested01",
    toc_encrypted: true,
    entry_count: 1,
    status: "ok",
    error_message: null,
  },
  {
    id: 3,
    virtual_path: "x64/levels/leonida/vehicles.rpf",
    disk_path: "x64/levels/leonida/vehicles.rpf",
    parent_archive_id: null,
    file_size: 428_341_248,
    mtime_ns: 1,
    header_fingerprint: "veh00099",
    toc_encrypted: true,
    entry_count: 7,
    status: "ok",
    error_message: null,
  },
  {
    id: 4,
    virtual_path: "x64/textures.rpf",
    disk_path: "x64/textures.rpf",
    parent_archive_id: null,
    file_size: 216_006_656,
    mtime_ns: 1,
    header_fingerprint: "tex00042",
    toc_encrypted: true,
    entry_count: 2,
    status: "ok",
    error_message: null,
  },
  {
    id: 5,
    virtual_path: "x64/audio/sfx.rpf",
    disk_path: "x64/audio/sfx.rpf",
    parent_archive_id: null,
    file_size: 94_128_128,
    mtime_ns: 1,
    header_fingerprint: "aud00077",
    toc_encrypted: false,
    entry_count: 1,
    status: "ok",
    error_message: null,
  },
  {
    id: 6,
    virtual_path: "update/update.rpf",
    disk_path: "update/update.rpf",
    parent_archive_id: null,
    file_size: 62_914_560,
    mtime_ns: 1,
    header_fingerprint: "upd00012",
    toc_encrypted: true,
    entry_count: 0,
    status: "corrupt",
    error_message: "Truncated TOC chunk directory (isolated safely)",
  },
  {
    id: 7,
    virtual_path: "streaming/loose_textures.ttpf",
    disk_path: "streaming/loose_textures.ttpf",
    parent_archive_id: null,
    file_size: 16_777_216,
    mtime_ns: 1,
    header_fingerprint: "ttpf0001",
    toc_encrypted: false,
    entry_count: 1,
    status: "ok",
    error_message: null,
  },
  {
    id: 8,
    virtual_path: "@loose",
    disk_path: "@loose",
    parent_archive_id: null,
    file_size: 65_840,
    mtime_ns: 1,
    header_fingerprint: "loose001",
    toc_encrypted: false,
    entry_count: 3,
    status: "ok",
    error_message: null,
  },
];

const mockEntries: EntryRow[] = [
  {
    id: 199,
    archive_id: 3,
    archive_path: "x64/levels/leonida/vehicles.rpf",
    entry_index: 0,
    virtual_path: "x64/levels/leonida/vehicles.rpf/vehicles/vice_gt.zft",
    display_name: "vehicles/vice_gt.zft",
    extension: "zft",
    name64_hex: "0x7c10ab0022990001",
    joaat_hex: "0x7c10ab00",
    type_id: 3,
    asset_kind: "fragment",
    spec_coverage: "partial",
    storage_form: "resource",
    stored_size: 4_120_512,
    decoded_size: 9_842_176,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "dictionary",
  },
  {
    id: 198,
    archive_id: 3,
    archive_path: "x64/levels/leonida/vehicles.rpf",
    entry_index: 1,
    virtual_path: "x64/levels/leonida/vehicles.rpf/vehicles/vice_gt_hi.zft",
    display_name: "vehicles/vice_gt_hi.zft",
    extension: "zft",
    name64_hex: "0x7c10ab0022990002",
    joaat_hex: "0x7c10ab01",
    type_id: 3,
    asset_kind: "fragment",
    spec_coverage: "partial",
    storage_form: "resource",
    stored_size: 6_840_120,
    decoded_size: 14_920_000,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "dictionary",
  },
  {
    id: 197,
    archive_id: 3,
    archive_path: "x64/levels/leonida/vehicles.rpf",
    entry_index: 2,
    virtual_path: "x64/levels/leonida/vehicles.rpf/vehicles/wheel_sport.zdr",
    display_name: "vehicles/wheel_sport.zdr",
    extension: "zdr",
    name64_hex: "0x7c10ab0022990003",
    joaat_hex: "0x7c10ab02",
    type_id: 2,
    asset_kind: "drawable",
    spec_coverage: "partial",
    storage_form: "resource",
    stored_size: 412_000,
    decoded_size: 980_000,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "dictionary",
  },
  {
    id: 196,
    archive_id: 3,
    archive_path: "x64/levels/leonida/vehicles.rpf",
    entry_index: 3,
    virtual_path: "x64/levels/leonida/vehicles.rpf/vehicles/wheel_deepdish.zdr",
    display_name: "vehicles/wheel_deepdish.zdr",
    extension: "zdr",
    name64_hex: "0x7c10ab0022990004",
    joaat_hex: "0x7c10ab03",
    type_id: 2,
    asset_kind: "drawable",
    spec_coverage: "partial",
    storage_form: "resource",
    stored_size: 488_000,
    decoded_size: 1_120_000,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "dictionary",
  },
  {
    id: 101,
    archive_id: 3,
    archive_path: "x64/levels/leonida/vehicles.rpf",
    entry_index: 0,
    virtual_path: "x64/levels/leonida/vehicles.rpf/coupe_classic_95.zdr",
    display_name: "coupe_classic_95.zdr",
    extension: "zdr",
    name64_hex: "0x9f4a2c108e441102",
    joaat_hex: "0x9f4a2c10",
    type_id: 112,
    asset_kind: "drawable",
    spec_coverage: "partial",
    storage_form: "resource",
    stored_size: 8_304_720,
    decoded_size: 13_086_228,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "dictionary",
  },
  {
    id: 102,
    archive_id: 3,
    archive_path: "x64/levels/leonida/vehicles.rpf",
    entry_index: 1,
    virtual_path: "x64/levels/leonida/vehicles.rpf/coupe_classic_95.ztd",
    display_name: "coupe_classic_95.ztd",
    extension: "ztd",
    name64_hex: "0x4b18e7d211ac00f1",
    joaat_hex: "0x4b18e7d2",
    type_id: 5,
    asset_kind: "texture_dict",
    spec_coverage: "verified",
    storage_form: "resource",
    stored_size: 14_260_633,
    decoded_size: 25_333_596,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "dictionary",
  },
  {
    id: 103,
    archive_id: 3,
    archive_path: "x64/levels/leonida/vehicles.rpf",
    entry_index: 2,
    virtual_path: "x64/levels/leonida/vehicles.rpf/handling.meta",
    display_name: "handling.meta",
    extension: "meta",
    name64_hex: "0x8b12e901f0e3a211",
    joaat_hex: "0x8b12e901",
    type_id: 255,
    asset_kind: "xml_text",
    spec_coverage: "verified",
    storage_form: "chunked_file",
    stored_size: 14_320,
    decoded_size: 49_356,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "dictionary",
  },
  {
    id: 104,
    archive_id: 3,
    archive_path: "x64/levels/leonida/vehicles.rpf",
    entry_index: 3,
    virtual_path: "x64/levels/leonida/vehicles.rpf/leonida_strings.gxt",
    display_name: "leonida_strings.gxt",
    extension: "gxt",
    name64_hex: "0x3e74a109c72219e8",
    joaat_hex: "0x3e74a109",
    type_id: 18,
    asset_kind: "text_table",
    spec_coverage: "verified",
    storage_form: "raw_file",
    stored_size: 13_107,
    decoded_size: 13_107,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "harvested",
  },
  {
    id: 105,
    archive_id: 3,
    archive_path: "x64/levels/leonida/vehicles.rpf",
    entry_index: 4,
    virtual_path: "x64/levels/leonida/vehicles.rpf/vehicle_tunables.json",
    display_name: "vehicle_tunables.json",
    extension: "json",
    name64_hex: "0x1c90d4429a8102ff",
    joaat_hex: null,
    type_id: 255,
    asset_kind: "xml_text",
    spec_coverage: "verified",
    storage_form: "raw_file",
    stored_size: 18_841,
    decoded_size: 18_841,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "custom_label",
  },
  {
    id: 106,
    archive_id: 3,
    archive_path: "x64/levels/leonida/vehicles.rpf",
    entry_index: 5,
    virtual_path: "x64/levels/leonida/vehicles.rpf/carcols.zmt",
    display_name: "carcols.zmt",
    extension: "zmt",
    name64_hex: "0x7109c2b1001e4a52",
    joaat_hex: "0x7109c2b1",
    type_id: 11,
    asset_kind: "metadata_psin",
    spec_coverage: "partial",
    storage_form: "chunked_file",
    stored_size: 28_672,
    decoded_size: 64_120,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "dictionary",
  },
  {
    id: 107,
    archive_id: 3,
    archive_path: "x64/levels/leonida/vehicles.rpf",
    entry_index: 6,
    virtual_path: "x64/levels/leonida/vehicles.rpf/unknown_0x7a4f91c2.bin",
    display_name: "unknown_0x7a4f91c2.bin",
    extension: null,
    name64_hex: "0x7a4f91c2e0218b99",
    joaat_hex: null,
    type_id: 255,
    asset_kind: "unknown",
    spec_coverage: "unverified_raw",
    storage_form: "raw_file",
    stored_size: 262_144,
    decoded_size: 262_144,
    is_encrypted: true,
    is_nested_rpf: false,
    name_source: "unresolved",
  },
  {
    id: 201,
    archive_id: 1,
    archive_path: "common.rpf",
    entry_index: 0,
    virtual_path: "common.rpf/data/version.txt",
    display_name: "data/version.txt",
    extension: "txt",
    name64_hex: "0xb25191f9e85dfda4",
    joaat_hex: "0x8bfe3c0d",
    type_id: 255,
    asset_kind: "xml_text",
    spec_coverage: "verified",
    storage_form: "chunked_file",
    stored_size: 32,
    decoded_size: 18,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "dictionary",
  },
  {
    id: 202,
    archive_id: 1,
    archive_path: "common.rpf",
    entry_index: 1,
    virtual_path: "common.rpf/data/gameconfig.rbf",
    display_name: "data/gameconfig.rbf",
    extension: "rbf",
    name64_hex: "0xd44019a210f4c011",
    joaat_hex: null,
    type_id: 12,
    asset_kind: "metadata_rbf0",
    spec_coverage: "verified",
    storage_form: "raw_file",
    stored_size: 4_096,
    decoded_size: 4_096,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "dictionary",
  },
  {
    id: 203,
    archive_id: 1,
    archive_path: "common.rpf",
    entry_index: 2,
    virtual_path: "common.rpf/nested_patch.rpf",
    display_name: "nested_patch.rpf",
    extension: "rpf",
    name64_hex: "0x1122334455667788",
    joaat_hex: null,
    type_id: 0,
    asset_kind: "archive",
    spec_coverage: "verified",
    storage_form: "raw_file",
    stored_size: 1_240_064,
    decoded_size: 1_240_064,
    is_encrypted: true,
    is_nested_rpf: true,
    name_source: "dictionary",
  },
  {
    id: 204,
    archive_id: 2,
    archive_path: "common.rpf/nested_patch.rpf",
    entry_index: 0,
    virtual_path: "common.rpf/nested_patch.rpf/patch_notes.xml",
    display_name: "patch_notes.xml",
    extension: "xml",
    name64_hex: "0x55aa100199ef0234",
    joaat_hex: null,
    type_id: 255,
    asset_kind: "xml_text",
    spec_coverage: "verified",
    storage_form: "chunked_file",
    stored_size: 512,
    decoded_size: 1_024,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "dictionary",
  },
  {
    id: 301,
    archive_id: 4,
    archive_path: "x64/textures.rpf",
    entry_index: 0,
    virtual_path: "x64/textures.rpf/vice_beach_neon.ztd",
    display_name: "vice_beach_neon.ztd",
    extension: "ztd",
    name64_hex: "0x5a07d4c3aa921088",
    joaat_hex: "0x5a07d4c3",
    type_id: 5,
    asset_kind: "texture_dict",
    spec_coverage: "verified",
    storage_form: "resource",
    stored_size: 9_804_224,
    decoded_size: 14_889_779,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "dictionary",
  },
  {
    id: 302,
    archive_id: 4,
    archive_path: "x64/textures.rpf",
    entry_index: 1,
    virtual_path: "x64/textures.rpf/ocean_palms_lod.zdd",
    display_name: "ocean_palms_lod.zdd",
    extension: "zdd",
    name64_hex: "0xc3129e0832fa1120",
    joaat_hex: "0xc3129e08",
    type_id: 113,
    asset_kind: "drawable_dict",
    spec_coverage: "partial",
    storage_form: "resource",
    stored_size: 2_110_400,
    decoded_size: 3_575_644,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "harvested",
  },
  {
    id: 401,
    archive_id: 5,
    archive_path: "x64/audio/sfx.rpf",
    entry_index: 0,
    virtual_path: "x64/audio/sfx.rpf/coupe_v12_engine.awc",
    display_name: "coupe_v12_engine.awc",
    extension: "awc",
    name64_hex: "0xf0441b7718d30029",
    joaat_hex: "0xf0441b77",
    type_id: 15,
    asset_kind: "audio_awc",
    spec_coverage: "verified",
    storage_form: "raw_file",
    stored_size: 7_235_174,
    decoded_size: 7_235_174,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "dictionary",
  },
  {
    id: 501,
    archive_id: 7,
    archive_path: "streaming/loose_textures.ttpf",
    entry_index: 0,
    virtual_path: "streaming/loose_textures.ttpf/rds5_stream_00.ttpf",
    display_name: "rds5_stream_00.ttpf",
    extension: "ttpf",
    name64_hex: "0x6601aa22bc33dd44",
    joaat_hex: null,
    type_id: 5,
    asset_kind: "texture_store",
    spec_coverage: "verified",
    storage_form: "raw_file",
    stored_size: 16_777_216,
    decoded_size: 16_777_216,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "dictionary",
  },
  {
    id: 205,
    archive_id: 1,
    archive_path: "common.rpf",
    entry_index: 3,
    virtual_path: "common.rpf/0xdeadbeef00000001.bin",
    display_name: "0xdeadbeef00000001.bin",
    extension: "bin",
    name64_hex: "0xdeadbeef00000001",
    joaat_hex: null,
    type_id: 255,
    asset_kind: "unknown",
    spec_coverage: "unverified_raw",
    storage_form: "raw_file",
    stored_size: 2_048,
    decoded_size: 2_048,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "hash_only",
  },
  {
    id: 206,
    archive_id: 1,
    archive_path: "common.rpf",
    entry_index: 4,
    virtual_path: "common.rpf/0xdeadbeef00000002.bin",
    display_name: "0xdeadbeef00000002.bin",
    extension: "bin",
    name64_hex: "0xdeadbeef00000002",
    joaat_hex: null,
    type_id: 255,
    asset_kind: "unknown",
    spec_coverage: "unverified_raw",
    storage_form: "raw_file",
    stored_size: 4_096,
    decoded_size: 4_096,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "hash_only",
  },
  {
    id: 601,
    archive_id: 8,
    archive_path: "@loose",
    entry_index: 0,
    virtual_path: "@loose/config/startup.xml",
    display_name: "config/startup.xml",
    extension: "xml",
    name64_hex: "0x7100000000000001",
    joaat_hex: null,
    type_id: 255,
    asset_kind: "xml_text",
    spec_coverage: "verified",
    storage_form: "loose_file",
    stored_size: 214,
    decoded_size: 214,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "disk",
  },
  {
    id: 602,
    archive_id: 8,
    archive_path: "@loose",
    entry_index: 1,
    virtual_path: "@loose/config/graphics.json",
    display_name: "config/graphics.json",
    extension: "json",
    name64_hex: "0x7100000000000002",
    joaat_hex: null,
    type_id: 255,
    asset_kind: "xml_text",
    spec_coverage: "verified",
    storage_form: "loose_file",
    stored_size: 98,
    decoded_size: 98,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "disk",
  },
  {
    id: 603,
    archive_id: 8,
    archive_path: "@loose",
    entry_index: 2,
    virtual_path: "@loose/videos/intro_demo.bk2",
    display_name: "videos/intro_demo.bk2",
    extension: "bk2",
    name64_hex: "0x7100000000000003",
    joaat_hex: null,
    type_id: 255,
    asset_kind: "video_bk2",
    spec_coverage: "unverified_raw",
    storage_form: "loose_file",
    stored_size: 65_528,
    decoded_size: 65_528,
    is_encrypted: false,
    is_nested_rpf: false,
    name_source: "disk",
  },
];

const sampleHandlingXml = `<?xml version="1.0" encoding="UTF-8"?>
<CHandlingDataMgr>
  <HandlingData>
    <Item type="CHandlingData">
      <handlingName>COUPE95</handlingName>
      <fMass value="1420.000000" />
      <fInitialDragCoeff value="8.250000" />
      <fDriveBiasFront value="0.150000" />
      <nInitialDriveGears value="6" />
      <fInitialDriveForce value="0.340000" />
      <fBrakeForce value="1.150000" />
      <fTractionCurveMax value="2.520000" />
      <fSuspensionRaise value="-0.025000" />
    </Item>
  </HandlingData>
</CHandlingDataMgr>`;

const sampleTunablesJson = `{
  "schema": "vicevi.demo.tunables/v1",
  "vehicle": "coupe_classic_95",
  "top_speed_kmh": 312,
  "aero_downforce": 1.42,
  "paint_slots": ["vice_red", "sunlit_lime", "carbon_slate"],
  "verified": true
}`;

const samplePsinXml = `<?xml version="1.0" encoding="UTF-8"?>
<!-- Read-Only PSIN PSO v122 DOM (unverified sections preserved untouched) -->
<CVehicleModelInfoVarGlobal>
  <Colours>
    <Item>
      <metallicID value="3" />
      <specColourIndex value="112" />
      <colorName>Coral Sunset</colorName>
    </Item>
  </Colours>
</CVehicleModelInfoVarGlobal>`;

const samplePeaks = Array.from({ length: 200 }, (_, i) => {
  const x = i / 200;
  return Math.min(1, Math.max(0.08, Math.abs(Math.sin(x * 26) * 0.65 + Math.cos(x * 7) * 0.35) * (0.4 + 0.6 * Math.sin(x * Math.PI))));
});

class BrowserPreviewState {
  profiles: ProfileStoreData = {
    last_active_profile_id: "prof-xsx",
    profiles: structuredClone(initialProfiles),
  };

  textContents = new Map<string, string>([
    ["0x8b12e901f0e3a211", sampleHandlingXml],
    ["0x1c90d4429a8102ff", sampleTunablesJson],
    ["0xb25191f9e85dfda4", "vicevi-demo-1.0.0\n"],
    ["0xd44019a210f4c011", "<GameConfig><MaxVehicles value=\"128\" /></GameConfig>"],
    ["0x55aa100199ef0234", "<PatchNotes><Build>synthetic-rpf9</Build></PatchNotes>"],
    ["0x7100000000000001", "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Startup>\n  <Windowed>false</Windowed>\n  <Language>en-US</Language>\n  <FastBoot>true</FastBoot>\n</Startup>\n"],
    ["0x7100000000000002", "{\n  \"preset\": \"quality\",\n  \"hdr\": true,\n  \"targetFps\": 60,\n  \"motionBlur\": false\n}\n"],
  ]);

  editState: ChangeSetState = {
    edit_mode_enabled: false,
    changes: [
      {
        id: "0x8b12e901f0e3a211_t255",
        archive_rel_path: "x64/levels/leonida/vehicles.rpf",
        entry_path: "handling.meta",
        entry_name64_hex: "0x8b12e901f0e3a211",
        type_id: 255,
        kind: "text",
        base_sha256: "e3b0c44298fc1c149afbf4c8996fb924",
        staged_file: "mods/workspace/x64_levels_leonida_vehicles.rpf/handling.meta",
        new_size: 49356,
        updated_at: "2026-12-26T18:10:00Z",
      },
      {
        id: "0x3e74a109c72219e8_t18",
        archive_rel_path: "x64/levels/leonida/vehicles.rpf",
        entry_path: "leonida_strings.gxt",
        entry_name64_hex: "0x3e74a109c72219e8",
        type_id: 18,
        kind: "gxt",
        base_sha256: "9b1e2349ac80f12b78a4a2d155ef0911",
        staged_file: "mods/workspace/x64_levels_leonida_vehicles.rpf/leonida_strings.gxt",
        new_size: 13107,
        updated_at: "2026-12-26T18:12:00Z",
      },
    ],
  };

  mods: InstalledMod[] = [
    {
      id: "mod-1",
      name: "Coupe Classic '95 Handling & Tunables",
      version: "1.4.2",
      description: "by LeonidaWorks · handling.meta, coupe_classic_95.zdr",
      package_dir: "mods/packages/coupe_handling",
      enabled: true,
      load_order: 0,
      installed_at: "2026-12-24T12:00:00Z",
    },
    {
      id: "mod-2",
      name: "Ocean Beach Neon & Palms 4K",
      version: "2.1.0",
      description: "by CoastalDev · 14 .ztd texture dictionaries",
      package_dir: "mods/packages/ocean_beach_4k",
      enabled: true,
      load_order: 1,
      installed_at: "2026-12-24T15:00:00Z",
    },
    {
      id: "mod-3",
      name: "Realistic Police Dispatch & Sirens",
      version: "1.0.8",
      description: "by RAGEAudio · police_sirens.awc, dispatch.rel",
      package_dir: "mods/packages/police_audio",
      enabled: true,
      load_order: 2,
      installed_at: "2026-12-25T09:00:00Z",
    },
    {
      id: "mod-4",
      name: "Keys Traffic Density Overhaul",
      version: "0.9.4",
      description: "by TrafficLab · popcycle.dat, popgroups.zmt",
      package_dir: "mods/packages/traffic_overhaul",
      enabled: true,
      load_order: 3,
      installed_at: "2026-12-25T16:30:00Z",
    },
    {
      id: "mod-5",
      name: "Sport Boat Physics & Wake",
      version: "1.2.0",
      description: "by MarineMod · handling.meta, vehicle_tunables.json",
      package_dir: "mods/packages/sport_boat_wake",
      enabled: true,
      load_order: 4,
      installed_at: "2026-12-26T08:00:00Z",
    },
    {
      id: "mod-6",
      name: "Legacy Keytable Patch (Unverified)",
      version: "0.3.1",
      description: "by Unknown · Blocked by RPF9 RSA signature guard",
      package_dir: "mods/packages/legacy_blocked",
      enabled: false,
      load_order: 5,
      installed_at: "2026-12-26T11:20:00Z",
    },
  ];

  receipts: DeployReceipt[] = [
    {
      id: "pre_deploy_20261226",
      deployed_at: "2026-12-26T17:40:00Z",
      target_dir: "D:\\Consoles\\XSX\\GTAVI_Synthetic_Demo\\mods",
      written_files: [
        "x64/levels/leonida/vehicles.rpf",
        "x64/textures.rpf",
        "common.rpf",
      ],
      backups: [
        ["x64/levels/leonida/vehicles.rpf", "backups/vehicles.rpf.bak", "sha256:9f4a2c10"],
      ],
      mods_included: [
        "Coupe Classic '95 Handling & Tunables",
        "Ocean Beach Neon & Palms 4K",
      ],
    },
  ];

  indexListeners = new Set<(p: IndexProgress) => void>();
  indexTimer: number | null = null;
  indexStatus: IndexProgress = {
    profile_id: "prof-xsx",
    state: "completed",
    phase: "done",
    current_archive: null,
    archives_done: mockArchives.length,
    archives_total: mockArchives.length,
    archives_skipped_unchanged: 0,
    archives_failed: 1,
    entries_indexed: mockEntries.length,
    bytes_scanned: 804_290_388,
    bytes_total: 804_290_388,
    eta_seconds: 0,
    warnings: ["update/update.rpf: Truncated TOC chunk directory (isolated safely)"],
  };

  cachedGlb: string | null = null;
  cachedWav: string | null = null;
  cachedTextures: Record<string, string | null> | null = null;

  getGlb(): string {
    if (!this.cachedGlb) this.cachedGlb = makeSyntheticCarGlbBase64();
    return this.cachedGlb;
  }

  getWav(): string {
    if (!this.cachedWav) this.cachedWav = makeSyntheticWavBase64(130, 1.4);
    return this.cachedWav;
  }

  getTextures(): Record<string, string | null> {
    if (!this.cachedTextures) {
      this.cachedTextures = {
        albedo: makeProceduralTexturePng(256, 160, "#c8324a", "#1f2937", "ALBEDO · BC7"),
        normal: makeProceduralTexturePng(256, 160, "#7f7fff", "#50b4ff", "NORMAL · BC5"),
        orm: makeProceduralTexturePng(256, 160, "#d8e32f", "#276749", "ORM · BC7"),
      };
    }
    return this.cachedTextures;
  }

  emitIndex(next: IndexProgress) {
    this.indexStatus = next;
    this.indexListeners.forEach((fn) => fn(next));
  }
}

const state = new BrowserPreviewState();

export const previewMock = {
  detectInstallations: async (): Promise<DetectedInstallation[]> => [
    {
      path: "D:\\Consoles\\XSX\\GTAVI_Synthetic_Demo",
      platform: "xbox_series",
      executable: "game_scarlett_master.exe",
      rpf_count: 6,
      source: "auto-scan",
    },
    {
      path: "/Volumes/LeonidaNVMe/GTAVI_PS5",
      platform: "ps5",
      executable: "eboot.bin",
      rpf_count: 6,
      source: "auto-scan",
    },
  ],

  getProfiles: async (): Promise<ProfileStoreData> => structuredClone(state.profiles),

  createDemoProfile: async (name: string, targetDir: string): Promise<GameProfile> => {
    const prof: GameProfile = {
      id: `prof-demo-${Date.now()}`,
      name,
      game_dir: targetDir || "/tmp/vicevi-demo",
      platform: "synthetic_demo",
      exe_path: `${targetDir || "/tmp/vicevi-demo"}/game_scarlett_master.exe`,
      external_tables_path: null,
      external_keys_path: null,
      created_at: new Date().toISOString(),
      last_opened_at: new Date().toISOString(),
      last_indexed_at: new Date().toISOString(),
    };
    state.profiles.profiles.push(prof);
    state.profiles.last_active_profile_id = prof.id;
    return structuredClone(prof);
  },

  addProfile: async (name: string, gameDir: string, platform?: PlatformKind): Promise<GameProfile> => {
    const prof: GameProfile = {
      id: `prof-${Date.now()}`,
      name,
      game_dir: gameDir,
      platform: platform ?? "xbox_series",
      exe_path: `${gameDir}/game_scarlett_master.exe`,
      external_tables_path: null,
      external_keys_path: null,
      max_nested_depth: 8,
      created_at: new Date().toISOString(),
      last_opened_at: new Date().toISOString(),
      last_indexed_at: null,
    };
    state.profiles.profiles.push(prof);
    state.profiles.last_active_profile_id = prof.id;
    return structuredClone(prof);
  },

  removeProfile: async (profileId: string, _deleteData: boolean): Promise<boolean> => {
    const idx = state.profiles.profiles.findIndex((p) => p.id === profileId);
    if (idx === -1) return false;
    state.profiles.profiles.splice(idx, 1);
    if (state.profiles.last_active_profile_id === profileId) {
      state.profiles.last_active_profile_id = state.profiles.profiles[0]?.id ?? null;
    }
    return true;
  },

  updateProfileSettings: async (
    profileId: string,
    externalTablesPath?: string | null,
    externalKeysPath?: string | null,
    maxNestedDepth?: number,
    bcpackTablesPath?: string | null
  ): Promise<GameProfile> => {
    const prof = state.profiles.profiles.find((p) => p.id === profileId);
    if (!prof) throw new Error(`Profile '${profileId}' not found`);
    if (externalTablesPath !== undefined) prof.external_tables_path = externalTablesPath;
    if (externalKeysPath !== undefined) prof.external_keys_path = externalKeysPath;
    if (bcpackTablesPath !== undefined) prof.bcpack_tables_path = bcpackTablesPath;
    if (maxNestedDepth !== undefined) prof.max_nested_depth = Math.max(1, Math.min(16, maxNestedDepth));
    return structuredClone(prof);
  },

  setBcpackTablesPath: async (profileId: string, path: string | null): Promise<KeySourceStatus> => {
    const prof = state.profiles.profiles.find((p) => p.id === profileId);
    if (!prof) throw new Error(`Profile '${profileId}' not found`);
    prof.bcpack_tables_path = path?.trim() ? path.trim() : null;
    return previewMock.getKeySourceStatus(profileId);
  },

  diagnoseRetailInstall: async (profileId: string): Promise<RetailDiagnosticReport> => {
    const prof = state.profiles.profiles.find((p) => p.id === profileId);
    return {
      game_dir: prof?.game_dir ?? "/sandbox/gtavi",
      platform: prof?.platform ?? "synthetic_demo",
      overall_status: "ready",
      executable: {
        found: true,
        path: prof?.exe_path ?? "/sandbox/gtavi/game_scarlett_master.exe",
        sha256: "ab".repeat(32),
        scan_ok: true,
        scan_error: null,
        decrypt_key_count: 2,
        encrypt_key_count: 2,
        rsa_key_count: 1,
        decrypt_key_ids: ["0x00000001", "0x10000001"],
        encrypt_key_ids: ["0x10000001", "0x10000002"],
        candidate_table_sets: 2,
        decrypt_tables_settled: true,
        encrypt_tables_settled: true,
      },
      bcpack: {
        found: !!prof?.bcpack_tables_path,
        path: prof?.bcpack_tables_path ?? null,
        valid: !!prof?.bcpack_tables_path,
        error: null,
      },
      archives_total: 2,
      archives_opened: 2,
      archives_failed: 0,
      rsa_verified: 2,
      rsa_failed: 0,
      total_entries: 13,
      encrypted_entries: 1,
      zft_fragments_found: 0,
      ttpf_stores_found: 1,
      ttpf_with_bcpack: 0,
      bcpack_sample_decode_ok: null,
      toc_descriptors_resolved: [4],
      encrypt_tables_settled: true,
      samples: [
        {
          rel_path: "common.rpf",
          opened: true,
          entry_count: 9,
          toc_encrypted: true,
          toc_descriptor: 4,
          rsa_status: "valid",
          ctr_sample_ok: true,
          zft_count: 0,
          error: null,
        },
        {
          rel_path: "data.rpf",
          opened: true,
          entry_count: 4,
          toc_encrypted: true,
          toc_descriptor: 4,
          rsa_status: "valid",
          ctr_sample_ok: null,
          zft_count: 0,
          error: null,
        },
      ],
      recommendations: [],
    };
  },

  getKeySourceStatus: async (profileId: string): Promise<KeySourceStatus> => {
    const prof = state.profiles.profiles.find((p) => p.id === profileId);
    const bcpackLoaded = !!prof?.bcpack_tables_path;
    const bcpackPath = prof?.bcpack_tables_path ?? null;
    if (prof?.external_tables_path && prof?.external_keys_path) {
      return {
        source: "external-tables-keys",
        has_decrypt_support: true,
        detail: "External tables.bin / keys.bin",
        bcpack_loaded: bcpackLoaded,
        bcpack_path: bcpackPath,
      };
    }
    if (prof?.platform === "synthetic_demo") {
      return {
        source: "cached-exe",
        has_decrypt_support: true,
        detail: "Cached PE64 key material",
        bcpack_loaded: bcpackLoaded,
        bcpack_path: bcpackPath,
      };
    }
    return {
      source: "none",
      has_decrypt_support: false,
      detail: "No decryption keys available",
      bcpack_loaded: bcpackLoaded,
      bcpack_path: bcpackPath,
    };
  },

  verifyArchiveIntegrity: async (
    _profileId: string,
    archiveVirtualPath: string,
    deep: boolean
  ): Promise<VerifyReport> => ({
    archive: archiveVirtualPath,
    entry_count: 14,
    nested_count: 1,
    signature_status: "valid",
    toc_encrypted: false,
    unknown_columns: [],
    issues: deep
      ? [
          {
            severity: "warning",
            scope: archiveVirtualPath,
            message: "UI Preview mode: synthetic integrity verification passed.",
          },
        ]
      : [],
  }),

  getArchiveInfo: async (
    _profileId: string,
    archiveVirtualPath: string
  ): Promise<ArchiveHeaderInfo> => ({
    archive_virtual_path: archiveVirtualPath,
    archive_id_hex: "0x000000001234abcd",
    platform_tag_hex: "0x7a00",
    front_size: 4096,
    toc_end: 3584,
    trailing_block_len: 0,
    entry_count: 14,
    nested_count: 1,
    resource_count: 5,
    encrypted_entry_count: 0,
    column_count: 6,
    trailer_column_count: 1,
    index_width: 2,
    flags: 7,
    toc_cipher: 0,
    toc_encrypted: false,
    type_set_hash_hex: "0x00000000",
    types_present: [0, 32, 64, 111],
    columns: [
      { hash_hex: "0x73bcb72dce74f11f", name: "name64", value_count: 14, stride: 8, is_trailer: false, known: true },
      { hash_hex: "0xb7076b6245d35fb5", name: "joaat", value_count: 14, stride: 4, is_trailer: false, known: true },
      { hash_hex: "0x33f70dfaf2c50989", name: "loc_24", value_count: 9, stride: 24, is_trailer: false, known: true },
      { hash_hex: "0xba180afb232d1b4b", name: "loc_resource", value_count: 5, stride: 20, is_trailer: false, known: true },
      { hash_hex: "0xb6f5bdb2c66da2e9", name: "digest", value_count: 14, stride: 8, is_trailer: true, known: true },
    ],
    unknown_columns_hex: [],
    unknown_columns_detail: [],
    section_b_chunk_ids: [6, 9],
    section_b_chunks: [
      { id: 6, offset: 80, size: 272, preserved: true, hex_sample: "01 00 01 00 a4 9c 2f 10 38 7b c1 e4" },
      { id: 9, offset: 352, size: 16, preserved: true, hex_sample: "04 00 20 40 6f 00 00 00 00 00 00 00" },
    ],
    unpreserved_section_b_chunks: [],
    signature_status: "valid",
    can_rebuild_safely: true,
    rebuild_refusals: [],
  }),

  launchDevSandbox: async (targetDir?: string, _reset?: boolean): Promise<GameProfile> => {
    const existing = state.profiles.profiles.find((x) => x.platform === "synthetic_demo");
    if (existing) {
      existing.last_opened_at = new Date().toISOString();
      state.profiles.last_active_profile_id = existing.id;
      return structuredClone(existing);
    }
    return previewMock.createDemoProfile(
      "Dev Sandbox (RPF9)",
      targetDir?.trim() || "AppData/ViceVI/dev-sandbox"
    );
  },

  setActiveProfile: async (idOrName: string): Promise<GameProfile> => {
    const p = state.profiles.profiles.find((x) => x.id === idOrName || x.name === idOrName);
    if (!p) throw new Error(`Profile '${idOrName}' not found`);
    p.last_opened_at = new Date().toISOString();
    state.profiles.last_active_profile_id = p.id;
    return structuredClone(p);
  },

  validateProfile: async (idOrName: string): Promise<ProfileValidation> => {
    const p = state.profiles.profiles.find((x) => x.id === idOrName || x.name === idOrName);
    if (!p) {
      return {
        profile_id: idOrName,
        status: "moved_or_missing",
        message: "Profile not found.",
        rpf_count: 0,
        exe_found: false,
      };
    }
    if (p.id === "prof-moved" && p.game_dir.startsWith("E:\\")) {
      return {
        profile_id: p.id,
        status: "moved_or_missing",
        message: `Missing game folder: ${p.game_dir}`,
        rpf_count: 0,
        exe_found: false,
      };
    }
    return {
      profile_id: p.id,
      status: "valid",
      message: "RPF9 archive layout and executable validated.",
      rpf_count: mockArchives.filter((a) => !a.parent_archive_id).length,
      exe_found: true,
    };
  },

  relinkProfile: async (idOrName: string, newDir: string): Promise<GameProfile> => {
    const p = state.profiles.profiles.find((x) => x.id === idOrName || x.name === idOrName);
    if (!p) throw new Error("Profile not found");
    p.game_dir = newDir;
    p.exe_path = `${newDir}/game_scarlett_master.exe`;
    return structuredClone(p);
  },

  startIndex: async (profileId: string, fullReindex = false): Promise<IndexProgress> => {
    if (state.indexTimer !== null) window.clearInterval(state.indexTimer);
    let step = 0;
    const total = mockArchives.length;
    state.emitIndex({
      profile_id: profileId,
      state: "running",
      phase: fullReindex ? "full-reindex" : "scanning",
      current_archive: mockArchives[0].virtual_path,
      archives_done: 0,
      archives_total: total,
      archives_skipped_unchanged: 0,
      archives_failed: 0,
      entries_indexed: 0,
      bytes_scanned: 0,
      bytes_total: 804_290_388,
      eta_seconds: 2.1,
      warnings: [],
    });

    return await new Promise<IndexProgress>((resolve) => {
      state.indexTimer = window.setInterval(() => {
        if (state.indexStatus.state === "paused") return;
        if (state.indexStatus.state === "cancelled") {
          if (state.indexTimer !== null) window.clearInterval(state.indexTimer);
          state.indexTimer = null;
          resolve(state.indexStatus);
          return;
        }
        step += 1;
        const done = Math.min(step, total);
        const cur = mockArchives[Math.min(done - 1, total - 1)];
        const isLast = done >= total;
        const next: IndexProgress = {
          profile_id: profileId,
          state: isLast ? "completed" : "running",
          phase: isLast ? "done" : "parsing-toc",
          current_archive: isLast ? null : cur.virtual_path,
          archives_done: done,
          archives_total: total,
          archives_skipped_unchanged: fullReindex ? 0 : Math.min(2, done),
          archives_failed: done >= 6 ? 1 : 0,
          entries_indexed: Math.round((done / total) * mockEntries.length),
          bytes_scanned: Math.round((done / total) * 804_290_388),
          bytes_total: 804_290_388,
          eta_seconds: isLast ? 0 : Math.max(0.2, (total - done) * 0.35),
          warnings: done >= 6 ? ["update/update.rpf: Truncated TOC chunk directory (isolated safely)"] : [],
        };
        state.emitIndex(next);
        if (isLast) {
          if (state.indexTimer !== null) window.clearInterval(state.indexTimer);
          state.indexTimer = null;
          resolve(next);
        }
      }, 320);
    });
  },

  pauseIndex: async () => {
    if (state.indexStatus.state === "running") {
      state.emitIndex({ ...state.indexStatus, state: "paused", phase: "paused" });
    }
  },

  resumeIndex: async () => {
    if (state.indexStatus.state === "paused") {
      state.emitIndex({ ...state.indexStatus, state: "running", phase: "parsing-toc" });
    }
  },

  cancelIndex: async () => {
    state.emitIndex({ ...state.indexStatus, state: "cancelled", phase: "cancelled", current_archive: null });
  },

  getIndexStatus: async (): Promise<IndexProgress> => ({ ...state.indexStatus }),

  onIndexProgress: async (handler: (p: IndexProgress) => void) => {
    state.indexListeners.add(handler);
    return () => {
      state.indexListeners.delete(handler);
    };
  },

  listArchives: async (): Promise<ArchiveRow[]> => structuredClone(mockArchives),

  listArchiveEntries: async (_profileId: string, archivePath: string): Promise<EntryRow[]> =>
    structuredClone(mockEntries.filter((e) => e.archive_path === archivePath)),

  searchEntries: async (_profileId: string, query: SearchQuery): Promise<SearchResultPage> => {
    const q = query.text.trim().toLowerCase();
    const filterMatch = (e: EntryRow) => {
      if (query.asset_kind && e.asset_kind !== query.asset_kind) return false;
      if (query.spec_coverage && e.spec_coverage !== query.spec_coverage) return false;
      if (query.extension && e.extension !== query.extension) return false;
      return true;
    };
    const exact = mockEntries.filter((e) => {
      if (!filterMatch(e)) return false;
      if (!q) return true;
      return (
        e.display_name.toLowerCase().includes(q) ||
        e.virtual_path.toLowerCase().includes(q) ||
        e.name64_hex.toLowerCase().includes(q) ||
        (e.joaat_hex?.toLowerCase().includes(q) ?? false) ||
        (e.extension?.toLowerCase().includes(q) ?? false)
      );
    });
    let usedFuzzy = false;
    let items = exact;
    if (exact.length === 0 && q.length >= 3) {
      items = mockEntries.filter(
        (e) =>
          filterMatch(e) &&
          [...q].every((ch) => e.display_name.toLowerCase().includes(ch))
      );
      usedFuzzy = items.length > 0;
    }
    return {
      items: structuredClone(items),
      total_returned: items.length,
      used_fuzzy_fallback: usedFuzzy,
    };
  },

  previewEntry: async (
    _profileId: string,
    _archivePath: string,
    entryName64Hex: string,
    _typeId: number,
    hexOffset = 0,
    bypassStaged = false,
    _textureOffset?: number,
    _textureLimit?: number,
    lodIndex = 0
  ): Promise<AssetPreview> => {
    const entry = mockEntries.find((e) => e.name64_hex === entryName64Hex);
    if (!entry) {
      return {
        kind: "unknown",
        coverage: "unverified_raw",
        editable: false,
        summary: "Unverified binary preview",
        warnings: ["Entry not found in preview fixture."],
        payload: {
          type: "raw",
          info: {
            total_size: 4096,
            sha256: "0000000000000000000000000000000000000000000000000000000000000000",
            magic_ascii: "9FPR",
            magic_hex: "39 46 50 52",
            entropy_bits_per_byte: 4.1,
            page_offset: hexOffset,
            page_len: 512,
            hex_lines: makeHexLines(hexOffset, 512, 7),
            reason: "Unverified format — safe read-only hex inspector.",
          },
        },
      };
    }

    if (entry.asset_kind === "texture_dict" || entry.asset_kind === "texture_store") {
      const tex = state.getTextures();
      const isStagedTex = state.editState.changes.some(
        (c) => c.entry_name64_hex === entry.name64_hex
      );
      return {
        kind: entry.asset_kind,
        coverage: "verified",
        editable: true,
        summary: `${entry.asset_kind === "texture_store" ? "RDS5/ETPF store" : ".ztd dictionary"} (3 textures)`,
        payload: {
          type: "textures",
          textures: [
            {
              name: "coupe_body_albedo",
              hash_hex: "0x4b18e7d200000001",
              width: 1024,
              height: 640,
              mips: 10,
              dxgi: 98,
              format_name: "BC7_UNORM",
              tile_mode: 2,
              png_base64: !bypassStaged && isStagedTex ? tex.orm : tex.albedo,
              note: !bypassStaged && isStagedTex ? "Staged sandbox replacement" : null,
            },
            {
              name: "coupe_body_normal",
              hash_hex: "0x4b18e7d200000002",
              width: 1024,
              height: 640,
              mips: 10,
              dxgi: 83,
              format_name: "BC5_UNORM",
              tile_mode: 2,
              png_base64: tex.normal,
              note: null,
            },
            {
              name: "coupe_body_orm",
              hash_hex: "0x4b18e7d200000003",
              width: 512,
              height: 320,
              mips: 9,
              dxgi: 98,
              format_name: "BC7_UNORM",
              tile_mode: 1,
              png_base64: tex.orm,
              note: null,
            },
          ],
        },
      };
    }

    if (
      entry.asset_kind === "drawable" ||
      entry.asset_kind === "drawable_dict" ||
      entry.asset_kind === "fragment"
    ) {
      const isFrag = entry.asset_kind === "fragment";
      const tris = lodIndex === 0 ? (isFrag ? 312 : 96) : 118;
      return {
        kind: entry.asset_kind,
        coverage: "partial",
        editable: false,
        summary: `1 drawable, ${tris * 2} verts, ${tris} tris${isFrag ? ", 11 bones" : ""}`,
        warnings: ["3D models & vehicles are export-only (.glb) in v0.5.0."],
        payload: {
          type: "model",
          summary: {
            drawable_count: 1,
            primitive_count: 11,
            vertex_count: tris * 2,
            triangle_count: tris,
            aabb_min: [-1.1, -0.5, -2.3],
            aabb_max: [1.1, 1.3, 2.3],
            names: [entry.display_name],
            lod_count: isFrag ? 2 : 1,
            bone_count: isFrag ? 11 : 0,
            material_count: 5,
            is_vehicle: isFrag || entry.display_name.toLowerCase().includes("coupe"),
            has_hi_variant: entry.display_name.includes("vice_gt"),
            bcpack_missing: false,
          },
          glb_base64: makeSyntheticCarGlbBase64(entry.display_name.includes("_hi")),
        },
      };
    }

    if (entry.asset_kind === "metadata_psin") {
      return {
        kind: "metadata_psin",
        coverage: "partial",
        editable: false,
        summary: "PSIN PSO v122 (14 nodes, 3 structs)",
        warnings: ["PSIN contains unverified sections (LSNS/LGID/LRSC/CHKS); read-only view."],
        payload: {
          type: "text",
          language: "xml",
          content: samplePsinXml,
          line_count: samplePsinXml.split("\n").length,
        },
      };
    }

    if (entry.asset_kind === "xml_text" || entry.asset_kind === "metadata_rbf0") {
      const stagedSampleHandling = sampleHandlingXml
        .replace('<fMass value="1420.000000" />', '<fMass value="1310.000000" />')
        .replace('<fInitialDriveForce value="0.340000" />', '<fInitialDriveForce value="0.460000" />\n      <fDownforceModifier value="1.850000" />')
        .replace('<fBrakeForce value="1.150000" />', '<fBrakeForce value="1.450000" />');
      const isStagedHandling =
        !bypassStaged &&
        entry.name64_hex === "0x8b12e901f0e3a211" &&
        state.editState.changes.some((c) => c.entry_name64_hex === "0x8b12e901f0e3a211") &&
        state.textContents.get("0x8b12e901f0e3a211") === sampleHandlingXml;
      const content = bypassStaged
        ? entry.name64_hex === "0x8b12e901f0e3a211"
          ? sampleHandlingXml
          : entry.name64_hex === "0x1c90d4429a8102ff"
            ? sampleTunablesJson
            : (state.textContents.get(entry.name64_hex) ?? "<Empty />")
        : isStagedHandling
          ? stagedSampleHandling
          : (state.textContents.get(entry.name64_hex) ?? "<Empty />");
      const language = content.trimStart().startsWith("{")
        ? "json"
        : content.trimStart().startsWith("<")
          ? "xml"
          : "text";
      return {
        kind: entry.asset_kind,
        coverage: "verified",
        editable: true,
        summary: `UTF-8 ${language.toUpperCase()} (${content.split("\n").length} lines)`,
        payload: {
          type: "text",
          language,
          content,
          line_count: content.split("\n").length,
        },
      };
    }

    if (entry.asset_kind === "text_table") {
      return {
        kind: "text_table",
        coverage: "verified",
        editable: true,
        summary: "0DRP text table (8 entries)",
        payload: {
          type: "text_table",
          groups: 2,
          string_pages: 1,
          entries: [
            { hash: 0x11aa22bb, hash_hex: "0x11aa22bb", text: "Coupe Classic '95" },
            { hash: 0x22bb33cc, hash_hex: "0x22bb33cc", text: "Leonida Keys" },
            { hash: 0x33cc44dd, hash_hex: "0x33cc44dd", text: "Ocean Beach Strip" },
            { hash: 0x44dd55ee, hash_hex: "0x44dd55ee", text: "Grassrivers Wetlands" },
            { hash: 0x55ee66ff, hash_hex: "0x55ee66ff", text: "Garage Ready" },
            { hash: 0x66ff7700, hash_hex: "0x66ff7700", text: "Sport Exhaust" },
            { hash: 0x77008811, hash_hex: "0x77008811", text: "Night Cruiser" },
            { hash: 0x88119922, hash_hex: "0x88119922", text: "Synthetic Demo Label" },
          ],
        },
      };
    }

    if (entry.asset_kind === "audio_awc") {
      return {
        kind: "audio_awc",
        coverage: "verified",
        editable: true,
        summary: "ADAT AWC bank (2 streams)",
        payload: {
          type: "audio",
          streams: [
            {
              index: 0,
              id: 0x1044001,
              codec_name: "PCM16",
              codec_id: 0,
              sample_rate: 22050,
              samples: 30870,
              duration_secs: 1.4,
              export_ext: "wav",
              waveform_peaks: samplePeaks,
            },
            {
              index: 1,
              id: 0x1044002,
              codec_name: "Opus",
              codec_id: 1,
              sample_rate: 48000,
              samples: 67200,
              duration_secs: 1.4,
              export_ext: "opus",
              waveform_peaks: samplePeaks.map((v, i) => Math.min(1, v * (0.7 + (i % 5) * 0.08))),
            },
          ],
        },
      };
    }

    return {
      kind: "unknown",
      coverage: "unverified_raw",
      editable: false,
      summary: `Raw binary (${entry.decoded_size} bytes, entropy 7.82 bits/B)`,
      warnings: ["Unverified encrypted or undocumented binary — safe read-only hex inspector."],
      payload: {
        type: "raw",
        info: {
          total_size: entry.decoded_size,
          sha256: "7a4f91c2e0218b99d4310c4a2e8b0019f73c2a1e91d483ab02fc981e473c22a1",
          magic_ascii: "9FPR",
          magic_hex: "39 46 50 52 09 00 00 00",
          entropy_bits_per_byte: 7.82,
          page_offset: hexOffset,
          page_len: 512,
          hex_lines: makeHexLines(hexOffset, 512, 42),
          reason: "Unverified encrypted payload — structured repacking blocked.",
        },
      },
    };
  },

  setCustomLabel: async (_profileId: string, hash64Hex: string, _joaatHex: string | null, label: string) => {
    const entry = mockEntries.find((e) => e.name64_hex === hash64Hex);
    if (entry) {
      entry.display_name = label;
      entry.name_source = "custom_label";
    }
  },

  importNameDictionary: async (): Promise<ImportNameDictionaryStats> => ({
    lines_read: 1240,
    entries_added: 38,
    mismatched_hashes: 0,
    entries_updated: 4,
  }),

  getEditWorkspace: async (): Promise<ChangeSetState> => structuredClone(state.editState),

  setEditMode: async (_profileId: string, enabled: boolean): Promise<ChangeSetState> => {
    state.editState.edit_mode_enabled = enabled;
    return structuredClone(state.editState);
  },

  stageTextEdit: async (
    _profileId: string,
    archiveRelPath: string,
    entryPath: string,
    entryName64Hex: string,
    typeId: number,
    newText: string
  ): Promise<StagedChange> => {
    state.textContents.set(entryName64Hex, newText);
    const id = `${entryName64Hex}_t${typeId}`;
    const change: StagedChange = {
      id,
      archive_rel_path: archiveRelPath,
      entry_path: entryPath,
      entry_name64_hex: entryName64Hex,
      type_id: typeId,
      kind: "text",
      base_sha256: "e3b0c44298fc1c149afbf4c8996fb924",
      staged_file: `mods/workspace/${archiveRelPath.replace(/[\\/]/g, "_")}/${entryPath}`,
      new_size: new TextEncoder().encode(newText).length,
      updated_at: new Date().toISOString(),
    };
    state.editState.changes = state.editState.changes.filter(
      (c) => !(c.archive_rel_path === archiveRelPath && c.id === id)
    );
    state.editState.changes.push(change);
    return structuredClone(change);
  },

  revertStagedChange: async (_profileId: string, archiveRelPath: string, changeId: string): Promise<boolean> => {
    const before = state.editState.changes.length;
    state.editState.changes = state.editState.changes.filter(
      (c) => !(c.archive_rel_path === archiveRelPath && c.id === changeId)
    );
    return state.editState.changes.length !== before;
  },

  revertAllStagedChanges: async (): Promise<ChangeSetState> => {
    state.editState.changes = [];
    return structuredClone(state.editState);
  },

  exportStagedAsMod: async (
    _profileId: string,
    modName: string,
    version: string,
    description: string,
    outDir: string,
    installIntoManager: boolean,
    preferStructural = true
  ): Promise<ExportModResult> => {
    const total = state.editState.changes.length;
    const structural = preferStructural
      ? state.editState.changes.filter((c) => c.kind === "text" || c.kind === "gxt").length
      : 0;
    if (installIntoManager) {
      state.mods.push({
        id: `mod-${Date.now()}`,
        name: modName,
        version,
        description: description || `Exported from ${total} staged change(s)`,
        package_dir: outDir,
        enabled: true,
        load_order: state.mods.length,
        installed_at: new Date().toISOString(),
        patch_count: total,
      });
    }
    return {
      out_dir: outDir,
      total_patches: total,
      structural_patches: structural,
      binary_patches: Math.max(0, total - structural),
    };
  },

  listMods: async (): Promise<InstalledMod[]> => structuredClone(state.mods),

  installModFolder: async (_profileId: string, folderPath: string): Promise<InstalledMod> => {
    const mod: InstalledMod = {
      id: `mod-${Date.now()}`,
      name: folderPath.split(/[\\/]/).pop() || "Custom Mod Package",
      version: "1.0.0",
      description: `Installed from ${folderPath}`,
      package_dir: folderPath,
      enabled: true,
      load_order: state.mods.length,
      installed_at: new Date().toISOString(),
      target_archives: ["common.rpf"],
      patch_count: 1,
    };
    state.mods.push(mod);
    return structuredClone(mod);
  },

  installModPackage: async (profileId: string, packagePath: string): Promise<InstalledMod> =>
    previewMock.installModFolder(profileId, packagePath),

  setModEnabled: async (_profileId: string, modId: string, enabled: boolean): Promise<boolean> => {
    const m = state.mods.find((x) => x.id === modId);
    if (!m) return false;
    m.enabled = enabled;
    return true;
  },

  uninstallMod: async (_profileId: string, modId: string): Promise<boolean> => {
    const idx = state.mods.findIndex((x) => x.id === modId);
    if (idx === -1) return false;
    state.mods.splice(idx, 1);
    state.mods.forEach((m, i) => {
      m.load_order = i;
    });
    return true;
  },

  reorderMods: async (_profileId: string, orderedIds: string[]): Promise<InstalledMod[]> => {
    const byId = new Map(state.mods.map((m) => [m.id, m]));
    const next: InstalledMod[] = [];
    orderedIds.forEach((id, idx) => {
      const m = byId.get(id);
      if (m) {
        next.push({ ...m, load_order: idx });
        byId.delete(id);
      }
    });
    for (const rem of byId.values()) next.push({ ...rem, load_order: next.length });
    state.mods = next;
    return structuredClone(state.mods);
  },

  checkDeploy: async (
    deployMode: import("../types/vicevi").DeployTargetMode = "rpf9_rebuild"
  ): Promise<DeployPreflight> => {
    const legacyEnabled = state.mods.some((m) => m.id === "mod-6" && m.enabled);
    const addonCount = state.mods
      .filter((m) => m.enabled)
      .reduce((acc, m) => acc + (m.addon_count ?? 0), 0);
    const isLoose = deployMode === "vise_loose" || deployMode === "openrage_loose";
    const errors: string[] = [];
    if (legacyEnabled && !isLoose) {
      errors.push("Legacy Keytable Patch (Unverified) blocked by RPF9 signature guard.");
    }
    if (deployMode === "rpf9_rebuild" && addonCount > 0) {
      errors.push(
        `Enabled mods contain ${addonCount} add-on file(s); switch deploy mode to vise_loose, openrage_loose, or hybrid.`
      );
    }
    return {
      ok: errors.length === 0,
      deploy_mode: deployMode,
      addon_file_count: addonCount,
      loose_compatible: true,
      archives: [
        {
          archive: "x64/levels/leonida/vehicles.rpf",
          mode: isLoose ? deployMode : "in_place_signed",
          patch_count: 2,
          refusals: [],
        },
        {
          archive: "x64/textures.rpf",
          mode: isLoose ? deployMode : "in_place_signed",
          patch_count: 1,
          refusals: [],
        },
        {
          archive: "common.rpf",
          mode: isLoose ? deployMode : "full_rebuild",
          patch_count: 2,
          refusals: [],
        },
        {
          archive: "x64/audio/sfx.rpf",
          mode: isLoose ? deployMode : "full_rebuild",
          patch_count: 1,
          refusals: [],
        },
        {
          archive: "update/update.rpf",
          mode: isLoose ? deployMode : "refused",
          patch_count: 0,
          refusals: isLoose ? [] : ["Truncated TOC chunk directory — unsafe to rebuild"],
        },
      ],
      conflicts: [
        {
          archive: "x64/levels/leonida/vehicles.rpf",
          entry_path: "handling.meta",
          mods: ["Coupe Classic '95 Handling & Tunables", "Sport Boat Physics & Wake"],
          resolution: "auto_merge_structural",
        },
        {
          archive: "common.rpf",
          entry_path: "popcycle.dat",
          mods: ["Keys Traffic Density Overhaul", "Realistic Police Dispatch & Sirens"],
          resolution: "last_mod_wins",
        },
        {
          archive: "x64/levels/leonida/vehicles.rpf",
          entry_path: "vehicle_tunables.json",
          mods: ["Coupe Classic '95 Handling & Tunables", "Sport Boat Physics & Wake"],
          resolution: "last_mod_wins",
        },
      ],
      errors,
    };
  },

  deployMods: async (
    _profileId: string,
    targetDir: string,
    deployMode: import("../types/vicevi").DeployTargetMode = "rpf9_rebuild"
  ): Promise<DeployReceipt> => {
    const written =
      deployMode === "vise_loose"
        ? ["mods/stream/vice_gt.zft", "mods/vehicles/handling.meta"]
        : deployMode === "openrage_loose"
          ? ["mods/vice-pack/mod.json", "mods/vice-pack/data/vehicles/vice_gt.zft"]
          : ["x64/levels/leonida/vehicles.rpf", "x64/textures.rpf", "common.rpf"];
    const receipt: DeployReceipt = {
      id: `deploy_${new Date().toISOString().slice(0, 10).replace(/-/g, "")}_${state.receipts.length + 1}`,
      deployed_at: new Date().toISOString(),
      target_dir: targetDir,
      written_files: written,
      backups:
        deployMode === "vise_loose" || deployMode === "openrage_loose"
          ? []
          : [["x64/levels/leonida/vehicles.rpf", "backups/vehicles.rpf.bak", "sha256:9f4a2c10"]],
      mods_included: state.mods.filter((m) => m.enabled).map((m) => m.name),
      deploy_mode: deployMode,
    };
    state.receipts.unshift(receipt);
    return structuredClone(receipt);
  },

  listDeployReceipts: async (): Promise<DeployReceipt[]> => structuredClone(state.receipts),

  rollbackDeploy: async (_profileId: string, receiptId: string): Promise<boolean> => {
    const before = state.receipts.length;
    state.receipts = state.receipts.filter((r) => r.id !== receiptId);
    return state.receipts.length !== before;
  },

  extractEntryToFile: async (
    _profileId: string,
    _archivePath: string,
    _entryName64Hex: string,
    _typeId: number,
    destPath: string
  ): Promise<ExtractResult> => ({
    path: destPath,
    bytes_written: 49356,
  }),

  exportAudioStream: async (): Promise<ExportedAudioStream> => ({
    ext: "wav",
    mime: "audio/wav",
    data_base64: state.getWav(),
  }),

  exportAllAudioStreams: async (destDir: string) => ({
    exported: 2,
    failed: 0,
    skipped: 0,
    dest_dir: destDir,
    warnings: [],
  }),

  findEntry: async (
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId: number | null
  ): Promise<EntryRow | null> => {
    const lower = entryName64Hex.toLowerCase();
    return (
      mockEntries.find(
        (e) =>
          e.archive_path === archiveVirtualPath &&
          e.name64_hex.toLowerCase() === lower &&
          (typeId === null || e.type_id === typeId)
      ) ?? null
    );
  },

  listArchiveEntriesPaged: async (
    _profileId: string,
    archiveVirtualPath: string,
    limit = 500,
    offset = 0,
    sortBy: "name" | "kind" | "coverage" | "storage" | "size" = "name",
    sortDir: "asc" | "desc" = "asc"
  ) => {
    const all = (await previewMock.listArchiveEntries(_profileId, archiveVirtualPath)).slice();
    const mult = sortDir === "asc" ? 1 : -1;
    all.sort((a, b) => {
      if (sortBy === "size") return (a.decoded_size - b.decoded_size) * mult;
      if (sortBy === "kind") return a.asset_kind.localeCompare(b.asset_kind) * mult;
      if (sortBy === "coverage") return a.spec_coverage.localeCompare(b.spec_coverage) * mult;
      if (sortBy === "storage") return a.storage_form.localeCompare(b.storage_form) * mult;
      return a.display_name.localeCompare(b.display_name) * mult;
    });
    const slice = all.slice(offset, offset + limit);
    return {
      items: slice,
      total_in_archive: all.length,
      has_more: offset + slice.length < all.length,
    };
  },

  exportTextureDds: async () => ({
    filename: "preview_texture.dds",
    ext: "dds",
    mime: "image/vnd-ms.dds",
    data_base64: "RERTIHwAAAA=",
  }),

  previewTextureMip: async (textureIndex: number, mipLevel: number) => ({
    texture_index: textureIndex,
    mip_level: mipLevel,
    width: Math.max(1, 512 >> mipLevel),
    height: Math.max(1, 512 >> mipLevel),
    png_base64: null,
    note: "Mipmap preview unavailable in browser sandbox mock.",
  }),

  exportAllTextures: async (_format: "png" | "dds", destDir: string) => ({
    exported: 1,
    failed: 0,
    bytes_written: 1024,
    dest_dir: destDir,
    errors: [],
  }),

  stageAssetReplace: async (
    archiveRelPath: string,
    entryPath: string,
    entryName64Hex: string,
    typeId: number,
    kind: string
  ) => {
    const autoEnabled = !state.editState.edit_mode_enabled;
    state.editState.edit_mode_enabled = true;
    const id = `${entryName64Hex}_t${typeId}`;
    const change = {
      id,
      archive_rel_path: archiveRelPath,
      entry_path: entryPath,
      entry_name64_hex: entryName64Hex,
      type_id: typeId,
      kind,
      base_sha256: "e3b0c44298fc1c149afbf4c8996fb924",
      staged_file: `mods/workspace/payloads/${id}.bin`,
      new_size: 16384,
      updated_at: new Date().toISOString(),
    };
    state.editState.changes = state.editState.changes.filter(
      (c) => !(c.archive_rel_path === archiveRelPath && c.id === id)
    );
    state.editState.changes.push(change);
    return {
      change,
      auto_enabled_edit_mode: autoEnabled,
      warning: null,
    };
  },

  batchExtractEntries: async (items: { relative_path: string }[], destDir: string) => ({
    extracted: items.length,
    bytes_written: items.length * 49356,
    dest_dir: destDir,
    errors: [],
  }),

  checkForUpdates: async (repo?: string): Promise<UpdateCheckResult> => {
    const simulated = isPreviewUpdateSimulated();
    const isOfficial = !repo?.trim() || repo.trim().toLowerCase() === "baragouinneur/vicevi";
    if (simulated && isOfficial) {
      return {
        current_version: __APP_VERSION__,
        latest_version: "0.4.6",
        update_available: true,
        status: "update_available",
        message: `Update available: v0.4.6 (installed: v${__APP_VERSION__}).`,
        release_name: "ViceVI v0.4.6",
        release_notes: "Silent background auto-updater stability fixes and faster RPF9 indexing.",
        published_at: "2026-12-27T18:00:00Z",
        release_url: "https://github.com/baragouinneur/ViceVI/releases/tag/v0.4.6",
        download_url:
          "https://github.com/baragouinneur/ViceVI/releases/download/v0.4.6/ViceVI_0.4.6_x64-setup.exe",
        download_name: "ViceVI_0.4.6_x64-setup.exe",
        checksums_url:
          "https://github.com/baragouinneur/ViceVI/releases/download/v0.4.6/SHA256SUMS.txt",
        is_official_repo: true,
        checked_repo: repo?.trim() || "baragouinneur/ViceVI",
        install_mode: "windows_nsis",
        auto_apply_supported: true,
      };
    }
    return {
      current_version: __APP_VERSION__,
      latest_version: __APP_VERSION__,
      update_available: false,
      status: "up_to_date",
      message: repo?.trim()
        ? `ViceVI v${__APP_VERSION__} is up to date (UI Preview — ${repo.trim()}).`
        : `ViceVI v${__APP_VERSION__} is up to date (baragouinneur/ViceVI).`,
      release_name: null,
      release_notes: null,
      published_at: null,
      release_url: null,
      download_url: null,
      download_name: null,
      checksums_url: null,
      is_official_repo: isOfficial,
      checked_repo: repo?.trim() || "baragouinneur/ViceVI",
      install_mode: "windows_nsis",
      auto_apply_supported: true,
    };
  },

  downloadAndVerifyUpdate: async (assetName: string) => ({
    file_path: `/cache/updates/${assetName}`,
    file_name: assetName,
    sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    bytes_written: 18_420_000,
  }),

  launchVerifiedInstaller: async (): Promise<void> => {},

  getPendingUpdate: async () => (isPreviewUpdateSimulated() ? makeSimulatedPendingUpdate() : null),

  autoCheckAndDownloadUpdate: async () => {
    if (isPreviewUpdateSimulated()) {
      const pending = makeSimulatedPendingUpdate();
      return {
        status: "ready" as const,
        message: "Update v0.4.6 downloaded and SHA-256 verified.",
        install_mode: "windows_nsis" as const,
        pending,
      };
    }
    return {
      status: "up_to_date" as const,
      message: `ViceVI v${__APP_VERSION__} is up to date (baragouinneur/ViceVI).`,
      install_mode: "windows_nsis" as const,
      pending: null,
    };
  },

  applyUpdateAndRestart: async () => ({
    restarting: true,
    action: "nsis_silent",
    message: "UI Preview: simulated silent NSIS update & relaunch for v0.4.6.",
  }),

  revealInFileManager: async (
    targetKind: "game_dir" | "mods_dir" | "archive" | "staged",
    archiveVirtualPath?: string
  ): Promise<string> => {
    if (targetKind === "mods_dir") return "AppData/ViceVI/profiles/prof-xsx/mods";
    if (targetKind === "staged") return `mods/workspace/${archiveVirtualPath ?? "staged"}`;
    if (targetKind === "archive" && archiveVirtualPath) {
      return `D:\\Consoles\\XSX\\GTAVI_Synthetic_Demo\\${archiveVirtualPath.replace(/\//g, "\\")}`;
    }
    return "D:\\Consoles\\XSX\\GTAVI_Synthetic_Demo";
  },

  openReleaseUrl: async (url: string): Promise<void> => {
    if (!/^https:\/\/github\.com\/[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+\/releases\/[^\s"'<>`\\]+$/.test(url)) {
      throw new Error("Only clean https://github.com/ release URLs can be opened.");
    }
    window.open(url, "_blank", "noopener,noreferrer");
  },

  // v0.4.5 Preview Sandbox Mocks
  startHarvest: async (
    _profileId: string,
    scanExe: boolean,
    scanArchives: boolean
  ): Promise<HarvestProgress> => ({
    phase: "done",
    sources_scanned: (scanExe ? 1 : 0) + (scanArchives ? 2 : 0),
    sources_total: (scanExe ? 1 : 0) + (scanArchives ? 2 : 0),
    bytes_scanned: 4_194_304,
    names_discovered: 3,
    entries_updated: 3,
    current_source: null,
    finished: true,
    cancelled: false,
    error: null,
  }),

  cancelHarvest: async (): Promise<boolean> => true,

  exportHarvestedDictionary: async (_destPath: string, _asTsv: boolean): Promise<number> => 3,

  onHarvestProgress: async (
    _handler?: (profileId: string, progress: HarvestProgress) => void
  ): Promise<() => void> => () => {},

  listModPresets: async (): Promise<ModPreset[]> => structuredClone(mockPresets),

  saveModPreset: async (
    presetId: string | null,
    name: string,
    description: string
  ): Promise<ModPreset> => {
    const now = new Date().toISOString();
    const entries = state.mods.map((m, i) => ({
      mod_id: m.id,
      mod_name: m.name,
      enabled: m.enabled,
      load_order: i,
    }));
    const existing = presetId ? mockPresets.find((p) => p.id === presetId) : undefined;
    if (existing) {
      existing.name = name;
      existing.description = description;
      existing.updated_at = now;
      existing.entries = entries;
      return structuredClone(existing);
    }
    const created: ModPreset = {
      id: `preset-${Date.now()}`,
      name,
      description,
      created_at: now,
      updated_at: now,
      entries,
    };
    mockPresets.push(created);
    return structuredClone(created);
  },

  applyModPreset: async (presetId: string): Promise<ApplyPresetResult> => {
    const p = mockPresets.find((x) => x.id === presetId);
    if (!p) throw new Error(`Preset '${presetId}' not found`);
    const missing: string[] = [];
    let applied = 0;
    for (const e of p.entries) {
      const m = state.mods.find((x) => x.id === e.mod_id || x.name === e.mod_name);
      if (m) {
        m.enabled = e.enabled;
        m.load_order = e.load_order;
        applied++;
      } else {
        missing.push(e.mod_name);
      }
    }
    state.mods.sort((a, b) => a.load_order - b.load_order);
    return { preset_id: p.id, applied_count: applied, missing_mods: missing };
  },

  deleteModPreset: async (presetId: string): Promise<boolean> => {
    const before = mockPresets.length;
    mockPresets = mockPresets.filter((p) => p.id !== presetId);
    return mockPresets.length !== before;
  },

  exportModPreset: async (presetId: string): Promise<string> => {
    const p = mockPresets.find((x) => x.id === presetId);
    if (!p) throw new Error(`Preset '${presetId}' not found`);
    return JSON.stringify(p, null, 2);
  },

  importModPreset: async (jsonContent: string): Promise<ModPreset> => {
    const parsed = JSON.parse(jsonContent) as ModPreset;
    const now = new Date().toISOString();
    const copy: ModPreset = {
      ...parsed,
      id: `preset-${Date.now()}`,
      updated_at: now,
      created_at: parsed.created_at || now,
    };
    mockPresets.push(copy);
    return structuredClone(copy);
  },

  readModManifest: async (modId: string): Promise<ModManifest> => {
    const m = state.mods.find((x) => x.id === modId);
    return {
      mod: {
        name: m?.name ?? "Demo Mod",
        version: m?.version ?? "1.0.0",
        description: m?.description ?? "",
        author: "ViceVI",
        target_archive: m?.target_archives?.[0] ?? "common.rpf",
      },
      patch: [
        {
          path: "data/version.txt",
          archive: null,
          type_id: 255,
          base_sha256: null,
          file: null,
          op: [{ type: "text", find: "1.0", replace: "1.0-mod", count: 1 }],
        },
      ],
    };
  },

  saveModManifest: async (modId: string | null, manifest: ModManifest): Promise<InstalledMod> => {
    const existing = modId ? state.mods.find((m) => m.id === modId) : undefined;
    if (existing) {
      existing.name = manifest.mod.name;
      existing.version = manifest.mod.version;
      existing.description = manifest.mod.description;
      existing.patch_count = manifest.patch.length;
      return structuredClone(existing);
    }
    const created: InstalledMod = {
      id: `mod-${Date.now()}`,
      name: manifest.mod.name,
      version: manifest.mod.version,
      description: manifest.mod.description,
      package_dir: `mods/packages/${manifest.mod.name}`,
      enabled: true,
      load_order: state.mods.length,
      installed_at: new Date().toISOString(),
      target_archives: manifest.mod.target_archive ? [manifest.mod.target_archive] : [],
      patch_count: manifest.patch.length,
    };
    state.mods.push(created);
    return structuredClone(created);
  },

  previewModPatch: async (_arch: string, patch: ModPatch): Promise<PatchPreviewResult> => {
    const before = "version=1.0.2\nmode=retail\n";
    let after = before;
    for (const op of patch.op) {
      if (op.type === "text" && op.find) {
        after = after.replace(op.find, op.replace);
      }
    }
    return {
      ok: true,
      error: null,
      base_sha256: "00".repeat(32),
      patched_sha256: "11".repeat(32),
      before_text: before,
      after_text: after,
      byte_delta: after.length - before.length,
    };
  },

  inspectEntryResearch: async (
    _arch: string,
    _hash: string,
    assetKind: string
  ): Promise<ResearchReport> => ({
    format_id: `Research Diagnostic (${assetKind})`,
    confidence: "research",
    read_only: true,
    byte_len: 1024,
    magic_hex: "50 53 49 4e 00 00 04 00 4c 53 4e 53",
    entropy: 5.42,
    warnings: ["UI Preview read-only diagnostic sample. Writing is disabled."],
    sections: [
      {
        title: "Header",
        summary: "1024 bytes, read-only",
        fields: [
          { label: "Kind", value: assetKind },
          { label: "Mode", value: "read-only" },
        ],
        hex_sample: "50 53 49 4e 00 00 04 00 4c 53 4e 53 00 00 00 10",
      },
    ],
    raw_strings: ["PSIN", "LSNS", "vicevi_preview"],
  }),

  loadVehicleStudio: async (
    _arch: string,
    entryName64Hex: string,
    _typeId: number,
    lodIndex = 0,
    useHiVariant = false,
    rimName64Hex: string | null = null
  ): Promise<VehicleStudioPayload> => {
    const entry = mockEntries.find((e) => e.name64_hex === entryName64Hex);
    const rimStyle =
      rimName64Hex === "0x7c10ab0022990004"
        ? "deepdish"
        : rimName64Hex === "0x7c10ab0022990003"
          ? "sport"
          : "stock";
    const hi = useHiVariant || !!entry?.display_name.includes("_hi");
    const glb = makeSyntheticCarGlbBase64(hi, rimStyle);
    const tris = lodIndex === 0 ? (hi ? 428 : 312) : 124;
    const liv1 = makeProceduralTexturePng(128, 128, "#ff3ab2", "#1ce0f0", "VICE 86");
    const liv2 = makeProceduralTexturePng(128, 128, "#ffb430", "#8a2ee2", "SUNSET");
    return {
      summary: {
        drawable_count: 1,
        primitive_count: 11,
        vertex_count: tris * 2,
        triangle_count: tris,
        aabb_min: [-1.1, -0.5, -2.3],
        aabb_max: [1.1, 1.3, 2.3],
        names: [entry?.display_name ?? "vehicles/vice_gt.zft"],
        lod_count: 2,
        bone_count: 11,
        material_count: 5,
        is_vehicle: true,
        has_hi_variant: true,
        bcpack_missing: false,
      },
      glb_base64: glb,
      available_lods: [0, 1],
      active_lod: lodIndex,
      has_hi_variant: true,
      using_hi_variant: hi,
      is_vehicle: true,
      bones: [
        { index: 0, name: "chassis", parent: null, category: "chassis", articulation_axis: null, min_angle_deg: 0, max_angle_deg: 0, default_angle_deg: 0, local_pos: [0, 0, 0] },
        { index: 1, name: "wheel_lf", parent: 0, category: "wheel", articulation_axis: "y", min_angle_deg: -30, max_angle_deg: 30, default_angle_deg: 0, local_pos: [-0.88, 0.31, 1.32] },
        { index: 2, name: "wheel_rf", parent: 0, category: "wheel", articulation_axis: "y", min_angle_deg: -30, max_angle_deg: 30, default_angle_deg: 0, local_pos: [0.88, 0.31, 1.32] },
        { index: 3, name: "wheel_lr", parent: 0, category: "wheel", articulation_axis: null, min_angle_deg: 0, max_angle_deg: 0, default_angle_deg: 0, local_pos: [-0.9, 0.31, -1.3] },
        { index: 4, name: "wheel_rr", parent: 0, category: "wheel", articulation_axis: null, min_angle_deg: 0, max_angle_deg: 0, default_angle_deg: 0, local_pos: [0.9, 0.31, -1.3] },
        { index: 5, name: "door_dside_f", parent: 0, category: "door", articulation_axis: "y", min_angle_deg: 0, max_angle_deg: -65, default_angle_deg: 0, local_pos: [-0.88, 0.56, -0.52] },
        { index: 6, name: "door_pside_f", parent: 0, category: "door", articulation_axis: "y", min_angle_deg: 0, max_angle_deg: 65, default_angle_deg: 0, local_pos: [0.88, 0.56, -0.52] },
        { index: 7, name: "bonnet", parent: 0, category: "hood", articulation_axis: "x", min_angle_deg: 0, max_angle_deg: -52, default_angle_deg: 0, local_pos: [0, 0.68, 0.72] },
        { index: 8, name: "boot", parent: 0, category: "trunk", articulation_axis: "x", min_angle_deg: 0, max_angle_deg: 58, default_angle_deg: 0, local_pos: [0, 0.72, -1.24] },
        { index: 9, name: "spoiler", parent: 8, category: "extra", articulation_axis: null, min_angle_deg: 0, max_angle_deg: 0, default_angle_deg: 0, local_pos: [0, 0.16, -0.66] },
        { index: 10, name: "extra_1", parent: 0, category: "extra", articulation_axis: null, min_angle_deg: 0, max_angle_deg: 0, default_angle_deg: 0, local_pos: [0, 1.22, -0.1] },
      ],
      parts: [
        { id: "part_chassis", name: "chassis", bone_name: "chassis", category: "chassis", default_visible: true, triangle_count: 96 },
        { id: "part_door_dside_f", name: "door_dside_f", bone_name: "door_dside_f", category: "door", default_visible: true, triangle_count: 24 },
        { id: "part_door_pside_f", name: "door_pside_f", bone_name: "door_pside_f", category: "door", default_visible: true, triangle_count: 24 },
        { id: "part_bonnet", name: "bonnet", bone_name: "bonnet", category: "hood", default_visible: true, triangle_count: 24 },
        { id: "part_boot", name: "boot", bone_name: "boot", category: "trunk", default_visible: true, triangle_count: 12 },
        { id: "part_spoiler", name: "spoiler", bone_name: "spoiler", category: "extra", default_visible: true, triangle_count: 36 },
        { id: "part_extra_1", name: "extra_1", bone_name: "extra_1", category: "extra", default_visible: true, triangle_count: 12 },
      ],
      materials: [
        {
          index: 0,
          name: "d0_shader0_paint",
          role: "paint",
          diffuse_source: "companion_ztd",
          normal_source: "companion_ztd",
          roughness_source: "companion_ztd",
          diffuse_name: "vice_gt_body",
          bcpack_blocked: false,
          diffuse_link: {
            slot: "diffuse",
            source: "companion_ztd",
            texture_name: "vice_gt_body",
            archive_path: "x64/levels/leonida/vehicles.rpf",
            entry_name64_hex: "0x7c10ab0022990005",
            entry_type_id: 5,
            entry_display_name: "vehicles/vice_gt.ztd",
            texture_index: 0,
            bcpack_blocked: false,
            editable: true,
          },
          normal_link: {
            slot: "normal",
            source: "companion_ztd",
            texture_name: "vice_gt_normal",
            archive_path: "x64/levels/leonida/vehicles.rpf",
            entry_name64_hex: "0x7c10ab0022990005",
            entry_type_id: 5,
            entry_display_name: "vehicles/vice_gt.ztd",
            texture_index: 1,
            bcpack_blocked: false,
            editable: true,
          },
          roughness_link: null,
        },
        { index: 1, name: "d0_shader1_glass", role: "glass", diffuse_source: "fallback", normal_source: "fallback", roughness_source: "fallback", diffuse_name: null, bcpack_blocked: false },
        { index: 2, name: "d0_shader2_trim", role: "trim", diffuse_source: "fallback", normal_source: "fallback", roughness_source: "fallback", diffuse_name: null, bcpack_blocked: false },
        { index: 3, name: "d0_shader3_wheel", role: "wheel", diffuse_source: "companion_ztd", normal_source: "fallback", roughness_source: "fallback", diffuse_name: "vehshare_tire", bcpack_blocked: false },
        { index: 4, name: "d0_shader4_emissive", role: "emissive", diffuse_source: "fallback", normal_source: "fallback", roughness_source: "fallback", diffuse_name: null, bcpack_blocked: false },
      ],
      liveries: [
        ...(liv1 ? [{ id: "vice_gt_livery_1", name: "vice_gt_livery_1", png_base64: liv1 }] : []),
        ...(liv2 ? [{ id: "vice_gt_livery_2", name: "vice_gt_livery_2", png_base64: liv2 }] : []),
      ],
      available_rims: [
        { id: "wheel_sport", name: "wheel_sport", archive_path: "x64/levels/leonida/vehicles.rpf", entry_name64_hex: "0x7c10ab0022990003", type_id: 2 },
        { id: "wheel_deepdish", name: "wheel_deepdish", archive_path: "x64/levels/leonida/vehicles.rpf", entry_name64_hex: "0x7c10ab0022990004", type_id: 2 },
      ],
      active_rim_id: rimStyle === "stock" ? null : rimStyle === "sport" ? "wheel_sport" : "wheel_deepdish",
      bcpack_missing: false,
      bcpack_missing_count: 0,
      texture_sources: { embedded: 0, companion_ztd: 4, ttpf: 0, fallback: 0, bcpack_blocked: 0 },
      collision: {
        source_name: "vehicles/vice_gt.zbn",
        bound_count: 1,
        shape_count: 2,
        vertex_count: 16,
        edge_count: 24,
        aabb_min: [-1.05, 0.05, -2.2],
        aabb_max: [1.05, 1.25, 2.2],
        is_z_up: false,
        shapes: [
          {
            index: 0,
            kind: "Box",
            raw_type: 3,
            aabb_min: [-1.05, 0.12, -2.2],
            aabb_max: [1.05, 0.72, 2.2],
            radius: 2.5,
            vertex_count: 8,
            edge_count: 12,
            child_count: 0,
            is_aabb_fallback: false,
          },
          {
            index: 1,
            kind: "Box",
            raw_type: 3,
            aabb_min: [-0.82, 0.72, -1.05],
            aabb_max: [0.82, 1.25, 0.65],
            radius: 1.3,
            vertex_count: 8,
            edge_count: 12,
            child_count: 0,
            is_aabb_fallback: false,
          },
        ],
        wireframe_segments: [
          -1.05, 0.12, -2.2, 1.05, 0.12, -2.2, 1.05, 0.12, -2.2, 1.05, 0.12, 2.2,
          1.05, 0.12, 2.2, -1.05, 0.12, 2.2, -1.05, 0.12, 2.2, -1.05, 0.12, -2.2,
          -1.05, 0.72, -2.2, 1.05, 0.72, -2.2, 1.05, 0.72, -2.2, 1.05, 0.72, 2.2,
          1.05, 0.72, 2.2, -1.05, 0.72, 2.2, -1.05, 0.72, 2.2, -1.05, 0.72, -2.2,
          -1.05, 0.12, -2.2, -1.05, 0.72, -2.2, 1.05, 0.12, -2.2, 1.05, 0.72, -2.2,
          1.05, 0.12, 2.2, 1.05, 0.72, 2.2, -1.05, 0.12, 2.2, -1.05, 0.72, 2.2,
        ],
      },
    };
  },

  exportVehicleGlb: async (entryName64Hex: string, options: VehicleExportOptions) => {
    const entry = mockEntries.find((e) => e.name64_hex === entryName64Hex);
    const base = (entry?.display_name ?? "vice_gt").split("/").pop()?.replace(/\.[^.]+$/, "") ?? "vice_gt";
    const suffix = options.mode === "assembled" ? "_assembled" : "_raw";
    return {
      filename: `${base}${suffix}.glb`,
      ext: "glb",
      mime: "model/gltf-binary",
      data_base64: makeSyntheticCarGlbBase64(options.use_hi_variant),
    };
  },

  inspectExternalNativeSource: async (
    sourcePath: string
  ): Promise<import("../types/vicevi").ExternalSourceInspection> => {
    const label = sourcePath.split(/[\\/]/).pop() || "custom_bmw_pack";
    const kind = label.toLowerCase().endsWith(".zip")
      ? "zip"
      : label.toLowerCase().endsWith(".rpf")
        ? "rpf"
        : /\.[a-z0-9]{2,5}$/i.test(label)
          ? "file"
          : "folder";
    return {
      source_path: sourcePath,
      source_kind: kind,
      source_label: label,
      is_vehicle_pack: true,
      detected_stem: "vice_gt",
      warnings: [],
      items: [
        {
          id: "file::vice_gt.zft",
          rel_path: "vice_gt.zft",
          display_name: "vice_gt.zft",
          ext: "zft",
          type_id: 3,
          asset_kind: "fragment",
          size: 482_120,
          virtual_size: 262_144,
          has_rsc8: true,
          is_hi_variant: false,
          previewable_3d: true,
          source_container: kind,
        },
        {
          id: "file::vice_gt_hi.zft",
          rel_path: "vice_gt_hi.zft",
          display_name: "vice_gt_hi.zft",
          ext: "zft",
          type_id: 3,
          asset_kind: "fragment",
          size: 742_900,
          virtual_size: 393_216,
          has_rsc8: true,
          is_hi_variant: true,
          previewable_3d: true,
          source_container: kind,
        },
        {
          id: "file::vice_gt.ztd",
          rel_path: "vice_gt.ztd",
          display_name: "vice_gt.ztd",
          ext: "ztd",
          type_id: 5,
          asset_kind: "texture_dict",
          size: 1_240_000,
          virtual_size: 524_288,
          has_rsc8: true,
          is_hi_variant: false,
          previewable_3d: false,
          source_container: kind,
        },
      ],
      suggested_targets: [
        {
          archive_path: "x64/levels/leonida/vehicles.rpf",
          entry_path: "vehicles/vice_gt.zft",
          entry_name64_hex: "0x7c10ab0022990001",
          type_id: 3,
          display_name: "vehicles/vice_gt.zft",
          stem: "vice_gt",
          score: 100,
        },
      ],
      suggested_mappings: [
        {
          item_id: "file::vice_gt.zft",
          target_archive_path: "x64/levels/leonida/vehicles.rpf",
          target_entry_path: "vehicles/vice_gt.zft",
          target_name64_hex: "0x7c10ab0022990001",
          target_type_id: 3,
        },
      ],
    };
  },

  previewExternalNativeStudio: async (
    _sourcePath: string,
    itemId: string,
    lodIndex = 0
  ): Promise<VehicleStudioPayload> => {
    const hi = itemId.includes("_hi");
    return previewMock.loadVehicleStudio(
      "x64/levels/leonida/vehicles.rpf",
      "0x7c10ab0022990001",
      3,
      lodIndex,
      hi,
      null
    );
  },

  applyNativeReplacePack: async (
    _sourcePath: string,
    mappings: import("../types/vicevi").NativeReplaceMapping[],
    action: "stage" | "export_mod",
    opts?: {
      modName?: string;
      modVersion?: string;
      modDescription?: string;
      outDir?: string | null;
      installIntoManager?: boolean;
    }
  ): Promise<import("../types/vicevi").NativeReplaceResult> => {
    if (action === "stage") {
      const staged = mappings.map((m) => {
        const ch: StagedChange = {
          id: `${m.target_name64_hex}_t${m.target_type_id}`,
          archive_rel_path: m.target_archive_path,
          entry_path: m.target_entry_path,
          entry_name64_hex: m.target_name64_hex,
          type_id: m.target_type_id,
          kind: m.target_type_id === 5 ? "texture" : "model",
          base_sha256: "preview-mock-sha256",
          staged_file: `mods/workspace/${m.target_entry_path}`,
          new_size: 482_120,
          virtual_size: 262_144,
          updated_at: new Date().toISOString(),
        };
        state.editState.changes = state.editState.changes.filter(
          (c) => !(c.archive_rel_path === ch.archive_rel_path && c.id === ch.id)
        );
        state.editState.changes.push(ch);
        return ch;
      });
      state.editState.edit_mode_enabled = true;
      return {
        action: "stage",
        applied_count: staged.length,
        auto_enabled_edit_mode: true,
        staged_changes: staged,
      };
    }
    const mod: InstalledMod = {
      id: `mod-replace-${Date.now()}`,
      name: opts?.modName || "Native Replace Pack",
      version: opts?.modVersion || "1.0.0",
      description: opts?.modDescription || "",
      package_dir: opts?.outDir || "mods/packages/native_replace",
      enabled: true,
      load_order: state.mods.length,
      installed_at: new Date().toISOString(),
      target_archives: Array.from(new Set(mappings.map((m) => m.target_archive_path))),
      patch_count: mappings.length,
      mode: "replace",
      addon_count: 0,
    };
    if (opts?.installIntoManager) state.mods.push(mod);
    return {
      action: "export_mod",
      applied_count: mappings.length,
      auto_enabled_edit_mode: false,
      staged_changes: [],
      exported_mod_dir: mod.package_dir,
      installed_mod: opts?.installIntoManager ? mod : null,
    };
  },

  createNativeAddonMod: async (
    _sourcePath: string,
    modName: string,
    version: string,
    description: string,
    _mountFolder: string,
    itemIds: string[]
  ): Promise<InstalledMod> => {
    const mod: InstalledMod = {
      id: `mod-addon-${Date.now()}`,
      name: modName,
      version,
      description,
      package_dir: "mods/packages/native_addon",
      enabled: true,
      load_order: state.mods.length,
      installed_at: new Date().toISOString(),
      target_archives: [],
      patch_count: 0,
      mode: "addon",
      addon_count: itemIds.length,
    };
    state.mods.push(mod);
    return structuredClone(mod);
  },

  getEntryThumbnail: async (
    archiveVirtualPath: string,
    entryName64Hex: string,
    typeId: number
  ): Promise<import("../types/vicevi").EntryThumbnail> => {
    const fallbackPng =
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    const isTtpf = archiveVirtualPath.toLowerCase().endsWith(".ttpf");
    if (isTtpf) {
      const match = mockEntries.find(
        (e) => e.archive_path === archiveVirtualPath && e.name64_hex === entryName64Hex
      );
      if (match && match.decoded_size > 32 * 1024 * 1024) {
        return {
          png_base64: null,
          texture_count: 0,
          mosaic: false,
          width: 128,
          height: 128,
          cached: false,
          skipped_reason: "large_ttpf",
        };
      }
      const tex = state.getTextures();
      return {
        png_base64: tex.albedo ?? fallbackPng,
        texture_count: 3,
        mosaic: true,
        width: 128,
        height: 128,
        cached: false,
        skipped_reason: null,
      };
    }
    if (archiveVirtualPath === "@loose" || typeId !== 5) {
      return {
        png_base64: null,
        texture_count: 0,
        mosaic: false,
        width: 128,
        height: 128,
        cached: false,
        skipped_reason: "not_texture_container",
      };
    }
    const tex = state.getTextures();
    return {
      png_base64: tex.normal ?? tex.albedo ?? fallbackPng,
      texture_count: 3,
      mosaic: true,
      width: 128,
      height: 128,
      cached: false,
      skipped_reason: null,
    };
  },
};

let mockPresets: ModPreset[] = [];
