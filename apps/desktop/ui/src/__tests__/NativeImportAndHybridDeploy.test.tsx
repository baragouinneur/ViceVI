import React from "react";
import { describe, expect, it, vi, beforeEach } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { I18nProvider } from "../i18n";
import { NativeModImportModal } from "../components/NativeModImportModal";
import { DiffCompareModal } from "../components/DiffCompareModal";
import { ModManagerView } from "../components/ModManagerView";
import { viceviApi } from "../api/vicevi";
import type { GameProfile, InstalledMod } from "../types/vicevi";

const testProfile: GameProfile = {
  id: "p1",
  name: "Test Profile",
  game_dir: "/tmp/game",
  platform: "synthetic_demo",
  exe_path: null,
  external_tables_path: null,
  external_keys_path: null,
  created_at: "2026-12-30T00:00:00Z",
  last_opened_at: "2026-12-30T00:00:00Z",
  last_indexed_at: "2026-12-30T00:00:00Z",
};

const wrap = (ui: React.ReactElement) => <I18nProvider>{ui}</I18nProvider>;

describe("Jalon 3 — Native Import, 3D Diff & Hybrid Deployment", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it("scans an external native pack, triggers pre-import 3D preview, stages Replace, and creates Add-on", async () => {
    const inspectSpy = vi.spyOn(viceviApi, "inspectExternalNativeSource").mockResolvedValue({
      source_path: "/mods/bmw_m4",
      source_kind: "folder",
      source_label: "bmw_m4",
      is_vehicle_pack: true,
      detected_stem: "vice_gt",
      warnings: [],
      items: [
        {
          id: "file::vice_gt.zft",
          rel_path: "vice_gt.zft",
          display_name: "vice_gt.zft",
          ext: "zft",
          type_id: 3,
          asset_kind: "fragment",
          size: 4000,
          virtual_size: 2048,
          has_rsc8: true,
          is_hi_variant: false,
          previewable_3d: true,
          source_container: "folder",
        },
        {
          id: "file::vice_gt.ztd",
          rel_path: "vice_gt.ztd",
          display_name: "vice_gt.ztd",
          ext: "ztd",
          type_id: 5,
          asset_kind: "texture_dict",
          size: 8000,
          virtual_size: 4096,
          has_rsc8: true,
          is_hi_variant: false,
          previewable_3d: false,
          source_container: "folder",
        },
      ],
      suggested_targets: [
        {
          archive_path: "vehicles.rpf",
          entry_path: "vehicles/vice_gt.zft",
          entry_name64_hex: "0xabc1",
          type_id: 3,
          display_name: "vehicles/vice_gt.zft",
          stem: "vice_gt",
          score: 100,
        },
      ],
      suggested_mappings: [
        {
          item_id: "file::vice_gt.zft",
          target_archive_path: "vehicles.rpf",
          target_entry_path: "vehicles/vice_gt.zft",
          target_name64_hex: "0xabc1",
          target_type_id: 3,
        },
      ],
    });
    const applySpy = vi.spyOn(viceviApi, "applyNativeReplacePack").mockResolvedValue({
      action: "stage",
      applied_count: 1,
      auto_enabled_edit_mode: true,
      staged_changes: [],
    });
    const addonSpy = vi.spyOn(viceviApi, "createNativeAddonMod").mockResolvedValue({
      id: "addon-1",
      name: "BMW Addon",
      version: "1.0.0",
      description: "",
      package_dir: "/tmp/addon",
      enabled: true,
      load_order: 0,
      installed_at: "2026-12-30T00:00:00Z",
      mode: "addon",
      addon_count: 2,
    });

    const onPreview = vi.fn();
    const onStaged = vi.fn();
    const onInstalled = vi.fn();

    render(
      wrap(
        <NativeModImportModal
          profileId="p1"
          onClose={vi.fn()}
          onPreviewExternal3d={onPreview}
          onStagedSuccess={onStaged}
          onModInstalled={onInstalled}
        />
      )
    );

    const input = screen.getByPlaceholderText(/zft/i);
    fireEvent.change(input, { target: { value: "/mods/bmw_m4" } });
    fireEvent.click(screen.getByRole("button", { name: /^Scan$/i }));

    await waitFor(() => expect(inspectSpy).toHaveBeenCalledWith("p1", "/mods/bmw_m4"));
    expect(screen.getAllByText("RSC8").length).toBeGreaterThanOrEqual(2);

    fireEvent.click(screen.getByRole("button", { name: /Preview 3D/i }));
    expect(onPreview).toHaveBeenCalledWith("/mods/bmw_m4", "file::vice_gt.zft", "vice_gt.zft");

    fireEvent.click(screen.getByRole("button", { name: /Stage in Edit Sandbox/i }));
    await waitFor(() => expect(applySpy).toHaveBeenCalledTimes(1));
    expect(applySpy.mock.calls[0][3]).toBe("stage");
    expect(onStaged).toHaveBeenCalledTimes(1);

    // Switch to Add-on tab and create add-on mod
    fireEvent.click(screen.getByRole("tab", { name: /Add-on Mode/i }));
    fireEvent.click(screen.getByRole("button", { name: /Create & install add-on mod/i }));
    await waitFor(() => expect(addonSpy).toHaveBeenCalledTimes(1));
    expect(onInstalled).toHaveBeenCalledTimes(1);
  });

  it("renders lazy side-by-side 3D diff delta badges when both previews are models", async () => {
    vi.spyOn(viceviApi, "previewEntry").mockImplementation(
      async (_p, _a, _h, _t, _o, bypassStaged) => ({
        kind: "fragment",
        coverage: "partial",
        editable: false,
        summary: bypassStaged ? "orig" : "staged",
        payload: {
          type: "model",
          summary: {
            drawable_count: 1,
            vertex_count: bypassStaged ? 100 : 180,
            triangle_count: bypassStaged ? 60 : 120,
            primitive_count: 1,
            aabb_min: [-1, 0, -2],
            aabb_max: [1, 1.5, 2],
            names: ["vice_gt"],
            bone_count: bypassStaged ? 11 : 12,
            material_count: 4,
            lod_count: 2,
          },
          glb_base64: "Z2xURg==",
        },
      })
    );

    render(
      wrap(
        <DiffCompareModal
          profileId="p1"
          target={{
            archivePath: "vehicles.rpf",
            entryPath: "vehicles/vice_gt.zft",
            entryName64Hex: "0xabc1",
            typeId: 3,
          }}
          onClose={vi.fn()}
        />
      )
    );

    await waitFor(() => expect(screen.getByText(/Δ tris \+60/i)).toBeTruthy());
    expect(screen.getByText(/Δ verts \+80/i)).toBeTruthy();
    expect(screen.getByText(/Δ bones \+1/i)).toBeTruthy();
  });

  it("shows 4-option deployment mode selector, add-on badge, and passes deployMode on deploy", async () => {
    const mods: InstalledMod[] = [
      {
        id: "m-addon",
        name: "BMW M4 Addon",
        version: "1.0.0",
        description: "Loose vehicle add-on",
        package_dir: "/tmp/bmw",
        enabled: true,
        load_order: 0,
        installed_at: "2026-12-30T00:00:00Z",
        mode: "addon",
        addon_count: 2,
        patch_count: 0,
        target_archives: [],
      },
    ];
    const onDeployModeChange = vi.fn();
    const onDeploy = vi.fn().mockResolvedValue(undefined);

    render(
      wrap(
        <ModManagerView
          profile={testProfile}
          mods={mods}
          preflight={{
            ok: true,
            archives: [],
            conflicts: [],
            errors: [],
            deploy_mode: "vise_loose",
            addon_file_count: 2,
            loose_compatible: true,
          }}
          receipts={[]}
          searchText=""
          rightPaneOpen={true}
          deployMode="vise_loose"
          onDeployModeChange={onDeployModeChange}
          onOpenNativeImport={vi.fn()}
          onToggleMod={vi.fn().mockResolvedValue(undefined)}
          onReorderMods={vi.fn().mockResolvedValue(undefined)}
          onUninstallMod={vi.fn().mockResolvedValue(undefined)}
          onInstallModPackage={vi.fn().mockResolvedValue(undefined)}
          onRefreshPreflight={vi.fn().mockResolvedValue(undefined)}
          onDeploy={onDeploy}
          onRollback={vi.fn().mockResolvedValue(undefined)}
          onOpenExplorer={vi.fn()}
        />
      )
    );

    expect(screen.getByText("Add-on")).toBeTruthy();
    expect(screen.getByText("+2 add-on")).toBeTruthy();
    expect(screen.getByRole("radio", { name: /RPF9 Rebuild/i })).toBeTruthy();
    expect(screen.getByRole("radio", { name: /VISE Loose/i })).toBeTruthy();
    expect(screen.getByRole("radio", { name: /OpenRage Loose/i })).toBeTruthy();
    expect(screen.getByRole("radio", { name: /Hybrid/i })).toBeTruthy();

    fireEvent.click(screen.getByRole("radio", { name: /OpenRage Loose/i }));
    expect(onDeployModeChange).toHaveBeenCalledWith("openrage_loose");

    fireEvent.click(screen.getByRole("button", { name: /Deploy Active Mods/i }));
    await waitFor(() => expect(onDeploy).toHaveBeenCalledTimes(1));
    expect(onDeploy.mock.calls[0][4]).toBe("vise_loose");
  });
});
