import React from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { viceviApi } from "../api/vicevi";
import { HarvestModal } from "../components/HarvestModal";
import { VehicleStudioModal } from "../components/VehicleStudioModal";
import { AudioInspector } from "../components/inspector/AudioInspector";
import { ModelInspector } from "../components/inspector/ModelInspector";
import { TextMetadataInspector } from "../components/inspector/TextMetadataInspector";
import { TextTableInspector } from "../components/inspector/TextTableInspector";
import { TextureInspector } from "../components/inspector/TextureInspector";
import { I18nProvider } from "../i18n";
import type {
  AwcStreamSummary,
  EntryRow,
  HarvestProgress,
  ModelSummary,
  StudioTextureLink,
  TexturePreviewItem,
  VehicleStudioPayload,
} from "../types/vicevi";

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

const diffuseLink: StudioTextureLink = {
  slot: "diffuse",
  source: "companion_ztd",
  texture_name: "vice_gt_body",
  archive_path: "vehicles.rpf",
  entry_name64_hex: "0x7c10ab0022990002",
  entry_display_name: "vehicles/vice_gt.ztd",
  entry_type_id: 5,
  texture_index: 1,
  bcpack_blocked: false,
  editable: true,
};

function makeStudioPayload(withCollision: boolean): VehicleStudioPayload {
  return {
    summary: {
      drawable_count: 1,
      primitive_count: 4,
      vertex_count: 120,
      triangle_count: 60,
      aabb_min: [-1, -0.5, -2],
      aabb_max: [1, 1.2, 2],
      names: ["vehicles/vice_gt.zft"],
      lod_count: 1,
      bone_count: 2,
      material_count: 1,
      is_vehicle: true,
      has_hi_variant: false,
      bcpack_missing: false,
    },
    glb_base64: "Z2xURgIAAAA=",
    available_lods: [0],
    active_lod: 0,
    has_hi_variant: false,
    using_hi_variant: false,
    is_vehicle: true,
    bones: [],
    parts: [],
    materials: [
      {
        index: 0,
        name: "body_paint",
        role: "paint",
        diffuse_source: "companion_ztd",
        normal_source: "fallback",
        roughness_source: "fallback",
        diffuse_name: "vice_gt_body",
        diffuse_link: diffuseLink,
        bcpack_blocked: false,
      },
    ],
    liveries: [],
    available_rims: [],
    active_rim_id: null,
    bcpack_missing: false,
    bcpack_missing_count: 0,
    texture_sources: { embedded: 0, companion_ztd: 1, ttpf: 0, fallback: 2, bcpack_blocked: 0 },
    collision: withCollision
      ? {
          source_name: "vehicles/vice_gt.zbn",
          bound_count: 1,
          shape_count: 2,
          vertex_count: 16,
          edge_count: 24,
          aabb_min: [-1, -0.5, -2],
          aabb_max: [1, 1.2, 2],
          is_z_up: true,
          shapes: [
            {
              index: 0,
              kind: "Box",
              raw_type: 0,
              aabb_min: [-1, -0.5, -2],
              aabb_max: [1, 1.2, 2],
              radius: 2.5,
              vertex_count: 8,
              edge_count: 12,
              child_count: 0,
              is_aabb_fallback: false,
            },
          ],
          wireframe_segments: [-1, -0.5, -2, 1, -0.5, -2],
          wireframe_colors: [0.1, 0.9, 0.6, 0.1, 0.9, 0.6],
        }
      : null,
  };
}

