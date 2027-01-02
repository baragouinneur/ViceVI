import React, { Suspense, useEffect, useState } from "react";
import { Download, Edit2, Check, X, Layers, Box, GitCompareArrows, FlaskConical } from "lucide-react";
import { viceviApi } from "../api/vicevi";
import { useI18n } from "../i18n";
import type {
  AssetPreview,
  EntryRow,
  ExportedAudioStream,
  ResearchReport,
  TextureMipPreview,
} from "../types/vicevi";
import {
  assetKindLabel,
  assetKindShort,
  coverageLabel,
  formatBytes,
  storageFormLabel,
} from "../utils/format";
import { AudioInspector } from "./inspector/AudioInspector";
import { RawHexInspector } from "./inspector/RawHexInspector";
import { ResearchInspector } from "./inspector/ResearchInspector";
import { TextureInspector } from "./inspector/TextureInspector";
import { TextMetadataInspector } from "./inspector/TextMetadataInspector";
import { TextTableInspector } from "./inspector/TextTableInspector";

const LazyModelInspector = React.lazy(() =>
  import("./inspector/ModelInspector").then((m) => ({ default: m.ModelInspector }))
);

interface InspectorPaneProps {
  profileId?: string;
  entry: EntryRow | null;
  preview: AssetPreview | null;
  loading: boolean;
  editMode: boolean;
  researchMode?: boolean;
  isStaged?: boolean;
  dragActive?: boolean;
  renameSignal?: number;
  onExtract: () => void;
  onOpenDiff?: () => void;
  onRenameLabel: (newLabel: string) => Promise<void>;
  onStageTextEdit: (newText: string) => Promise<void>;
  onExportTextureDds: (textureIndex: number) => Promise<void>;
  onExportAllTextures?: (format: "png" | "dds") => Promise<void>;
  onLoadTextureMip?: (textureIndex: number, mipLevel: number) => Promise<TextureMipPreview>;
  onReplaceTexture: (
    textureIndex: number,
    sourceFilePath: string,
    allowAutoResize: boolean
  ) => Promise<void>;
  onAddZtdTexture?: (
    name: string,
    sourceFilePath: string,
    targetDxgi?: number,
    generateMips?: boolean
  ) => Promise<void>;
  onRemoveZtdTexture?: (textureIndex: number) => Promise<void>;
  onPageTextures?: (newOffset: number) => void;
  requestedTextureIndex?: number | null;
  requestedTextureNonce?: number;
  onReplaceAudioWav: (streamIndex: number, wavFilePath: string) => Promise<void>;
  onReplaceRawBin: (binFilePath: string) => Promise<void>;
  onActiveTextureIndexChange?: (idx: number) => void;
  onTextureAutoResizeChange?: (enabled: boolean) => void;
  onActiveAudioStreamChange?: (streamIndex: number) => void;
  onPageHex: (newOffset: number) => void;
  onExportAudioStream: (streamIndex: number) => Promise<ExportedAudioStream>;
  onExportAllAudioStreams?: () => Promise<void>;
  onOpenExpandedModel: () => void;
  activeLod?: number;
  onSelectLod?: (lod: number) => void;
  onOpenModManager: () => void;
  onOpenHarvester?: () => void;
  onLoadBcpackTables?: () => Promise<void>;
}

