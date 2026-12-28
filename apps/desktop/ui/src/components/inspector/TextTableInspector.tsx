import React, { useEffect, useMemo, useState } from "react";
import { Check, Search } from "lucide-react";
import { useI18n } from "../../i18n";
import type { TextTableEntry } from "../../types/vicevi";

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
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setDrafts({});
    setFilter("");
  }, [entries]);

  const filtered = useMemo(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return entries;
    return entries.filter(
      (e) => e.hash_hex.toLowerCase().includes(q) || (drafts[e.hash_hex] ?? e.text).toLowerCase().includes(q)
    );
  }, [entries, filter, drafts]);

  const dirtyCount = Object.keys(drafts).length;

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
    <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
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

      <div className="search-box" style={{ width: "100%" }}>
        <Search size={13} color="var(--muted)" />
        <input
          className="search-input"
          placeholder={t("gxt.filterPlaceholder")}
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        />
      </div>

      <div className="kv-card" style={{ maxHeight: 270, overflowY: "auto" }}>
        {filtered.map((item) => {
          const val = drafts[item.hash_hex] ?? item.text;
          const isDirty = item.hash_hex in drafts;
          return (
            <div
              key={item.hash_hex}
              style={{
                padding: "7px 10px",
                borderBottom: "1px solid var(--border-subtle)",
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
    </div>
  );
};
