import React, { useEffect, useMemo, useRef, useState } from "react";
import { Check, ChevronDown, ChevronUp, Replace, Search, X } from "lucide-react";
import { useI18n } from "../../i18n";
import type { TextTableEntry } from "../../types/vicevi";

const TABLE_ROW_LIMIT = 200;

interface TextTableInspectorProps {
  entries: TextTableEntry[];
  groups: number;
  stringPages: number;
  editMode: boolean;
  onStageJson: (newJson: string) => Promise<void>;
}

export const TextTableInspector: React.FC<TextTableInspectorProps> = ({
  entries,
  groups,
  stringPages,
  editMode,
  onStageJson,
}) => {
  const { t } = useI18n();
  const [filter, setFilter] = useState("");
  const [caseSensitive, setCaseSensitive] = useState(false);
  const [replaceOpen, setReplaceOpen] = useState(false);
  const [replaceValue, setReplaceValue] = useState("");
  const [activeMatchIdx, setActiveMatchIdx] = useState(0);
  const [showAll, setShowAll] = useState(false);
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const findInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    setDrafts({});
    setFilter("");
    setActiveMatchIdx(0);
    setShowAll(false);
    setReplaceOpen(false);
  }, [entries]);

  const filtered = useMemo(() => {
    const q = filter;
    if (!q.trim()) return entries;
    const needle = caseSensitive ? q : q.toLowerCase();
    return entries.filter((e) => {
      const val = drafts[e.hash_hex] ?? e.text;
      const hayHash = caseSensitive ? e.hash_hex : e.hash_hex.toLowerCase();
      const hayText = caseSensitive ? val : val.toLowerCase();
      return hayHash.includes(needle) || hayText.includes(needle);
    });
  }, [entries, filter, drafts, caseSensitive]);

  const clampedIdx = filtered.length > 0 ? activeMatchIdx % filtered.length : 0;
  const activeEntry = filter.trim() ? filtered[clampedIdx] ?? null : null;
  const displayed = showAll ? filtered : filtered.slice(0, TABLE_ROW_LIMIT);
  const isTruncated = filtered.length > TABLE_ROW_LIMIT;

  useEffect(() => {
    setActiveMatchIdx(0);
  }, [filter, caseSensitive]);

  const dirtyCount = Object.keys(drafts).length;

  const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
      e.preventDefault();
      e.stopPropagation();
      findInputRef.current?.focus();
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "h" && editMode) {
      e.preventDefault();
      e.stopPropagation();
      setReplaceOpen(true);
      findInputRef.current?.focus();
    } else if (e.key === "Escape" && (replaceOpen || filter)) {
      e.preventDefault();
      e.stopPropagation();
      setReplaceOpen(false);
      setFilter("");
    }
  };

  const replaceInString = (src: string, needle: string, replacement: string): string => {
    if (!needle) return src;
    if (caseSensitive) return src.split(needle).join(replacement);
    const escaped = needle.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    return src.replace(new RegExp(escaped, "gi"), () => replacement);
  };

  const handleReplaceActive = () => {
    if (!editMode || !activeEntry || !filter) return;
    const cur = drafts[activeEntry.hash_hex] ?? activeEntry.text;
    const next = replaceInString(cur, filter, replaceValue);
    if (next !== cur) {
      setDrafts((prev) => ({ ...prev, [activeEntry.hash_hex]: next }));
    }
  };

  const handleReplaceAll = () => {
    if (!editMode || !filter) return;
    setDrafts((prev) => {
      const next = { ...prev };
      for (const item of filtered) {
        const cur = prev[item.hash_hex] ?? item.text;
        const updated = replaceInString(cur, filter, replaceValue);
        if (updated !== cur) next[item.hash_hex] = updated;
      }
      return next;
    });
  };

  const handleStage = async () => {
    setBusy(true);
    try {
      const updated = entries.map((e) => ({
        hash_hex: e.hash_hex,
        text: drafts[e.hash_hex] ?? e.text,
      }));
      await onStageJson(JSON.stringify({ groups, string_pages: stringPages, entries: updated }, null, 2));
      setDrafts({});
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      tabIndex={-1}
      onKeyDown={handleKeyDown}
      style={{ display: "flex", flexDirection: "column", gap: 10, outline: "none" }}
    >
      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
        <span className="pill pill-neutral pill-mono">
          {entries.length} {t("gxt.keys")} · {groups} {t("gxt.groups")} · {stringPages} {t("gxt.pages")}
        </span>
        {editMode && dirtyCount > 0 && (
          <button type="button" className="btn btn-primary btn-sm" disabled={busy} onClick={handleStage}>
            <Check size={12} /> {t("gxt.stage")} ({dirtyCount})
          </button>
        )}
      </div>

      <div className="find-replace-bar">
        <div style={{ display: "flex", alignItems: "center", gap: 4 }}>
          <Search size={13} color="var(--muted)" style={{ flexShrink: 0 }} />
          <input
            ref={findInputRef}
            className="text-input"
            style={{ flex: 1, padding: "4px 7px", fontSize: 11.5 }}
            placeholder={t("gxt.filterPlaceholder")}
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && filtered.length > 0) {
                e.preventDefault();
                setActiveMatchIdx((prev) => (prev + (e.shiftKey ? -1 : 1) + filtered.length) % filtered.length);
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
          {filter.trim() && (
            <>
              <span className="mono tabular" style={{ fontSize: 10.5, color: "var(--muted)", minWidth: 40, textAlign: "center" }}>
                {filtered.length > 0 ? `${clampedIdx + 1}/${filtered.length}` : "0"}
              </span>
              <button
                type="button"
                className="btn-icon btn-icon-sm"
                title={t("find.prev")}
                aria-label={t("find.prev")}
                disabled={filtered.length === 0}
                onClick={() => setActiveMatchIdx((prev) => (prev - 1 + filtered.length) % filtered.length)}
              >
                <ChevronUp size={12} />
              </button>
              <button
                type="button"
                className="btn-icon btn-icon-sm"
                title={t("find.next")}
                aria-label={t("find.next")}
                disabled={filtered.length === 0}
                onClick={() => setActiveMatchIdx((prev) => (prev + 1) % filtered.length)}
              >
                <ChevronDown size={12} />
              </button>
            </>
          )}
          {editMode && (
            <button
              type="button"
              className={`btn-icon btn-icon-sm ${replaceOpen ? "active" : ""}`}
              title={t("find.replacePlaceholder")}
              aria-label={t("find.replacePlaceholder")}
              onClick={() => setReplaceOpen((v) => !v)}
            >
              <Replace size={12} />
            </button>
          )}
          {filter && (
            <button
              type="button"
              className="btn-icon btn-icon-sm"
              title={t("common.close")}
              aria-label={t("common.close")}
              onClick={() => setFilter("")}
            >
              <X size={12} />
            </button>
          )}
        </div>
        {replaceOpen && editMode && (
          <div style={{ display: "flex", alignItems: "center", gap: 4 }}>
            <input
              className="text-input"
              style={{ flex: 1, padding: "4px 7px", fontSize: 11.5 }}
              placeholder={t("find.replacePlaceholder")}
              value={replaceValue}
              onChange={(e) => setReplaceValue(e.target.value)}
            />
            <button
              type="button"
              className="btn btn-secondary btn-sm"
              disabled={!activeEntry}
              onClick={handleReplaceActive}
            >
              {t("find.replace")}
            </button>
            <button
              type="button"
              className="btn btn-secondary btn-sm"
              disabled={!filter || filtered.length === 0}
              onClick={handleReplaceAll}
            >
              {t("find.replaceAll")}
            </button>
          </div>
        )}
      </div>

      <div className="kv-card" style={{ maxHeight: 270, overflowY: "auto" }}>
        {displayed.map((item) => {
          const val = drafts[item.hash_hex] ?? item.text;
          const isDirty = item.hash_hex in drafts;
          const isActive = activeEntry?.hash_hex === item.hash_hex;
          return (
            <div
              key={item.hash_hex}
              style={{
                padding: "7px 10px",
                borderBottom: "1px solid var(--border-subtle)",
                background: isActive ? "var(--accent-soft)" : undefined,
                display: "flex",
                flexDirection: "column",
                gap: 4,
              }}
            >
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                <span className="mono" style={{ fontSize: 10.5, color: "var(--muted)" }}>{item.hash_hex}</span>
                {isDirty && <span className="pill pill-accent" style={{ padding: "0 5px", fontSize: 10 }}>{t("gxt.edited")}</span>}
              </div>
              {editMode ? (
                <input
                  className="text-input"
                  style={{ padding: "4px 7px", fontSize: 12 }}
                  value={val}
                  onChange={(e) =>
                    setDrafts((prev) => ({ ...prev, [item.hash_hex]: e.target.value }))
                  }
                />
              ) : (
                <span style={{ fontSize: 12, color: "var(--text)" }}>{val}</span>
              )}
            </div>
          );
        })}
      </div>

      {isTruncated && (
        <div className="alert-banner alert-amber" style={{ padding: "6px 10px", fontSize: 11 }}>
          <span>
            {showAll
              ? `${filtered.length} ${t("gxt.keys")}`
              : `${displayed.length} / ${filtered.length} ${t("gxt.keys")}`}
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
    </div>
  );
};
