import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { viceviApi } from "../api/vicevi";
import { TextureInspector } from "../components/inspector/TextureInspector";
import { RetailDiagnosticModal } from "../components/RetailDiagnosticModal";
import { I18nProvider } from "../i18n";
import type { RetailDiagnosticReport } from "../types/vicevi";

const mockReport: RetailDiagnosticReport = {
  game_dir: "/games/gtavi",
  platform: "xbox_series",
  overall_status: "partial",
  executable: {
    found: true,
    path: "/games/gtavi/game_scarlett_master.exe",
    sha256: "cd".repeat(32),
    scan_ok: true,
    scan_error: null,
    decrypt_key_count: 10,
    encrypt_key_count: 12,
    rsa_key_count: 2,
    decrypt_key_ids: ["0x10000001"],
    encrypt_key_ids: ["0x10000002"],
    candidate_table_sets: 2,
    decrypt_tables_settled: true,
    encrypt_tables_settled: true,
  },
  bcpack: {
    found: false,
    path: null,
    valid: false,
    error: null,
  },
  archives_total: 4,
  archives_opened: 4,
  archives_failed: 0,
  rsa_verified: 4,
  rsa_failed: 0,
  total_entries: 120,
  encrypted_entries: 15,
  zft_fragments_found: 8,
  ttpf_stores_found: 1,
  ttpf_with_bcpack: 1,
  bcpack_sample_decode_ok: null,
  toc_descriptors_resolved: [4],
  encrypt_tables_settled: true,
  samples: [
    {
      rel_path: "vehicles.rpf",
      opened: true,
      entry_count: 32,
      toc_encrypted: true,
      toc_descriptor: 4,
      rsa_status: "valid",
      ctr_sample_ok: true,
      zft_count: 8,
      error: null,
    },
  ],
  recommendations: ["Supply bcpack-tables.bin to decode BCPack textures."],
};

describe("BCPack banner & RetailDiagnosticModal", () => {
  it("shows non-blocking BCPack banner in TextureInspector and triggers onLoadBcpackTables", async () => {
    window.localStorage.setItem("vicevi.locale", "en");
    const user = userEvent.setup();
    const onLoadBcpackTables = vi.fn().mockResolvedValue(undefined);

    render(
      <I18nProvider>
        <TextureInspector
          textures={[
            {
              name: "0x0000000000000001",
              hash_hex: "0x0000000000000001",
              width: 256,
              height: 256,
              mips: 9,
              dxgi: 98,
              format_name: "BC7_UNORM",
              tile_mode: 1,
              png_base64: null,
              note: "supply bcpack-tables.bin to decode",
            },
          ]}
          editable={false}
          bcpackMissing={true}
          onLoadBcpackTables={onLoadBcpackTables}
          onExportDds={vi.fn().mockResolvedValue(undefined)}
          onReplaceTexture={vi.fn().mockResolvedValue(undefined)}
        />
      </I18nProvider>
    );

    expect(screen.getByText(/Xbox BCPack chunks detected/i)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Load bcpack-tables.bin" }));
    expect(onLoadBcpackTables).toHaveBeenCalledTimes(1);
  });

  it("runs diagnostic, displays counts and zero-key notice, and copies JSON report", async () => {
    window.localStorage.setItem("vicevi.locale", "en");
    const user = userEvent.setup();
    const spy = vi.spyOn(viceviApi, "diagnoseRetailInstall").mockResolvedValue(mockReport);
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    });

    render(
      <I18nProvider>
        <RetailDiagnosticModal
          open={true}
          profileId="prof-1"
          profileName="Retail Xbox"
          onClose={vi.fn()}
        />
      </I18nProvider>
    );

    await waitFor(() => {
      expect(spy).toHaveBeenCalledWith("prof-1");
    });
    expect(screen.getByText(/Zero raw key material/i)).toBeInTheDocument();
    expect(screen.getByText("Partial")).toBeInTheDocument();
    expect(screen.getByText(/10 dec \/ 12 enc \/ 2 RSA/i)).toBeInTheDocument();
    expect(screen.getByText(/\.zft fragments: 8/i)).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: /Copy JSON Report/i }));
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledTimes(1);
    });
    expect(writeText.mock.calls[0][0]).toContain('"overall_status": "partial"');

    spy.mockRestore();
  });
});
