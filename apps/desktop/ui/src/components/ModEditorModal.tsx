import React, { useEffect, useState } from "react";
import { Eye, Plus, Save, Trash2, X } from "lucide-react";
import { viceviApi } from "../api/vicevi";
import { useI18n } from "../i18n";
import type {
  InstalledMod,
  ModManifest,
  ModPatch,
  PatchOp,
  PatchPreviewResult,
} from "../types/vicevi";

interface ModEditorModalProps {
  open: boolean;
  profileId: string;
  editingModId: string | null;
  onClose: () => void;
  onSaved: (mod: InstalledMod) => void;
  onToast: (kind: "success" | "error" | "warn", text: string) => void;
}

function emptyManifest(): ModManifest {
  return {
    mod: {
      name: "",
      version: "0.1.0",
      description: "",
      author: "",
      target_archive: "common.rpf",
    },
    patch: [
      {
        path: "data/version.txt",
        archive: null,
        type_id: null,
        base_sha256: null,
        file: null,
        op: [{ type: "text", find: "", replace: "", count: 1 }],
      },
    ],
  };
}

function defaultOp(kind: PatchOp["type"]): PatchOp {
  switch (kind) {
    case "xml":
      return { type: "xml", path: "Root/Item", attr: null, value: "", expect: null };
    case "json":
      return { type: "json", path: "section/key", value: "", expect: null };
    case "gxt":
      return { type: "gxt", key: "LABEL", value: "", expect: null };
    case "bytes":
      return { type: "bytes", offset: 0, expect: "", data: "" };
    default:
      return { type: "text", find: "", replace: "", count: 1 };
  }
}

