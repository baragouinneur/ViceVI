import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { I18nProvider } from "../i18n";
import { ModManagerView } from "../components/ModManagerView";
import { viceviApi } from "../api/vicevi";
import type { GameProfile, InstalledMod, ModPreset } from "../types/vicevi";

const mockProfile: GameProfile = {
  id: "p-test",
  name: "Test Profile",
  game_dir: "/games/test",
  exe_path: null,
  external_tables_path: null,
  external_keys_path: null,
  platform: "xbox_series",
  max_nested_depth: 8,
  created_at: "2026-12-29T00:00:00Z",
  last_opened_at: "2026-12-29T00:00:00Z",
  last_indexed_at: null,
};

const mockMods: InstalledMod[] = [
  {
    id: "m1",
    name: "Alpha Mod",
    version: "1.0.0",
    description: "First mod",
    package_dir: "/mods/m1",
    enabled: true,
    load_order: 0,
    installed_at: "2026-12-29T00:00:00Z",
    target_archives: ["common.rpf"],
    patch_count: 1,
  },
  {
    id: "m2",
    name: "Beta Mod",
    version: "1.0.0",
    description: "Second mod",
    package_dir: "/mods/m2",
    enabled: true,
    load_order: 1,
    installed_at: "2026-12-29T00:00:00Z",
    target_archives: ["common.rpf"],
    patch_count: 1,
  },
];

describe("ModManagerView presets, visual editor & drag-and-drop", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it("creates, applies (warning on missing mod), and deletes presets", async () => {
    const preset: ModPreset = {
      id: "pre-1",
      name: "Weekend Pack",
      description: "",
      created_at: "2026-12-29T00:00:00Z",
      updated_at: "2026-12-29T00:00:00Z",
      entries: [
        { mod_id: "m1", mod_name: "Alpha Mod", enabled: true, load_order: 0 },
        { mod_id: "m-gone", mod_name: "Removed Mod", enabled: true, load_order: 1 },
      ],
    };
    const listSpy = vi
      .spyOn(viceviApi, "listModPresets")
      .mockResolvedValueOnce([])
      .mockResolvedValue([preset]);
    const saveSpy = vi.spyOn(viceviApi, "saveModPreset").mockResolvedValue(preset);
    const applySpy = vi.spyOn(viceviApi, "applyModPreset").mockResolvedValue({
      preset_id: "pre-1",
      applied_count: 1,
      missing_mods: ["Removed Mod"],
    });
    const deleteSpy = vi.spyOn(viceviApi, "deleteModPreset").mockResolvedValue(true);
    const onToast = vi.fn();

    render(
      <I18nProvider>
        <ModManagerView
          profile={mockProfile}
          mods={mockMods}
          preflight={{ ok: true, archives: [], conflicts: [], errors: [] }}
          receipts={[]}
          searchText=""
          rightPaneOpen={true}
          onToggleMod={vi.fn()}
          onReorderMods={vi.fn()}
          onUninstallMod={vi.fn()}
          onInstallModPackage={vi.fn()}
          onRefreshPreflight={vi.fn()}
          onDeploy={vi.fn()}
          onRollback={vi.fn()}
          onOpenExplorer={vi.fn()}
          onToast={onToast}
        />
      </I18nProvider>
    );

    const input = screen.getByPlaceholderText(/Preset name|Nom du préréglage/i);
    fireEvent.change(input, { target: { value: "Weekend Pack" } });
    fireEvent.click(screen.getByRole("button", { name: /Save current order|Enregistrer l'ordre/i }));
    await waitFor(() => expect(saveSpy).toHaveBeenCalledWith("p-test", null, "Weekend Pack", ""));
    await waitFor(() => expect(screen.getByText("Weekend Pack")).toBeTruthy());

    fireEvent.click(screen.getByText("Weekend Pack"));
    await waitFor(() => expect(applySpy).toHaveBeenCalledWith("p-test", "pre-1"));
    expect(onToast).toHaveBeenCalledWith("warn", expect.stringContaining("Removed Mod"));

    fireEvent.click(screen.getByRole("button", { name: /Delete preset Weekend Pack|Supprimer le préréglage Weekend Pack/i }));
    await waitFor(() => expect(deleteSpy).toHaveBeenCalledWith("p-test", "pre-1"));
    expect(listSpy).toHaveBeenCalled();
  });

  it("opens visual mod.toml editor, previews a patch, and saves; supports drag-and-drop reorder", async () => {
    const onReorderMods = vi.fn().mockResolvedValue(undefined);
    const previewSpy = vi.spyOn(viceviApi, "previewModPatch").mockResolvedValue({
      ok: true,
      error: null,
      base_sha256: "aa",
      patched_sha256: "bb",
      before_text: "old",
      after_text: "new",
      byte_delta: 0,
    });
    const saveModSpy = vi.spyOn(viceviApi, "saveModManifest").mockResolvedValue(mockMods[0]);

    render(
      <I18nProvider>
        <ModManagerView
          profile={mockProfile}
          mods={mockMods}
          preflight={{ ok: true, archives: [], conflicts: [], errors: [] }}
          receipts={[]}
          searchText=""
          rightPaneOpen={true}
          onToggleMod={vi.fn()}
          onReorderMods={onReorderMods}
          onUninstallMod={vi.fn()}
          onInstallModPackage={vi.fn()}
          onRefreshPreflight={vi.fn()}
          onDeploy={vi.fn()}
          onRollback={vi.fn()}
          onOpenExplorer={vi.fn()}
        />
      </I18nProvider>
    );

    // Drag m2 onto m1 -> reorders to ["m2", "m1"]
    fireEvent.dragStart(screen.getByTestId("mod-row-m2"));
    fireEvent.dragOver(screen.getByTestId("mod-row-m1"));
    fireEvent.drop(screen.getByTestId("mod-row-m1"));
    await waitFor(() => expect(onReorderMods).toHaveBeenCalledWith(["m2", "m1"]));

    // Open New mod.toml modal
    fireEvent.click(screen.getByRole("button", { name: /New mod\.toml|Nouveau mod\.toml/i }));
    const nameInput = screen.getByPlaceholderText("My ViceVI Mod");
    fireEvent.change(nameInput, { target: { value: "My Test Mod" } });

    // Live Preview Patch
    fireEvent.click(screen.getByRole("button", { name: /Preview|Aperçu/i }));
    await waitFor(() => expect(previewSpy).toHaveBeenCalled());
    await waitFor(() => expect(screen.getByText("new")).toBeTruthy());

    // Save mod.toml
    fireEvent.click(screen.getByRole("button", { name: /Save mod\.toml|Enregistrer mod\.toml/i }));
    await waitFor(() => expect(saveModSpy).toHaveBeenCalled());
  });
});
