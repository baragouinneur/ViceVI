import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Check,
  ChevronDown,
  ChevronUp,
  Edit3,
  Lock,
  Replace,
  Search,
  Sparkles,
  X,
} from "lucide-react";
import { useI18n } from "../../i18n";
import type { PsinResolutionStats } from "../../types/vicevi";
import { computeLineDiff } from "../../utils/format";

const PREVIEW_LINE_LIMIT = 200;
const AUTO_EXPAND_LIMIT = 5000;
const WINDOW_RADIUS = 150;

interface TextMatch {
  start: number;
  end: number;
  line: number;
}

interface TextMetadataInspectorProps {
  language: string;
  content: string;
  editable: boolean;
  editMode: boolean;
  warnings?: string[];
  psinStats?: PsinResolutionStats | null;
  onOpenHarvester?: () => void;
  onStageEdit: (newText: string) => Promise<void>;
}

function findMatches(source: string, query: string, caseSensitive: boolean): TextMatch[] {
  if (!query) return [];
  const hay = caseSensitive ? source : source.toLowerCase();
  const needle = caseSensitive ? query : query.toLowerCase();
  const out: TextMatch[] = [];
  let pos = 0;
  let line = 0;
  let lineScan = 0;
  while (pos <= hay.length - needle.length && out.length < 5000) {
    const idx = hay.indexOf(needle, pos);
    if (idx === -1) break;
    while (lineScan < idx) {
      if (source.charCodeAt(lineScan) === 10) line += 1;
      lineScan += 1;
    }
    out.push({ start: idx, end: idx + needle.length, line });
    pos = idx + Math.max(1, needle.length);
  }
  return out;
}