export const ModEditorModal: React.FC<ModEditorModalProps> = ({
  open,
  profileId,
  editingModId,
  onClose,
  onSaved,
  onToast,
}) => {
  const { t } = useI18n();
  const [manifest, setManifest] = useState<ModManifest>(emptyManifest);
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [previewIdx, setPreviewIdx] = useState<number | null>(null);
  const [previewResult, setPreviewResult] = useState<PatchPreviewResult | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);

  useEffect(() => {
    if (!open) return;
    setPreviewResult(null);
    setPreviewIdx(null);
    if (!editingModId) {
      setManifest(emptyManifest());
      return;
    }
    setLoading(true);
    viceviApi
      .readModManifest(profileId, editingModId)
      .then((m) => setManifest(m))
      .catch((err) => onToast("error", `${t("modEditor.loadFailed")} ${String(err)}`))
      .finally(() => setLoading(false));
  }, [open, editingModId, profileId, onToast, t]);

  if (!open) return null;

  const updateMeta = <K extends keyof ModManifest["mod"]>(key: K, val: ModManifest["mod"][K]) => {
    setManifest((prev) => ({ ...prev, mod: { ...prev.mod, [key]: val } }));
  };

  const updatePatch = (idx: number, patch: ModPatch) => {
    setManifest((prev) => {
      const next = [...prev.patch];
      next[idx] = patch;
      return { ...prev, patch: next };
    });
  };

  const handleSave = async () => {
    if (!manifest.mod.name.trim()) {
      onToast("warn", t("modEditor.nameRequired"));
      return;
    }
    setSaving(true);
    try {
      const saved = await viceviApi.saveModManifest(profileId, editingModId, manifest);
      onToast("success", `${t("modEditor.saved")} ${saved.name}`);
      onSaved(saved);
      onClose();
    } catch (err) {
      onToast("error", `${t("modEditor.saveFailed")} ${String(err)}`);
    } finally {
      setSaving(false);
    }
  };

  const handlePreview = async (idx: number) => {
    const patch = manifest.patch[idx];
    const targetArch = patch.archive?.trim() || manifest.mod.target_archive.trim();
    if (!targetArch) {
      onToast("warn", t("modEditor.archiveRequired"));
      return;
    }
    setPreviewIdx(idx);
    setPreviewLoading(true);
    try {
      const res = await viceviApi.previewModPatch(profileId, targetArch, patch, editingModId);
      setPreviewResult(res);
    } catch (err) {
      setPreviewResult({
        ok: false,
        error: String(err),
        base_sha256: "",
        patched_sha256: null,
        before_text: "",
        after_text: "",
        byte_delta: 0,
      });
    } finally {
      setPreviewLoading(false);
    }
  };

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={editingModId ? t("modEditor.editTitle") : t("modEditor.newTitle")}
    >
      <div
        className="modal-card"
        style={{ width: 760, maxWidth: "96vw", maxHeight: "90vh", display: "flex", flexDirection: "column" }}
      >
        <div className="modal-header">
          <h3 style={{ margin: 0 }}>
            {editingModId ? t("modEditor.editTitle") : t("modEditor.newTitle")}
          </h3>
          <button type="button" className="icon-btn" onClick={onClose} aria-label={t("common.close")}>
            <X size={15} />
          </button>
        </div>

        <div className="modal-body" style={{ overflowY: "auto", display: "flex", flexDirection: "column", gap: 14 }}>
          {loading ? (
            <p className="muted">{t("modEditor.loading")}</p>
          ) : (
            <>
              <div style={{ display: "grid", gridTemplateColumns: "1fr 140px", gap: 8 }}>
                <label style={{ display: "flex", flexDirection: "column", gap: 4, fontSize: 11.5 }}>
                  <span className="muted">{t("modEditor.name")}</span>
                  <input
                    className="input"
                    value={manifest.mod.name}
                    onChange={(e) => updateMeta("name", e.target.value)}
                    placeholder="My ViceVI Mod"
                  />
                </label>
                <label style={{ display: "flex", flexDirection: "column", gap: 4, fontSize: 11.5 }}>
                  <span className="muted">{t("modEditor.version")}</span>
                  <input
                    className="input mono"
                    value={manifest.mod.version}
                    onChange={(e) => updateMeta("version", e.target.value)}
                  />
                </label>
                <label style={{ display: "flex", flexDirection: "column", gap: 4, fontSize: 11.5 }}>
                  <span className="muted">{t("modEditor.targetArchive")}</span>
                  <input
                    className="input mono"
                    value={manifest.mod.target_archive}
                    onChange={(e) => updateMeta("target_archive", e.target.value)}
                    placeholder="common.rpf::levels/nested.rpf"
                  />
                </label>
                <label style={{ display: "flex", flexDirection: "column", gap: 4, fontSize: 11.5 }}>
                  <span className="muted">{t("modEditor.author")}</span>
                  <input
                    className="input"
                    value={manifest.mod.author}
                    onChange={(e) => updateMeta("author", e.target.value)}
                  />
                </label>
                <label style={{ gridColumn: "1 / -1", display: "flex", flexDirection: "column", gap: 4, fontSize: 11.5 }}>
                  <span className="muted">{t("modEditor.description")}</span>
                  <input
                    className="input"
                    value={manifest.mod.description}
                    onChange={(e) => updateMeta("description", e.target.value)}
                  />
                </label>
              </div>

              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                <strong style={{ fontSize: 12.5 }}>{t("modEditor.patches")} ({manifest.patch.length})</strong>
                <button
                  type="button"
                  className="btn"
                  onClick={() =>
                    setManifest((prev) => ({
                      ...prev,
                      patch: [
                        ...prev.patch,
                        { path: "", archive: null, type_id: null, base_sha256: null, file: null, op: [] },
                      ],
                    }))
                  }
                >
                  <Plus size={13} />
                  {t("modEditor.addPatch")}
                </button>
              </div>

              {manifest.patch.map((p, pi) => (
                <div
                  key={pi}
                  style={{
                    border: "1px solid var(--border)",
                    borderRadius: 6,
                    padding: 10,
                    background: "var(--surface-2)",
                    display: "flex",
                    flexDirection: "column",
                    gap: 8,
                  }}
                >
                  <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr 80px auto", gap: 6, alignItems: "end" }}>
                    <label style={{ display: "flex", flexDirection: "column", gap: 3, fontSize: 11 }}>
                      <span className="muted">{t("modEditor.entryPath")}</span>
                      <input
                        className="input mono"
                        value={p.path}
                        onChange={(e) => updatePatch(pi, { ...p, path: e.target.value })}
                        placeholder="data/version.txt"
                      />
                    </label>
                    <label style={{ display: "flex", flexDirection: "column", gap: 3, fontSize: 11 }}>
                      <span className="muted">{t("modEditor.archiveOverride")}</span>
                      <input
                        className="input mono"
                        value={p.archive ?? ""}
                        onChange={(e) => updatePatch(pi, { ...p, archive: e.target.value || null })}
                        placeholder="common.rpf::inner.rpf"
                      />
                    </label>
                    <label style={{ display: "flex", flexDirection: "column", gap: 3, fontSize: 11 }}>
                      <span className="muted">{t("modEditor.typeId")}</span>
                      <input
                        className="input mono"
                        type="number"
                        value={p.type_id ?? ""}
                        onChange={(e) =>
                          updatePatch(pi, {
                            ...p,
                            type_id: e.target.value === "" ? null : Number(e.target.value),
                          })
                        }
                        placeholder="255"
                      />
                    </label>
                    <div style={{ display: "flex", gap: 4 }}>
                      <button
                        type="button"
                        className="btn"
                        title={t("modEditor.previewPatch")}
                        onClick={() => void handlePreview(pi)}
                      >
                        <Eye size={13} />
                        {t("modEditor.previewPatch")}
                      </button>
                      <button
                        type="button"
                        className="icon-btn"
                        aria-label={t("modEditor.removePatch")}
                        onClick={() =>
                          setManifest((prev) => ({
                            ...prev,
                            patch: prev.patch.filter((_, i) => i !== pi),
                          }))
                        }
                      >
                        <Trash2 size={13} />
                      </button>
                    </div>
                  </div>

                  <label style={{ display: "flex", flexDirection: "column", gap: 3, fontSize: 11 }}>
                    <span className="muted">{t("modEditor.baseSha256")}</span>
                    <input
                      className="input mono"
                      value={p.base_sha256 ?? ""}
                      onChange={(e) => updatePatch(pi, { ...p, base_sha256: e.target.value || null })}
                      placeholder="optional SHA-256 hex guard"
                    />
                  </label>

                  <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                    {p.op.map((op, oi) => (
                      <div
                        key={oi}
                        style={{
                          display: "grid",
                          gridTemplateColumns: "90px 1fr 1fr auto",
                          gap: 6,
                          alignItems: "center",
                        }}
                      >
                        <select
                          className="input mono"
                          value={op.type}
                          onChange={(e) => {
                            const nextOps = [...p.op];
                            nextOps[oi] = defaultOp(e.target.value as PatchOp["type"]);
                            updatePatch(pi, { ...p, op: nextOps });
                          }}
                        >
                          <option value="text">text</option>
                          <option value="xml">xml</option>
                          <option value="json">json</option>
                          <option value="gxt">gxt</option>
                          <option value="bytes">bytes</option>
                        </select>
                        {op.type === "text" && (
                          <>
                            <input
                              className="input mono"
                              placeholder="find"
                              value={op.find}
                              onChange={(e) => {
                                const nextOps = [...p.op];
                                nextOps[oi] = { ...op, find: e.target.value };
                                updatePatch(pi, { ...p, op: nextOps });
                              }}
                            />
                            <input
                              className="input mono"
                              placeholder="replace"
                              value={op.replace}
                              onChange={(e) => {
                                const nextOps = [...p.op];
                                nextOps[oi] = { ...op, replace: e.target.value };
                                updatePatch(pi, { ...p, op: nextOps });
                              }}
                            />
                          </>
                        )}
                        {op.type === "xml" && (
                          <>
                            <input
                              className="input mono"
                              placeholder="Root/Item"
                              value={op.path}
                              onChange={(e) => {
                                const nextOps = [...p.op];
                                nextOps[oi] = { ...op, path: e.target.value };
                                updatePatch(pi, { ...p, op: nextOps });
                              }}
                            />
                            <input
                              className="input mono"
                              placeholder="value"
                              value={op.value}
                              onChange={(e) => {
                                const nextOps = [...p.op];
                                nextOps[oi] = { ...op, value: e.target.value };
                                updatePatch(pi, { ...p, op: nextOps });
                              }}
                            />
                          </>
                        )}
                        {op.type === "json" && (
                          <>
                            <input
                              className="input mono"
                              placeholder="a/b/0"
                              value={op.path}
                              onChange={(e) => {
                                const nextOps = [...p.op];
                                nextOps[oi] = { ...op, path: e.target.value };
                                updatePatch(pi, { ...p, op: nextOps });
                              }}
                            />
                            <input
                              className="input mono"
                              placeholder="JSON value"
                              value={typeof op.value === "string" ? op.value : JSON.stringify(op.value)}
                              onChange={(e) => {
                                let parsed: unknown = e.target.value;
                                try {
                                  parsed = JSON.parse(e.target.value);
                                } catch {
                                  parsed = e.target.value;
                                }
                                const nextOps = [...p.op];
                                nextOps[oi] = { ...op, value: parsed };
                                updatePatch(pi, { ...p, op: nextOps });
                              }}
                            />
                          </>
                        )}
                        {op.type === "gxt" && (
                          <>
                            <input
                              className="input mono"
                              placeholder="LABEL or 0xhash"
                              value={op.key}
                              onChange={(e) => {
                                const nextOps = [...p.op];
                                nextOps[oi] = { ...op, key: e.target.value };
                                updatePatch(pi, { ...p, op: nextOps });
                              }}
                            />
                            <input
                              className="input"
                              placeholder="value"
                              value={op.value}
                              onChange={(e) => {
                                const nextOps = [...p.op];
                                nextOps[oi] = { ...op, value: e.target.value };
                                updatePatch(pi, { ...p, op: nextOps });
                              }}
                            />
                          </>
                        )}
                        {op.type === "bytes" && (
                          <>
                            <input
                              className="input mono"
                              placeholder="expect hex"
                              value={op.expect}
                              onChange={(e) => {
                                const nextOps = [...p.op];
                                nextOps[oi] = { ...op, expect: e.target.value };
                                updatePatch(pi, { ...p, op: nextOps });
                              }}
                            />
                            <input
                              className="input mono"
                              placeholder="data hex"
                              value={op.data}
                              onChange={(e) => {
                                const nextOps = [...p.op];
                                nextOps[oi] = { ...op, data: e.target.value };
                                updatePatch(pi, { ...p, op: nextOps });
                              }}
                            />
                          </>
                        )}
                        <button
                          type="button"
                          className="icon-btn"
                          aria-label={t("modEditor.removeOp")}
                          onClick={() =>
                            updatePatch(pi, { ...p, op: p.op.filter((_, i) => i !== oi) })
                          }
                        >
                          <Trash2 size={12} />
                        </button>
                      </div>
                    ))}
                    <button
                      type="button"
                      className="btn"
                      style={{ alignSelf: "flex-start", fontSize: 11 }}
                      onClick={() => updatePatch(pi, { ...p, op: [...p.op, defaultOp("text")] })}
                    >
                      <Plus size={12} />
                      {t("modEditor.addOp")}
                    </button>
                  </div>

                  {previewIdx === pi && (
                    <div
                      style={{
                        borderTop: "1px solid var(--border)",
                        paddingTop: 8,
                        fontSize: 11,
                      }}
                    >
                      {previewLoading ? (
                        <span className="muted">{t("modEditor.previewLoading")}</span>
                      ) : previewResult ? (
                        previewResult.ok ? (
                          <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
                            <div>
                              <div className="muted">{t("modEditor.before")}</div>
                              <pre className="mono" style={{ background: "var(--bg)", padding: 6, borderRadius: 4, maxHeight: 140, overflow: "auto", fontSize: 10 }}>
                                {previewResult.before_text}
                              </pre>
                            </div>
                            <div>
                              <div className="muted">
                                {t("modEditor.after")} ({previewResult.byte_delta >= 0 ? "+" : ""}
                                {previewResult.byte_delta} B)
                              </div>
                              <pre className="mono" style={{ background: "var(--bg)", padding: 6, borderRadius: 4, maxHeight: 140, overflow: "auto", fontSize: 10 }}>
                                {previewResult.after_text}
                              </pre>
                            </div>
                          </div>
                        ) : (
                          <div style={{ color: "var(--red)" }}>{previewResult.error}</div>
                        )
                      ) : null}
                    </div>
                  )}
                </div>
              ))}
            </>
          )}
        </div>

        <div className="modal-footer" style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
          <button type="button" className="btn" onClick={onClose}>
            {t("common.cancel")}
          </button>
          <button
            type="button"
            className="btn btn-primary"
            disabled={saving || loading}
            onClick={() => void handleSave()}
          >
            <Save size={13} />
            {t("modEditor.save")}
          </button>
        </div>
      </div>
    </div>
  );
};
