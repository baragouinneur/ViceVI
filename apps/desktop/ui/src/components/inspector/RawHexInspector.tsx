import React, { useState } from "react";
import { AlertTriangle, ChevronLeft, ChevronRight, Copy, Check, Upload } from "lucide-react";
import { pickFileDialog } from "../../api/dialogs";
import { useI18n } from "../../i18n";
import type { RawInspection } from "../../types/vicevi";
import { formatBytes } from "../../utils/format";

interface RawHexInspectorProps {
  info: RawInspection;
  onPageHex: (newOffset: number) => void;
  onReplaceRawBin?: (binFilePath: string) => Promise<void>;
}

export const RawHexInspector: React.FC<RawHexInspectorProps> = ({
  info,
  onPageHex,
  onReplaceRawBin,
}) => {
  const { t, locale } = useI18n();
  const [copied, setCopied] = useState(false);
  const [replacing, setReplacing] = useState(false);

  const entropyPct = Math.min(100, Math.max(0, (info.entropy_bits_per_byte / 8) * 100));
  const entropyColor =
    info.entropy_bits_per_byte >= 7.2
      ? "var(--red)"
      : info.entropy_bits_per_byte >= 5.5
        ? "var(--amber)"
        : "var(--green)";

  const copySha = () => {
    navigator.clipboard
      ?.writeText(info.sha256)
      .then(() => {
        setCopied(true);
        window.setTimeout(() => setCopied(false), 1200);
      })
      .catch(() => {});
  };

  const handleReplace = async () => {
    if (!onReplaceRawBin) return;
    const file = await pickFileDialog(t("raw.stageReplace"), [
      { name: "Binary / Raw Files", extensions: ["bin", "dat", "raw", "*"] },
    ]);
    if (!file) return;
    setReplacing(true);
    try {
      await onReplaceRawBin(file);
    } finally {
      setReplacing(false);
    }
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
      <div className="alert-banner alert-amber" style={{ padding: "8px 10px", fontSize: 11.5 }}>
        <div style={{ display: "flex", alignItems: "flex-start", gap: 7 }}>
          <AlertTriangle size={14} color="var(--amber)" style={{ flexShrink: 0, marginTop: 1 }} />
          <span>{info.reason}</span>
        </div>
      </div>

      <div className="kv-card">
        <div className="kv-row">
          <span className="kv-key">{t("raw.magic")}</span>
          <span className="kv-val mono" style={{ fontSize: 11 }}>
            {info.magic_ascii || "—"} ({info.magic_hex.slice(0, 14)})
          </span>
        </div>
        <div className="kv-row">
          <span className="kv-key">SHA-256</span>
          <button
            type="button"
            className="mono"
            style={{ display: "inline-flex", alignItems: "center", gap: 4, fontSize: 10.5, color: "var(--text)" }}
            onClick={copySha}
            title={info.sha256}
          >
            <span>{info.sha256.slice(0, 14)}…</span>
            {copied ? <Check size={11} color="var(--green)" /> : <Copy size={11} color="var(--muted)" />}
          </button>
        </div>
        <div className="kv-row" style={{ flexDirection: "column", alignItems: "stretch", gap: 6 }}>
          <div style={{ display: "flex", justifyContent: "space-between", fontSize: 11.5 }}>
            <span className="kv-key">{t("raw.entropy")}</span>
            <span className="mono tabular" style={{ color: entropyColor }}>
              {info.entropy_bits_per_byte.toFixed(2)} / 8.00 bits/B
            </span>
          </div>
          <div className="entropy-track">
            <div className="entropy-fill" style={{ width: `${entropyPct}%`, background: entropyColor }} />
          </div>
        </div>
      </div>

      <div className="code-box" style={{ maxHeight: 244, padding: "6px 0" }}>
        {info.hex_lines.flatMap((line, i) => {
          const m = line.match(/^([0-9a-fA-F]+)\s+((?:[0-9a-fA-F]{2}\s*){8})\s+((?:[0-9a-fA-F]{2}\s*){1,8})\s+\|(.+)\|$/);
          if (!m) {
            return [<div key={`${i}-0`} className="hex-line">{line}</div>];
          }
          const base = parseInt(m[1], 16);
          const addr1 = m[1].padStart(8, "0");
          const addr2 = (base + 8).toString(16).padStart(8, "0");
          const ascii = m[4];
          return [
            <div key={`${i}-0`} className="hex-line">
              <span style={{ color: "var(--subtle)" }}>{addr1}</span>{"  "}{m[2].trim()}{"  "}<span style={{ color: "var(--text)" }}>|{ascii.slice(0, 8)}|</span>
            </div>,
            <div key={`${i}-1`} className="hex-line">
              <span style={{ color: "var(--subtle)" }}>{addr2}</span>{"  "}{m[3].trim()}{"  "}<span style={{ color: "var(--text)" }}>|{ascii.slice(8)}|</span>
            </div>,
          ];
        })}
      </div>

      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", fontSize: 11 }}>
        <button
          type="button"
          className="btn btn-secondary btn-sm"
          disabled={info.page_offset <= 0}
          onClick={() => onPageHex(Math.max(0, info.page_offset - info.page_len))}
        >
          <ChevronLeft size={12} /> {t("common.prev")}
        </button>
        <span className="mono tabular" style={{ color: "var(--muted)" }}>
          0x{info.page_offset.toString(16)} / {formatBytes(info.total_size, locale)}
        </span>
        <button
          type="button"
          className="btn btn-secondary btn-sm"
          disabled={info.page_offset + info.page_len >= info.total_size}
          onClick={() => onPageHex(info.page_offset + info.page_len)}
        >
          {t("common.next")} <ChevronRight size={12} />
        </button>
      </div>

      {onReplaceRawBin && (
        <div className="dropzone-hint">
          <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
            <span style={{ fontSize: 11.5, color: "var(--muted)" }}>{t("raw.stageReplace")}</span>
            <button
              type="button"
              className="btn btn-secondary btn-sm"
              disabled={replacing}
              onClick={handleReplace}
            >
              <Upload size={12} />
              <span>{replacing ? t("tex.staging") : t("raw.replaceBin")}</span>
            </button>
          </div>
        </div>
      )}
    </div>
  );
};
