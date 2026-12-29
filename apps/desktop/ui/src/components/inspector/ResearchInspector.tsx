import React, { useState } from "react";
import { AlertTriangle, ChevronDown, ChevronRight, FlaskConical, ShieldAlert } from "lucide-react";
import { useI18n } from "../../i18n";
import type { ResearchReport } from "../../types/vicevi";
import { formatBytes } from "../../utils/format";

interface ResearchInspectorProps {
  report: ResearchReport | null;
  loading: boolean;
  error: string | null;
}

export const ResearchInspector: React.FC<ResearchInspectorProps> = ({
  report,
  loading,
  error,
}) => {
  const { t, locale } = useI18n();
  const [collapsed, setCollapsed] = useState<Record<number, boolean>>({});

  if (loading) {
    return (
      <div className="empty-state" style={{ padding: 24 }}>
        <FlaskConical size={20} color="var(--amber)" />
        <p className="muted">{t("research.loading")}</p>
      </div>
    );
  }

  if (error) {
    return (
      <div className="empty-state" style={{ padding: 24 }}>
        <AlertTriangle size={20} color="var(--red)" />
        <p style={{ color: "var(--red)", fontSize: 12 }}>{error}</p>
      </div>
    );
  }

  if (!report) {
    return (
      <div className="empty-state" style={{ padding: 24 }}>
        <FlaskConical size={20} color="var(--amber)" />
        <p className="muted">{t("research.selectHint")}</p>
      </div>
    );
  }

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 10, padding: 12 }}>
      <div
        role="note"
        style={{
          display: "flex",
          gap: 8,
          alignItems: "center",
          padding: "8px 10px",
          borderRadius: 6,
          background: "rgba(245, 158, 11, 0.12)",
          border: "1px solid rgba(245, 158, 11, 0.45)",
          color: "#fbbf24",
          fontSize: 11.5,
        }}
      >
        <ShieldAlert size={14} style={{ flexShrink: 0 }} />
        <span>{t("research.readOnlyBanner")}</span>
      </div>

      <div
        style={{
          display: "grid",
          gridTemplateColumns: "1fr 1fr",
          gap: 6,
          fontSize: 11.5,
          background: "var(--surface-2)",
          border: "1px solid var(--border)",
          borderRadius: 6,
          padding: 10,
        }}
      >
        <div>
          <span className="muted">{t("research.format")}: </span>
          <strong>{report.format_id}</strong>
        </div>
        <div>
          <span className="muted">{t("research.confidence")}: </span>
          <span className="pill pill-amber pill-mono" style={{ fontSize: 10 }}>
            {report.confidence}
          </span>
        </div>
        <div>
          <span className="muted">{t("research.size")}: </span>
          <span className="mono">{formatBytes(report.byte_len, locale)}</span>
        </div>
        <div>
          <span className="muted">{t("research.entropy")}: </span>
          <span className="mono">{report.entropy.toFixed(2)} b/B</span>
        </div>
        <div style={{ gridColumn: "1 / -1" }}>
          <span className="muted">{t("research.magic")}: </span>
          <span className="mono" style={{ fontSize: 10.5 }}>
            {report.magic_hex || "—"}
          </span>
        </div>
      </div>

      {report.warnings.length > 0 && (
        <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
          {report.warnings.map((w, i) => (
            <div
              key={i}
              style={{
                fontSize: 11,
                color: "#fbbf24",
                background: "rgba(245, 158, 11, 0.08)",
                border: "1px solid rgba(245, 158, 11, 0.25)",
                borderRadius: 4,
                padding: "4px 8px",
              }}
            >
              {w}
            </div>
          ))}
        </div>
      )}

      {report.sections.map((sec, idx) => {
        const isCollapsed = Boolean(collapsed[idx]);
        return (
          <div
            key={`${sec.title}-${idx}`}
            style={{
              border: "1px solid var(--border)",
              borderRadius: 6,
              background: "var(--surface-2)",
              overflow: "hidden",
            }}
          >
            <button
              type="button"
              onClick={() => setCollapsed((prev) => ({ ...prev, [idx]: !prev[idx] }))}
              style={{
                width: "100%",
                display: "flex",
                alignItems: "center",
                gap: 6,
                padding: "7px 10px",
                background: "transparent",
                border: "none",
                color: "var(--text)",
                fontSize: 12,
                textAlign: "left",
                cursor: "pointer",
              }}
            >
              {isCollapsed ? <ChevronRight size={13} /> : <ChevronDown size={13} />}
              <strong style={{ fontSize: 11.5 }}>{sec.title}</strong>
              <span className="muted mono truncate" style={{ fontSize: 10.5, marginLeft: "auto" }}>
                {sec.summary}
              </span>
            </button>
            {!isCollapsed && (
              <div style={{ padding: "6px 10px 10px", borderTop: "1px solid var(--border)" }}>
                <div style={{ display: "flex", flexDirection: "column", gap: 3, fontSize: 11 }}>
                  {sec.fields.map((f, fi) => (
                    <div key={fi} style={{ display: "flex", justifyContent: "space-between", gap: 10 }}>
                      <span className="muted">{f.label}</span>
                      <span className="mono" style={{ textAlign: "right", wordBreak: "break-all" }}>
                        {f.value}
                      </span>
                    </div>
                  ))}
                </div>
                {sec.hex_sample && (
                  <pre
                    className="mono"
                    style={{
                      marginTop: 8,
                      padding: 8,
                      borderRadius: 4,
                      background: "var(--bg)",
                      border: "1px solid var(--border)",
                      fontSize: 10,
                      overflowX: "auto",
                      whiteSpace: "pre-wrap",
                      wordBreak: "break-word",
                    }}
                  >
                    {sec.hex_sample}
                  </pre>
                )}
              </div>
            )}
          </div>
        );
      })}

      {report.raw_strings.length > 0 && (
        <div
          style={{
            border: "1px solid var(--border)",
            borderRadius: 6,
            padding: 10,
            background: "var(--surface-2)",
          }}
        >
          <div style={{ fontSize: 11.5, fontWeight: 600, marginBottom: 6 }}>
            {t("research.strings")} ({report.raw_strings.length})
          </div>
          <div
            className="mono"
            style={{
              display: "flex",
              flexWrap: "wrap",
              gap: 4,
              maxHeight: 160,
              overflowY: "auto",
              fontSize: 10,
            }}
          >
            {report.raw_strings.map((s, idx) => (
              <span
                key={idx}
                style={{
                  padding: "2px 6px",
                  borderRadius: 3,
                  background: "var(--bg)",
                  border: "1px solid var(--border)",
                }}
              >
                {s}
              </span>
            ))}
          </div>
        </div>
      )}
    </div>
  );
};
