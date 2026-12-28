import React, { useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  ArrowRight,
  FlaskConical,
  FolderOpen,
  FolderPlus,
  Gamepad2,
  Monitor,
  Plus,
  RefreshCw,
  Zap,
} from "lucide-react";
import { pickFolderDialog } from "../api/dialogs";
import { useI18n } from "../i18n";
import type {
  DetectedInstallation,
  GameProfile,
  PlatformKind,
  ProfileValidation,
} from "../types/vicevi";
import { platformLabel } from "../utils/format";

interface OnboardingViewProps {
  profiles: GameProfile[];
  validations: Record<string, ProfileValidation>;
  detected: DetectedInstallation[];
  activeProfileId: string | null;
  onRescan: () => void;
  onOpenProfile: (profileId: string) => void;
  onAddProfile: (name: string, gameDir: string, platform: PlatformKind) => Promise<void>;
  onLaunchDevSandbox: (targetDir?: string, reset?: boolean) => Promise<void>;
  onSkip: () => Promise<void>;
  onRelinkProfile: (profileId: string, newDir: string) => Promise<void>;
}

function PlatformIcon({ platform }: { platform: PlatformKind }) {
  if (platform === "pc_future") return <Monitor size={17} />;
  if (platform === "synthetic_demo") return <FlaskConical size={17} />;
  return <Gamepad2 size={17} />;
}