export const InspectorPane: React.FC<InspectorPaneProps> = ({
  profileId,
  entry,
  preview,
  loading,
  editMode,
  researchMode = false,
  isStaged = false,
  dragActive = false,
  renameSignal = 0,
  onExtract,
  onOpenDiff,
  onRenameLabel,
  onStageTextEdit,
  onExportTextureDds,
  onExportAllTextures,
  onLoadTextureMip,
  onReplaceTexture,
  onAddZtdTexture,
  onRemoveZtdTexture,
  onPageTextures,
  requestedTextureIndex = null,
  requestedTextureNonce = 0,
  onReplaceAudioWav,
  onReplaceRawBin,
  onActiveTextureIndexChange,
  onTextureAutoResizeChange,
  onActiveAudioStreamChange,
  onPageHex,
  onExportAudioStream,
  onExportAllAudioStreams,
  onOpenExpandedModel,
  activeLod,
  onSelectLod,
  onOpenModManager,
  onOpenHarvester,
  onLoadBcpackTables,
}) => {
  const { t, locale } = useI18n();
  const [renaming, setRenaming] = useState(false);
  const [labelDraft, setLabelDraft] = useState("");
  const [inspectorTab, setInspectorTab] = useState<"preview" | "research">("preview");
  const [researchReport, setResearchReport] = useState<ResearchReport | null>(null);
  const [researchLoading, setResearchLoading] = useState(false);
  const [researchError, setResearchError] = useState<string | null>(null);

  useEffect(() => {
    setRenaming(false);
    setLabelDraft(entry?.display_name ?? "");
    setResearchReport(null);
    setResearchError(null);
  }, [entry?.name64_hex, entry?.display_name, entry?.archive_path]);

  useEffect(() => {
    if (!researchMode && inspectorTab === "research") {
      setInspectorTab("preview");
    }
  }, [researchMode, inspectorTab]);

  useEffect(() => {
    if (!researchMode || inspectorTab !== "research" || !entry || !profileId) return;
    let cancelled = false;
    setResearchLoading(true);
    setResearchError(null);
    viceviApi
      .inspectEntryResearch(
        profileId,
        entry.archive_path,
        entry.name64_hex,
        entry.type_id,
        entry.asset_kind
      )
      .then((res) => {
        if (!cancelled) setResearchReport(res);
      })
      .catch((err) => {
        if (!cancelled) setResearchError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (!cancelled) setResearchLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [researchMode, inspectorTab, entry, profileId]);

  useEffect(() => {
    if (renameSignal > 0 && entry) {
      setLabelDraft(entry.display_name);
      setRenaming(true);
    }
  }, [renameSignal, entry]);

  if (!entry) {
    return (
      <aside className="pane-right" aria-label={t("inspector.information")}>
        <div className="pane-right-scroll">
          <div className="empty-state" style={{ marginTop: 40 }}>
            <Box size={28} color="var(--subtle)" />
            <span style={{ fontSize: 13, fontWeight: 500, color: "var(--text)" }}>{t("inspector.selectEntry")}</span>
            <span style={{ fontSize: 12 }}>{t("inspector.selectHint")}</span>
          </div>
        </div>
      </aside>
    );
  }

  const badge = assetKindShort(entry.asset_kind, entry.extension);
  const coveragePill =
    entry.spec_coverage === "verified"
      ? "pill-green"
      : entry.spec_coverage === "partial"
        ? "pill-amber"
        : "pill-red";

  const handleSaveLabel = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!labelDraft.trim()) return;
    await onRenameLabel(labelDraft.trim());
    setRenaming(false);
  };

  return (
    <aside className="pane-right" id="inspector-pane" aria-label={t("inspector.information")}>
      <div className="pane-right-scroll">
        <div style={{ display: "flex", alignItems: "flex-start", justifyContent: "space-between", gap: 8 }}>
          <div style={{ display: "flex", flexDirection: "column", gap: 3, minWidth: 0, flex: 1 }}>
            {renaming ? (
              <form onSubmit={handleSaveLabel} style={{ display: "flex", gap: 4 }}>
                <input
                  className="text-input mono"
                  style={{ flex: 1, padding: "3px 6px", fontSize: 12 }}
                  value={labelDraft}
                  onChange={(e) => setLabelDraft(e.target.value)}
                  autoFocus
                />
                <button
                  type="submit"
                  className="btn-icon btn-icon-sm"
                  title={t("inspector.saveLabel")}
                  aria-label={t("inspector.saveLabel")}
                >
                  <Check size={13} color="var(--green)" />
                </button>
                <button
                  type="button"
                  className="btn-icon btn-icon-sm"
                  onClick={() => setRenaming(false)}
                  title={t("common.cancel")}
                  aria-label={t("common.cancel")}
                >
                  <X size={13} />
                </button>
              </form>
            ) : (
              <div style={{ display: "flex", alignItems: "center", gap: 5, minWidth: 0 }}>
                <h2
                  id="inspector-name"
                  style={{ margin: 0, fontSize: 14, fontWeight: 600, letterSpacing: "-0.01em", wordBreak: "break-all" }}
                >
                  {entry.display_name}
                </h2>
                <button
                  type="button"
                  className="btn-icon btn-icon-bare"
                  style={{ width: 22, height: 22 }}
                  title={t("ctx.renameLabel")}
                  aria-label={t("ctx.renameLabel")}
                  onClick={() => {
                    setLabelDraft(entry.display_name);
                    setRenaming(true);
                  }}
                >
                  <Edit2 size={12} />
                </button>
              </div>
            )}
            <span className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
              {badge} · {formatBytes(entry.decoded_size, locale)}
            </span>
          </div>
          <span className={`pill pill-mono ${coveragePill}`} id="inspector-ext">
            {coverageLabel(entry.spec_coverage, locale)}
          </span>
        </div>

        {researchMode && (
          <div className="segmented" role="tablist" aria-label={t("research.tabLabel")}>
            <button
              type="button"
              role="tab"
              aria-selected={inspectorTab === "preview"}
              className={`segmented-btn ${inspectorTab === "preview" ? "active" : ""}`}
              onClick={() => setInspectorTab("preview")}
            >
              <span>{t("inspector.tabPreview")}</span>
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={inspectorTab === "research"}
              className={`segmented-btn ${inspectorTab === "research" ? "active" : ""}`}
              onClick={() => setInspectorTab("research")}
            >
              <FlaskConical size={11} color="#fbbf24" />
              <span>{t("research.badgeShort")}</span>
            </button>
          </div>
        )}

        {researchMode && inspectorTab === "research" ? (
          <ResearchInspector
            report={researchReport}
            loading={researchLoading}
            error={researchError}
          />
        ) : (
          <>
            {isStaged && onOpenDiff && (
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: 8,
                  padding: "7px 10px",
                  borderRadius: "var(--radius-md)",
                  background: "var(--accent-soft)",
                  border: "1px solid var(--accent-border)",
                }}
              >
                <span className="mono" style={{ fontSize: 11, color: "var(--accent)", fontWeight: 600 }}>
                  {t("inspector.stagedPath")}
                </span>
                <button type="button" className="btn btn-secondary btn-sm" onClick={onOpenDiff}>
                  <GitCompareArrows size={12} />
                  <span>{t("inspector.compareStaged")}</span>
                </button>
              </div>
            )}

            {loading && (
              <div className="preview-frame" style={{ padding: 28, textAlign: "center", fontSize: 12, color: "var(--muted)" }}>
                {t("inspector.decoding")}
              </div>
            )}

            {!loading && preview?.payload.type === "textures" && (
              <TextureInspector
                textures={preview.payload.textures}
                totalTextures={preview.payload.total_textures}
                offset={preview.payload.offset}
                editable={preview.editable}
                canAddRemove={entry.asset_kind === "texture_dict"}
                warnings={preview.warnings}
                bcpackMissing={preview.payload.bcpack_missing}
                dragActive={dragActive}
                onLoadBcpackTables={onLoadBcpackTables}
                onExportDds={onExportTextureDds}
                onExportAll={onExportAllTextures}
                onLoadMip={onLoadTextureMip}
                onReplaceTexture={onReplaceTexture}
                onAddTexture={onAddZtdTexture}
                onRemoveTexture={onRemoveZtdTexture}
                onPageTextures={onPageTextures}
                requestedTextureIndex={requestedTextureIndex}
                requestedTextureNonce={requestedTextureNonce}
                onActiveIndexChange={onActiveTextureIndexChange}
                onAutoResizeChange={onTextureAutoResizeChange}
              />
            )}

            {!loading && preview?.payload.type === "model" && (
              <Suspense
                fallback={
                  <div className="preview-frame" style={{ padding: 28, textAlign: "center", fontSize: 12, color: "var(--muted)" }}>
                    {t("inspector.loading3d")}
                  </div>
                }
              >
                <LazyModelInspector
                  filename={entry.display_name}
                  summary={preview.payload.summary}
                  glbBase64={preview.payload.glb_base64}
                  activeLod={activeLod}
                  onSelectLod={onSelectLod}
                  onLoadBcpackTables={onLoadBcpackTables}
                  onRequestExpand={onOpenExpandedModel}
                />
              </Suspense>
            )}

            {!loading && preview?.payload.type === "text" && (
              <TextMetadataInspector
                language={preview.payload.language}
                content={preview.payload.content}
                editable={preview.editable}
                editMode={editMode}
                warnings={preview.warnings}
                psinStats={preview.payload.psin_stats}
                onOpenHarvester={onOpenHarvester}
                onStageEdit={onStageTextEdit}
              />
            )}

            {!loading && preview?.payload.type === "text_table" && (
              <TextTableInspector
                entries={preview.payload.entries}
                groups={preview.payload.groups}
                stringPages={preview.payload.string_pages}
                editMode={editMode}
                onStageJson={onStageTextEdit}
              />
            )}

            {!loading && preview?.payload.type === "audio" && (
              <AudioInspector
                streams={preview.payload.streams}
                dragActive={dragActive}
                onExportStream={onExportAudioStream}
                onExportAllStreams={onExportAllAudioStreams}
                onReplaceStreamWav={onReplaceAudioWav}
                onActiveStreamChange={onActiveAudioStreamChange}
              />
            )}

            {!loading && preview?.payload.type === "raw" && (
              <RawHexInspector
                info={preview.payload.info}
                onPageHex={onPageHex}
                onReplaceRawBin={onReplaceRawBin}
              />
            )}
          </>
        )}

        <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
          <span style={{ fontSize: 11.5, fontWeight: 600, color: "var(--muted)" }}>{t("inspector.information")}</span>
          <div className="kv-card">
            <div className="kv-row">
              <span className="kv-key">{t("inspector.category")}</span>
              <span className="kv-val">{assetKindLabel(entry.asset_kind, locale)}</span>
            </div>
            <div className="kv-row">
              <span className="kv-key">{t("inspector.schema")}</span>
              <span className={`pill ${coveragePill}`} style={{ padding: "1px 6px", fontSize: 10.5 }}>
                {coverageLabel(entry.spec_coverage, locale)}
              </span>
            </div>
            <div className="kv-row">
              <span className="kv-key">{t("inspector.storage")}</span>
              <span className="kv-val">{storageFormLabel(entry.storage_form, locale)}</span>
            </div>
            <div className="kv-row">
              <span className="kv-key">{t("inspector.decodedSize")}</span>
              <span className="kv-val mono tabular">{formatBytes(entry.decoded_size, locale)}</span>
            </div>
            <div className="kv-row">
              <span className="kv-key">{t("inspector.storedSize")}</span>
              <span className="kv-val mono tabular">{formatBytes(entry.stored_size, locale)}</span>
            </div>
            <div className="kv-row">
              <span className="kv-key">Murmur3-64</span>
              <span className="kv-val mono tabular" style={{ fontSize: 10.5 }}>{entry.name64_hex}</span>
            </div>
            {entry.joaat_hex && (
              <div className="kv-row">
                <span className="kv-key">JOAAT-32</span>
                <span className="kv-val mono tabular" style={{ fontSize: 10.5 }}>{entry.joaat_hex}</span>
              </div>
            )}
            <div className="kv-row">
              <span className="kv-key">{t("inspector.nameSource")}</span>
              <span className="kv-val mono" style={{ fontSize: 11 }}>{entry.name_source}</span>
            </div>
          </div>
        </div>
      </div>

      <div className="pane-right-footer" style={{ flexDirection: "row", gap: 8 }}>
        <button type="button" className="btn btn-primary" style={{ flex: 1, height: 34 }} onClick={onExtract}>
          <Download size={13} />
          <span>{t("inspector.extractFile")}</span>
        </button>

        {preview?.payload.type === "model" ? (
          <button type="button" className="btn btn-secondary" style={{ height: 34 }} onClick={onOpenExpandedModel}>
            <Box size={13} />
            <span>{t("model.expand")}</span>
          </button>
        ) : (
          <button type="button" className="btn btn-secondary" style={{ height: 34 }} onClick={onOpenModManager}>
            <Layers size={13} />
            <span>{t("toolbar.mods")}</span>
          </button>
        )}
      </div>
    </aside>
  );
};
