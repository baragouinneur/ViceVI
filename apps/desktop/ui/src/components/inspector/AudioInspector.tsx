import React, { useEffect, useRef, useState } from "react";
import { Download, FolderDown, Pause, Play, Repeat, Upload, Volume1, Volume2, VolumeX } from "lucide-react";
import { pickFileDialog } from "../../api/dialogs";
import { useI18n } from "../../i18n";
import type { AwcStreamSummary, ExportedAudioStream } from "../../types/vicevi";
import { base64ToBytes, formatDuration, triggerDownloadBytes } from "../../utils/format";

const VOLUME_STORAGE_KEY = "vicevi.audio.volume";

function readInitialVolume(): number {
  try {
    const raw = window.localStorage.getItem(VOLUME_STORAGE_KEY);
    if (raw === null) return 0.85;
    const parsed = Number(raw);
    return Number.isFinite(parsed) ? Math.max(0, Math.min(1, parsed)) : 0.85;
  } catch {
    return 0.85;
  }
}

interface AudioInspectorProps {
  streams: AwcStreamSummary[];
  dragActive?: boolean;
  onExportStream: (streamIndex: number) => Promise<ExportedAudioStream>;
  onExportAllStreams?: () => Promise<void>;
  onReplaceStreamWav: (streamIndex: number, wavFilePath: string) => Promise<void>;
  onActiveStreamChange?: (streamIndex: number) => void;
}

