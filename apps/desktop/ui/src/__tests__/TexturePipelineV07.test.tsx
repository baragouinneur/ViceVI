import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { TextureInspector } from "../components/inspector/TextureInspector";
import { ModManagerView } from "../components/ModManagerView";
import { I18nProvider } from "../i18n";
import type {
  DeployPreflight,
  GameProfile,
  TextureMipPreview,
  TexturePreviewItem,
} from "../types/vicevi";

const SAMPLE_PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

const multiMipTex: TexturePreviewItem = {
  name: "car_body_albedo",
  hash_hex: "0x12345678",
  width: 64,
  height: 64,
  mips: 3,
  dxgi: 98,
  format_name: "BC7_UNORM",
  tile_mode: 5,
  png_base64: SAMPLE_PNG,
  note: null,
};

const baseProfile: GameProfile = {
  id: "prof-v07",
  name: "GTA VI Xbox",
  game_dir: "/games/gtavi",
  platform: "xbox_series",
  exe_path: null,
  external_tables_path: null,
  external_keys_path: null,
  max_nested_depth: 8,
  created_at: "2026-01-01T00:00:00Z",
  last_opened_at: "2026-01-02T00:00:00Z",
  last_indexed_at: "2026-01-02T00:00:00Z",
};

describe("v0.7.0 TexturePipeline UX & loose_ttpf preflight", () => {
  beforeEach(() => {
    window.localStorage.setItem("vicevi.locale", "en");
  });

  it("supports zoom in/out, fit reset, and pixelated rendering at >= 2x", async () => {
    const user = userEvent.setup();
    const { container } = render(
      <I18nProvider>
        <TextureInspector
          textures={[multiMipTex]}
          totalTextures={1}
          editable={false}
          onExportDds={vi.fn().mockResolvedValue(undefined)}
          onReplaceTexture={vi.fn().mockResolvedValue(undefined)}
        />
      </I18nProvider>
    );

    const zoomInBtn = screen.getByRole("button", { name: "Zoom in" });
    const fitBtn = screen.getByRole("button", { name: "Fit" });
    const canvas = container.querySelector("canvas")!;

    expect(screen.getByText("100%")).toBeInTheDocument();
    await user.click(zoomInBtn);
    await user.click(zoomInBtn);
    await user.click(zoomInBtn);
    await user.click(zoomInBtn); // ~2.44x -> pixelated
    expect(canvas.style.imageRendering).toBe("pixelated");

    await user.click(fitBtn);
    expect(screen.getByText("100%")).toBeInTheDocument();
    expect(canvas.style.imageRendering).toBe("auto");
  });

  it("switches mipmap levels via onLoadMip and updates footer dimensions", async () => {
    const user = userEvent.setup();
    const onLoadMip = vi.fn<(idx: number, mip: number) => Promise<TextureMipPreview>>().mockResolvedValue({
      texture_index: 0,
      mip_level: 1,
      width: 32,
      height: 32,
      png_base64: SAMPLE_PNG,
      note: null,
    });

    render(
      <I18nProvider>
        <TextureInspector
          textures={[multiMipTex]}
          totalTextures={1}
          editable={false}
          onExportDds={vi.fn().mockResolvedValue(undefined)}
          onLoadMip={onLoadMip}
          onReplaceTexture={vi.fn().mockResolvedValue(undefined)}
        />
      </I18nProvider>
    );

    const mipSelect = screen.getByLabelText("Mipmap level");
    await user.selectOptions(mipSelect, "1");

    await waitFor(() => {
      expect(onLoadMip).toHaveBeenCalledWith(0, 1);
      expect(screen.getByText(/32×32 \(Mip 1\)/)).toBeInTheDocument();
    });
  });

  it("exposes Export All PNG/DDS even on read-only BCPack .ttpf stores", async () => {
    const user = userEvent.setup();
    const onExportAll = vi.fn().mockResolvedValue(undefined);
    render(
      <I18nProvider>
        <TextureInspector
          textures={[multiMipTex]}
          totalTextures={1}
          editable={false}
          canAddRemove={false}
          onExportDds={vi.fn().mockResolvedValue(undefined)}
          onExportAll={onExportAll}
          onReplaceTexture={vi.fn().mockResolvedValue(undefined)}
        />
      </I18nProvider>
    );

    await user.click(screen.getByRole("button", { name: "All PNG" }));
    await user.click(screen.getByRole("button", { name: "All DDS" }));
    expect(onExportAll).toHaveBeenNthCalledWith(1, "png");
    expect(onExportAll).toHaveBeenNthCalledWith(2, "dds");
    expect(screen.queryByRole("button", { name: "Add" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Remove" })).not.toBeInTheDocument();
  });

  it("shows Add/Remove controls only for editable .ztd and disables Remove when only 1 texture remains", async () => {
    const user = userEvent.setup();
    const onAdd = vi.fn().mockResolvedValue(undefined);
    const onRemove = vi.fn().mockResolvedValue(undefined);

    const { rerender } = render(
      <I18nProvider>
        <TextureInspector
          textures={[multiMipTex]}
          totalTextures={1}
          editable={true}
          canAddRemove={true}
          onExportDds={vi.fn().mockResolvedValue(undefined)}
          onReplaceTexture={vi.fn().mockResolvedValue(undefined)}
          onAddTexture={onAdd}
          onRemoveTexture={onRemove}
        />
      </I18nProvider>
    );

    expect(screen.getByRole("button", { name: "Add" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Remove" })).toBeDisabled();

    // Hide on loose .ttpf (canAddRemove={false}).
    rerender(
      <I18nProvider>
        <TextureInspector
          textures={[multiMipTex]}
          totalTextures={2}
          editable={true}
          canAddRemove={false}
          onExportDds={vi.fn().mockResolvedValue(undefined)}
          onReplaceTexture={vi.fn().mockResolvedValue(undefined)}
          onAddTexture={onAdd}
          onRemoveTexture={onRemove}
        />
      </I18nProvider>
    );
    expect(screen.queryByRole("button", { name: "Add" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Remove" })).not.toBeInTheDocument();

    // Enable Remove and confirm removal when total >= 2 on .ztd.
    rerender(
      <I18nProvider>
        <TextureInspector
          textures={[multiMipTex]}
          totalTextures={2}
          editable={true}
          canAddRemove={true}
          onExportDds={vi.fn().mockResolvedValue(undefined)}
          onReplaceTexture={vi.fn().mockResolvedValue(undefined)}
          onAddTexture={onAdd}
          onRemoveTexture={onRemove}
        />
      </I18nProvider>
    );
    await user.click(screen.getByRole("button", { name: "Remove" }));
    await user.click(screen.getByRole("button", { name: "Confirm" }));
    expect(onRemove).toHaveBeenCalledWith(0);
  });

  it("renders loose_ttpf preflight card as a green non-refused badge in ModManagerView", () => {
    const preflight: DeployPreflight = {
      ok: true,
      archives: [
        {
          archive: "textures/car_pack.ttpf",
          mode: "loose_ttpf",
          patch_count: 1,
          refusals: [],
        },
      ],
      conflicts: [],
      errors: [],
    };
    render(
      <I18nProvider>
        <ModManagerView
          profile={baseProfile}
          mods={[]}
          preflight={preflight}
          receipts={[]}
          searchText=""
          rightPaneOpen={true}
          onToggleMod={vi.fn().mockResolvedValue(undefined)}
          onReorderMods={vi.fn().mockResolvedValue(undefined)}
          onUninstallMod={vi.fn().mockResolvedValue(undefined)}
          onInstallModPackage={vi.fn().mockResolvedValue(undefined)}
          onRefreshPreflight={vi.fn().mockResolvedValue(undefined)}
          onDeploy={vi.fn().mockResolvedValue(undefined)}
          onRollback={vi.fn().mockResolvedValue(undefined)}
          onOpenExplorer={vi.fn()}
        />
      </I18nProvider>
    );

    const badge = screen.getByText("loose_ttpf");
    expect(badge).toHaveClass("pill-green");
    expect(screen.getByText(/Non-BCPack loose \.ttpf store replacement/i)).toBeInTheDocument();
  });
});
