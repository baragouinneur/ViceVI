import type { AssetKind, PlatformKind, SpecCoverage } from "../types/vicevi";

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const idx = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const val = bytes / Math.pow(1024, idx);
  return idx === 0 ? `${Math.round(val)} B` : `${val.toFixed(val >= 100 ? 1 : 2)} ${units[idx]}`;
}

export function formatDuration(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "0:00";
  const m = Math.floor(seconds / 60);
  const s = Math.floor(seconds % 60);
  return `${m}:${String(s).padStart(2, "0")}`;
}

export function platformLabel(platform: PlatformKind): string {
  switch (platform) {
    case "xbox_series":
      return "Xbox Series X|S";
    case "ps5":
      return "PlayStation 5";
    case "pc_future":
      return "PC (Future)";
    case "synthetic_demo":
      return "Synthetic Demo";
  }
}

export function assetKindLabel(kind: AssetKind): string {
  switch (kind) {
    case "archive":
      return "RPF9 Archive";
    case "texture_dict":
      return "Texture Dictionary";
    case "texture_store":
      return "Texture Store (RDS5)";
    case "drawable":
      return "3D Drawable";
    case "drawable_dict":
      return "Drawable Dictionary";
    case "fragment":
      return "Physics Fragment";
    case "metadata_psin":
      return "PSIN PSO v122";
    case "metadata_rbf0":
      return "RBF0 Binary XML";
    case "text_table":
      return "Text Table (0DRP)";
    case "xml_text":
      return "UTF-8 Text / Meta";
    case "audio_awc":
      return "Audio Bank (AWC)";
    case "video_bk2":
      return "Bink Video";
    case "script":
      return "Script Bytecode";
    case "shader":
      return "Shader Binary";
    case "collision":
      return "Collision Bounds";
    case "map_data":
      return "Map Data";
    default:
      return "Unverified Binary";
  }
}

export function assetKindShort(kind: AssetKind, extension: string | null): string {
  if (extension) return extension.replace(/^\./, "").toUpperCase();
  switch (kind) {
    case "archive":
      return "RPF9";
    case "texture_dict":
      return "ZTD";
    case "texture_store":
      return "TTPF";
    case "drawable":
      return "ZDR";
    case "drawable_dict":
      return "ZDD";
    case "fragment":
      return "ZFT";
    case "metadata_psin":
      return "PSIN";
    case "metadata_rbf0":
      return "RBF0";
    case "text_table":
      return "GXT";
    case "xml_text":
      return "TXT";
    case "audio_awc":
      return "AWC";
    default:
      return "RAW";
  }
}

export function storageFormLabel(form: string): string {
  switch (form) {
    case "resource":
      return "RSC8 Resource";
    case "chunked_file":
      return "Chunked (zlib)";
    case "raw_file":
      return "Stored Raw";
    case "raw_deflate":
      return "Raw Deflate";
    default:
      return form;
  }
}

export function coverageLabel(cov: SpecCoverage): string {
  switch (cov) {
    case "verified":
      return "Verified";
    case "partial":
      return "Partial";
    case "unverified_raw":
      return "Unverified";
  }
}

export function computeLineDiff(before: string, after: string): { added: number; removed: number } {
  const a = before.split(/\r?\n/);
  const b = after.split(/\r?\n/);
  const countA = new Map<string, number>();
  for (const line of a) countA.set(line, (countA.get(line) ?? 0) + 1);
  let shared = 0;
  for (const line of b) {
    const n = countA.get(line) ?? 0;
    if (n > 0) {
      shared += 1;
      countA.set(line, n - 1);
    }
  }
  return { added: b.length - shared, removed: a.length - shared };
}

export function base64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i += 1) {
    out[i] = bin.charCodeAt(i);
  }
  return out;
}

export function bytesToBase64(bytes: Uint8Array): string {
  let bin = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    bin += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(bin);
}

export function triggerDownloadBytes(bytes: Uint8Array, filename: string, mime = "application/octet-stream"): void {
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  const blob = new Blob([copy], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 1500);
}

export function triggerDownloadBase64(b64: string, filename: string, mime = "application/octet-stream"): void {
  triggerDownloadBytes(base64ToBytes(b64), filename, mime);
}