export const AudioInspector: React.FC<AudioInspectorProps> = ({
  streams,
  dragActive = false,
  onExportStream,
  onExportAllStreams,
  onReplaceStreamWav,
  onActiveStreamChange,
}) => {
  const { t } = useI18n();
  const [activeIdx, setActiveIdx] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [loop, setLoop] = useState(false);
  const [volume, setVolume] = useState<number>(readInitialVolume);
  const [muted, setMuted] = useState(false);
  const [progress, setProgress] = useState(0);
  const [loading, setLoading] = useState(false);
  const [exportingAll, setExportingAll] = useState(false);
  const [replacing, setReplacing] = useState(false);
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const urlRef = useRef<string | null>(null);

  const stream = streams[activeIdx] ?? streams[0];

  useEffect(() => {
    if (stream) onActiveStreamChange?.(stream.index);
  }, [stream, onActiveStreamChange]);

  useEffect(() => {
    try {
      window.localStorage.setItem(VOLUME_STORAGE_KEY, String(volume));
    } catch {
      // Ignore storage errors in restricted environments.
    }
    if (audioRef.current) {
      audioRef.current.volume = volume;
      audioRef.current.muted = muted;
    }
  }, [volume, muted]);

  const stopAndCleanup = () => {
    if (audioRef.current) {
      audioRef.current.pause();
      audioRef.current = null;
    }
    if (urlRef.current) {
      URL.revokeObjectURL(urlRef.current);
      urlRef.current = null;
    }
    setPlaying(false);
    setProgress(0);
  };

  useEffect(() => {
    stopAndCleanup();
    return stopAndCleanup;
  }, [streams, activeIdx]);

  const applySeekRatio = (ratio: number) => {
    const clamped = Math.max(0, Math.min(1, ratio));
    setProgress(clamped);
    if (audioRef.current && audioRef.current.duration > 0) {
      audioRef.current.currentTime = clamped * audioRef.current.duration;
    }
  };

  const handleTogglePlay = async () => {
    if (!stream) return;
    if (playing && audioRef.current) {
      audioRef.current.pause();
      setPlaying(false);
      return;
    }
    if (audioRef.current) {
      await audioRef.current.play()?.catch(() => {});
      setPlaying(true);
      return;
    }
    setLoading(true);
    try {
      const exported = await onExportStream(stream.index);
      const bytes = base64ToBytes(exported.data_base64);
      const copy = new Uint8Array(bytes.byteLength);
      copy.set(bytes);
      const blob = new Blob([copy], { type: exported.mime });
      const url = URL.createObjectURL(blob);
      urlRef.current = url;
      const el = new Audio(url);
      el.loop = loop;
      el.volume = volume;
      el.muted = muted;
      el.ontimeupdate = () => {
        if (el.duration > 0) setProgress(el.currentTime / el.duration);
      };
      el.onended = () => {
        setPlaying(false);
        setProgress(0);
      };
      audioRef.current = el;
      await el.play()?.catch(() => {});
      setPlaying(true);
    } finally {
      setLoading(false);
    }
  };

  const handleSliderKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const step = e.shiftKey ? 0.1 : 0.05;
    if (e.key === "ArrowRight") {
      e.preventDefault();
      applySeekRatio(progress + step);
    } else if (e.key === "ArrowLeft") {
      e.preventDefault();
      applySeekRatio(progress - step);
    } else if (e.key === "Home") {
      e.preventDefault();
      applySeekRatio(0);
    } else if (e.key === "End") {
      e.preventDefault();
      applySeekRatio(1);
    } else if (e.key === " ") {
      e.preventDefault();
      void handleTogglePlay();
    }
  };

  const handleDownload = async () => {
    if (!stream) return;
    const exported = await onExportStream(stream.index);
    triggerDownloadBytes(
      base64ToBytes(exported.data_base64),
      `stream_${stream.id.toString(16)}.${exported.ext}`,
      exported.mime
    );
  };

  const handleReplaceWav = async () => {
    if (!stream) return;
    const file = await pickFileDialog(t("audio.replaceHint"), [
      { name: "WAV Audio", extensions: ["wav"] },
    ]);
    if (!file) return;
    setReplacing(true);
    try {
      await onReplaceStreamWav(stream.index, file);
    } finally {
      setReplacing(false);
    }
  };

  const waveCanvasRef = useRef<HTMLCanvasElement>(null);
  const peaks = stream?.waveform_peaks.length ? stream.waveform_peaks : [0.2];

  useEffect(() => {
    const canvas = waveCanvasRef.current;
    if (!canvas) return;
    const draw = () => {
      const parentW = canvas.parentElement?.clientWidth || 300;
      const w = Math.max(120, parentW - 16);
      const h = 52;
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      canvas.width = w * dpr;
      canvas.height = h * dpr;
      canvas.style.width = `${w}px`;
      canvas.style.height = `${h}px`;
      const ctx = canvas.getContext("2d");
      if (!ctx) return;
      ctx.scale(dpr, dpr);
      ctx.clearRect(0, 0, w, h);

      const barCount = Math.min(peaks.length, Math.max(40, Math.floor(w / 4)));
      const step = w / barCount;
      const barW = Math.max(1.5, step - 1.5);
      const playedX = progress * w;

      for (let i = 0; i < barCount; i += 1) {
        const srcIdx = Math.floor((i / barCount) * peaks.length);
        const amp = Math.max(0.08, Math.min(1, peaks[srcIdx] ?? 0.1));
        const bh = Math.round(amp * (h - 4));
        const x = i * step;
        const y = (h - bh) / 2;
        ctx.fillStyle = progress > 0 && x <= playedX ? "#d8e32f" : "rgba(161, 161, 166, 0.42)";
        ctx.fillRect(x, y, barW, bh);
      }
    };
    draw();
    const ro = new ResizeObserver(draw);
    if (canvas.parentElement) ro.observe(canvas.parentElement);
    return () => ro.disconnect();
  }, [peaks, progress]);

  if (!stream) return <div className="empty-state">{t("audio.empty")}</div>;

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
      <div className="kv-card">
        {streams.map((s, idx) => (
          <button
            key={s.id}
            type="button"
            className="kv-row"
            style={{
              width: "100%",
              background: idx === activeIdx ? "var(--elevated)" : "transparent",
              textAlign: "left",
            }}
            onClick={() => setActiveIdx(idx)}
          >
            <span style={{ display: "flex", alignItems: "center", gap: 7 }}>
              <span className={`status-dot ${idx === activeIdx ? "dot-accent" : "dot-muted"}`} />
              <span className="mono" style={{ fontSize: 11.5 }}>
                0x{s.id.toString(16)}
              </span>
            </span>
            <span style={{ display: "flex", alignItems: "center", gap: 6 }}>
              <span className="pill pill-green" style={{ padding: "1px 6px", fontSize: 10.5 }}>
                {s.codec_name}
              </span>
              <span className="mono tabular" style={{ fontSize: 11, color: "var(--muted)" }}>
                {formatDuration(s.duration_secs)}
              </span>
            </span>
          </button>
        ))}
      </div>

      <div
        className="waveform-bars"
        role="slider"
        aria-label={t("audio.scrubberAria")}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(progress * 100)}
        tabIndex={0}
        onKeyDown={handleSliderKeyDown}
        onClick={(e) => {
          const rect = e.currentTarget.getBoundingClientRect();
          applySeekRatio((e.clientX - rect.left) / Math.max(1, rect.width));
        }}
      >
        <canvas ref={waveCanvasRef} style={{ display: "block", width: "100%", height: 52 }} />
      </div>

      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
        <div style={{ display: "inline-flex", gap: 6 }}>
          <button type="button" className="btn btn-primary btn-sm" disabled={loading} onClick={handleTogglePlay}>
            {playing ? <Pause size={12} /> : <Play size={12} />}
            <span>{loading ? t("audio.loading") : playing ? t("audio.pause") : t("audio.play")}</span>
          </button>
          <button
            type="button"
            className={`btn btn-sm ${loop ? "btn-outline-accent" : "btn-secondary"}`}
            onClick={() => {
              const next = !loop;
              setLoop(next);
              if (audioRef.current) audioRef.current.loop = next;
            }}
            title={t("audio.toggleLoop")}
            aria-label={t("audio.toggleLoop")}
          >
            <Repeat size={12} />
          </button>
        </div>

        <div style={{ display: "inline-flex", gap: 6 }}>
          <button type="button" className="btn btn-secondary btn-sm" onClick={handleDownload}>
            <Download size={12} /> .{stream.export_ext}
          </button>
          {onExportAllStreams && streams.length > 0 && (
            <button
              type="button"
              className="btn btn-secondary btn-sm"
              disabled={exportingAll}
              onClick={() => {
                setExportingAll(true);
                void onExportAllStreams().finally(() => setExportingAll(false));
              }}
            >
              <FolderDown size={12} /> {t("audio.exportAll")}
            </button>
          )}
        </div>
      </div>

      <div className="audio-volume-row">
        <button
          type="button"
          className="btn-icon btn-icon-sm"
          title={muted ? t("audio.unmute") : t("audio.mute")}
          aria-label={muted ? t("audio.unmute") : t("audio.mute")}
          onClick={() => setMuted((m) => !m)}
        >
          {muted || volume === 0 ? (
            <VolumeX size={13} />
          ) : volume < 0.5 ? (
            <Volume1 size={13} />
          ) : (
            <Volume2 size={13} />
          )}
        </button>
        <input
          type="range"
          min={0}
          max={1}
          step={0.01}
          aria-label={t("audio.volume")}
          value={muted ? 0 : volume}
          onChange={(e) => {
            const next = Number(e.target.value);
            setVolume(next);
            if (next > 0 && muted) setMuted(false);
          }}
        />
        <span className="mono tabular" style={{ fontSize: 10.5, color: "var(--muted)", width: 34, textAlign: "right" }}>
          {Math.round((muted ? 0 : volume) * 100)}%
        </span>
      </div>

      <div className={`dropzone-hint ${dragActive ? "drag-active" : ""}`}>
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
          <span style={{ fontSize: 11.5, color: "var(--muted)" }}>
            {dragActive ? t("audio.dropHint") : t("audio.replaceHint")}
          </span>
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            disabled={replacing}
            onClick={handleReplaceWav}
          >
            <Upload size={12} />
            <span>{replacing ? t("tex.staging") : t("audio.replaceWav")}</span>
          </button>
        </div>
      </div>

      <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
        <span className="pill pill-neutral pill-mono">{stream.sample_rate.toLocaleString()} Hz</span>
        <span className="pill pill-neutral pill-mono">{stream.samples.toLocaleString()}</span>
        <span className="pill pill-neutral pill-mono">{formatDuration(stream.duration_secs)}</span>
      </div>
    </div>
  );
};
