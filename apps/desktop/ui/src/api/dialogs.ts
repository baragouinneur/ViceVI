import { open as tauriOpen, save as tauriSave } from "@tauri-apps/plugin-dialog";
import { isTauriRuntime } from "./vicevi";

export interface FileFilter {
  name: string;
  extensions: string[];
}

export async function pickFolderDialog(title: string, defaultPath?: string): Promise<string | null> {
  if (!isTauriRuntime()) {
    const entered = window.prompt(title, defaultPath ?? "D:\\Games\\Grand Theft Auto VI");
    return entered && entered.trim() ? entered.trim() : null;
  }
  const selected = await tauriOpen({
    title,
    directory: true,
    multiple: false,
    defaultPath,
  });
  return typeof selected === "string" ? selected : null;
}

export async function pickFileDialog(
  title: string,
  filters: FileFilter[],
  defaultPath?: string
): Promise<string | null> {
  if (!isTauriRuntime()) {
    const exts = filters.flatMap((f) => f.extensions).join(", ");
    const entered = window.prompt(`${title} (${exts})`, defaultPath ?? "");
    return entered && entered.trim() ? entered.trim() : null;
  }
  const selected = await tauriOpen({
    title,
    directory: false,
    multiple: false,
    filters,
    defaultPath,
  });
  return typeof selected === "string" ? selected : null;
}

export async function saveFileDialog(
  title: string,
  defaultPath?: string,
  filters?: FileFilter[]
): Promise<string | null> {
  if (!isTauriRuntime()) {
    const entered = window.prompt(title, defaultPath ?? "");
    return entered && entered.trim() ? entered.trim() : null;
  }
  const selected = await tauriSave({
    title,
    defaultPath,
    filters,
  });
  return typeof selected === "string" ? selected : null;
}
