import React, { useEffect, useState } from "react";
import { AlertTriangle, CheckCircle2, FileSearch, ShieldAlert, ShieldCheck, Table2, X } from "lucide-react";
import { viceviApi } from "../api/vicevi";
import { useI18n } from "../i18n";
import type { ArchiveHeaderInfo, VerifyReport } from "../types/vicevi";
import { formatBytes } from "../utils/format";

export type ArchiveInspectTab = "integrity" | "info";

interface ArchiveInspectModalProps {
  profileId: string;
  archiveVirtualPath: string;
  initialTab?: ArchiveInspectTab;
  researchMode?: boolean;
  onClose: () => void;
}

export const ArchiveInspectModal: React.FC<ArchiveInspectModalProps> = ({
  profileId,
  archiveVirtualPath,
  initialTab = "integrity",
  researchMode = false,
  onClose,
}) => {
  const { t, locale } = useI18n();
  const [tab, setTab] = useState<ArchiveInspectTab>(initialTab);
  const [report, setReport] = useState<VerifyReport | null>(null);
  const [verifying, setVerifying] = useState(false);
  const [verifyError, setVerifyError] = useState<string | null>(null);

  const [info, setInfo] = useState<ArchiveHeaderInfo | null>(null);
  const [loadingInfo, setLoadingInfo] = useState(false);
  const [infoError, setInfoError] = useState<string | null>(null);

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

  const runVerify = async (deep: boolean) => {
    setVerifying(true);
    setVerifyError(null);
    try {
      const res = await viceviApi.verifyArchiveIntegrity(profileId, archiveVirtualPath, deep);
      setReport(res);
    } catch (err) {
      setVerifyError(err instanceof Error ? err.message : String(err));
    } finally {
      setVerifying(false);
    }
  };

  useEffect(() => {
    let cancelled = false;
    setLoadingInfo(true);
    setInfoError(null);
    viceviApi
      .getArchiveInfo(profileId, archiveVirtualPath)
      .then((res) => {
        if (!cancelled) setInfo(res);
      })
      .catch((err) => {
        if (!cancelled) setInfoError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (!cancelled) setLoadingInfo(false);
      });

    void runVerify(false);
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [profileId, archiveVirtualPath]);

  const hasErrors = report ? report.issues.some((i) => i.severity === "error") : false;
  const sigBadgeClass = (status: string) =>
    status === "valid"
      ? "pill-green"
      : status === "invalid"
        ? "pill-red"
        : "pill-amber";

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={t("archInspect.title")}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-card modal-wide" style={{ width: 820, maxWidth: "calc(100vw - 32px)" }}>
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
              <FileSearch size={15} />
            </span>
            <div style={{ minWidth: 0 }}>
              <strong style={{ fontSize: 14.5, display: "block" }}>{t("archInspect.title")}</strong>
              <span className="mono truncate" style={{ fontSize: 11, color: "var(--muted)", display: "block" }}>
                {archiveVirtualPath}
              </span>
            </div>
          </div>
          <button
            type="button"
            className="btn-icon btn-icon-sm"
            onClick={onClose}
            aria-label={t("common.close")}
          >
            <X size={14} />
          </button>
        </div>

        <div style={{ padding: "10px 18px 0", display: "flex", alignItems: "center", justifyContent: "space-between", gap: 10, flexWrap: "wrap" }}>
          <div className="segmented" role="tablist" aria-label={t("archInspect.title")}>
            <button
              type="button"
              role="tab"
              aria-selected={tab === "integrity"}
              className={`segmented-btn ${tab === "integrity" ? "active" : ""}`}
              onClick={() => setTab("integrity")}
            >
              <ShieldCheck size={12} />
              <span>{t("archInspect.tabIntegrity")}</span>
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={tab === "info"}
              className={`segmented-btn ${tab === "info" ? "active" : ""}`}
              onClick={() => setTab("info")}
            >
              <Table2 size={12} />
              <span>{t("archInspect.tabInfo")}</span>
            </button>
          </div>

          {tab === "integrity" && (
            <div style={{ display: "flex", gap: 6 }}>
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                disabled={verifying}
                onClick={() => void runVerify(false)}
              >
                {t("archInspect.runFast")}
              </button>
              <button
                type="button"
                className="btn btn-primary btn-sm"
                disabled={verifying}
                onClick={() => void runVerify(true)}
              >
                {t("archInspect.runDeep")}
              </button>
            </div>
          )}
        </div>

        <div className="modal-body" style={{ gap: 12 }}>
          {tab === "integrity" ? (
            verifying ? (
              <div className="empty-state" style={{ padding: "32px 16px" }}>
                <span className="mono" style={{ fontSize: 12 }}>{t("archInspect.verifying")}</span>
              </div>
            ) : verifyError ? (
              <div className="alert-banner alert-red">{verifyError}</div>
            ) : report ? (
              <>
                <div className={`alert-banner ${hasErrors ? "alert-red" : "alert-green"}`}>
                  <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                    {hasErrors ? <ShieldAlert size={16} /> : <CheckCircle2 size={16} />}
                    <strong>{hasErrors ? t("archInspect.failed") : t("archInspect.passed")}</strong>
                  </div>
                  <span className={`pill pill-mono ${sigBadgeClass(report.signature_status)}`}>
                    {t("archInspect.signature")}: {report.signature_status}
                  </span>
                </div>

                <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
                  <span className="pill pill-neutral pill-mono">
                    {t("archInspect.entries")}: {report.entry_count}
                  </span>
                  <span className="pill pill-neutral pill-mono">
                    {t("archInspect.nested")}: {report.nested_count}
                  </span>
                  <span className="pill pill-neutral pill-mono">
                    {t("archInspect.tocEncrypted")}: {report.toc_encrypted ? t("archInspect.yes") : t("archInspect.no")}
                  </span>
                  <span className={`pill pill-mono ${report.unknown_columns.length > 0 ? "pill-amber" : "pill-neutral"}`}>
                    {t("archInspect.unknownColumns")}: {report.unknown_columns.length}
                  </span>
                </div>

                {report.issues.length === 0 ? (
                  <div className="kv-card" style={{ padding: 14, fontSize: 12, color: "var(--muted)" }}>
                    {t("archInspect.noIssues")}
                  </div>
                ) : (
                  <div className="kv-card" style={{ maxHeight: 280, overflowY: "auto" }}>
                    {report.issues.map((issue, idx) => (
                      <div key={idx} className="kv-row" style={{ alignItems: "flex-start", gap: 10 }}>
                        <span className={`pill pill-mono ${issue.severity === "error" ? "pill-red" : "pill-amber"}`}>
                          {issue.severity}
                        </span>
                        <div style={{ flex: 1, minWidth: 0 }}>
                          <div className="mono" style={{ fontSize: 11, color: "var(--subtle)" }}>{issue.scope}</div>
                          <div style={{ fontSize: 12, color: "var(--text)" }}>{issue.message}</div>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </>
            ) : null
          ) : loadingInfo ? (
            <div className="empty-state" style={{ padding: "32px 16px" }}>
              <span className="mono" style={{ fontSize: 12 }}>{t("archInspect.loadingInfo")}</span>
            </div>
          ) : infoError ? (
            <div className="alert-banner alert-red">{infoError}</div>
          ) : info ? (
            <>
              <div className={`alert-banner ${info.can_rebuild_safely ? "alert-green" : "alert-amber"}`}>
                <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                  {info.can_rebuild_safely ? <ShieldCheck size={15} /> : <AlertTriangle size={15} />}
                  <span>
                    <strong>{t("archInspect.rebuildSafe")}:</strong>{" "}
                    {info.can_rebuild_safely ? t("archInspect.rebuildAllowed") : t("archInspect.rebuildRefused")}
                  </span>
                </div>
                <span className={`pill pill-mono ${sigBadgeClass(info.signature_status)}`}>
                  {info.signature_status}
                </span>
              </div>

              {info.rebuild_refusals.length > 0 && (
                <div className="kv-card" style={{ padding: "8px 12px", display: "flex", flexDirection: "column", gap: 4 }}>
                  {info.rebuild_refusals.map((r, i) => (
                    <span key={i} className="mono" style={{ fontSize: 11, color: "var(--amber)" }}>
                      • {r}
                    </span>
                  ))}
                </div>
              )}

              <span className="sidebar-section-header" style={{ padding: 0 }}>{t("archInspect.headerGrid")}</span>
              <div className="kv-card" style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 0 }}>
                <div className="kv-row">
                  <span className="kv-key">{t("archInspect.archiveId")}</span>
                  <span className="kv-val mono">{info.archive_id_hex}</span>
                </div>
                <div className="kv-row">
                  <span className="kv-key">{t("archInspect.platformTag")}</span>
                  <span className="kv-val mono">{info.platform_tag_hex}</span>
                </div>
                <div className="kv-row">
                  <span className="kv-key">{t("archInspect.frontSize")}</span>
                  <span className="kv-val mono">{formatBytes(info.front_size, locale)}</span>
                </div>
                <div className="kv-row">
                  <span className="kv-key">{t("archInspect.tocEnd")}</span>
                  <span className="kv-val mono">{formatBytes(info.toc_end, locale)}</span>
                </div>
                <div className="kv-row">
                  <span className="kv-key">{t("archInspect.entries")}</span>
                  <span className="kv-val mono">{info.entry_count}</span>
                </div>
                <div className="kv-row">
                  <span className="kv-key">{t("archInspect.nested")} / {t("archInspect.resources")}</span>
                  <span className="kv-val mono">{info.nested_count} / {info.resource_count}</span>
                </div>
                <div className="kv-row">
                  <span className="kv-key">{t("archInspect.indexWidth")}</span>
                  <span className="kv-val mono">{info.index_width} B</span>
                </div>
                <div className="kv-row">
                  <span className="kv-key">{t("archInspect.flags")} / {t("archInspect.tocCipher")}</span>
                  <span className="kv-val mono">0x{info.flags.toString(16)} / {info.toc_cipher}</span>
                </div>
                <div className="kv-row">
                  <span className="kv-key">{t("archInspect.typeSetHash")}</span>
                  <span className="kv-val mono">{info.type_set_hash_hex}</span>
                </div>
                <div className="kv-row">
                  <span className="kv-key">{t("archInspect.encryptedEntries")}</span>
                  <span className="kv-val mono">{info.encrypted_entry_count}</span>
                </div>
                <div className="kv-row">
                  <span className="kv-key">{t("archInspect.typesPresent")}</span>
                  <span className="kv-val mono">{info.types_present.join(", ") || t("archInspect.none")}</span>
                </div>
                <div className="kv-row">
                  <span className="kv-key">{t("archInspect.sectionBChunks")}</span>
                  <span className="kv-val mono">{info.section_b_chunk_ids.join(", ") || t("archInspect.none")}</span>
                </div>
              </div>

              {info.unpreserved_section_b_chunks.length > 0 && (
                <div className="alert-banner alert-amber" style={{ fontSize: 11.5 }}>
                  {t("archInspect.unpreservedChunks")}: {info.unpreserved_section_b_chunks.join(", ")}
                </div>
              )}

              <span className="sidebar-section-header" style={{ padding: 0 }}>{t("archInspect.tocColumns")}</span>
              <div className="kv-card" style={{ maxHeight: 220, overflowY: "auto" }}>
                <table className="entry-table" style={{ fontSize: 11.5 }}>
                  <thead>
                    <tr>
                      <th>{t("archInspect.colName")}</th>
                      <th>{t("archInspect.colHash")}</th>
                      <th className="right">{t("archInspect.colCount")}</th>
                      <th className="right">{t("archInspect.colStride")}</th>
                      <th>{t("archInspect.colTrailer")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {info.columns.map((c) => (
                      <tr key={`${c.hash_hex}-${c.is_trailer}`}>
                        <td>
                          <span className={`pill pill-mono ${c.known ? "pill-neutral" : "pill-amber"}`}>
                            {c.known ? c.name : t("archInspect.unknown")}
                          </span>
                        </td>
                        <td className="mono">{c.hash_hex}</td>
                        <td className="mono tabular right">{c.value_count}</td>
                        <td className="mono tabular right">{c.stride}</td>
                        <td className="mono">{c.is_trailer ? t("archInspect.yes") : t("archInspect.no")}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              {info.section_b_chunks && info.section_b_chunks.length > 0 && (
                <>
                  <span className="sidebar-section-header" style={{ padding: 0 }}>
                    {t("archInspect.sectionBTable")}
                  </span>
                  <div className="kv-card" style={{ maxHeight: 180, overflowY: "auto" }}>
                    <table className="entry-table" style={{ fontSize: 11 }}>
                      <thead>
                        <tr>
                          <th>{t("archInspect.chunkId")}</th>
                          <th className="right">{t("archInspect.chunkOffset")}</th>
                          <th className="right">{t("archInspect.chunkSize")}</th>
                          <th>{t("archInspect.chunkPreserved")}</th>
                          <th>{t("archInspect.chunkSample")}</th>
                        </tr>
                      </thead>
                      <tbody>
                        {info.section_b_chunks.map((ch, i) => (
                          <tr key={`${ch.id}-${ch.offset}-${i}`}>
                            <td className="mono">{ch.id}</td>
                            <td className="mono tabular right">0x{ch.offset.toString(16)}</td>
                            <td className="mono tabular right">{ch.size} B</td>
                            <td>
                              <span className={`pill pill-mono ${ch.preserved ? "pill-green" : "pill-amber"}`}>
                                {ch.preserved ? t("archInspect.yes") : t("archInspect.no")}
                              </span>
                            </td>
                            <td className="mono truncate" style={{ maxWidth: 260, fontSize: 10 }}>
                              {ch.hex_sample || "—"}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </>
              )}

              {researchMode && info.unknown_columns_detail && info.unknown_columns_detail.length > 0 && (
                <>
                  <span className="sidebar-section-header" style={{ padding: 0, color: "#fbbf24" }}>
                    {t("archInspect.unknownColSamples")}
                  </span>
                  <div className="kv-card" style={{ display: "flex", flexDirection: "column", gap: 6, padding: 10 }}>
                    {info.unknown_columns_detail.map((uc, i) => (
                      <div key={i} style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                        <span className="mono" style={{ fontSize: 11, color: "#fbbf24" }}>
                          hash={uc.hash} · count={uc.value_count} · stride={uc.stride} · trailer={uc.is_trailer ? "1" : "0"}
                        </span>
                        <pre className="mono" style={{ margin: 0, fontSize: 10, padding: 6, background: "var(--bg)", borderRadius: 4, overflowX: "auto" }}>
                          {uc.hex_sample || "—"}
                        </pre>
                      </div>
                    ))}
                  </div>
                </>
              )}
            </>
          ) : null}
        </div>

        <div className="modal-footer">
          <button type="button" className="btn btn-primary" onClick={onClose}>
            {t("common.close")}
          </button>
        </div>
      </div>
    </div>
  );
};