describe("ViceVI v0.8.0 Polish", () => {
  afterEach(() => {
    vi.restoreAllMocks();
    window.localStorage.clear();
  });

  it("renders collision shape pill and defaults wireframe on for collision ModelInspector", () => {
    const summary: ModelSummary = {
      drawable_count: 1,
      primitive_count: 1,
      vertex_count: 8,
      triangle_count: 12,
      aabb_min: [-1, -1, -1],
      aabb_max: [1, 1, 1],
      names: ["models/demo_bounds.zbd"],
      is_collision: true,
      collision_shape_count: 3,
    };

    render(
      <I18nProvider>
        <ModelInspector filename="models/demo_bounds.zbd" summary={summary} glbBase64="Z2xURgIAAAA=" />
      </I18nProvider>
    );

    expect(screen.getByText(/3 shapes/)).toBeInTheDocument();
    const wireBtn = screen.getByRole("button", { name: "Wire" });
    expect(wireBtn).toHaveClass("btn-primary");
  });

  it("enables Studio collision toggle when collision data exists and disables with tooltip when absent", async () => {
    const loadSpy = vi
      .spyOn(viceviApi, "loadVehicleStudio")
      .mockResolvedValueOnce(makeStudioPayload(true))
      .mockResolvedValueOnce(makeStudioPayload(false));

    const { unmount } = render(
      <I18nProvider>
        <VehicleStudioModal profileId="prof-1" entry={vehicleEntry} onClose={() => {}} />
      </I18nProvider>
    );

    await waitFor(() => expect(loadSpy).toHaveBeenCalledTimes(1));
    const enabledBtn = await screen.findByRole("button", { name: /^Collision/ });
    expect(enabledBtn).not.toBeDisabled();
    fireEvent.click(enabledBtn);
    unmount();

    render(
      <I18nProvider>
        <VehicleStudioModal profileId="prof-1" entry={vehicleEntry} onClose={() => {}} />
      </I18nProvider>
    );

    await waitFor(() => expect(loadSpy).toHaveBeenCalledTimes(2));
    const disabledBtn = await screen.findByRole("button", { name: "Collision" });
    expect(disabledBtn).toBeDisabled();
    expect(disabledBtn).toHaveAttribute("title", "No companion collision (.zbn/.zbd) found");
  });

  it("triggers Material -> Texture inspect and replace (reloading Studio on success)", async () => {
    const loadSpy = vi
      .spyOn(viceviApi, "loadVehicleStudio")
      .mockResolvedValue(makeStudioPayload(true));
    const onInspect = vi.fn();
    const onReplace = vi.fn(async () => true);

    render(
      <I18nProvider>
        <VehicleStudioModal
          profileId="prof-1"
          entry={vehicleEntry}
          onClose={() => {}}
          onInspectTexture={onInspect}
          onReplaceTextureLink={onReplace}
        />
      </I18nProvider>
    );

    await waitFor(() => expect(loadSpy).toHaveBeenCalledTimes(1));
    fireEvent.click(screen.getByRole("tab", { name: "Materials" }));

    const inspectBtn = await screen.findByRole("button", { name: "Inspect texture" });
    fireEvent.click(inspectBtn);
    expect(onInspect).toHaveBeenCalledWith(diffuseLink);

    const replaceBtn = screen.getByRole("button", { name: "Replace texture" });
    fireEvent.click(replaceBtn);
    await waitFor(() => expect(onReplace).toHaveBeenCalledWith(diffuseLink));
    await waitFor(() => expect(loadSpy).toHaveBeenCalledTimes(2));
  });

  it("selects requestedTextureIndex in TextureInspector when nonce updates", () => {
    const textures: TexturePreviewItem[] = [
      {
        name: "tex_zero",
        hash_hex: "0x01",
        width: 64,
        height: 64,
        mips: 1,
        dxgi: 28,
        format_name: "RGBA8_UNORM",
        tile_mode: 5,
        png_base64: null,
        note: null,
      },
      {
        name: "tex_target",
        hash_hex: "0x02",
        width: 128,
        height: 128,
        mips: 1,
        dxgi: 28,
        format_name: "RGBA8_UNORM",
        tile_mode: 5,
        png_base64: null,
        note: null,
      },
    ];

    render(
      <I18nProvider>
        <TextureInspector
          textures={textures}
          totalTextures={2}
          offset={0}
          editable={false}
          requestedTextureIndex={1}
          requestedTextureNonce={1}
          onExportDds={async () => {}}
          onReplaceTexture={async () => {}}
          onPageTextures={() => {}}
        />
      </I18nProvider>
    );

    expect(screen.getByText(/128×128/)).toBeInTheDocument();
  });

  it("persists AudioInspector volume, toggles mute, and invokes Export All", async () => {
    const streams: AwcStreamSummary[] = [
      {
        index: 0,
        id: 101,
        codec_name: "PCM16",
        codec_id: 0,
        sample_rate: 48000,
        samples: 48000,
        duration_secs: 1,
        export_ext: "wav",
        waveform_peaks: [0.2, 0.8, 0.4],
      },
    ];
    const onExportAll = vi.fn(async () => {});

    render(
      <I18nProvider>
        <AudioInspector
          streams={streams}
          onExportStream={async () => ({ ext: "wav", mime: "audio/wav", data_base64: "" })}
          onExportAllStreams={onExportAll}
          onReplaceStreamWav={async () => {}}
        />
      </I18nProvider>
    );

    const slider = screen.getByRole("slider", { name: "Volume" });
    fireEvent.change(slider, { target: { value: "0.42" } });
    expect(window.localStorage.getItem("vicevi.audio.volume")).toBe("0.42");

    fireEvent.click(screen.getByRole("button", { name: "Mute" }));
    expect(screen.getByRole("button", { name: "Unmute" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Export All" }));
    await waitFor(() => expect(onExportAll).toHaveBeenCalledTimes(1));
  });

  it("supports Ctrl+F/Ctrl+H Find & Replace and PSIN harvester CTA in TextMetadataInspector", async () => {
    const onOpenHarvester = vi.fn();
    const onStageEdit = vi.fn(async () => {});

    const { container } = render(
      <I18nProvider>
        <TextMetadataInspector
          language="xml"
          content={"<root>\n  <Item>alpha</Item>\n  <Item>alpha</Item>\n</root>"}
          editable={true}
          editMode={true}
          psinStats={{ total_hashes: 10, resolved_hashes: 6, auto_harvested_now: 2 }}
          onOpenHarvester={onOpenHarvester}
          onStageEdit={onStageEdit}
        />
      </I18nProvider>
    );

    expect(screen.getByText(/hashes resolved: 6\/10/)).toBeInTheDocument();
    expect(screen.getByText(/\+2 Auto-harvested/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Harvest Local Names" }));
    expect(onOpenHarvester).toHaveBeenCalledTimes(1);

    const root = container.firstElementChild as HTMLElement;
    fireEvent.keyDown(root, { key: "f", ctrlKey: true });
    const findInput = await screen.findByPlaceholderText("Find…");
    fireEvent.change(findInput, { target: { value: "alpha" } });

    expect(container.querySelectorAll("mark.find-match").length).toBe(2);

    fireEvent.keyDown(root, { key: "h", ctrlKey: true });
    const replaceInput = await screen.findByPlaceholderText("Replace with…");
    fireEvent.change(replaceInput, { target: { value: "beta" } });
    fireEvent.click(screen.getByRole("button", { name: "Replace All" }));

    const textarea = container.querySelector("textarea") as HTMLTextAreaElement;
    expect(textarea).toBeTruthy();
    expect(textarea.value).toContain("<Item>beta</Item>");
    expect(textarea.value).not.toContain("alpha");
  });

  it("supports Find & Replace inside TextTableInspector in edit mode", async () => {
    const onStageJson = vi.fn(async () => {});
    const { container } = render(
      <I18nProvider>
        <TextTableInspector
          entries={[
            { hash: 1, hash_hex: "0x00000001", text: "Hello Vice" },
            { hash: 2, hash_hex: "0x00000002", text: "Welcome to Vice" },
          ]}
          groups={1}
          stringPages={1}
          editMode={true}
          onStageJson={onStageJson}
        />
      </I18nProvider>
    );

    const root = container.firstElementChild as HTMLElement;
    fireEvent.keyDown(root, { key: "h", ctrlKey: true });
    const findInput = screen.getByPlaceholderText("Filter hash or string...");
    fireEvent.change(findInput, { target: { value: "Vice" } });
    const replaceInput = await screen.findByPlaceholderText("Replace with…");
    fireEvent.change(replaceInput, { target: { value: "Leonida" } });
    fireEvent.click(screen.getByRole("button", { name: "Replace All" }));
    fireEvent.change(findInput, { target: { value: "" } });

    await waitFor(() => {
      expect(screen.getByDisplayValue("Hello Leonida")).toBeInTheDocument();
      expect(screen.getByDisplayValue("Welcome to Leonida")).toBeInTheDocument();
    });
  });

  it("displays PSIN resolved hash count in HarvestModal", () => {
    const progress: HarvestProgress = {
      phase: "done",
      sources_scanned: 4,
      sources_total: 4,
      bytes_scanned: 2048,
      names_discovered: 12,
      entries_updated: 3,
      psin_hashes_resolved: 7,
      current_source: null,
      finished: true,
      cancelled: false,
      error: null,
    };

    render(
      <I18nProvider>
        <HarvestModal
          open={true}
          profileId="prof-1"
          progress={progress}
          onProgressUpdate={() => {}}
          onClose={() => {}}
          onToast={() => {}}
        />
      </I18nProvider>
    );

    expect(screen.getByText(/PSIN hashes resolved/)).toBeInTheDocument();
    expect(screen.getByText("7")).toBeInTheDocument();
  });
});
