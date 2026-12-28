import React, { useEffect, useMemo, useState } from "react";
import { AlertTriangle, Check, Edit3, Lock } from "lucide-react";
import { useI18n } from "../../i18n";
import { computeLineDiff } from "../../utils/format";

const PREVIEW_LINE_LIMIT = 200;

interface TextMetadataInspectorProps {
  language: string;
  content: string;
  editable: boolean;
  editMode: boolean;
  warnings?: string[];
  onStageEdit: (newText: string) => Promise<void>;
}

function renderHighlightedLine(line: string, language: string): React.ReactNode {
  if (language === "xml") {
    const parts = line.split(/(<[^>]+>)/g);
    return parts.map((part, idx) => {
      if (part.startsWith("<") && part.endsWith(">")) {
        return (
          <span key={idx} className="xml-tag">
            {part}
          </span>
        );
      }
      return <span key={idx}>{part}</span>;
    });
  }
  if (language === "json") {
    const m = line.match(/^(\s*)("[^"]+")(\s*:\s*)(.*)$/);
    if (m) {
      const val = m[4];
      const isStr = val.trimStart().startsWith('"');
      const isNum = /^-?\d/.test(val.trimStart());
      return (
        <>
          <span>{m[1]}</span>
          <span className="json-key">{m[2]}</span>
          <span>{m[3]}</span>
          <span className={isStr ? "xml-str" : isNum ? "json-num" : ""}>{val}</span>
        </>
      );
    }
  }
  return line;
}

export const TextMetadataInspector: React.FC<TextMetadataInspectorProps> = ({
  language,
  content,
  editable,
  editMode,
  warnings,
  onStageEdit,
}) => {
  const { t } = useI18n();
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(content);
  const [busy, setBusy] = useState(false);
  const [showAll, setShowAll] = useState(false);

  useEffect(() => {
    setDraft(content);
    setEditing(false);
    setShowAll(false);
  }, [content]);

  const lines = useMemo(() => content.split(/\r?\n/), [content]);
  const diff = useMemo(() => computeLineDiff(content, draft), [content, draft]);
  const canEdit = editable && editMode;
  const isTruncated = lines.length > PREVIEW_LINE_LIMIT;
  const displayedLines = showAll ? lines : lines.slice(0, PREVIEW_LINE_LIMIT);

  const handleStage = async () => {
    setBusy(true);
    try {
      await onStageEdit(draft);
      setEditing(false);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
      {!editable && (
        <div className="alert-banner alert-amber" style={{ padding: "8px 10px", fontSize: 11.5 }}>
          <div style={{ display: "flex", alignItems: "center", gap: 7 }}>
            <Lock size={13} color="var(--amber)" style={{ flexShrink: 0 }} />
            <span>{warnings?.[0] ?? t("text.readOnly")}</span>
          </div>
        </div>
      )}

      {editable && !editMode && (
        <div className="alert-banner alert-amber" style={{ padding: "7px 10px", fontSize: 11.5 }}>
          <div style={{ display: "flex", alignItems: "center", gap: 7 }}>
            <AlertTriangle size={13} color="var(--amber)" style={{ flexShrink: 0 }} />
            <span>{t("text.enableEdit")}</span>
          </div>
        </div>
      )}

      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
        <span className="pill pill-neutral pill-mono">
          {language.toUpperCase()} · {lines.length} {t("text.lines")}
        </span>

        {canEdit && !editing && (
          <button type="button" className="btn btn-secondary btn-sm" onClick={() => setEditing(true)}>
            <Edit3 size={12} /> {t("text.editInSandbox")}
          </button>
        )}
        {editing && (
          <span className="mono tabular" style={{ fontSize: 11 }}>
            <span className="diff-add">+{diff.added}</span>{" "}
            <span className="diff-rem">-{diff.removed}</span>
          </span>
        )}
      </div>

      {editing ? (
        <>
          <textarea
            className="text-area mono"
            style={{ width: "100%", minHeight: 240, fontSize: 11, lineHeight: 1.5, resize: "vertical" }}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            spellCheck={false}
          />
          <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
            <button
              type="button"
              className="btn btn-secondary btn-sm"
              onClick={() => {
                setDraft(content);
                setEditing(false);
              }}
            >
              {t("common.cancel")}
            </button>
            <button
              type="button"
              className="btn btn-primary btn-sm"
              disabled={busy || draft === content}
              onClick={handleStage}
            >
              <Check size={12} /> {t("text.stageChange")}
            </button>
          </div>
        </>
      ) : (
        <>
          <div className="code-box">
            {displayedLines.map((line, idx) => (
              <div key={idx} className="code-line">
                <span className="code-ln">{idx + 1}</span>
                <span>{renderHighlightedLine(line, language)}</span>
              </div>
            ))}
          </div>
          {isTruncated && (
            <div className="alert-banner alert-amber" style={{ padding: "6px 10px", fontSize: 11 }}>
              <span>
                {showAll
                  ? `${lines.length} ${t("text.lines")}`
                  : `${t("text.truncatedNotice")} ${lines.length}`}
              </span>
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                onClick={() => setShowAll((v) => !v)}
              >
                {showAll ? t("text.collapse") : t("text.showAll")}
              </button>
            </div>
          )}
        </>
      )}
    </div>
  );
};
