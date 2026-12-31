import React from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { viceviApi } from "../api/vicevi";
import { ExplorerView } from "../components/ExplorerView";
import { VehicleStudioModal } from "../components/VehicleStudioModal";
import { ModelInspector } from "../components/inspector/ModelInspector";
import { I18nProvider } from "../i18n";
import type { EntryRow, GameProfile, ModelSummary, VehicleStudioPayload } from "../types/vicevi";

const mockProfile: GameProfile = {
  id: "prof-1",
  name: "Dev Sandbox",
  game_dir: "/tmp/sandbox",
  platform: "synthetic_demo",
  exe_path: null,
  external_tables_path: null,
  external_keys_path: null,
  created_at: "2026-12-30T00:00:00Z",
  last_opened_at: "2026-12-30T00:00:00Z",
  last_indexed_at: "2026-12-30T00:00:00Z",
};

const vehicleEntry: EntryRow = {
  id: 1,
  archive_id: 1,
  archive_path: "vehicles.rpf",
  entry_index: 0,
  virtual_path: "vehicles.rpf/vehicles/vice_gt.zft",
  display_name: "vehicles/vice_gt.zft",
  extension: "zft",
  name64_hex: "0x7c10ab0022990001",
  joaat_hex: "0x7c10ab00",
  type_id: 3,
  asset_kind: "fragment",
  spec_coverage: "partial",
  storage_form: "resource",
  stored_size: 4096,
  decoded_size: 16384,
  is_encrypted: false,
  is_nested_rpf: false,
  name_source: "dictionary",
};

const audioEntry: EntryRow = {
  id: 2,
  archive_id: 2,
  archive_path: "audio.rpf",
  entry_index: 0,
  virtual_path: "audio.rpf/audio/demo_tone.awc",
  display_name: "audio/demo_tone.awc",
  extension: "awc",
  name64_hex: "0x1234567800000002",
  joaat_hex: null,
  type_id: 255,
  asset_kind: "audio_awc",
  spec_coverage: "verified",
  storage_form: "raw_file",
  stored_size: 1024,
  decoded_size: 1024,
  is_encrypted: false,
  is_nested_rpf: false,
  name_source: "dictionary",
};

const mockStudioPayload: VehicleStudioPayload = {
  summary: {
    drawable_count: 1,
    primitive_count: 11,
    vertex_count: 624,
    triangle_count: 312,
    aabb_min: [-1, -0.5, -2.2],
    aabb_max: [1, 1.3, 2.2],
    names: ["vehicles/vice_gt.zft"],
    lod_count: 2,
    bone_count: 11,
    material_count: 5,
    is_vehicle: true,
    has_hi_variant: true,
    bcpack_missing: true,
  },
  glb_base64: "Z2xURgIAAAA=",
  available_lods: [0, 1],
  active_lod: 0,
  has_hi_variant: true,
  using_hi_variant: false,
  is_vehicle: true,
  bones: [
    { index: 0, name: "chassis", parent: null, category: "chassis", articulation_axis: null, min_angle_deg: 0, max_angle_deg: 0, default_angle_deg: 0, local_pos: [0, 0, 0] },
    { index: 1, name: "door_dside_f", parent: 0, category: "door", articulation_axis: "z", min_angle_deg: 0, max_angle_deg: -65, default_angle_deg: 0, local_pos: [-0.88, 0.52, 0.56] },
    { index: 2, name: "bonnet", parent: 0, category: "hood", articulation_axis: "x", min_angle_deg: 0, max_angle_deg: 52, default_angle_deg: 0, local_pos: [0, 0.68, 0.78] },
  ],
  parts: [
    { id: "part_chassis", name: "chassis", bone_name: "chassis", category: "chassis", default_visible: true, triangle_count: 120 },
    { id: "part_extra_1", name: "extra_1", bone_name: "extra_1", category: "extra", default_visible: true, triangle_count: 24 },
  ],
  materials: [
    {
      index: 0,
      name: "d0_shader0_paint",
      role: "paint",
      diffuse_source: "companion_ztd",
      normal_source: "companion_ztd",
      roughness_source: "ttpf",
      diffuse_name: "vice_gt_body",
      bcpack_blocked: true,
    },
  ],
  liveries: [{ id: "vice_gt_livery_1", name: "vice_gt_livery_1", png_base64: "iVBORw0KGgo=" }],
  available_rims: [
    {
      id: "wheel_sport",
      name: "wheel_sport",
      archive_path: "vehicles.rpf",
      entry_name64_hex: "0x7c10ab0022990003",
      type_id: 2,
    },
  ],
  active_rim_id: null,
  bcpack_missing: true,
  bcpack_missing_count: 1,
  texture_sources: { embedded: 0, companion_ztd: 2, ttpf: 0, fallback: 1, bcpack_blocked: 1 },
};

