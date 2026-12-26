import React, { useEffect, useRef, useState } from "react";
import { Download } from "lucide-react";
import type { TexturePreviewItem } from "../../types/vicevi";
import { triggerDownloadBase64 } from "../../utils/format";

type ChannelMode = "RGBA" | "R" | "G" | "B" | "A";

interface TextureInspectorProps {
  textures: TexturePreviewItem[];
}

export const TextureInspector: React.FC<TextureInspectorProps> = ({ textures }) => {
  const [activeIdx, setActiveIdx] = useState(0);
  const [channel, setChannel] = useState<ChannelMode>("RGBA");
  const canvasRef = useRef<HTMLCanvasElement>(null);

  const tex = textures[activeIdx] ?? textures[0];

  useEffect(() => {
    setActiveIdx(0);
    setChannel("RGBA");
  }, [textures]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !tex?.png_base64) return;
    let cancelled = false;
    const img = new Image();
    img.onload = () => {
      if (cancelled) return;
      canvas.width = img.naturalWidth || 256;
      canvas.height = img.naturalHeight || 160;
      const ctx = canvas.getContext("2d", { willReadFrequently: true });
      if (!ctx) return;
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      ctx.drawImage(img, 0, 0);
      if (channel !== "RGBA") {
        const frame = ctx.getImageData(0, 0, canvas.width, canvas.height);
        const d = frame.data;
        for (let i = 0; i < d.length; i += 4) {
          const r = d[i], g = d[i + 1], b = d[i + 2], a = d[i + 3];
          if (channel === "R") {
            d[i] = r; d[i + 1] = 0; d[i + 2] = 0; d[i + 3] = 255;
          } else if (channel === "G") {
            d[i] = 0; d[i + 1] = g; d[i + 2] = 0; d[i + 3] = 255;
          } else if (channel === "B") {
            d[i] = 0; d[i + 1] = 0; d[i + 2] = b; d[i + 3] = 255;
          } else if (channel === "A") {
            d[i] = a; d[i + 1] = a; d[i + 2] = a; d[i + 3] = 255;
          }
        }
        ctx.putImageData(frame, 0, 0);
      }
    };
    img.src = `data:image/png;base64,${tex.png_base64}`;
    return () => {
      cancelled = true;
    };
  }, [tex, channel]);

  if (!tex) {
    return <div className="empty-state">No decodable textures found in dictionary.</div>;
  }

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
      <div className="preview-frame">
        <div className="preview-checker" style={{ display: "flex", alignItems: "center", justifyContent: "center", minHeight: 156 }}>
          {tex.png_base64 ? (
            <canvas
              ref={canvasRef}
              style={{ maxWidth: "100%", maxHeight: 190, objectFit: "contain", display: "block" }}
            />
          ) : (
            <span style={{ fontSize: 12, color: "var(--muted)", padding: 24 }}>
              {tex.note ?? "Preview unavailable for this format"}
            </span>
          )}
        </div>
        <div className="preview-footer">
          <span>
            {tex.width}×{tex.height} · {tex.mips} mips
          </span>
          <span style={{ color: "var(--accent)" }}>{tex.format_name}</span>
        </div>
      </div>

      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
        <div className="segmented" role="group" aria-label="Texture channel selector">
          {(["RGBA", "R", "G", "B", "A"] as ChannelMode[]).map((ch) => (
            <button
              key={ch}
              type="button"
              className="segmented-btn"
              style={{ padding: "3px 7px", fontSize: 11 }}
              aria-pressed={channel === ch}
              onClick={() => setChannel(ch)}
            >
              {ch}
            </button>
          ))}
        </div>

        <button
          type="button"
          className="btn btn-secondary btn-sm"
          disabled={!tex.png_base64}
          onClick={() => tex.png_base64 && triggerDownloadBase64(tex.png_base64, `${tex.name}.png`, "image/png")}
        >
          <Download size={12} /> PNG
        </button>
      </div>

      <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
        <span className="pill pill-neutral pill-mono">DXGI {tex.dxgi}</span>
        <span className="pill pill-neutral pill-mono">Tile {tex.tile_mode}</span>
        <span className="pill pill-neutral pill-mono">{tex.hash_hex}</span>
      </div>

      {textures.length > 1 && (
        <div className="tex-thumb-grid">
          {textures.map((item, idx) => (
            <button
              key={item.hash_hex}
              type="button"
              className={`tex-thumb ${idx === activeIdx ? "active" : ""}`}
              onClick={() => setActiveIdx(idx)}
            >
              {item.png_base64 ? (
                <img src={`data:image/png;base64,${item.png_base64}`} alt={item.name} />
              ) : (
                <div style={{ height: 44, display: "flex", alignItems: "center", justifyContent: "center", fontSize: 10, color: "var(--subtle)" }}>
                  N/A
                </div>
              )}
              <span className="mono truncate" style={{ fontSize: 10, color: "var(--text)" }}>
                {item.name}
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
};
