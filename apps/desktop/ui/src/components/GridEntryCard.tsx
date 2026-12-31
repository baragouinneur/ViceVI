import React, { useEffect, useRef, useState } from "react";
import { Eye, Lock } from "lucide-react";
import { useI18n } from "../i18n";
import type { EntryRow, EntryThumbnail } from "../types/vicevi";
import { assetKindShort, coverageLabel, formatBytes } from "../utils/format";

interface GridEntryCardProps {
  entry: EntryRow;
  label: string;
  isSelected: boolean;
  isMultiChecked: boolean;
  isStaged: boolean;
  thumbnail: EntryThumbnail | null | undefined;
  renderFallbackIcon: (kind: EntryRow["asset_kind"]) => React.ReactNode;
  onRequestThumbnail: (entry: EntryRow) => void;
  onSelect: (e: React.MouseEvent | React.KeyboardEvent) => void;
  onDoubleClick: () => void;
  onContextMenu: (e: React.MouseEvent) => void;
  onQuickPreview: () => void;
}

export const GridEntryCard: React.FC<GridEntryCardProps> = ({
  entry,
  label,
  isSelected,
  isMultiChecked,
  isStaged,
  thumbnail,
  renderFallbackIcon,
  onRequestThumbnail,
  onSelect,
  onDoubleClick,
  onContextMenu,
  onQuickPreview,
}) => {
  const { t, locale } = useI18n();
  const cardRef = useRef<HTMLDivElement>(null);
  const [inView, setInView] = useState(typeof IntersectionObserver === "undefined");
  const isTextureContainer =
    entry.asset_kind === "texture_dict" || entry.asset_kind === "texture_store";

  useEffect(() => {
    if (!isTextureContainer || inView) return;
    const el = cardRef.current;
    if (!el || typeof IntersectionObserver === "undefined") {
      setInView(true);
      return;
    }
    const obs = new IntersectionObserver(
      (entries) => {
        if (entries.some((it) => it.isIntersecting)) {
          setInView(true);
          obs.disconnect();
        }
      },
      { rootMargin: "120px" }
    );
    obs.observe(el);
    return () => obs.disconnect();
  }, [isTextureContainer, inView]);

  useEffect(() => {
    if (isTextureContainer && inView && thumbnail === undefined) {
      onRequestThumbnail(entry);
    }
  }, [isTextureContainer, inView, thumbnail, entry, onRequestThumbnail]);

  const thumbSrc =
    thumbnail?.png_base64 ? `data:image/png;base64,${thumbnail.png_base64}` : null;

  return (
    <div
      ref={cardRef}
      role="button"
      tabIndex={0}
      aria-selected={isSelected || isMultiChecked}
      className={`entry-card ${isSelected ? "selected" : isMultiChecked ? "multi-selected" : ""}`}
      title={entry.display_name}
      onClick={onSelect}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          onDoubleClick();
        } else if (e.key === " ") {
          e.preventDefault();
          onSelect(e);
          onQuickPreview();
        }
      }}
      onDoubleClick={onDoubleClick}
      onContextMenu={onContextMenu}
    >
      <div className="entry-card-thumb">
        {thumbSrc ? (
          <img
            src={thumbSrc}
            alt={label}
            className="entry-card-thumb-img"
            draggable={false}
          />
        ) : (
          <div className="entry-card-thumb-fallback">
            {renderFallbackIcon(entry.asset_kind)}
            {thumbnail?.skipped_reason === "large_ttpf" && (
              <span className="entry-card-thumb-hint mono">{t("explorer.thumbLargeTtpf")}</span>
            )}
            {thumbnail?.skipped_reason === "bcpack_tables_required" && (
              <span className="entry-card-thumb-hint mono">{t("explorer.thumbBcpack")}</span>
            )}
          </div>
        )}
        <span className="entry-card-ext-badge mono">
          {assetKindShort(entry.asset_kind, entry.extension)}
        </span>
        {thumbnail && thumbnail.texture_count > 1 && (
          <span className="entry-card-count-badge mono">
            {thumbnail.texture_count} {t("explorer.thumbTexUnit")}
          </span>
        )}
        {isStaged && (
          <span className="entry-card-staged-badge pill pill-accent pill-mono">M</span>
        )}
        {entry.is_encrypted && (
          <span className="entry-card-lock-badge" title={t("explorer.encryptedLabel")}>
            <Lock size={10} />
          </span>
        )}
        <button
          type="button"
          className="entry-card-eye-btn"
          aria-label={t("explorer.quickPreview")}
          title={`${t("explorer.quickPreview")} (Space)`}
          onClick={(e) => {
            e.stopPropagation();
            onSelect(e);
            onQuickPreview();
          }}
        >
          <Eye size={12} />
        </button>
      </div>
      <span className="truncate entry-card-label">{label}</span>
      <div className="entry-card-meta mono tabular row-muted">
        <span>{coverageLabel(entry.spec_coverage, locale)}</span>
        <span>{formatBytes(entry.decoded_size, locale)}</span>
      </div>
    </div>
  );
};
