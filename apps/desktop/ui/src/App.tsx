import { useEffect, useState } from "react";
import { viceviApi } from "./api/vicevi";
import type {
  ArchiveRow,
  AssetPreview,
  EntryRow,
  GameProfile,
  IndexProgress,
  ProfileValidation,
} from "./types/vicevi";

/**
 * Phase 1 minimal unstyled functional contract harness.
 * Visual styling, layout, and component polish are intentionally deferred until Figma files
 * are provided for Phase 2 (see docs/FIGMA_HANDOFF.md).
 */
export default function App() {
  const [profiles, setProfiles] = useState<GameProfile[]>([]);
  const [activeProfile, setActiveProfile] = useState<GameProfile | null>(null);
  const [validation, setValidation] = useState<ProfileValidation | null>(null);
  const [progress, setProgress] = useState<IndexProgress | null>(null);
  const [archives, setArchives] = useState<ArchiveRow[]>([]);
  const [selectedArchive, setSelectedArchive] = useState<string>("");
  const [entries, setEntries] = useState<EntryRow[]>([]);
  const [query, setQuery] = useState("");
  const [preview, setPreview] = useState<AssetPreview | null>(null);
  const [editMode, setEditMode] = useState(false);
  const [log, setLog] = useState<string>("");

  useEffect(() => {
    viceviApi
      .getProfiles()
      .then((store) => {
        setProfiles(store.profiles);
        const active =
          store.profiles.find((p) => p.id === store.last_active_profile_id) ??
          store.profiles[0] ??
          null;
        setActiveProfile(active);
      })
      .catch((err) => setLog(`IPC unavailable (expected in standalone browser): ${String(err)}`));

    let unlisten: (() => void) | undefined;
    viceviApi
      .onIndexProgress((p) => setProgress(p))
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  useEffect(() => {
    if (!activeProfile) return;
    viceviApi.validateProfile(activeProfile.id).then(setValidation).catch(() => {});
    viceviApi.listArchives(activeProfile.id).then(setArchives).catch(() => {});
    viceviApi
      .getEditWorkspace(activeProfile.id)
      .then((ws) => setEditMode(ws.edit_mode_enabled))
      .catch(() => {});
  }, [activeProfile]);

  async function handleStartIndex(full = false) {
    if (!activeProfile) return;
    try {
      const res = await viceviApi.startIndex(activeProfile.id, full);
      setProgress(res);
      setArchives(await viceviApi.listArchives(activeProfile.id));
    } catch (e) {
      setLog(String(e));
    }
  }

  async function handleSelectArchive(vpath: string) {
    if (!activeProfile) return;
    setSelectedArchive(vpath);
    const list = await viceviApi.listArchiveEntries(activeProfile.id, vpath);
    setEntries(list);
  }

  async function handleSearch() {
    if (!activeProfile) return;
    const res = await viceviApi.searchEntries(activeProfile.id, { text: query, limit: 100 });
    setEntries(res.items);
  }

  async function handlePreview(entry: EntryRow) {
    if (!activeProfile) return;
    const res = await viceviApi.previewEntry(
      activeProfile.id,
      entry.archive_path,
      entry.name64_hex,
      entry.type_id
    );
    setPreview(res);
  }

  async function handleToggleEditMode() {
    if (!activeProfile) return;
    const next = await viceviApi.setEditMode(activeProfile.id, !editMode);
    setEditMode(next.edit_mode_enabled);
  }

  return (
    <main>
      <h1>ViceVI — Phase 1 IPC Contract Harness (Unstyled)</h1>
      <p>Awaiting Figma designs for Phase 2 visual UI. See docs/FIGMA_HANDOFF.md.</p>

      <section>
        <h2>Profiles ({profiles.length})</h2>
        <select
          value={activeProfile?.id ?? ""}
          onChange={(e) => {
            const found = profiles.find((p) => p.id === e.target.value) ?? null;
            setActiveProfile(found);
          }}
        >
          <option value="">-- Select profile --</option>
          {profiles.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name} ({p.game_dir})
            </option>
          ))}
        </select>
        {validation && (
          <p>
            Status: <strong>{validation.status}</strong> — {validation.message}
          </p>
        )}
        <button onClick={() => handleStartIndex(false)} disabled={!activeProfile}>
          Incremental Index
        </button>
        <button onClick={() => handleStartIndex(true)} disabled={!activeProfile}>
          Full Reindex
        </button>
        <button onClick={handleToggleEditMode} disabled={!activeProfile}>
          Edit Mode: {editMode ? "ON" : "OFF"}
        </button>
        {progress && (
          <pre>{JSON.stringify(progress, null, 2)}</pre>
        )}
      </section>

      <section>
        <h2>Archives ({archives.length})</h2>
        <ul>
          {archives.map((a) => (
            <li key={a.id}>
              <button onClick={() => handleSelectArchive(a.virtual_path)}>
                {a.virtual_path} [{a.status}] ({a.entry_count})
              </button>
            </li>
          ))}
        </ul>
      </section>

      <section>
        <h2>Entries {selectedArchive && `— ${selectedArchive}`}</h2>
        <input
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Search filename, path, or 0xhash..."
        />
        <button onClick={handleSearch} disabled={!activeProfile}>
          Search
        </button>
        <ul>
          {entries.map((entry) => (
            <li key={entry.id}>
              <button onClick={() => handlePreview(entry)}>
                {entry.display_name} [{entry.asset_kind} / {entry.spec_coverage}]
              </button>
            </li>
          ))}
        </ul>
      </section>

      <section>
        <h2>Preview</h2>
        {preview ? <pre>{JSON.stringify(preview, null, 2)}</pre> : <p>No entry selected.</p>}
      </section>

      {log && (
        <section>
          <h2>Log</h2>
          <pre>{log}</pre>
        </section>
      )}
    </main>
  );
}
