import React, { useState } from "react";
import { Download, Play, Search, Square, X } from "lucide-react";
import { saveFileDialog } from "../api/dialogs";
import { viceviApi } from "../api/vicevi";
import { useI18n } from "../i18n";
import type { HarvestProgress } from "../types/vicevi";
import { formatBytes } from "../utils/format";

interface HarvestModalProps {
  open: boolean;
  profileId: string;
  progress: HarvestProgress | null;
  onProgressUpdate: (p: HarvestProgress) => void;
  onClose: () => void;
  onToast: (kind: "success" | "error" | "warn", text: string) => void;
}

export const HarvestModal: React.FC<HarvestModalProps> = ({
  open,
  profileId,
  progress,
  onProgressUpdate,
  onClose,
  onToast,
}) => {
  const { t, locale } = useI18n();
  const [scanExe, setScanExe] = useState(true);
  const [scanArchives, setScanArchives] = useState(true);
  const [busy, setBusy] = useState(false);

  if (!open) return null;

  const isRunning = Boolean(
    busy || (progress && !progress.finished && progress.phase !== "idle" && progress.phase !== "")
  );

  const pct =
    progress && progress.sources_total > 0
      ? Math.min(100, Math.round((progress.sources_scanned / progress.sources_total) * 100))
      : progress?.finished
        ? 100
        : 0;

  const handleStart = async () => {
    if (!scanExe && !scanArchives) {
      onToast("warn", t("harvest.selectSource"));
      return;
    }
    setBusy(true);
    try {
      const initial = await viceviApi.startHarvest(profileId, scanExe, scanArchives);
      onProgressUpdate(initial);
    } catch (err) {
      onToast("error", `${t("harvest.failed")} ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleCancel = async () => {
    try {
      await viceviApi.cancelHarvest(profileId);
    } catch (err) {
      onToast("error", String(err));
    }
  };

  const handleExport = async (asTsv: boolean) => {
    try {
      const ext = asTsv ? "tsv" : "txt";
      const dest = await saveFileDialog(
        asTsv ? t("harvest.exportTsv") : t("harvest.exportTxt"),
        `vicevi_harvested.${ext}`,
        [{ name: asTsv ? "TSV Dictionary" : "TXT Dictionary", extensions: [ext] }]
      );
      if (!dest) return;
      const count = await viceviApi.exportHarvestedDictionary(profileId, dest, asTsv);
      onToast("success", `${t("harvest.exported")} (${count})`);
    } catch (err) {
      onToast("error", `${t("harvest.exportFailed")} ${String(err)}`);
    }
  };

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label={t("harvest.title")}>
      <div className="modal-card" style={{ width: 520, maxWidth: "94vw" }}>
        <div className="modal-header">
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <Search size={16} color="var(--accent)" />
            <h3 style={{ margin: 0 }}>{t("harvest.title")}</h3>
          </div>
          <button type="button" className="icon-btn" onClick={onClose} aria-label={t("common.close")}>
            <X size={15} />
          </button>
        </div>

        <div className="modal-body" style={{ display: "flex", flexDirection: "column", gap: 14 }}>
          <p className="muted" style={{ margin: 0, fontSize: 12 }}>
            {t("harvest.desc")}
          </p>

          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            <label style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12.5 }}>
              <input
                type="checkbox"
                checked={scanExe}
                disabled={isRunning}
                onChange={(e) => setScanExe(e.target.checked)}
              />
              <span>{t("harvest.scanExe")}</span>
            </label>
            <label style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12.5 }}>
              <input
                type="checkbox"
                checked={scanArchives}
                disabled={isRunning}
                onChange={(e) => setScanArchives(e.target.checked)}
              />
              <span>{t("harvest.scanArchives")}</span>
            </label>
          </div>

          {progress && (
            <div
              style={{
                border: "1px solid var(--border)",
                borderRadius: 6,
                padding: 12,
                background: "var(--surface-2)",
                display: "flex",
                flexDirection: "column",
                gap: 8,
              }}
            >
              <div style={{ display: "flex", justifyContent: "space-between", fontSize: 11.5 }}>
                <span>
                  {t("harvest.phase")}: <strong className="mono">{progress.phase}</strong>
                </span>
                <span className="mono">{pct}%</span>
              </div>
              <div className="progress-track" style={{ width: "100%", height: 6 }}>
                <div className="progress-fill" style={{ width: `${pct}%` }} />
              </div>
              {progress.current_source && (
                <div className="muted mono truncate" style={{ fontSize: 10.5 }}>
                  {progress.current_source}
                </div>
              )}
              <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 6, fontSize: 11.5 }}>
                <div>
                  <span className="muted">{t("harvest.sources")}: </span>
                  <span className="mono">
                    {progress.sources_scanned}/{progress.sources_total}
                  </span>
                </div>
                <div>
                  <span className="muted">{t("harvest.bytes")}: </span>
                  <span className="mono">{formatBytes(progress.bytes_scanned, locale)}</span>
                </div>
                <div>
                  <span className="muted">{t("harvest.discovered")}: </span>
                  <strong className="mono">{progress.names_discovered}</strong>
                </div>
                <div>
                  <span className="muted">{t("harvest.updated")}: </span>
                  <strong className="mono">{progress.entries_updated}</strong>
                </div>
                {progress.psin_hashes_resolved !== undefined && (
                  <div style={{ gridColumn: "1 / -1" }}>
                    <span className="muted">{t("harvest.psinResolved")}: </span>
                    <strong className="mono">{progress.psin_hashes_resolved}</strong>
                  </div>
                )}
              </div>
              {progress.error && (
                <div style={{ color: "var(--red)", fontSize: 11 }}>{progress.error}</div>
              )}
            </div>
          )}

          <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
            <button
              type="button"
              className="btn btn-primary"
              disabled={isRunning}
              onClick={() => void handleStart()}
            >
              <Play size={13} />
              {t("harvest.start")}
            </button>
            <button
              type="button"
              className="btn"
              disabled={!isRunning}
              onClick={() => void handleCancel()}
            >
              <Square size={13} />
              {t("harvest.cancel")}
            </button>
            <div style={{ marginLeft: "auto", display: "flex", gap: 6 }}>
              <button
                type="button"
                className="btn"
                disabled={isRunning}
                onClick={() => void handleExport(false)}
              >
                <Download size={13} />
                {t("harvest.exportTxt")}
              </button>
              <button
                type="button"
                className="btn"
                disabled={isRunning}
                onClick={() => void handleExport(true)}
              >
                <Download size={13} />
                {t("harvest.exportTsv")}
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
