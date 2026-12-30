import React, { useEffect, useMemo, useRef, useState } from "react";
import { Columns2, GitCompareArrows, Layers, MoveHorizontal, Rows3, X } from "lucide-react";
import { viceviApi } from "../api/vicevi";
import { useI18n } from "../i18n";
import type { AssetPreview, TexturePreviewItem } from "../types/vicevi";
import { formatBytes } from "../utils/format";

const LazyModelDiffViewer = React.lazy(() =>
  import("./inspector/ModelDiffViewer").then((m) => ({ default: m.ModelDiffViewer }))
);

export interface DiffTarget {
  archivePath: string;
  entryPath: string;
  entryName64Hex: string;
  typeId: number;
}

interface DiffCompareModalProps {
  profileId: string;
  target: DiffTarget;
  onClose: () => void;
}

interface DiffLine {
  kind: "same" | "add" | "del";
  oldLineNo: number | null;
  newLineNo: number | null;
  text: string;
}

function computeLineDiff(beforeText: string, afterText: string): DiffLine[] {
  const a = beforeText.replace(/\r\n/g, "\n").split("\n");
  const b = afterText.replace(/\r\n/g, "\n").split("\n");
  const m = a.length;
  const n = b.length;

  if (m * n > 1_200_000) {
    const out: DiffLine[] = [];
    const maxLen = Math.max(m, n);
    for (let i = 0; i < maxLen; i++) {
      const l = a[i];
      const r = b[i];
      if (l === r && l !== undefined) {
        out.push({ kind: "same", oldLineNo: i + 1, newLineNo: i + 1, text: l });
      } else {
        if (l !== undefined) out.push({ kind: "del", oldLineNo: i + 1, newLineNo: null, text: l });
        if (r !== undefined) out.push({ kind: "add", oldLineNo: null, newLineNo: i + 1, text: r });
      }
    }
    return out;
  }

  const dp: Uint32Array[] = Array.from({ length: m + 1 }, () => new Uint32Array(n + 1));
  for (let i = m - 1; i >= 0; i--) {
    for (let j = n - 1; j >= 0; j--) {
      if (a[i] === b[j]) {
        dp[i][j] = dp[i + 1][j + 1] + 1;
      } else {
        dp[i][j] = Math.max(dp[i + 1][j], dp[i][j + 1]);
      }
    }
  }

  const out: DiffLine[] = [];
  let i = 0;
  let j = 0;
  while (i < m && j < n) {
    if (a[i] === b[j]) {
      out.push({ kind: "same", oldLineNo: i + 1, newLineNo: j + 1, text: a[i] });
      i++;
      j++;
    } else if (dp[i + 1][j] >= dp[i][j + 1]) {
      out.push({ kind: "del", oldLineNo: i + 1, newLineNo: null, text: a[i] });
      i++;
    } else {
      out.push({ kind: "add", oldLineNo: null, newLineNo: j + 1, text: b[j] });
      j++;
    }
  }
  while (i < m) {
    out.push({ kind: "del", oldLineNo: i + 1, newLineNo: null, text: a[i] });
    i++;
  }
  while (j < n) {
    out.push({ kind: "add", oldLineNo: null, newLineNo: j + 1, text: b[j] });
    j++;
  }
  return out;
}

function previewToText(preview: AssetPreview | null): string | null {
  if (!preview) return null;
  if (preview.payload.type === "text") return preview.payload.content;
  if (preview.payload.type === "text_table") {
    return preview.payload.entries.map((e) => `${e.hash_hex} = ${e.text}`).join("\n");
  }
  return null;
}

