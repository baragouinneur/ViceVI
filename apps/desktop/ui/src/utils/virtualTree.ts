import type { EntryRow } from "../types/vicevi";

export const LOOSE_FILES_ARCHIVE = "@loose";
export const UNRESOLVED_FOLDER_SEGMENT = "__unresolved__";

export type FolderViewMode = "tree" | "flat";

export interface VirtualFolderItem {
  name: string;
  path: string;
  isUnresolvedBucket: boolean;
  entryCount: number;
  totalSize: number;
  hasStaged: boolean;
}

export interface VirtualFolderViewResult {
  folders: VirtualFolderItem[];
  files: EntryRow[];
  hasMixedUnresolved: boolean;
  totalEntriesInScope: number;
}

/** Normalize an entry's virtual path within its archive to clean forward-slash relative segments. */
export function normalizeEntryRelPath(entry: EntryRow): string {
  const raw = (entry.display_name || "").replace(/\\/g, "/").replace(/^\/+|\/+$/g, "");
  return raw;
}

/** Whether an entry has only an unresolved hash name (never resolved via dictionary/disk/custom label). */
export function isUnresolvedEntry(entry: EntryRow): boolean {
  const src = (entry.name_source || "").toLowerCase();
  if (src === "hash_only" || src === "unresolved" || src === "hash") {
    return true;
  }
  if (src === "disk" || src === "dictionary" || src === "custom_label" || src === "harvested") {
    return false;
  }
  const base = entryBaseName(entry);
  return /^0x[0-9a-f]{8,16}(\.[a-z0-9_]+)?$/i.test(base);
}

/** Return the basename of an entry relative path (without enclosing folders). */
export function entryBaseName(entry: EntryRow): string {
  const norm = normalizeEntryRelPath(entry);
  const idx = norm.lastIndexOf("/");
  return idx >= 0 ? norm.slice(idx + 1) : norm;
}

/** Return the parent folder path of a virtual folder path, or "" for root. */
export function parentFolderPath(folderPath: string): string {
  const norm = folderPath.replace(/\\/g, "/").replace(/^\/+|\/+$/g, "");
  if (!norm) return "";
  const idx = norm.lastIndexOf("/");
  return idx >= 0 ? norm.slice(0, idx) : "";
}

/**
 * Group archive or `@loose` entries into Windows/OpenIV-style virtual subfolders.
 * Unresolved `0x...` hashes are placed inside a dedicated `__unresolved__` virtual bucket
 * only when `groupUnresolved` is enabled AND the current entry set mixes resolved and unresolved items.
 */
export function buildVirtualFolderView(
  entries: EntryRow[],
  currentFolderPath: string,
  folderMode: FolderViewMode,
  groupUnresolved: boolean,
  stagedKeys: ReadonlySet<string>
): VirtualFolderViewResult {
  const normFolder = currentFolderPath.replace(/\\/g, "/").replace(/^\/+|\/+$/g, "");
  const resolvedCount = entries.filter((e) => !isUnresolvedEntry(e)).length;
  const unresolvedCount = entries.length - resolvedCount;
  const hasMixedUnresolved = resolvedCount > 0 && unresolvedCount > 0;
  const bucketUnresolved = groupUnresolved && hasMixedUnresolved;

  if (folderMode === "flat") {
    return {
      folders: [],
      files: entries,
      hasMixedUnresolved,
      totalEntriesInScope: entries.length,
    };
  }

  // Navigating inside the virtual [Unresolved / Hashes] bucket.
  if (normFolder === UNRESOLVED_FOLDER_SEGMENT) {
    if (!bucketUnresolved) {
      return {
        folders: [],
        files: [],
        hasMixedUnresolved,
        totalEntriesInScope: 0,
      };
    }
    const files = entries.filter((e) => isUnresolvedEntry(e));
    return {
      folders: [],
      files,
      hasMixedUnresolved,
      totalEntriesInScope: files.length,
    };
  }

  const folderMap = new Map<string, VirtualFolderItem>();
  const directFiles: EntryRow[] = [];
  let unresolvedBucket: VirtualFolderItem | null = null;
  let totalEntriesInScope = 0;

  const prefix = normFolder ? `${normFolder}/` : "";

  for (const entry of entries) {
    const unresolved = isUnresolvedEntry(entry);
    const isStaged = stagedKeys.has(`${entry.archive_path}::${entry.name64_hex}`);

    // Unresolved entries with no folder go into the root __unresolved__ bucket when mixed mode is active.
    const rel = normalizeEntryRelPath(entry);
    if (bucketUnresolved && unresolved && !rel.includes("/")) {
      if (normFolder === "") {
        totalEntriesInScope += 1;
        if (!unresolvedBucket) {
          unresolvedBucket = {
            name: UNRESOLVED_FOLDER_SEGMENT,
            path: UNRESOLVED_FOLDER_SEGMENT,
            isUnresolvedBucket: true,
            entryCount: 0,
            totalSize: 0,
            hasStaged: false,
          };
        }
        unresolvedBucket.entryCount += 1;
        unresolvedBucket.totalSize += entry.decoded_size || 0;
        if (isStaged) unresolvedBucket.hasStaged = true;
      }
      continue;
    }

    // If a hash-only entry actually lives under a prefix, still group unresolved at root when bucketUnresolved.
    if (bucketUnresolved && unresolved) {
      if (normFolder === "") {
        totalEntriesInScope += 1;
        if (!unresolvedBucket) {
          unresolvedBucket = {
            name: UNRESOLVED_FOLDER_SEGMENT,
            path: UNRESOLVED_FOLDER_SEGMENT,
            isUnresolvedBucket: true,
            entryCount: 0,
            totalSize: 0,
            hasStaged: false,
          };
        }
        unresolvedBucket.entryCount += 1;
        unresolvedBucket.totalSize += entry.decoded_size || 0;
        if (isStaged) unresolvedBucket.hasStaged = true;
      }
      continue;
    }

    if (prefix && !rel.startsWith(prefix)) {
      continue;
    }
    totalEntriesInScope += 1;
    const remainder = prefix ? rel.slice(prefix.length) : rel;
    const slashIdx = remainder.indexOf("/");
    if (slashIdx === -1) {
      directFiles.push(entry);
    } else {
      const seg = remainder.slice(0, slashIdx);
      const childPath = prefix ? `${prefix}${seg}` : seg;
      let folder = folderMap.get(childPath);
      if (!folder) {
        folder = {
          name: seg,
          path: childPath,
          isUnresolvedBucket: false,
          entryCount: 0,
          totalSize: 0,
          hasStaged: false,
        };
        folderMap.set(childPath, folder);
      }
      folder.entryCount += 1;
      folder.totalSize += entry.decoded_size || 0;
      if (isStaged) folder.hasStaged = true;
    }
  }

  const folders = Array.from(folderMap.values()).sort((a, b) =>
    a.name.localeCompare(b.name, undefined, { sensitivity: "base", numeric: true })
  );
  if (unresolvedBucket) {
    folders.push(unresolvedBucket);
  }

  return {
    folders,
    files: directFiles,
    hasMixedUnresolved,
    totalEntriesInScope,
  };
}