describe("Vehicle Studio & Vehicles Filter (Jalon 2)", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("filters Vehicles category inside ExplorerView", () => {
    render(
      <I18nProvider>
        <ExplorerView
          profile={mockProfile}
          archives={[]}
          selectedArchivePath={null}
          onSelectArchive={() => {}}
          entries={[vehicleEntry, audioEntry]}
          totalInArchive={2}
          hasMore={false}
          loadingMore={false}
          onLoadMore={() => {}}
          sortBy="name"
          sortDir="asc"
          onChangeSort={() => {}}
          searchResult={null}
          searchFilters={{ extension: "", assetKind: "", specCoverage: "" }}
          onChangeSearchFilters={() => {}}
          onApplySearchFilters={() => {}}
          onLoadMoreSearch={() => {}}
          searchHasMore={false}
          onClearSearch={() => {}}
          selectedEntry={null}
          selectedEntryIds={new Set()}
          onSelectEntry={() => {}}
          onToggleSelectAll={() => {}}
          onBatchExtract={() => {}}
          preview={null}
          previewLoading={false}
          viewMode="list"
          rightPaneOpen={false}
          editState={{ edit_mode_enabled: false, changes: [] }}
          favorites={[]}
          recents={[]}
          isFavorite={() => false}
          onToggleFavorite={() => {}}
          onRemoveFavorite={() => {}}
          onOpenBookmark={() => {}}
          onOpenDiff={() => {}}
          onInspectArchive={() => {}}
          onRevealInOs={() => {}}
          onCopyText={() => {}}
          onExtract={() => {}}
          onRenameLabel={async () => {}}
          onStageTextEdit={async () => {}}
          onExportTextureDds={async () => {}}
          onReplaceTexture={async () => {}}
          onPageTextures={() => {}}
          onReplaceAudioWav={async () => {}}
          onReplaceRawBin={async () => {}}
          onRevertChange={async () => {}}
          onRevertAll={async () => {}}
          onExportAsMod={async () => {}}
          onPageHex={() => {}}
          onExportAudioStream={async () => ({ ext: "wav", mime: "audio/wav", data_base64: "" })}
          onOpenExpandedModel={() => {}}
          onOpenModManager={() => {}}
          onReindex={() => {}}
        />
      </I18nProvider>
    );

    expect(screen.getByText("vehicles/vice_gt.zft")).toBeInTheDocument();
    expect(screen.getByText("audio/demo_tone.awc")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Vehicles" }));
    expect(screen.getByText("vehicles/vice_gt.zft")).toBeInTheDocument();
    expect(screen.queryByText("audio/demo_tone.awc")).not.toBeInTheDocument();
  });

  it("renders Tier 1 ModelInspector telemetry, LOD switcher, BCPack notice, and Garage CTA", () => {
    const onSelectLod = vi.fn();
    const onRequestExpand = vi.fn();
    const onLoadBcpackTables = vi.fn(async () => {});
    const summary: ModelSummary = {
      ...mockStudioPayload.summary,
    };

    render(
      <I18nProvider>
        <ModelInspector
          filename="vehicles/vice_gt.zft"
          summary={summary}
          glbBase64="Z2xURgIAAAA="
          activeLod={0}
          onSelectLod={onSelectLod}
          onLoadBcpackTables={onLoadBcpackTables}
          onRequestExpand={onRequestExpand}
        />
      </I18nProvider>
    );

    expect(screen.getByText(/2 LOD/)).toBeInTheDocument();
    expect(screen.getByText(/11 bones/)).toBeInTheDocument();
    expect(screen.getByText(/5 mats/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "LOD1" }));
    expect(onSelectLod).toHaveBeenCalledWith(1);

    fireEvent.click(screen.getByRole("button", { name: "Load bcpack-tables.bin" }));
    expect(onLoadBcpackTables).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole("button", { name: "Vehicle Garage" }));
    expect(onRequestExpand).toHaveBeenCalledTimes(1);
  });

  it("supports VehicleStudioModal tabs, LOD/_hi, paint, bones, parts, rim swap, BCPack reload, and Raw/Assembled export", async () => {
    const loadSpy = vi
      .spyOn(viceviApi, "loadVehicleStudio")
      .mockResolvedValue(mockStudioPayload);
    const exportSpy = vi.spyOn(viceviApi, "exportVehicleGlb").mockResolvedValue({
      filename: "vice_gt_assembled.glb",
      ext: "glb",
      mime: "model/gltf-binary",
      data_base64: "Z2xURgIAAAA=",
    });
    const onLoadBcpackTables = vi.fn(async () => {});

    render(
      <I18nProvider>
        <VehicleStudioModal
          profileId="prof-1"
          entry={vehicleEntry}
          onClose={() => {}}
          onLoadBcpackTables={onLoadBcpackTables}
        />
      </I18nProvider>
    );

    await waitFor(() => expect(loadSpy).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(screen.getByText("Vehicle")).toBeInTheDocument());

    // BCPack banner reload
    fireEvent.click(screen.getByRole("button", { name: "Load bcpack-tables.bin" }));
    await waitFor(() => expect(onLoadBcpackTables).toHaveBeenCalledTimes(1));

    // LOD1 and _hi variant
    fireEvent.click(screen.getByRole("button", { name: "LOD1" }));
    await waitFor(() =>
      expect(loadSpy).toHaveBeenLastCalledWith(
        "prof-1",
        "vehicles.rpf",
        vehicleEntry.name64_hex,
        3,
        expect.objectContaining({ lodIndex: 1 })
      )
    );
    fireEvent.click(screen.getByRole("button", { name: "HD (_hi)" }));
    await waitFor(() =>
      expect(loadSpy).toHaveBeenLastCalledWith(
        "prof-1",
        "vehicles.rpf",
        vehicleEntry.name64_hex,
        3,
        expect.objectContaining({ useHiVariant: true })
      )
    );

    // Paint recipe
    fireEvent.click(screen.getByRole("button", { name: "Pearlescent" }));

    // Parts & Bones tab
    fireEvent.click(screen.getByRole("tab", { name: "Parts & Bones" }));
    fireEvent.click(screen.getByRole("button", { name: "Doors" }));
    expect(screen.getByText("-65°")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /extra_1/ }));

    // Wheels tab -> rim swap
    fireEvent.click(screen.getByRole("tab", { name: "Wheels" }));
    fireEvent.click(screen.getByRole("button", { name: /wheel_sport/ }));
    await waitFor(() =>
      expect(loadSpy).toHaveBeenLastCalledWith(
        "prof-1",
        "vehicles.rpf",
        vehicleEntry.name64_hex,
        3,
        expect.objectContaining({ rimName64Hex: "0x7c10ab0022990003" })
      )
    );

    // Materials tab
    fireEvent.click(screen.getByRole("tab", { name: "Materials" }));
    expect(screen.getByText("vice_gt_body")).toBeInTheDocument();

    // Raw & Assembled GLB export
    fireEvent.click(screen.getByRole("button", { name: "Export Raw .glb" }));
    await waitFor(() =>
      expect(exportSpy).toHaveBeenCalledWith(
        "prof-1",
        "vehicles.rpf",
        vehicleEntry.name64_hex,
        3,
        expect.objectContaining({ mode: "raw" })
      )
    );

    fireEvent.click(screen.getByRole("button", { name: "Export Assembled .glb" }));
    await waitFor(() =>
      expect(exportSpy).toHaveBeenCalledWith(
        "prof-1",
        "vehicles.rpf",
        vehicleEntry.name64_hex,
        3,
        expect.objectContaining({
          mode: "assembled",
          paint_recipe: "pearlescent",
          hidden_parts: ["part_extra_1"],
        })
      )
    );
  });
});
