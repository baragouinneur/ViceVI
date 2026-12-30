import React, { useCallback, useEffect, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Copy,
  Database,
  RefreshCw,
  ShieldCheck,
  X,
  XCircle,
} from "lucide-react";
import { viceviApi } from "../api/vicevi";
import { useI18n } from "../i18n";
import type { DiagnosticStatus, RetailDiagnosticReport } from "../types/vicevi";

interface RetailDiagnosticModalProps {
  open: boolean;
  profileId: string;
  profileName: string;
  onClose: () => void;
  onLoadBcpackTables?: () => Promise<void>;
}

function statusPillClass(status: DiagnosticStatus): string {
  switch (status) {
    case "ready":
      return "pill-green";
    case "partial":
      return "pill-amber";
    case "error":
      return "pill-red";
  }
}

export const RetailDiagnosticModal: React.FC<RetailDiagnosticModalProps> = ({
  open,
  profileId,
  profileName,
  onClose,
  onLoadBcpackTables,
}) => {
  const { t } = useI18n();
  const [report, setReport] = useState<RetailDiagnosticReport | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [showSamples, setShowSamples] = useState(false);

  const runDiag = useCallback(async () => {
    setLoading(true);
    setError(null);
    setCopied(false);
    try {
      const res = await viceviApi.diagnoseRetailInstall(profileId);
      setReport(res);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, [profileId]);

  useEffect(() => {
    if (open) {
      void runDiag();
    } else {
      setCopied(false);
    }
  }, [open, runDiag]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

  const statusLabel = (s: DiagnosticStatus) => {
    if (s === "ready") return t("diag.statusReady");
    if (s === "partial") return t("diag.statusPartial");
    return t("diag.statusError");
  };

  const handleCopyJson = async () => {
    if (!report) return;
    const json = JSON.stringify(report, null, 2);
    try {
      await navigator.clipboard.writeText(json);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      // Ignore clipboard failures in restricted test/browser contexts.
    }
  };

  const displayedSamples = report
    ? [
        ...report.samples.filter((s) => !s.opened),
        ...report.samples.filter((s) => s.opened).slice(0, 25),
      ]
    : [];

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={t("diag.title")}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-card" style={{ width: 760, maxWidth: "calc(100vw - 32px)" }}>
        <div className="modal-header">
          <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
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
              }}
            >
              <Database size={15} />
            </span>
            <div>
              <strong style={{ fontSize: 15, display: "block" }}>{t("diag.title")}</strong>
              <span style={{ fontSize: 11.5, color: "var(--muted)" }}>{profileName}</span>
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

        <div className="modal-body" style={{ gap: 12, maxHeight: "70vh", overflowY: "auto" }}>
          <div className="alert-banner" style={{ fontSize: 11.5, padding: "7px 10px" }}>
            <ShieldCheck size={14} style={{ flexShrink: 0, color: "var(--green)" }} />
            <span>{t("diag.zeroKeyNotice")}</span>
          </div>

          {loading && (
            <div style={{ padding: 24, textAlign: "center", color: "var(--muted)", fontSize: 12.5 }}>
              {t("diag.running")}
            </div>
          )}

          {error && (
            <div className="alert-banner alert-red" style={{ fontSize: 12 }}>
              <XCircle size={14} style={{ flexShrink: 0 }} />
              <span>{error}</span>
            </div>
          )}

          {!loading && report && (
            <>
              <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                <span className={`pill pill-mono ${statusPillClass(report.overall_status)}`}>
                  {report.overall_status === "ready" ? (
                    <CheckCircle2 size={12} />
                  ) : report.overall_status === "partial" ? (
                    <AlertTriangle size={12} />
                  ) : (
                    <XCircle size={12} />
                  )}
                  <span>{statusLabel(report.overall_status)}</span>
                </span>
                <span className="pill pill-neutral pill-mono">{report.platform}</span>
                <span className="pill pill-neutral mono" style={{ fontSize: 11 }}>
                  {report.game_dir}
                </span>
              </div>

              <div
                style={{
                  display: "grid",
                  gridTemplateColumns: "repeat(auto-fit, minmax(210px, 1fr))",
                  gap: 10,
                }}
              >
                <div className="settings-section" style={{ padding: 11, gap: 6 }}>
                  <strong style={{ fontSize: 12.5 }}>{t("diag.exeSection")}</strong>
                  <div className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
                    {t("diag.keysCount")}: {report.executable.decrypt_key_count} dec /{" "}
                    {report.executable.encrypt_key_count} enc / {report.executable.rsa_key_count} RSA
                  </div>
                  <div className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
                    {t("diag.tableSets")}: {report.executable.candidate_table_sets} · dec{" "}
                    {report.executable.decrypt_tables_settled ? "✓" : "—"} · enc{" "}
                    {report.executable.encrypt_tables_settled ? "✓" : "—"}
                  </div>
                  {report.executable.sha256 && (
                    <div
                      className="mono truncate"
                      style={{ fontSize: 10.5, color: "var(--subtle)" }}
                      title={report.executable.sha256}
                    >
                      SHA-256: {report.executable.sha256.slice(0, 16)}…
                    </div>
                  )}
                  {report.executable.scan_error && (
                    <div style={{ fontSize: 11, color: "var(--amber)" }}>
                      {report.executable.scan_error}
                    </div>
                  )}
                </div>

                <div className="settings-section" style={{ padding: 11, gap: 6 }}>
                  <strong style={{ fontSize: 12.5 }}>{t("diag.archivesSection")}</strong>
                  <div className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
                    {report.archives_opened} / {report.archives_total} {t("diag.opened")} (
                    {report.archives_failed} {t("diag.failed")})
                  </div>
                  <div className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
                    RSA: {report.rsa_verified} ✓ / {report.rsa_failed} ✗
                  </div>
                  <div className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
                    {t("diag.zftCount")}: {report.zft_fragments_found} · CTR:{" "}
                    {report.encrypted_entries} ({report.encrypt_tables_settled ? "✓" : "—"})
                  </div>
                </div>

                <div className="settings-section" style={{ padding: 11, gap: 6 }}>
                  <strong style={{ fontSize: 12.5 }}>{t("diag.bcpackSection")}</strong>
                  <div className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
                    .ttpf: {report.ttpf_stores_found} ({report.ttpf_with_bcpack} BCPack)
                  </div>
                  <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
                    <span
                      className={`pill pill-mono ${report.bcpack.valid ? "pill-green" : report.ttpf_with_bcpack > 0 ? "pill-amber" : "pill-neutral"}`}
                    >
                      {report.bcpack.valid
                        ? t("diag.bcpackReady")
                        : report.bcpack.found
                          ? t("diag.bcpackInvalid")
                          : t("diag.bcpackMissing")}
                    </span>
                    {!report.bcpack.valid && onLoadBcpackTables && (
                      <button
                        type="button"
                        className="btn btn-secondary btn-sm"
                        onClick={async () => {
                          await onLoadBcpackTables();
                          await runDiag();
                        }}
                      >
                        {t("tex.loadBcpackBtn")}
                      </button>
                    )}
                  </div>
                  {report.bcpack.error && (
                    <div style={{ fontSize: 11, color: "var(--amber)" }}>{report.bcpack.error}</div>
                  )}
                </div>
              </div>

              {report.recommendations.length > 0 && (
                <div className="alert-banner alert-amber" style={{ flexDirection: "column", alignItems: "flex-start", gap: 4 }}>
                  <strong style={{ fontSize: 12 }}>{t("diag.recommendations")}</strong>
                  <ul style={{ margin: 0, paddingLeft: 18, fontSize: 11.5 }}>
                    {report.recommendations.map((rec, i) => (
                      <li key={i}>{rec}</li>
                    ))}
                  </ul>
                </div>
              )}

              {displayedSamples.length > 0 && (
                <div className="settings-section" style={{ padding: 10, gap: 8 }}>
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    style={{ alignSelf: "flex-start" }}
                    onClick={() => setShowSamples((v) => !v)}
                  >
                    {showSamples ? t("diag.hideSamples") : t("diag.showSamples")} (
                    {displayedSamples.length})
                  </button>
                  {showSamples && (
                    <div style={{ overflowX: "auto" }}>
                      <table style={{ width: "100%", borderCollapse: "collapse", fontSize: 11 }}>
                        <thead>
                          <tr style={{ textAlign: "left", color: "var(--muted)", borderBottom: "1px solid var(--border)" }}>
                            <th style={{ padding: "4px 6px" }}>{t("diag.colArchive")}</th>
                            <th style={{ padding: "4px 6px" }}>{t("diag.colEntries")}</th>
                            <th style={{ padding: "4px 6px" }}>TOC</th>
                            <th style={{ padding: "4px 6px" }}>RSA</th>
                            <th style={{ padding: "4px 6px" }}>.zft</th>
                          </tr>
                        </thead>
                        <tbody className="mono">
                          {displayedSamples.map((s) => (
                            <tr key={s.rel_path} style={{ borderBottom: "1px solid var(--border-subtle)" }}>
                              <td style={{ padding: "4px 6px" }} title={s.error ?? undefined}>
                                {s.opened ? "✓ " : "✗ "}
                                {s.rel_path}
                              </td>
                              <td style={{ padding: "4px 6px" }}>{s.entry_count}</td>
                              <td style={{ padding: "4px 6px" }}>
                                {s.toc_encrypted ? `CBC#${s.toc_descriptor ?? "?"}` : "plain"}
                              </td>
                              <td style={{ padding: "4px 6px" }}>{s.rsa_status}</td>
                              <td style={{ padding: "4px 6px" }}>{s.zft_count}</td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  )}
                </div>
              )}
            </>
          )}
        </div>

        <div className="modal-footer" style={{ justifyContent: "space-between" }}>
          <div style={{ display: "flex", gap: 6 }}>
            <button
              type="button"
              className="btn btn-secondary"
              disabled={loading}
              onClick={() => void runDiag()}
            >
              <RefreshCw size={13} />
              <span>{t("diag.rerun")}</span>
            </button>
            <button
              type="button"
              className="btn btn-secondary"
              disabled={!report || loading}
              onClick={() => void handleCopyJson()}
            >
              <Copy size={13} />
              <span>{copied ? t("diag.copied") : t("diag.copyJson")}</span>
            </button>
          </div>
          <button type="button" className="btn btn-primary" onClick={onClose}>
            {t("common.close")}
          </button>
        </div>
      </div>
    </div>
  );
};
