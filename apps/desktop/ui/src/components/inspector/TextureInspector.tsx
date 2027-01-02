import React, { useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  ChevronLeft,
  ChevronRight,
  Download,
  FolderDown,
  Maximize2,
  Plus,
  Trash2,
  Upload,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { pickFileDialog } from "../../api/dialogs";
import { useI18n } from "../../i18n";
import type { TextureMipPreview, TexturePreviewItem } from "../../types/vicevi";
import { triggerDownloadBase64 } from "../../utils/format";

type ChannelMode = "RGBA" | "R" | "G" | "B" | "A";

const TEXTURE_PAGE_SIZE = 64;
const MIN_ZOOM = 0.25;
const MAX_ZOOM = 8;

const ADD_DXGI_OPTIONS: { value: number; label: string }[] = [
  { value: 98, label: "BC7_UNORM (98)" },
  { value: 71, label: "BC1_UNORM (71)" },
  { value: 74, label: "BC2_UNORM (74)" },
  { value: 77, label: "BC3_UNORM (77)" },
  { value: 80, label: "BC4_UNORM (80)" },
  { value: 83, label: "BC5_UNORM (83)" },
  { value: 28, label: "RGBA8_UNORM (28)" },
];

interface TextureInspectorProps {
  textures: TexturePreviewItem[];
  totalTextures?: number;
  offset?: number;
  editable: boolean;
  canAddRemove?: boolean;
  warnings?: string[];
  bcpackMissing?: boolean;
  dragActive?: boolean;
  onLoadBcpackTables?: () => Promise<void>;
  onExportDds: (textureIndex: number) => Promise<void>;
  onExportAll?: (format: "png" | "dds") => Promise<void>;
  onLoadMip?: (textureIndex: number, mipLevel: number) => Promise<TextureMipPreview>;
  onReplaceTexture: (
    textureIndex: number,
    sourceFilePath: string,
    allowAutoResize: boolean
  ) => Promise<void>;
  onAddTexture?: (
    name: string,
    sourceFilePath: string,
    targetDxgi?: number,
    generateMips?: boolean
  ) => Promise<void>;
  onRemoveTexture?: (textureIndex: number) => Promise<void>;
  onPageTextures?: (newOffset: number) => void;
  onActiveIndexChange?: (idx: number) => void;
  onAutoResizeChange?: (enabled: boolean) => void;
  requestedTextureIndex?: number | null;
  requestedTextureNonce?: number;
}

export const TextureInspector: React.FC<TextureInspectorProps> = ({
  textures,
  totalTextures,
  offset = 0,
  editable,
  canAddRemove = false,
  warnings,
  bcpackMissing = false,
  dragActive = false,
  onLoadBcpackTables,
  onExportDds,
  onExportAll,
  onLoadMip,
  onReplaceTexture,
  onAddTexture,
  onRemoveTexture,
  onPageTextures,
  onActiveIndexChange,
  onAutoResizeChange,
  requestedTextureIndex = null,
  requestedTextureNonce = 0,
}) => {
  const { t } = useI18n();
  const [activeIdx, setActiveIdx] = useState(0);
  const [channel, setChannel] = useState<ChannelMode>("RGBA");
  const [allowAutoResize, setAllowAutoResize] = useState(false);
  const [busy, setBusy] = useState(false);
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState<{ x: number; y: number }>({ x: 0, y: 0 });
  const [panning, setPanning] = useState(false);
  const [activeMip, setActiveMip] = useState(0);
  const [mipCache, setMipCache] = useState<Record<string, TextureMipPreview>>({});
  const [mipLoading, setMipLoading] = useState(false);
  const [addOpen, setAddOpen] = useState(false);
  const [addName, setAddName] = useState("");
  const [addDxgi, setAddDxgi] = useState(98);
  const [addGenMips, setAddGenMips] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const panStartRef = useRef<{ x: number; y: number; px: number; py: number } | null>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);

  const tex = textures[activeIdx] ?? textures[0];
  const total = totalTextures ?? textures.length;
  const globalIdx = offset + activeIdx;
  const hasPagination = total > textures.length && !!onPageTextures;
  const mipKey = `${globalIdx}:${activeMip}`;
  const cachedMip = activeMip > 0 ? mipCache[mipKey] : undefined;
  const activePngBase64 = activeMip === 0 ? tex?.png_base64 ?? null : cachedMip?.png_base64 ?? null;
  const activeWidth =
    activeMip === 0
      ? tex?.width ?? 0
      : cachedMip?.width ?? Math.max(1, (tex?.width ?? 1) >> activeMip);
  const activeHeight =
    activeMip === 0
      ? tex?.height ?? 0
      : cachedMip?.height ?? Math.max(1, (tex?.height ?? 1) >> activeMip);
  const activeNote =
    activeMip === 0 ? tex?.note ?? null : cachedMip?.note ?? null;

  useEffect(() => {
    const requestedLocal =
      requestedTextureIndex != null &&
      requestedTextureIndex >= offset &&
      requestedTextureIndex < offset + textures.length
        ? requestedTextureIndex - offset
        : 0;
    setActiveIdx(requestedLocal);
    setChannel("RGBA");
    setActiveMip(0);
    setMipCache({});
    setZoom(1);
    setPan({ x: 0, y: 0 });
    setConfirmRemove(false);
    onActiveIndexChange?.(offset + requestedLocal);
  }, [textures, offset, onActiveIndexChange, requestedTextureIndex, requestedTextureNonce]);

  useEffect(() => {
    setActiveMip(0);
    setZoom(1);
    setPan({ x: 0, y: 0 });
    setConfirmRemove(false);
    onActiveIndexChange?.(offset + activeIdx);
  }, [activeIdx, offset, onActiveIndexChange]);

  useEffect(() => {
    onAutoResizeChange?.(allowAutoResize);
  }, [allowAutoResize, onAutoResizeChange]);

  useEffect(() => {
    if (activeMip === 0 || !onLoadMip || !tex) return;
    const key = `${globalIdx}:${activeMip}`;
    if (mipCache[key]) return;
    let cancelled = false;
    setMipLoading(true);
    void onLoadMip(globalIdx, activeMip)
      .then((res) => {
        if (cancelled) return;
        setMipCache((prev) => ({ ...prev, [key]: res }));
      })
      .catch((err) => {
        if (cancelled) return;
        setMipCache((prev) => ({
          ...prev,
          [key]: {
            texture_index: globalIdx,
            mip_level: activeMip,
            width: Math.max(1, tex.width >> activeMip),
            height: Math.max(1, tex.height >> activeMip),
            png_base64: null,
            note: String(err),
          },
        }));
      })
      .finally(() => {
        if (!cancelled) setMipLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [activeMip, globalIdx, mipCache, onLoadMip, tex]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !activePngBase64) return;
    let cancelled = false;
    const img = new Image();
    img.onload = () => {
      if (cancelled) return;
      canvas.width = img.naturalWidth || 256;
      canvas.height = img.naturalHeight || 160;
      const ctx = canvas.getContext("2d", { willReadFrequently: true });
      if (!ctx) return;
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      ctx.drawImage(img, 0, 0);
      if (channel !== "RGBA") {
        const frame = ctx.getImageData(0, 0, canvas.width, canvas.height);
        const d = frame.data;
        for (let i = 0; i < d.length; i += 4) {
          const r = d[i], g = d[i + 1], b = d[i + 2], a = d[i + 3];
          if (channel === "R") {
            d[i] = r; d[i + 1] = 0; d[i + 2] = 0; d[i + 3] = 255;
          } else if (channel === "G") {
            d[i] = 0; d[i + 1] = g; d[i + 2] = 0; d[i + 3] = 255;
          } else if (channel === "B") {
            d[i] = 0; d[i + 1] = 0; d[i + 2] = b; d[i + 3] = 255;
          } else if (channel === "A") {
            d[i] = a; d[i + 1] = a; d[i + 2] = a; d[i + 3] = 255;
          }
        }
        ctx.putImageData(frame, 0, 0);
      }
    };
    img.src = `data:image/png;base64,${activePngBase64}`;
    return () => {
      cancelled = true;
    };
  }, [activePngBase64, channel]);

  if (!tex) {
    return <div className="empty-state">{t("tex.empty")}</div>;
  }

  const clampZoom = (next: number) => Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, Number(next.toFixed(2))));

  const handleResetView = () => {
    setZoom(1);
    setPan({ x: 0, y: 0 });
  };

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    if (!activePngBase64) return;
    e.preventDefault();
    const factor = e.deltaY < 0 ? 1.25 : 0.8;
    setZoom((z) => clampZoom(z * factor));
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!activePngBase64) return;
    panStartRef.current = { x: e.clientX, y: e.clientY, px: pan.x, py: pan.y };
    setPanning(true);
    try {
      e.currentTarget.setPointerCapture(e.pointerId);
    } catch {
      // Ignore synthetic events in tests without pointer capture support.
    }
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const start = panStartRef.current;
    if (!start) return;
    setPan({
      x: start.px + (e.clientX - start.x),
      y: start.py + (e.clientY - start.y),
    });
  };

  const handlePointerUp = () => {
    panStartRef.current = null;
    setPanning(false);
  };

  const handleBrowseReplace = async () => {
    const file = await pickFileDialog(t("tex.replaceHint"), [
      { name: "Textures (DDS / PNG)", extensions: ["dds", "png"] },
    ]);
    if (!file) return;
    setBusy(true);
    try {
      await onReplaceTexture(globalIdx, file, allowAutoResize);
    } finally {
      setBusy(false);
    }
  };

  const handleBrowseAdd = async () => {
    if (!onAddTexture || !addName.trim()) return;
    const file = await pickFileDialog(t("tex.chooseFile"), [
      { name: "Textures (DDS / PNG)", extensions: ["dds", "png"] },
    ]);
    if (!file) return;
    setBusy(true);
    try {
      await onAddTexture(addName.trim(), file, addDxgi, addGenMips);
      setAddName("");
      setAddOpen(false);
    } finally {
      setBusy(false);
    }
  };

  const handleConfirmRemove = async () => {
    if (!onRemoveTexture) return;
    setBusy(true);
    try {
      await onRemoveTexture(globalIdx);
      setConfirmRemove(false);
    } finally {
      setBusy(false);
    }
  };

  const showAddRemove = editable && canAddRemove && (!!onAddTexture || !!onRemoveTexture);

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
      {warnings && warnings.length > 0 && (
        <div className="alert-banner alert-amber" style={{ padding: "7px 10px", fontSize: 11.5 }}>
          <AlertTriangle size={13} style={{ flexShrink: 0 }} />
          <span>{warnings[0]}</span>
        </div>
      )}

      {bcpackMissing && (
        <div
          className="alert-banner alert-amber"
          style={{
            padding: "8px 10px",
            fontSize: 11.5,
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: 8,
            flexWrap: "wrap",
          }}
        >
          <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
            <AlertTriangle size={13} style={{ flexShrink: 0 }} />
            <span>{t("tex.bcpackBanner")}</span>
          </span>
          {onLoadBcpackTables && (
            <button
              type="button"
              className="btn btn-secondary btn-sm"
              disabled={busy}
              onClick={async () => {
                setBusy(true);
                try {
                  await onLoadBcpackTables();
                } finally {
                  setBusy(false);
                }
              }}
            >
              {t("tex.loadBcpackBtn")}
            </button>
          )}
        </div>
      )}

      <div className="preview-frame">
        <div className="tex-viewport-bar">
          <div className="tex-zoom-group">
            <button
              type="button"
              className="tex-zoom-btn"
              aria-label={t("tex.zoomOut")}
              title={t("tex.zoomOut")}
              disabled={zoom <= MIN_ZOOM}
              onClick={() => setZoom((z) => clampZoom(z / 1.25))}
            >
              <ZoomOut size={11} />
            </button>
            <span className="tex-zoom-readout tabular">{Math.round(zoom * 100)}%</span>
            <button
              type="button"
              className="tex-zoom-btn"
              aria-label={t("tex.zoomIn")}
              title={t("tex.zoomIn")}
              disabled={zoom >= MAX_ZOOM}
              onClick={() => setZoom((z) => clampZoom(z * 1.25))}
            >
              <ZoomIn size={11} />
            </button>
            <button
              type="button"
              className="tex-zoom-btn"
              title={t("tex.zoomFit")}
              onClick={handleResetView}
            >
              <Maximize2 size={10} style={{ marginRight: 2 }} />
              {t("tex.zoomFit")}
            </button>
          </div>

          {tex.mips > 1 && (
            <select
              className="tex-mip-select"
              aria-label={t("tex.mipLevel")}
              value={activeMip}
              onChange={(e) => setActiveMip(Number(e.target.value))}
            >
              {Array.from({ length: tex.mips }, (_, m) => {
                const mw = Math.max(1, tex.width >> m);
                const mh = Math.max(1, tex.height >> m);
                return (
                  <option key={m} value={m}>
                    Mip {m} ({mw}×{mh})
                  </option>
                );
              })}
            </select>
          )}
        </div>

        <div
          className={`preview-checker tex-pan-viewport ${panning ? "panning" : ""}`}
          onWheel={handleWheel}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerUp}
          onPointerCancel={handlePointerUp}
          onDoubleClick={handleResetView}
        >
          {mipLoading ? (
            <span style={{ fontSize: 12, color: "var(--muted)", padding: 24 }}>
              {t("tex.loadingMip")}
            </span>
          ) : activePngBase64 ? (
            <canvas
              ref={canvasRef}
              className="tex-pan-canvas"
              style={{
                transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})`,
                imageRendering: zoom >= 2 ? "pixelated" : "auto",
              }}
            />
          ) : (
            <span style={{ fontSize: 12, color: "var(--muted)", padding: 24 }}>
              {activeNote ?? t("tex.unavailable")}
            </span>
          )}
        </div>
        <div className="preview-footer">
          <span>
            {activeWidth}×{activeHeight}
            {activeMip > 0 ? ` (Mip ${activeMip})` : ""} · {tex.mips} {t("tex.mips")}
          </span>
          <span style={{ color: "var(--accent)" }}>{tex.format_name}</span>
        </div>
      </div>

      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 6, flexWrap: "wrap" }}>
        <div className="segmented" role="group" aria-label="RGBA">
          {(["RGBA", "R", "G", "B", "A"] as ChannelMode[]).map((ch) => (
            <button
              key={ch}
              type="button"
              className="segmented-btn"
              style={{ padding: "3px 7px", fontSize: 11 }}
              aria-pressed={channel === ch}
              onClick={() => setChannel(ch)}
            >
              {ch}
            </button>
          ))}
        </div>

        <div className="tex-export-row">
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            disabled={!activePngBase64}
            onClick={() =>
              activePngBase64 &&
              triggerDownloadBase64(
                activePngBase64,
                activeMip === 0 ? `${tex.name}.png` : `${tex.name}_mip${activeMip}.png`,
                "image/png"
              )
            }
          >
            <Download size={12} /> PNG
          </button>
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            disabled={busy}
            onClick={async () => {
              setBusy(true);
              try {
                await onExportDds(globalIdx);
              } finally {
                setBusy(false);
              }
            }}
            title={t("tex.exportDdsTitle")}
          >
            <Download size={12} /> DDS
          </button>
          {onExportAll && total > 0 && (
            <>
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                disabled={busy}
                title={t("tex.exportAllTitle")}
                onClick={async () => {
                  setBusy(true);
                  try {
                    await onExportAll("png");
                  } finally {
                    setBusy(false);
                  }
                }}
              >
                <FolderDown size={12} /> {t("tex.exportAllPng")}
              </button>
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                disabled={busy}
                title={t("tex.exportAllTitle")}
                onClick={async () => {
                  setBusy(true);
                  try {
                    await onExportAll("dds");
                  } finally {
                    setBusy(false);
                  }
                }}
              >
                <FolderDown size={12} /> {t("tex.exportAllDds")}
              </button>
            </>
          )}
        </div>
      </div>

      {editable && (
        <div className={`dropzone-hint ${dragActive ? "drag-active" : ""}`}>
          <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8, flexWrap: "wrap" }}>
            <span style={{ fontSize: 11.5, color: "var(--muted)" }}>
              {dragActive ? t("tex.dropHint") : t("tex.replaceHint")}
            </span>
            <div style={{ display: "inline-flex", gap: 5, alignItems: "center" }}>
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                disabled={busy}
                onClick={handleBrowseReplace}
              >
                <Upload size={12} />
                <span>{busy ? t("tex.staging") : t("tex.replace")}</span>
              </button>
              {showAddRemove && onAddTexture && (
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  disabled={busy}
                  onClick={() => setAddOpen((o) => !o)}
                >
                  <Plus size={12} />
                  <span>{t("tex.addTexture")}</span>
                </button>
              )}
              {showAddRemove && onRemoveTexture && !confirmRemove && (
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  disabled={busy || total <= 1}
                  onClick={() => setConfirmRemove(true)}
                >
                  <Trash2 size={12} />
                  <span>{t("tex.removeTexture")}</span>
                </button>
              )}
              {showAddRemove && onRemoveTexture && confirmRemove && (
                <>
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    style={{ color: "var(--red)" }}
                    disabled={busy}
                    onClick={handleConfirmRemove}
                  >
                    {t("tex.confirmRemove")}
                  </button>
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    disabled={busy}
                    onClick={() => setConfirmRemove(false)}
                  >
                    {t("tex.cancel")}
                  </button>
                </>
              )}
            </div>
          </div>
          <label
            style={{
              display: "flex",
              alignItems: "center",
              gap: 6,
              fontSize: 11,
              color: "var(--subtle)",
              cursor: "pointer",
            }}
          >
            <input
              type="checkbox"
              className="entry-checkbox"
              checked={allowAutoResize}
              onChange={(e) => setAllowAutoResize(e.target.checked)}
            />
            <span>{t("tex.autoResize")} ({tex.width}×{tex.height})</span>
          </label>
        </div>
      )}

      {showAddRemove && addOpen && onAddTexture && (
        <div className="tex-add-panel">
          <div className="tex-add-row">
            <input
              type="text"
              className="tex-add-input"
              placeholder={t("tex.addNamePlaceholder")}
              value={addName}
              onChange={(e) => setAddName(e.target.value)}
            />
            <select
              className="tex-mip-select"
              style={{ height: 26 }}
              value={addDxgi}
              onChange={(e) => setAddDxgi(Number(e.target.value))}
            >
              {ADD_DXGI_OPTIONS.map((opt) => (
                <option key={opt.value} value={opt.value}>
                  {opt.label}
                </option>
              ))}
            </select>
          </div>
          <div className="tex-add-row" style={{ justifyContent: "space-between" }}>
            <label
              style={{
                display: "inline-flex",
                alignItems: "center",
                gap: 6,
                fontSize: 11,
                color: "var(--muted)",
                cursor: "pointer",
              }}
            >
              <input
                type="checkbox"
                className="entry-checkbox"
                checked={addGenMips}
                onChange={(e) => setAddGenMips(e.target.checked)}
              />
              <span>{t("tex.generateMips")}</span>
            </label>
            <div style={{ display: "inline-flex", gap: 5 }}>
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                disabled={busy || !addName.trim()}
                onClick={handleBrowseAdd}
              >
                <Upload size={12} /> {t("tex.chooseFile")}
              </button>
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                onClick={() => setAddOpen(false)}
              >
                {t("tex.cancel")}
              </button>
            </div>
          </div>
        </div>
      )}

      <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
        <span className="pill pill-neutral pill-mono">DXGI {tex.dxgi}</span>
        <span className="pill pill-neutral pill-mono">Tile {tex.tile_mode}</span>
        <span className="pill pill-neutral pill-mono">{tex.hash_hex}</span>
      </div>

      {hasPagination && (
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 6, fontSize: 11 }}>
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            disabled={offset <= 0}
            onClick={() => onPageTextures?.(Math.max(0, offset - TEXTURE_PAGE_SIZE))}
          >
            <ChevronLeft size={12} /> {t("common.prev")}
          </button>
          <span className="mono tabular" style={{ color: "var(--muted)" }}>
            {t("tex.showingRange")} {offset + 1}–{offset + textures.length} {t("tex.of")} {total}
          </span>
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            disabled={offset + textures.length >= total}
            onClick={() => onPageTextures?.(offset + TEXTURE_PAGE_SIZE)}
          >
            {t("common.next")} <ChevronRight size={12} />
          </button>
        </div>
      )}

      {textures.length > 1 && (
        <div className="tex-thumb-grid">
          {textures.map((item, idx) => (
            <button
              key={item.hash_hex}
              type="button"
              className={`tex-thumb ${idx === activeIdx ? "active" : ""}`}
              onClick={() => setActiveIdx(idx)}
            >
              {item.png_base64 ? (
                <img src={`data:image/png;base64,${item.png_base64}`} alt={item.name} />
              ) : (
                <div style={{ height: 44, display: "flex", alignItems: "center", justifyContent: "center", fontSize: 10, color: "var(--subtle)" }}>
                  N/A
                </div>
              )}
              <span className="mono truncate" style={{ fontSize: 10, color: "var(--text)" }}>
                {item.name}
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
};