export const DiffCompareModal: React.FC<DiffCompareModalProps> = ({ profileId, target, onClose }) => {
  const { t, locale } = useI18n();
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [originalPreview, setOriginalPreview] = useState<AssetPreview | null>(null);
  const [stagedPreview, setStagedPreview] = useState<AssetPreview | null>(null);

  const [textMode, setTextMode] = useState<"split" | "unified">("split");
  const [texMode, setTexMode] = useState<"slider" | "side">("slider");
  const [texIndex, setTexIndex] = useState(0);
  const [sliderPct, setSliderPct] = useState(50);
  const sliderBoxRef = useRef<HTMLDivElement>(null);
  const draggingRef = useRef(false);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    Promise.all([
      viceviApi.previewEntry(profileId, target.archivePath, target.entryName64Hex, target.typeId, 0, true),
      viceviApi.previewEntry(profileId, target.archivePath, target.entryName64Hex, target.typeId, 0, false),
    ])
      .then(([orig, staged]) => {
        if (cancelled) return;
        setOriginalPreview(orig);
        setStagedPreview(staged);
        setTexIndex(0);
      })
      .catch((err) => {
        if (!cancelled) setError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [profileId, target]);

  const origText = useMemo(() => previewToText(originalPreview), [originalPreview]);
  const stagedText = useMemo(() => previewToText(stagedPreview), [stagedPreview]);
  const textDiff = useMemo(() => {
    if (origText === null || stagedText === null) return null;
    return computeLineDiff(origText, stagedText);
  }, [origText, stagedText]);

  const diffStats = useMemo(() => {
    if (!textDiff) return { add: 0, del: 0, same: 0 };
    let add = 0;
    let del = 0;
    let same = 0;
    for (const line of textDiff) {
      if (line.kind === "add") add++;
      else if (line.kind === "del") del++;
      else same++;
    }
    return { add, del, same };
  }, [textDiff]);

  const splitRows = useMemo(() => {
    if (!textDiff) return [];
    const rows: { left: DiffLine | null; right: DiffLine | null }[] = [];
    let idx = 0;
    while (idx < textDiff.length) {
      const cur = textDiff[idx];
      if (cur.kind === "same") {
        rows.push({ left: cur, right: cur });
        idx++;
      } else {
        const dels: DiffLine[] = [];
        const adds: DiffLine[] = [];
        while (idx < textDiff.length && textDiff[idx].kind !== "same") {
          if (textDiff[idx].kind === "del") dels.push(textDiff[idx]);
          else adds.push(textDiff[idx]);
          idx++;
        }
        const pairs = Math.max(dels.length, adds.length);
        for (let k = 0; k < pairs; k++) {
          rows.push({ left: dels[k] ?? null, right: adds[k] ?? null });
        }
      }
    }
    return rows;
  }, [textDiff]);

  const origTextures: TexturePreviewItem[] =
    originalPreview?.payload.type === "textures" ? originalPreview.payload.textures : [];
  const stagedTextures: TexturePreviewItem[] =
    stagedPreview?.payload.type === "textures" ? stagedPreview.payload.textures : [];
  const isTextureDiff = origTextures.length > 0 && stagedTextures.length > 0;
  const origTex = origTextures[texIndex] ?? origTextures[0];
  const stagedTex = stagedTextures[texIndex] ?? stagedTextures[0];
  const isModelDiff =
    originalPreview?.payload.type === "model" && stagedPreview?.payload.type === "model";

  const updateSliderFromClientX = (clientX: number) => {
    const box = sliderBoxRef.current;
    if (!box) return;
    const rect = box.getBoundingClientRect();
    const pct = ((clientX - rect.left) / Math.max(1, rect.width)) * 100;
    setSliderPct(Math.max(2, Math.min(98, Math.round(pct))));
  };

  const handleSliderKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const step = e.shiftKey ? 10 : 5;
    if (e.key === "ArrowLeft") {
      e.preventDefault();
      setSliderPct((v) => Math.max(2, v - step));
    } else if (e.key === "ArrowRight") {
      e.preventDefault();
      setSliderPct((v) => Math.min(98, v + step));
    } else if (e.key === "Home") {
      e.preventDefault();
      setSliderPct(2);
    } else if (e.key === "End") {
      e.preventDefault();
      setSliderPct(98);
    }
  };

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={t("diff.title")}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-card modal-wide" style={{ maxWidth: isModelDiff ? 1120 : 980 }}>
        <div className="modal-header">
          <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
            <span
              style={{
                width: 28,
                height: 28,
                borderRadius: 7,
                background: "var(--accent-soft)",
                border: "1px solid var(--accent-border)",
                color: "var(--accent)",
                display: "inline-flex",
                alignItems: "center",
                justifyContent: "center",
                flexShrink: 0,
              }}
            >
              <GitCompareArrows size={15} />
            </span>
            <div style={{ minWidth: 0 }}>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <strong style={{ fontSize: 14.5 }}>{t("diff.title")}</strong>
                <span className="pill pill-accent pill-mono" style={{ fontSize: 10.5 }}>
                  {target.entryPath}
                </span>
              </div>
              <span className="mono truncate" style={{ fontSize: 11, color: "var(--muted)", display: "block" }}>
                {target.archivePath} · {t("diff.subtitle")}
              </span>
            </div>
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            {textDiff && (
              <div className="segmented" role="group" aria-label={t("diff.title")}>
                <button
                  type="button"
                  className={`segmented-btn ${textMode === "split" ? "active" : ""}`}
                  onClick={() => setTextMode("split")}
                >
                  <Columns2 size={12} />
                  <span>{t("diff.split")}</span>
                </button>
                <button
                  type="button"
                  className={`segmented-btn ${textMode === "unified" ? "active" : ""}`}
                  onClick={() => setTextMode("unified")}
                >
                  <Rows3 size={12} />
                  <span>{t("diff.unified")}</span>
                </button>
              </div>
            )}
            {isTextureDiff && (
              <div className="segmented" role="group" aria-label={t("diff.slider")}>
                <button
                  type="button"
                  className={`segmented-btn ${texMode === "slider" ? "active" : ""}`}
                  onClick={() => setTexMode("slider")}
                >
                  <MoveHorizontal size={12} />
                  <span>{t("diff.slider")}</span>
                </button>
                <button
                  type="button"
                  className={`segmented-btn ${texMode === "side" ? "active" : ""}`}
                  onClick={() => setTexMode("side")}
                >
                  <Columns2 size={12} />
                  <span>{t("diff.sideBySide")}</span>
                </button>
              </div>
            )}
            <button type="button" className="btn-icon btn-icon-sm" onClick={onClose} aria-label={t("diff.close")}>
              <X size={14} />
            </button>
          </div>
        </div>

        <div className="modal-body" style={{ gap: 12 }}>
          {loading ? (
            <div className="empty-state" style={{ padding: "48px 16px" }}>
              <span className="mono" style={{ fontSize: 12 }}>
                {t("diff.loading")}
              </span>
            </div>
          ) : error ? (
            <div className="alert-banner alert-red">{error}</div>
          ) : textDiff ? (
            <>
              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 10 }}>
                <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                  <span className="pill pill-green pill-mono">+{diffStats.add} {t("diff.additions")}</span>
                  <span className="pill pill-red pill-mono">-{diffStats.del} {t("diff.deletions")}</span>
                  <span className="pill pill-neutral pill-mono">{diffStats.same} {t("diff.unchanged")}</span>
                </div>
                <span className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
                  {target.entryName64Hex}
                </span>
              </div>

              {diffStats.add === 0 && diffStats.del === 0 ? (
                <div className="alert-banner alert-amber" style={{ fontSize: 12 }}>
                  {t("diff.noDiff")}
                </div>
              ) : textMode === "split" ? (
                <div className="diff-split-container">
                  <div className="diff-pane-header-row">
                    <span>{t("diff.original")}</span>
                    <span>{t("diff.staged")}</span>
                  </div>
                  <div className="diff-split-scroll">
                    {splitRows.map((row, idx) => (
                      <div className="diff-split-row" key={idx}>
                        <div className={`diff-cell ${row.left?.kind ?? "empty"}`}>
                          <span className="diff-ln">{row.left?.oldLineNo ?? ""}</span>
                          <span className="diff-sign">{row.left?.kind === "del" ? "-" : " "}</span>
                          <span className="diff-code">{row.left?.text ?? ""}</span>
                        </div>
                        <div className={`diff-cell ${row.right?.kind ?? "empty"}`}>
                          <span className="diff-ln">{row.right?.newLineNo ?? ""}</span>
                          <span className="diff-sign">{row.right?.kind === "add" ? "+" : " "}</span>
                          <span className="diff-code">{row.right?.text ?? ""}</span>
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              ) : (
                <div className="diff-unified-container">
                  <div className="diff-unified-scroll">
                    {textDiff.map((line, idx) => (
                      <div className={`diff-cell ${line.kind}`} key={idx}>
                        <span className="diff-ln">{line.oldLineNo ?? ""}</span>
                        <span className="diff-ln">{line.newLineNo ?? ""}</span>
                        <span className="diff-sign">
                          {line.kind === "add" ? "+" : line.kind === "del" ? "-" : " "}
                        </span>
                        <span className="diff-code">{line.text}</span>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </>
          ) : isTextureDiff && origTex && stagedTex ? (
            <>
              {origTextures.length > 1 && (
                <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                  <Layers size={13} color="var(--muted)" />
                  {origTextures.map((item, idx) => (
                    <button
                      key={`${item.hash_hex}-${idx}`}
                      type="button"
                      className={`btn btn-sm ${idx === texIndex ? "btn-primary" : "btn-secondary"}`}
                      onClick={() => setTexIndex(idx)}
                    >
                      {item.name}
                    </button>
                  ))}
                </div>
              )}

              {texMode === "slider" ? (
                <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                  <div
                    ref={sliderBoxRef}
                    className="diff-tex-slider preview-checker"
                    role="slider"
                    tabIndex={0}
                    aria-label={t("diff.sliderAria")}
                    aria-valuemin={2}
                    aria-valuemax={98}
                    aria-valuenow={sliderPct}
                    onKeyDown={handleSliderKeyDown}
                    onPointerDown={(e) => {
                      draggingRef.current = true;
                      e.currentTarget.setPointerCapture?.(e.pointerId);
                      updateSliderFromClientX(e.clientX);
                    }}
                    onPointerMove={(e) => {
                      if (draggingRef.current) updateSliderFromClientX(e.clientX);
                    }}
                    onPointerUp={(e) => {
                      draggingRef.current = false;
                      e.currentTarget.releasePointerCapture?.(e.pointerId);
                    }}
                    onPointerCancel={() => {
                      draggingRef.current = false;
                    }}
                  >
                    {stagedTex.png_base64 && (
                      <img
                        src={`data:image/png;base64,${stagedTex.png_base64}`}
                        alt={t("diff.staged")}
                        className="diff-tex-img"
                        draggable={false}
                      />
                    )}
                    {origTex.png_base64 && (
                      <div
                        className="diff-tex-overlay"
                        style={{ clipPath: `inset(0 ${100 - sliderPct}% 0 0)` }}
                      >
                        <img
                          src={`data:image/png;base64,${origTex.png_base64}`}
                          alt={t("diff.original")}
                          className="diff-tex-img"
                          draggable={false}
                        />
                      </div>
                    )}
                    <div className="diff-tex-divider" style={{ left: `${sliderPct}%` }}>
                      <div className="diff-tex-knob">
                        <MoveHorizontal size={13} />
                      </div>
                    </div>
                    <span className="diff-tex-badge left">{t("diff.original")}</span>
                    <span className="diff-tex-badge right">{t("diff.staged")}</span>
                  </div>
                  <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", fontSize: 11, color: "var(--muted)" }}>
                    <span>{t("diff.dragSliderHint")}</span>
                    <span className="mono">
                      {origTex.width}×{origTex.height} ({origTex.format_name}) → {stagedTex.width}×{stagedTex.height} ({stagedTex.format_name}) · {sliderPct}%
                    </span>
                  </div>
                </div>
              ) : (
                <div className="diff-tex-side-grid">
                  <div className="preview-frame">
                    <div className="preview-checker" style={{ padding: 12, display: "flex", justifyContent: "center" }}>
                      {origTex.png_base64 && (
                        <img
                          src={`data:image/png;base64,${origTex.png_base64}`}
                          alt={t("diff.original")}
                          style={{ maxWidth: "100%", maxHeight: 340, objectFit: "contain" }}
                        />
                      )}
                    </div>
                    <div className="preview-footer">
                      <span>{t("diff.original")}</span>
                      <span>{origTex.width}×{origTex.height} · {origTex.format_name}</span>
                    </div>
                  </div>
                  <div className="preview-frame">
                    <div className="preview-checker" style={{ padding: 12, display: "flex", justifyContent: "center" }}>
                      {stagedTex.png_base64 && (
                        <img
                          src={`data:image/png;base64,${stagedTex.png_base64}`}
                          alt={t("diff.staged")}
                          style={{ maxWidth: "100%", maxHeight: 340, objectFit: "contain" }}
                        />
                      )}
                    </div>
                    <div className="preview-footer">
                      <span style={{ color: "var(--accent)" }}>{t("diff.staged")}</span>
                      <span>{stagedTex.width}×{stagedTex.height} · {stagedTex.format_name}</span>
                    </div>
                  </div>
                </div>
              )}
            </>
          ) : isModelDiff &&
            originalPreview?.payload.type === "model" &&
            stagedPreview?.payload.type === "model" ? (
            <React.Suspense
              fallback={
                <div className="empty-state" style={{ padding: "48px 16px" }}>
                  <span className="mono" style={{ fontSize: 12 }}>
                    {t("diff.loading")}
                  </span>
                </div>
              }
            >
              <LazyModelDiffViewer
                originalSummary={originalPreview.payload.summary}
                originalGlbBase64={originalPreview.payload.glb_base64}
                stagedSummary={stagedPreview.payload.summary}
                stagedGlbBase64={stagedPreview.payload.glb_base64}
              />
            </React.Suspense>
          ) : (
            <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
              <div className="alert-banner alert-amber" style={{ fontSize: 12 }}>
                {t("diff.binaryNotice")}
              </div>
              <div className="diff-tex-side-grid">
                <div className="kv-card">
                  <div className="kv-row">
                    <span className="kv-key">{t("diff.original")}</span>
                    <span className="kv-val mono">{originalPreview?.summary ?? "—"}</span>
                  </div>
                  {originalPreview?.payload.type === "raw" && (
                    <>
                      <div className="kv-row">
                        <span className="kv-key">{t("diff.size")}</span>
                        <span className="kv-val mono">{formatBytes(originalPreview.payload.info.total_size, locale)}</span>
                      </div>
                      <div className="kv-row">
                        <span className="kv-key">SHA-256</span>
                        <span className="kv-val mono">{originalPreview.payload.info.sha256.slice(0, 16)}…</span>
                      </div>
                    </>
                  )}
                </div>
                <div className="kv-card">
                  <div className="kv-row">
                    <span className="kv-key">{t("diff.staged")}</span>
                    <span className="kv-val mono" style={{ color: "var(--accent)" }}>{stagedPreview?.summary ?? "—"}</span>
                  </div>
                  {stagedPreview?.payload.type === "raw" && (
                    <>
                      <div className="kv-row">
                        <span className="kv-key">{t("diff.size")}</span>
                        <span className="kv-val mono">{formatBytes(stagedPreview.payload.info.total_size, locale)}</span>
                      </div>
                      <div className="kv-row">
                        <span className="kv-key">SHA-256</span>
                        <span className="kv-val mono">{stagedPreview.payload.info.sha256.slice(0, 16)}…</span>
                      </div>
                    </>
                  )}
                </div>
              </div>
            </div>
          )}
        </div>

        <div className="modal-footer">
          <button type="button" className="btn btn-primary" onClick={onClose}>
            {t("diff.close")}
          </button>
        </div>
      </div>
    </div>
  );
};
