import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { I18nProvider } from "../i18n";
import { HarvestModal } from "../components/HarvestModal";
import { InspectorPane } from "../components/InspectorPane";
import { StatusBar } from "../components/StatusBar";
import { viceviApi } from "../api/vicevi";
import type { EntryRow, HarvestProgress } from "../types/vicevi";

const mockEntry: EntryRow = {
  id: 1,
  archive_id: 1,
  archive_path: "common.rpf",
  entry_index: 0,
  virtual_path: "common.rpf/meta/demo.zmt",
  display_name: "meta/demo.zmt",
  extension: "zmt",
  name64_hex: "0x1122334455667788",
  joaat_hex: null,
  type_id: 11,
  asset_kind: "metadata_psin",
  spec_coverage: "partial",
  storage_form: "chunked_file",
  stored_size: 128,
  decoded_size: 256,
  is_encrypted: false,
  is_nested_rpf: false,
  name_source: "dictionary",
};

describe("Research Mode (RO) & Local String Harvester", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it("hides Research (RO) badge and tab when researchMode is OFF, and shows strictly read-only UI when ON", async () => {
    const inspectSpy = vi.spyOn(viceviApi, "inspectEntryResearch").mockResolvedValue({
      format_id: "PSIN (PSO v122)",
      confidence: "partial",
      read_only: true,
      byte_len: 256,
      magic_hex: "50 53 49 4e",
      entropy: 4.5,
      warnings: ["Unverified chunk LSNS; read-only."],
      sections: [
        {
          title: "IFF Chunk LSNS",
          summary: "offset 0x8, 16 B",
          fields: [{ label: "FourCC", value: "LSNS" }],
          hex_sample: "ab ab ab ab",
        },
      ],
      raw_strings: ["PSIN", "LSNS"],
    });

    const { rerender } = render(
      <I18nProvider>
        <StatusBar
          activeProfile={null}
          archivesCount={0}
          progress={null}
          onPause={vi.fn()}
          onResume={vi.fn()}
          onCancel={vi.fn()}
          onReindex={vi.fn()}
          onOpenProfilesInSettings={vi.fn()}
          selectedLabel={null}
          selectedSize={null}
          editMode={false}
          isPreviewMode={true}
          researchMode={false}
        />
        <InspectorPane
          profileId="p1"
          entry={mockEntry}
          preview={null}
          loading={false}
          editMode={false}
          researchMode={false}
          onExtract={vi.fn()}
          onRenameLabel={vi.fn()}
          onStageTextEdit={vi.fn()}
          onExportTextureDds={vi.fn()}
          onReplaceTexture={vi.fn()}
          onReplaceAudioWav={vi.fn()}
          onReplaceRawBin={vi.fn()}
          onPageHex={vi.fn()}
          onExportAudioStream={vi.fn()}
          onOpenExpandedModel={vi.fn()}
          onOpenModManager={vi.fn()}
        />
      </I18nProvider>
    );

    expect(screen.queryByText(/Research \(RO\)|Recherche \(LS\)/)).toBeNull();

    rerender(
      <I18nProvider>
        <StatusBar
          activeProfile={null}
          archivesCount={0}
          progress={null}
          onPause={vi.fn()}
          onResume={vi.fn()}
          onCancel={vi.fn()}
          onReindex={vi.fn()}
          onOpenProfilesInSettings={vi.fn()}
          selectedLabel={null}
          selectedSize={null}
          editMode={false}
          isPreviewMode={true}
          researchMode={true}
        />
        <InspectorPane
          profileId="p1"
          entry={mockEntry}
          preview={null}
          loading={false}
          editMode={false}
          researchMode={true}
          onExtract={vi.fn()}
          onRenameLabel={vi.fn()}
          onStageTextEdit={vi.fn()}
          onExportTextureDds={vi.fn()}
          onReplaceTexture={vi.fn()}
          onReplaceAudioWav={vi.fn()}
          onReplaceRawBin={vi.fn()}
          onPageHex={vi.fn()}
          onExportAudioStream={vi.fn()}
          onOpenExpandedModel={vi.fn()}
          onOpenModManager={vi.fn()}
        />
      </I18nProvider>
    );

    const badges = screen.getAllByText(/Research \(RO\)|Recherche \(LS\)/);
    expect(badges.length).toBeGreaterThanOrEqual(2);
    fireEvent.click(screen.getByRole("tab", { name: /Research \(RO\)|Recherche \(LS\)/ }));

    await waitFor(() => expect(inspectSpy).toHaveBeenCalled());
    await waitFor(() => expect(screen.getByText("PSIN (PSO v122)")).toBeTruthy());
    expect(screen.getByRole("note")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /save|repack|enregistrer/i })).toBeNull();
  });

  it("starts local harvest and displays live progress counters", async () => {
    const progress: HarvestProgress = {
      phase: "done",
      sources_scanned: 3,
      sources_total: 3,
      bytes_scanned: 2048,
      names_discovered: 5,
      entries_updated: 5,
      current_source: null,
      finished: true,
      cancelled: false,
      error: null,
    };
    const startSpy = vi.spyOn(viceviApi, "startHarvest").mockResolvedValue(progress);
    const onProgressUpdate = vi.fn();

    render(
      <I18nProvider>
        <HarvestModal
          open={true}
          profileId="p1"
          progress={progress}
          onProgressUpdate={onProgressUpdate}
          onClose={vi.fn()}
          onToast={vi.fn()}
        />
      </I18nProvider>
    );

    fireEvent.click(screen.getByRole("button", { name: /Start Harvest|Lancer la récolte/i }));
    await waitFor(() => expect(startSpy).toHaveBeenCalledWith("p1", true, true));
    expect(onProgressUpdate).toHaveBeenCalledWith(progress);
    expect(screen.getByText("100%")).toBeTruthy();
    expect(screen.getAllByText("5").length).toBeGreaterThanOrEqual(2);
  });
});