export const OnboardingView: React.FC<OnboardingViewProps> = ({
  profiles,
  validations,
  detected,
  activeProfileId,
  onRescan,
  onOpenProfile,
  onAddProfile,
  onLaunchDevSandbox,
  onSkip,
  onRelinkProfile,
}) => {
  const { t, locale } = useI18n();
  const [selectedId, setSelectedId] = useState<string | null>(
    activeProfileId ?? profiles[0]?.id ?? null
  );
  const [platform, setPlatform] = useState<PlatformKind>("xbox_series");
  const [profileName, setProfileName] = useState("My GTA VI Profile");
  const [gameDir, setGameDir] = useState("");
  const [demoDir, setDemoDir] = useState("");
  const [relinkTarget, setRelinkTarget] = useState<GameProfile | null>(null);
  const [relinkPath, setRelinkPath] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!relinkTarget) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        setRelinkTarget(null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [relinkTarget]);

  const missingProfile = useMemo(
    () =>
      profiles.find((p) => {
        const v = validations[p.id];
        return v && v.status !== "valid";
      }) ?? null,
    [profiles, validations]
  );

  const effectiveSelected =
    profiles.find((p) => p.id === selectedId) ?? profiles[0] ?? null;

  const handleManualAdd = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!gameDir.trim()) return;
    setBusy(true);
    try {
      await onAddProfile(profileName.trim() || "GTA VI", gameDir.trim(), platform);
    } finally {
      setBusy(false);
    }
  };

  const handleLaunchDevSandbox = async () => {
    setBusy(true);
    try {
      await onLaunchDevSandbox(demoDir.trim() || undefined);
    } finally {
      setBusy(false);
    }
  };

  const handleSkip = async () => {
    setBusy(true);
    try {
      await onSkip();
    } finally {
      setBusy(false);
    }
  };

  const handleConfirmRelink = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!relinkTarget || !relinkPath.trim()) return;
    setBusy(true);
    try {
      await onRelinkProfile(relinkTarget.id, relinkPath.trim());
      setRelinkTarget(null);
      setRelinkPath("");
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <main className="onboarding-body">
        <div className="onboarding-container">
          <div className="onboarding-grid">
            <section style={{ display: "flex", flexDirection: "column", gap: 14 }} aria-labelledby="profiles-heading">
              <div style={{ display: "flex", alignItems: "flex-start", justifyContent: "space-between", gap: 12 }}>
                <div style={{ display: "flex", flexDirection: "column", gap: 3 }}>
                  <h1 id="profiles-heading" style={{ margin: 0, fontSize: 21, fontWeight: 700, letterSpacing: "-0.02em" }}>
                    {t("onboarding.title")}
                  </h1>
                  <p style={{ margin: 0, fontSize: 12.5, color: "var(--muted)" }}>
                    {t("onboarding.subtitle")}
                  </p>
                </div>
                <button type="button" className="btn btn-secondary" onClick={onRescan} disabled={busy}>
                  <RefreshCw size={13} />
                  <span>{t("onboarding.rescan")}</span>
                </button>
              </div>

              {missingProfile && (
                <div className="alert-banner alert-amber" role="alert">
                  <div style={{ display: "flex", alignItems: "center", gap: 9, minWidth: 0 }}>
                    <AlertTriangle size={16} color="var(--amber)" style={{ flexShrink: 0 }} />
                    <span style={{ fontSize: 12, color: "var(--amber)" }} className="truncate">
                      {t("onboarding.movedAlert")} <span className="mono">{missingProfile.game_dir}</span>
                    </span>
                  </div>
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    style={{ borderColor: "var(--amber-border)", color: "var(--amber)", background: "rgba(255,214,10,0.08)" }}
                    onClick={() => {
                      setRelinkTarget(missingProfile);
                      setRelinkPath(missingProfile.game_dir);
                    }}
                  >
                    <FolderOpen size={12} />
                    <span>{t("onboarding.relinkFolder")}</span>
                  </button>
                </div>
              )}

              {profiles.length === 0 ? (
                <div className="card">
                  <div className="empty-state" style={{ padding: "28px 16px" }}>
                    <p style={{ margin: 0 }}>{t("onboarding.noProfiles")}</p>
                  </div>
                </div>
              ) : (
                <div role="radiogroup" aria-label={t("settings.profilesTitle")} style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                  {profiles.map((prof) => {
                    const v = validations[prof.id];
                    const isReady = !v || v.status === "valid";
                    const isDemo = prof.platform === "synthetic_demo";
                    const isSelected = effectiveSelected?.id === prof.id;
                    const keySource = prof.external_tables_path
                      ? "keys.bin"
                      : isDemo
                        ? "built-in"
                        : "runtime-exe";

                    return (
                      <button
                        key={prof.id}
                        type="button"
                        role="radio"
                        aria-checked={isSelected}
                        className={`profile-card ${isSelected ? "selected" : ""}`}
                        onClick={() => setSelectedId(prof.id)}
                        onDoubleClick={() => onOpenProfile(prof.id)}
                      >
                        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 12 }}>
                          <div style={{ display: "flex", alignItems: "center", gap: 12, minWidth: 0 }}>
                            <span className="profile-icon-box">
                              <PlatformIcon platform={prof.platform} />
                            </span>
                            <div style={{ display: "flex", flexDirection: "column", gap: 4, minWidth: 0 }}>
                              <span style={{ fontSize: 13.5, fontWeight: 600, color: "var(--text)" }} className="truncate">
                                {prof.name}
                              </span>
                              <span className="mono truncate" style={{ fontSize: 11.5, color: "var(--muted)" }}>
                                {prof.game_dir}
                              </span>
                              <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap", marginTop: 2 }}>
                                <span className={`pill pill-mono ${isReady ? "pill-green" : "pill-amber"}`}>
                                  <span className={`status-dot ${isReady ? "dot-green" : "dot-amber"}`} style={{ width: 6, height: 6 }} />
                                  <span>
                                    {isReady
                                      ? `${isDemo ? t("onboarding.statusDemo") : t("onboarding.statusValid")} · ${v ? v.rpf_count : 0} RPF9`
                                      : v.status === "missing_executable"
                                        ? t("onboarding.statusNoExe")
                                        : t("onboarding.statusMissing")}
                                  </span>
                                </span>
                                <span className={`pill pill-mono ${isDemo ? "pill-purple" : "pill-neutral"}`}>
                                  {keySource}
                                </span>
                              </div>
                            </div>
                          </div>

                          <span className="profile-radio-ring" aria-hidden="true">
                            {isSelected && <span className="profile-radio-dot" />}
                          </span>
                        </div>
                      </button>
                    );
                  })}
                </div>
              )}

              {detected.length > 0 && (
                <div style={{ display: "flex", flexDirection: "column", gap: 6, paddingTop: 4 }}>
                  <span style={{ fontSize: 11.5, color: "var(--muted)", fontWeight: 500 }}>
                    {t("onboarding.newlyDetected")} ({detected.length})
                  </span>
                  {detected.map((d) => (
                    <div
                      key={d.path}
                      style={{
                        display: "flex",
                        alignItems: "center",
                        justifyContent: "space-between",
                        gap: 8,
                        padding: "7px 10px",
                        borderRadius: "var(--radius-sm)",
                        background: "var(--surface)",
                        border: "1px solid var(--border)",
                        fontSize: 11.5,
                      }}
                    >
                      <span className="mono truncate" style={{ color: "var(--muted)" }}>{d.path}</span>
                      <button
                        type="button"
                        className="btn btn-secondary btn-sm"
                        onClick={() => onAddProfile(`GTA VI (${platformLabel(d.platform, locale)})`, d.path, d.platform)}
                      >
                        <Plus size={12} /> {t("common.add")}
                      </button>
                    </div>
                  ))}
                </div>
              )}

              <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 12, paddingTop: 6 }}>
                <span className="mono truncate" style={{ fontSize: 11.5, color: "var(--muted)" }}>
                  {effectiveSelected ? `${t("onboarding.active")} ${effectiveSelected.name}` : t("onboarding.noneSelected")}
                </span>
                <button
                  type="button"
                  className="btn btn-primary"
                  style={{ height: 34, padding: "0 16px" }}
                  disabled={!effectiveSelected || busy}
                  onClick={() => effectiveSelected && onOpenProfile(effectiveSelected.id)}
                >
                  <span>{t("onboarding.openExplorer")}</span>
                  <ArrowRight size={14} />
                </button>
              </div>
            </section>

            <div className="onboarding-stack">
              <form className="card" onSubmit={handleManualAdd} aria-labelledby="manual-heading">
                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
                  <h2 id="manual-heading" style={{ margin: 0, fontSize: 14.5, fontWeight: 600 }}>
                    {t("onboarding.addCustom")}
                  </h2>
                  <FolderPlus size={15} color="var(--muted)" />
                </div>

                <div className="form-field">
                  <label className="form-label" htmlFor="manual-profile-name">{t("onboarding.profileName")}</label>
                  <input
                    id="manual-profile-name"
                    className="text-input"
                    value={profileName}
                    onChange={(e) => setProfileName(e.target.value)}
                    placeholder={t("onboarding.profilePlaceholder")}
                  />
                </div>

                <div className="form-field">
                  <label className="form-label" htmlFor="manual-folder-input">{t("onboarding.gameDirectory")}</label>
                  <div style={{ display: "flex", gap: 6 }}>
                    <input
                      id="manual-folder-input"
                      className="text-input mono"
                      style={{ flex: 1, fontSize: 12 }}
                      value={gameDir}
                      onChange={(e) => setGameDir(e.target.value)}
                      placeholder={t("onboarding.dirPlaceholder")}
                    />
                    <button
                      type="button"
                      className="btn btn-secondary"
                      onClick={async () => {
                        const chosen = await pickFolderDialog(t("onboarding.gameDirectory"), gameDir || undefined);
                        if (chosen) setGameDir(chosen);
                      }}
                    >
                      <FolderOpen size={13} />
                      <span>{t("common.browse")}</span>
                    </button>
                  </div>
                </div>

                <div className="form-field">
                  <span className="form-label">{t("onboarding.platform")}</span>
                  <div className="segmented grid-3" role="group" aria-label={t("onboarding.platform")}>
                    {(
                      [
                        ["xbox_series", "Xbox Series"],
                        ["ps5", "PS5"],
                        ["pc_future", "PC"],
                      ] as const
                    ).map(([id, label]) => (
                      <button
                        key={id}
                        type="button"
                        className="segmented-btn"
                        aria-pressed={platform === id}
                        onClick={() => setPlatform(id)}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </div>

                <button type="submit" className="btn btn-secondary btn-full" disabled={busy || !gameDir.trim()}>
                  <Plus size={14} />
                  <span>{t("onboarding.addProfileBtn")}</span>
                </button>
              </form>

              <section className="card" aria-labelledby="demo-heading">
                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
                  <h2 id="demo-heading" style={{ margin: 0, fontSize: 14.5, fontWeight: 600 }}>
                    {t("onboarding.quickStart")}
                  </h2>
                  <Zap size={15} color="var(--accent)" />
                </div>

                <p style={{ margin: 0, fontSize: 12, color: "var(--muted)", lineHeight: 1.5 }}>
                  {t("onboarding.quickStartDesc")}
                </p>

                <div className="form-field">
                  <label className="form-label" htmlFor="demo-dir-input">{t("onboarding.sandboxDir")}</label>
                  <div style={{ display: "flex", gap: 6 }}>
                    <input
                      id="demo-dir-input"
                      className="text-input mono"
                      style={{ flex: 1, fontSize: 11.5 }}
                      value={demoDir}
                      onChange={(e) => setDemoDir(e.target.value)}
                      placeholder={t("onboarding.sandboxDirPlaceholder")}
                    />
                    <button
                      type="button"
                      className="btn btn-secondary btn-sm"
                      onClick={async () => {
                        const chosen = await pickFolderDialog(t("onboarding.sandboxDir"), demoDir || undefined);
                        if (chosen) setDemoDir(chosen);
                      }}
                    >
                      {t("common.browse")}
                    </button>
                  </div>
                </div>

                <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                  <button
                    type="button"
                    className="btn btn-secondary"
                    style={{ flex: 1, height: 34 }}
                    disabled={busy}
                    onClick={handleLaunchDevSandbox}
                  >
                    <FlaskConical size={13} color="var(--accent)" />
                    <span>{t("onboarding.launchSandbox")}</span>
                  </button>
                  <button
                    type="button"
                    className="btn"
                    style={{ color: "var(--muted)", padding: "0 8px" }}
                    disabled={busy}
                    onClick={handleSkip}
                  >
                    <span>{t("onboarding.skipEmpty")}</span>
                  </button>
                </div>
              </section>
            </div>
          </div>
        </div>
      </main>

      {relinkTarget && (
        <div
          className="modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-label={t("onboarding.relinkTitle")}
          onClick={(e) => {
            if (e.target === e.currentTarget) setRelinkTarget(null);
          }}
        >
          <form className="modal-card" onSubmit={handleConfirmRelink}>
            <div className="modal-header">
              <strong>{t("onboarding.relinkTitle")}</strong>
              <button type="button" className="btn btn-secondary btn-sm" onClick={() => setRelinkTarget(null)}>
                {t("common.cancel")}
              </button>
            </div>
            <div className="modal-body">
              <p style={{ margin: 0, fontSize: 12.5, color: "var(--muted)" }}>
                {t("onboarding.relinkDesc")} (<strong>{relinkTarget.name}</strong>)
              </p>
              <div className="form-field">
                <label className="form-label" htmlFor="relink-dir-input">{t("onboarding.newDirPath")}</label>
                <div style={{ display: "flex", gap: 6 }}>
                  <input
                    id="relink-dir-input"
                    className="text-input mono"
                    style={{ flex: 1 }}
                    value={relinkPath}
                    onChange={(e) => setRelinkPath(e.target.value)}
                    autoFocus
                  />
                  <button
                    type="button"
                    className="btn btn-secondary"
                    onClick={async () => {
                      const chosen = await pickFolderDialog(t("onboarding.relinkTitle"), relinkPath);
                      if (chosen) setRelinkPath(chosen);
                    }}
                  >
                    {t("common.browse")}
                  </button>
                </div>
              </div>
            </div>
            <div className="modal-footer">
              <button type="button" className="btn btn-secondary" onClick={() => setRelinkTarget(null)}>
                {t("common.cancel")}
              </button>
              <button type="submit" className="btn btn-primary" disabled={busy || !relinkPath.trim()}>
                {t("onboarding.saveRelink")}
              </button>
            </div>
          </form>
        </div>
      )}
    </>
  );
};
