import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ModManagerView } from "../components/ModManagerView";
import { I18nProvider } from "../i18n";
import type {
  DeployPreflight,
  DeployReceipt,
  GameProfile,
  InstalledMod,
} from "../types/vicevi";

const baseProfile: GameProfile = {
  id: "prof-1",
  name: "GTA VI Xbox",
  game_dir: "/games/gtavi-one",
  platform: "xbox_series",
  exe_path: null,
  external_tables_path: null,
  external_keys_path: null,
  max_nested_depth: 8,
  created_at: "2026-01-01T00:00:00Z",
  last_opened_at: "2026-01-02T00:00:00Z",
  last_indexed_at: "2026-01-02T00:00:00Z",
};

const sampleMods: InstalledMod[] = [
  {
    id: "mod-a",
    name: "Handling Tune",
    version: "1.2.0",
    description: "Adjusts handling curves",
    package_dir: "/mods/handling",
    enabled: true,
    load_order: 0,
    installed_at: "2026-02-01T00:00:00Z",
    target_archives: ["common.rpf"],
    patch_count: 3,
  },
  {
    id: "mod-b",
    name: "Blocked Override",
    version: "0.9.0",
    description: "Targets unverified archive",
    package_dir: "/mods/blocked",
    enabled: true,
    load_order: 1,
    installed_at: "2026-02-02T00:00:00Z",
    target_archives: ["x64/locked.rpf"],
    patch_count: 2,
  },
];

const samplePreflight: DeployPreflight = {
  ok: false,
  archives: [
    {
      archive: "common.rpf",
      mode: "full_rebuild",
      patch_count: 3,
      refusals: [],
    },
    {
      archive: "x64/locked.rpf",
      mode: "refused",
      patch_count: 2,
      refusals: ["Refusal reason alpha", "Refusal reason beta"],
    },
  ],
  conflicts: [],
  errors: ["Preflight error one", "Preflight error two"],
};

const sampleReceipts: DeployReceipt[] = [
  {
    id: "rcpt-old",
    deployed_at: "2026-02-01T10:00:00Z",
    target_dir: "/games/gtavi-one/mods",
    written_files: ["common.rpf"],
    backups: [],
    mods_included: ["Handling Tune"],
  },
  {
    id: "rcpt-latest",
    deployed_at: "2026-02-03T10:00:00Z",
    target_dir: "/games/gtavi-one/mods",
    written_files: ["common.rpf"],
    backups: [],
    mods_included: ["Handling Tune", "Blocked Override"],
  },
];

function renderModManager(overrides: Partial<React.ComponentProps<typeof ModManagerView>> = {}, locale: "en" | "fr" = "en") {
  window.localStorage.setItem("vicevi.locale", locale);
  const props: React.ComponentProps<typeof ModManagerView> = {
    profile: baseProfile,
    mods: sampleMods,
    preflight: samplePreflight,
    receipts: sampleReceipts,
    searchText: "",
    rightPaneOpen: true,
    onToggleMod: vi.fn().mockResolvedValue(undefined),
    onReorderMods: vi.fn().mockResolvedValue(undefined),
    onUninstallMod: vi.fn().mockResolvedValue(undefined),
    onInstallModPackage: vi.fn().mockResolvedValue(undefined),
    onRefreshPreflight: vi.fn().mockResolvedValue(undefined),
    onDeploy: vi.fn().mockResolvedValue(undefined),
    onRollback: vi.fn().mockResolvedValue(undefined),
    onOpenExplorer: vi.fn(),
    ...overrides,
  };
  const view = render(
    <I18nProvider>
      <ModManagerView {...props} />
    </I18nProvider>
  );
  return { ...view, props };
}

describe("ModManagerView", () => {
  it("displays the last chronological receipt as latestReceipt, all errors/refusals, and real target archives & patch counts", () => {
    renderModManager();

    expect(screen.getByTestId("latest-receipt-id")).toHaveTextContent("#rcpt-latest");
    expect(screen.getByText("Preflight error one")).toBeInTheDocument();
    expect(screen.getByText("Preflight error two")).toBeInTheDocument();
    expect(screen.getByText("Refusal reason alpha")).toBeInTheDocument();
    expect(screen.getByText("Refusal reason beta")).toBeInTheDocument();
    expect(screen.getAllByText("3 patches").length).toBeGreaterThanOrEqual(2);
    expect(screen.getAllByText("2 patches").length).toBeGreaterThanOrEqual(1);
    expect(screen.getAllByText("locked.rpf").length).toBeGreaterThanOrEqual(1);
    expect(screen.getAllByText("common.rpf").length).toBeGreaterThanOrEqual(1);
  });

  it("opens uninstall confirmation modal and invokes onUninstallMod on confirm", async () => {
    const user = userEvent.setup();
    const { props } = renderModManager();

    await user.click(screen.getByRole("button", { name: "Uninstall Handling Tune" }));
    const dialog = screen.getByRole("dialog", { name: "Uninstall Mod" });
    expect(within(dialog).getByText("Handling Tune")).toBeInTheDocument();

    await user.click(within(dialog).getByRole("button", { name: "Uninstall" }));
    expect(props.onUninstallMod).toHaveBeenCalledWith("mod-a");
  });

  it("resets deploy targetDir when active profile changes and supports French locale", () => {
    const { rerender, props } = renderModManager({}, "fr");

    expect(screen.getByRole("heading", { name: /Mods installés/i })).toBeInTheDocument();
    expect(screen.getByLabelText("Cible de déploiement")).toHaveValue("/games/gtavi-one/mods");

    const nextProfile: GameProfile = {
      ...baseProfile,
      id: "prof-2",
      name: "GTA VI PS5",
      game_dir: "/games/gtavi-two",
    };
    rerender(
      <I18nProvider>
        <ModManagerView {...props} profile={nextProfile} />
      </I18nProvider>
    );

    expect(screen.getByLabelText("Cible de déploiement")).toHaveValue("/games/gtavi-two/mods");
  });
});
