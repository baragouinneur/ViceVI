import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ArchiveInspectModal } from "../components/ArchiveInspectModal";
import { AudioInspector } from "../components/inspector/AudioInspector";
import { TextMetadataInspector } from "../components/inspector/TextMetadataInspector";
import { TextureInspector } from "../components/inspector/TextureInspector";
import { I18nProvider } from "../i18n";
import { viceviApi } from "../api/vicevi";
import type { AwcStreamSummary, TexturePreviewItem } from "../types/vicevi";

function withI18n(ui: React.ReactElement, locale: "en" | "fr" = "en") {
  window.localStorage.setItem("vicevi.locale", locale);
  return render(<I18nProvider>{ui}</I18nProvider>);
}

describe("Inspectors and ArchiveInspectModal", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it("truncates TextMetadataInspector at 200 lines and toggles Show All / Collapse", async () => {
    const user = userEvent.setup();
    const lines = Array.from({ length: 240 }, (_, i) => `line-${i + 1}`);
    withI18n(
      <TextMetadataInspector
        language="xml"
        content={lines.join("\n")}
        editable={false}
        editMode={false}
        onStageEdit={vi.fn().mockResolvedValue(undefined)}
      />
    );

    expect(screen.getByText("line-200")).toBeInTheDocument();
    expect(screen.queryByText("line-240")).not.toBeInTheDocument();
    expect(screen.getByText(/Showing first 200 lines of 240/i)).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Show All Lines" }));
    expect(screen.getByText("line-240")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Show First 200" }));
    expect(screen.queryByText("line-240")).not.toBeInTheDocument();
  });

  it("paginates TextureInspector and invokes onPageTextures for Next and Prev", async () => {
    const user = userEvent.setup();
    const onPageTextures = vi.fn();
    const pageItems: TexturePreviewItem[] = [
      {
        name: "tex_64",
        hash_hex: "0x1111",
        width: 64,
        height: 64,
        mips: 4,
        dxgi: 71,
        format_name: "BC1_UNORM",
        tile_mode: 0,
        png_base64: null,
        note: "synthetic",
      },
      {
        name: "tex_65",
        hash_hex: "0x2222",
        width: 64,
        height: 64,
        mips: 4,
        dxgi: 71,
        format_name: "BC1_UNORM",
        tile_mode: 0,
        png_base64: null,
        note: "synthetic",
      },
    ];

    withI18n(
      <TextureInspector
        textures={pageItems}
        totalTextures={140}
        offset={64}
        editable={false}
        onExportDds={vi.fn().mockResolvedValue(undefined)}
        onReplaceTexture={vi.fn().mockResolvedValue(undefined)}
        onPageTextures={onPageTextures}
      />
    );

    expect(screen.getByText(/Showing 65–66 of 140/i)).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: /Next/i }));
    expect(onPageTextures).toHaveBeenCalledWith(128);

    await user.click(screen.getByRole("button", { name: /Prev/i }));
    expect(onPageTextures).toHaveBeenCalledWith(0);
  });

  it("loads ArchiveInspectModal, switches between Integrity and Info tabs, and closes on Escape", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    vi.spyOn(viceviApi, "verifyArchiveIntegrity").mockResolvedValue({
      archive: "common.rpf",
      entry_count: 12,
      nested_count: 1,
      signature_status: "valid",
      toc_encrypted: false,
      unknown_columns: [],
      issues: [],
    });
    vi.spyOn(viceviApi, "getArchiveInfo").mockResolvedValue({
      archive_virtual_path: "common.rpf",
      archive_id_hex: "0x00000001",
      platform_tag_hex: "0x00000002",
      front_size: 4096,
      toc_end: 2048,
      trailing_block_len: 0,
      entry_count: 12,
      nested_count: 1,
      resource_count: 5,
      encrypted_entry_count: 0,
      column_count: 1,
      trailer_column_count: 0,
      index_width: 4,
      flags: 7,
      toc_cipher: 0,
      toc_encrypted: false,
      type_set_hash_hex: "0xdeadbeef",
      types_present: [0, 1],
      columns: [
        {
          hash_hex: "0x12345678",
          name: "name_hash",
          value_count: 12,
          stride: 8,
          is_trailer: false,
          known: true,
        },
      ],
      unknown_columns_hex: [],
      unknown_columns_detail: [],
      section_b_chunk_ids: [],
      section_b_chunks: [],
      unpreserved_section_b_chunks: [],
      signature_status: "valid",
      can_rebuild_safely: true,
      rebuild_refusals: [],
    });

    withI18n(
      <ArchiveInspectModal
        profileId="prof-1"
        archiveVirtualPath="common.rpf"
        onClose={onClose}
      />
    );

    await waitFor(() => {
      expect(screen.getByText("Integrity check passed")).toBeInTheDocument();
    });

    await user.click(screen.getByRole("tab", { name: /Header & TOC Info/i }));
    await waitFor(() => {
      expect(screen.getByText("0xdeadbeef")).toBeInTheDocument();
      expect(screen.getByText("name_hash")).toBeInTheDocument();
    });

    fireEvent.keyDown(window, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("handles keyboard seeking on AudioInspector slider", () => {
    const streams: AwcStreamSummary[] = [
      {
        index: 0,
        id: 0x101,
        codec_name: "PCM",
        codec_id: 0,
        sample_rate: 48000,
        samples: 48000,
        duration_secs: 1,
        export_ext: "wav",
        waveform_peaks: [0.3, 0.7, 0.5],
      },
    ];

    withI18n(
      <AudioInspector
        streams={streams}
        onExportStream={vi.fn().mockResolvedValue({ ext: "wav", mime: "audio/wav", data_base64: "" })}
        onReplaceStreamWav={vi.fn().mockResolvedValue(undefined)}
      />
    );

    const slider = screen.getByRole("slider", { name: "Waveform scrubber" });
    expect(slider).toHaveAttribute("aria-valuenow", "0");

    fireEvent.keyDown(slider, { key: "ArrowRight" });
    expect(slider).toHaveAttribute("aria-valuenow", "5");

    fireEvent.keyDown(slider, { key: "ArrowRight", shiftKey: true });
    expect(slider).toHaveAttribute("aria-valuenow", "15");

    fireEvent.keyDown(slider, { key: "ArrowLeft" });
    expect(slider).toHaveAttribute("aria-valuenow", "10");

    fireEvent.keyDown(slider, { key: "End" });
    expect(slider).toHaveAttribute("aria-valuenow", "100");

    fireEvent.keyDown(slider, { key: "Home" });
    expect(slider).toHaveAttribute("aria-valuenow", "0");
  });
});