function renderHighlightedLine(
  line: string,
  language: string,
  query: string,
  caseSensitive: boolean,
  lineIdx: number,
  activeLine: number | null,
  activeOccurrenceOnLine: number
): React.ReactNode {
  if (query) {
    const hay = caseSensitive ? line : line.toLowerCase();
    const needle = caseSensitive ? query : query.toLowerCase();
    const nodes: React.ReactNode[] = [];
    let cursor = 0;
    let occ = 0;
    while (cursor <= hay.length - needle.length) {
      const idx = hay.indexOf(needle, cursor);
      if (idx === -1) break;
      if (idx > cursor) {
        nodes.push(<span key={`t-${cursor}`}>{line.slice(cursor, idx)}</span>);
      }
      const isAct = activeLine === lineIdx && occ === activeOccurrenceOnLine;
      nodes.push(
        <mark key={`m-${idx}`} className={`find-match ${isAct ? "active" : ""}`}>
          {line.slice(idx, idx + needle.length)}
        </mark>
      );
      occ += 1;
      cursor = idx + Math.max(1, needle.length);
    }
    if (nodes.length > 0) {
      if (cursor < line.length) {
        nodes.push(<span key="tail">{line.slice(cursor)}</span>);
      }
      return nodes;
    }
  }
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
  psinStats = null,
  onOpenHarvester,
  onStageEdit,
}) => {
  const { t } = useI18n();
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(content);
  const [busy, setBusy] = useState(false);
  const [showAll, setShowAll] = useState(false);

  const [findOpen, setFindOpen] = useState(false);
  const [replaceOpen, setReplaceOpen] = useState(false);
  const [findQuery, setFindQuery] = useState("");
  const [replaceValue, setReplaceValue] = useState("");
  const [caseSensitive, setCaseSensitive] = useState(false);
  const [activeMatchIdx, setActiveMatchIdx] = useState(0);

  const rootRef = useRef<HTMLDivElement>(null);
  const findInputRef = useRef<HTMLInputElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const activeLineRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setDraft(content);
    setEditing(false);
    setShowAll(false);
    setActiveMatchIdx(0);
  }, [content]);

  const lines = useMemo(() => content.split(/\r?\n/), [content]);
  const diff = useMemo(() => computeLineDiff(content, draft), [content, draft]);
  const canEdit = editable && editMode;
  const searchSource = editing ? draft : content;

  const matches = useMemo(
    () => (findOpen && findQuery ? findMatches(searchSource, findQuery, caseSensitive) : []),
    [findOpen, findQuery, searchSource, caseSensitive]
  );
  const clampedMatchIdx = matches.length > 0 ? activeMatchIdx % matches.length : 0;
  const activeMatch = matches[clampedMatchIdx] ?? null;

  // Count which occurrence within its line the active match corresponds to.
  const activeOccurrenceOnLine = useMemo(() => {
    if (!activeMatch) return 0;
    let count = 0;
    for (let i = 0; i < clampedMatchIdx; i += 1) {
      if (matches[i].line === activeMatch.line) count += 1;
    }
    return count;
  }, [activeMatch, clampedMatchIdx, matches]);

  useEffect(() => {
    setActiveMatchIdx(0);
  }, [findQuery, caseSensitive]);

  // Auto-expand <= 5000 lines when searching, or window around active match for huge files.
  useEffect(() => {
    if (!editing && findOpen && activeMatch) {
      if (lines.length <= AUTO_EXPAND_LIMIT && lines.length > PREVIEW_LINE_LIMIT) {
        setShowAll(true);
      }
      activeLineRef.current?.scrollIntoView?.({ block: "center" });
    }
  }, [editing, findOpen, activeMatch, lines.length]);

  useEffect(() => {
    if (editing && findOpen && activeMatch && textareaRef.current) {
      textareaRef.current.focus();
      textareaRef.current.setSelectionRange(activeMatch.start, activeMatch.end);
    }
  }, [editing, findOpen, activeMatch, clampedMatchIdx]);

  const isWindowed =
    !showAll && !editing && findOpen && Boolean(activeMatch) && lines.length > AUTO_EXPAND_LIMIT;
  const windowStart = isWindowed
    ? Math.max(0, (activeMatch?.line ?? 0) - WINDOW_RADIUS)
    : 0;
  const windowEnd = isWindowed
    ? Math.min(lines.length, (activeMatch?.line ?? 0) + WINDOW_RADIUS)
    : showAll
      ? lines.length
      : Math.min(lines.length, PREVIEW_LINE_LIMIT);
  const displayedLines = lines.slice(windowStart, windowEnd);
  const isTruncated = lines.length > PREVIEW_LINE_LIMIT;

  const openFind = (withReplace: boolean) => {
    setFindOpen(true);
    if (withReplace && canEdit) {
      setReplaceOpen(true);
      setEditing(true);
    } else {
      setReplaceOpen(withReplace && canEdit);
    }
    window.setTimeout(() => findInputRef.current?.focus(), 0);
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
      e.preventDefault();
      e.stopPropagation();
      openFind(false);
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "h") {
      e.preventDefault();
      e.stopPropagation();
      openFind(true);
    } else if (e.key === "Escape" && findOpen) {
      e.preventDefault();
      e.stopPropagation();
      setFindOpen(false);
      setReplaceOpen(false);
    }
  };

  const handleStepMatch = (delta: number) => {
    if (matches.length === 0) return;
    setActiveMatchIdx((prev) => (prev + delta + matches.length) % matches.length);
  };

  const handleReplaceOne = () => {
    if (!editing || !activeMatch || !findQuery) return;
    const next =
      draft.slice(0, activeMatch.start) + replaceValue + draft.slice(activeMatch.end);
    setDraft(next);
  };

  const handleReplaceAll = () => {
    if (!editing || !findQuery || matches.length === 0) return;
    if (caseSensitive) {
      setDraft(draft.split(findQuery).join(replaceValue));
    } else {
      const escaped = findQuery.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      setDraft(draft.replace(new RegExp(escaped, "gi"), () => replaceValue));
    }
    setActiveMatchIdx(0);
  };

  const handleStage = async () => {
    setBusy(true);
    try {
      await onStageEdit(draft);
      setEditing(false);
    } finally {
      setBusy(false);
    }
  };

  const unresolvedPsin = psinStats ? Math.max(0, psinStats.total_hashes - psinStats.resolved_hashes) : 0;

  return (
    <div
      ref={rootRef}
      tabIndex={-1}
      onKeyDown={handleKeyDown}
      style={{ display: "flex", flexDirection: "column", gap: 10, outline: "none" }}
    >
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

      {psinStats && (
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 6, flexWrap: "wrap" }}>
          <div style={{ display: "inline-flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
            <span className={`pill pill-mono ${unresolvedPsin === 0 ? "pill-green" : "pill-amber"}`}>
              {t("psin.hashesResolved")}: {psinStats.resolved_hashes}/{psinStats.total_hashes}
            </span>
            {psinStats.auto_harvested_now > 0 && (
              <span className="pill pill-accent pill-mono">
                +{psinStats.auto_harvested_now} {t("psin.autoHarvested")}
              </span>
            )}
          </div>
          {unresolvedPsin > 0 && onOpenHarvester && (
            <button type="button" className="btn btn-secondary btn-sm" onClick={onOpenHarvester}>
              <Sparkles size={11} /> {t("psin.runHarvester")}
            </button>
          )}
        </div>
      )}

      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8, flexWrap: "wrap" }}>
        <span className="pill pill-neutral pill-mono">
          {language.toUpperCase()} · {lines.length} {t("text.lines")}
        </span>

        <div style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
          <button
            type="button"
            className={`btn btn-sm ${findOpen ? "btn-primary" : "btn-secondary"}`}
            title={t("find.toggle")}
            aria-label={t("find.toggle")}
            onClick={() => {
              if (findOpen) {
                setFindOpen(false);
                setReplaceOpen(false);
              } else {
                openFind(false);
              }
            }}
          >
            <Search size={12} />
          </button>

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
      </div>

      {findOpen && (
        <div className="find-replace-bar" role="region" aria-label={t("find.toggle")}>
          <div style={{ display: "flex", alignItems: "center", gap: 4 }}>
            <input
              ref={findInputRef}
              className="text-input mono"
              style={{ flex: 1, padding: "4px 7px", fontSize: 11.5 }}
              placeholder={t("find.placeholder")}
              value={findQuery}
              onChange={(e) => setFindQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  handleStepMatch(e.shiftKey ? -1 : 1);
                }
              }}
            />
            <button
              type="button"
              className={`btn btn-sm ${caseSensitive ? "btn-primary" : "btn-secondary"}`}
              title={t("find.caseSensitive")}
              aria-label={t("find.caseSensitive")}
              onClick={() => setCaseSensitive((v) => !v)}
            >
              Aa
            </button>
            <span className="mono tabular" style={{ fontSize: 10.5, color: "var(--muted)", minWidth: 44, textAlign: "center" }}>
              {matches.length > 0 ? `${clampedMatchIdx + 1}/${matches.length}` : "0"}
            </span>
            <button
              type="button"
              className="btn-icon btn-icon-sm"
              title={t("find.prev")}
              aria-label={t("find.prev")}
              disabled={matches.length === 0}
              onClick={() => handleStepMatch(-1)}
            >
              <ChevronUp size={12} />
            </button>
            <button
              type="button"
              className="btn-icon btn-icon-sm"
              title={t("find.next")}
              aria-label={t("find.next")}
              disabled={matches.length === 0}
              onClick={() => handleStepMatch(1)}
            >
              <ChevronDown size={12} />
            </button>
            {canEdit && (
              <button
                type="button"
                className={`btn-icon btn-icon-sm ${replaceOpen ? "active" : ""}`}
                title={t("find.replacePlaceholder")}
                aria-label={t("find.replacePlaceholder")}
                onClick={() => {
                  setReplaceOpen((v) => !v);
                  if (!editing) setEditing(true);
                }}
              >
                <Replace size={12} />
              </button>
            )}
            <button
              type="button"
              className="btn-icon btn-icon-sm"
              title={t("common.close")}
              aria-label={t("common.close")}
              onClick={() => {
                setFindOpen(false);
                setReplaceOpen(false);
              }}
            >
              <X size={12} />
            </button>
          </div>
          {replaceOpen && editing && (
            <div style={{ display: "flex", alignItems: "center", gap: 4 }}>
              <input
                className="text-input mono"
                style={{ flex: 1, padding: "4px 7px", fontSize: 11.5 }}
                placeholder={t("find.replacePlaceholder")}
                value={replaceValue}
                onChange={(e) => setReplaceValue(e.target.value)}
              />
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                disabled={matches.length === 0}
                onClick={handleReplaceOne}
              >
                {t("find.replace")}
              </button>
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                disabled={matches.length === 0}
                onClick={handleReplaceAll}
              >
                {t("find.replaceAll")}
              </button>
            </div>
          )}
        </div>
      )}

      {editing ? (
        <>
          <textarea
            ref={textareaRef}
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
            {displayedLines.map((line, i) => {
              const absIdx = windowStart + i;
              const isActLine = activeMatch?.line === absIdx;
              return (
                <div
                  key={absIdx}
                  ref={isActLine ? activeLineRef : undefined}
                  className="code-line"
                >
                  <span className="code-ln">{absIdx + 1}</span>
                  <span>
                    {renderHighlightedLine(
                      line,
                      language,
                      findOpen ? findQuery : "",
                      caseSensitive,
                      absIdx,
                      activeMatch?.line ?? null,
                      activeOccurrenceOnLine
                    )}
                  </span>
                </div>
              );
            })}
          </div>
          {isTruncated && (
            <div className="alert-banner alert-amber" style={{ padding: "6px 10px", fontSize: 11 }}>
              <span>
                {showAll
                  ? `${lines.length} ${t("text.lines")}`
                  : isWindowed
                    ? `${windowStart + 1}–${windowEnd} / ${lines.length}`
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
