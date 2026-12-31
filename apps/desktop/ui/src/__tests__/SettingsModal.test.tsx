import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { SettingsModal } from "../components/SettingsModal";
import { I18nProvider } from "../i18n";
import type { GameProfile, ProfileValidation } from "../types/vicevi";

const profile: GameProfile = {
  id: "prof-1",
  name: "Vice Test Profile",
  game_dir: "/games/gtavi",
  platform: "xbox_series",
  exe_path: null,
  external_tables_path: "/keys/old_tables.bin",
  external_keys_path: "/keys/old_keys.bin",
  max_nested_depth: 6,
  created_at: "2026-01-01T00:00:00Z",
  last_opened_at: "2026-01-02T00:00:00Z",
  last_indexed_at: "2026-01-02T00:00:00Z",
};

const validations: Record<string, ProfileValidation> = {
  "prof-1": {
    profile_id: "prof-1",
    status: "valid",
    message: "OK",
    rpf_count: 5,
    exe_found: true,
  },
};

function renderSettings(overrides: Partial<React.ComponentProps<typeof SettingsModal>> = {}) {
  window.localStorage.setItem("vicevi.locale", "en");
  const props: React.ComponentProps<typeof SettingsModal> = {
    profiles: [profile],
    activeProfile: profile,
    validations,
    keySourceStatus: {
      source: "external_files",
      has_decrypt_support: true,
      detail: "loaded",
    },
    maxNestedDepth: 6,
    onChangeMaxNestedDepth: vi.fn(),
    onClose: vi.fn(),
    onSelectProfile: vi.fn().mockResolvedValue(undefined),
    onAddProfile: vi.fn().mockResolvedValue(undefined),
    onRelinkProfile: vi.fn().mockResolvedValue(undefined),
    onRemoveProfile: vi.fn().mockResolvedValue(undefined),
    onSaveProfileSettings: vi.fn().mockResolvedValue(undefined),
    onLaunchDevSandbox: vi.fn().mockResolvedValue(undefined),
    onImportDictionary: vi.fn().mockResolvedValue({
      lines_read: 10,
      entries_added: 8,
      entries_updated: 2,
      mismatched_hashes: 0,
    }),
    onFullReindex: vi.fn(),
    onCheckForUpdates: vi.fn().mockResolvedValue({
      current_version: "0.4.5",
      latest_version: "0.4.5",
      update_available: false,
      status: "up_to_date",
      message: "Up to date",
      release_name: null,
      release_notes: null,
      published_at: null,
      release_url: null,
      download_url: null,
      download_name: null,
      checksums_url: null,
      is_official_repo: true,
      checked_repo: "baragouinneur/ViceVI",
      install_mode: "linux_portable",
      auto_apply_supported: false,
    }),
    onOpenReleaseUrl: vi.fn().mockResolvedValue(undefined),
    autoUpdateEnabled: false,
    onToggleAutoUpdate: vi.fn(),
    pendingUpdate: null,
    applyingUpdate: false,
    onAutoCheckAndDownload: vi.fn().mockResolvedValue({
      status: "up_to_date",
      message: "Up to date",
      install_mode: "linux_portable",
      pending: null,
    }),
    onApplyPendingUpdate: vi.fn().mockResolvedValue(undefined),
    ...overrides,
  };
  const view = render(
    <I18nProvider>
      <SettingsModal {...props} />
    </I18nProvider>
  );
  return { ...view, props };
}

describe("SettingsModal", () => {
  it("saves external tables/keys paths and maxNestedDepth via onSaveProfileSettings", async () => {
    const user = userEvent.setup();
    const { props } = renderSettings({ maxNestedDepth: 9 });

    const tablesInput = screen.getByLabelText(/External tables\.bin/i);
    const keysInput = screen.getByLabelText(/External keys\.bin/i);
    const bcpackInput = screen.getByLabelText(/BCPack tables/i);
    await user.clear(tablesInput);
    await user.type(tablesInput, "/keys/new_tables.bin");
    await user.clear(keysInput);
    await user.type(keysInput, "/keys/new_keys.bin");
    await user.type(bcpackInput, "/keys/bcpack-tables.bin");

    await user.click(screen.getByRole("button", { name: "Save Settings" }));
    expect(props.onSaveProfileSettings).toHaveBeenCalledWith({
      externalTablesPath: "/keys/new_tables.bin",
      externalKeysPath: "/keys/new_keys.bin",
      bcpackTablesPath: "/keys/bcpack-tables.bin",
      maxNestedDepth: 9,
    });
    expect(props.onClose).toHaveBeenCalled();
  });

  it("confirms profile deletion and passes deleteAppData checkbox state", async () => {
    const user = userEvent.setup();
    const { props } = renderSettings();

    await user.click(screen.getByRole("button", { name: "Delete Vice Test Profile" }));
    const dialog = screen.getByRole("dialog", { name: "Delete Profile" });
    const checkbox = within(dialog).getByRole("checkbox");
    await user.click(checkbox);
    await user.click(within(dialog).getByRole("button", { name: "Delete Profile" }));

    expect(props.onRemoveProfile).toHaveBeenCalledWith("prof-1", true);
  });

  it("switches UI text live between English and French", async () => {
    const user = userEvent.setup();
    renderSettings();

    expect(screen.getByRole("dialog", { name: "Settings & Profiles" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Français" }));

    expect(screen.getByRole("dialog", { name: "Paramètres & Profils" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Enregistrer" })).toBeInTheDocument();
  });
});
