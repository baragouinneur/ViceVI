import { useCallback, useEffect, useState } from "react";

export interface BookmarkItem {
  key: string; // "archive::<virtualPath>" or "entry::<archivePath>::<name64Hex>"
  kind: "archive" | "entry";
  label: string;
  archivePath: string;
  entryName64Hex?: string;
  typeId?: number;
  updatedAt: number;
}

const MAX_RECENTS = 6;

function loadList(storageKey: string): BookmarkItem[] {
  try {
    const raw = window.localStorage.getItem(storageKey);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function saveList(storageKey: string, items: BookmarkItem[]) {
  try {
    window.localStorage.setItem(storageKey, JSON.stringify(items));
  } catch {
    // ignore quota errors
  }
}

export function archiveBookmarkKey(archivePath: string): string {
  return `archive::${archivePath}`;
}

export function entryBookmarkKey(archivePath: string, name64Hex: string): string {
  return `entry::${archivePath}::${name64Hex}`;
}

export function useBookmarks(profileId: string | null) {
  const favKey = profileId ? `vicevi.bookmarks.${profileId}` : null;
  const recKey = profileId ? `vicevi.recents.${profileId}` : null;

  const [favorites, setFavorites] = useState<BookmarkItem[]>([]);
  const [recents, setRecents] = useState<BookmarkItem[]>([]);

  useEffect(() => {
    if (!favKey || !recKey) {
      setFavorites([]);
      setRecents([]);
      return;
    }
    setFavorites(loadList(favKey));
    setRecents(loadList(recKey));
  }, [favKey, recKey]);

  const isFavorite = useCallback(
    (key: string) => favorites.some((f) => f.key === key),
    [favorites]
  );

  const toggleFavorite = useCallback(
    (item: Omit<BookmarkItem, "updatedAt">) => {
      if (!favKey) return false;
      let added = false;
      setFavorites((prev) => {
        const exists = prev.some((f) => f.key === item.key);
        const next = exists
          ? prev.filter((f) => f.key !== item.key)
          : [{ ...item, updatedAt: Date.now() }, ...prev];
        added = !exists;
        saveList(favKey, next);
        return next;
      });
      return added;
    },
    [favKey]
  );

  const removeFavorite = useCallback(
    (key: string) => {
      if (!favKey) return;
      setFavorites((prev) => {
        const next = prev.filter((f) => f.key !== key);
        saveList(favKey, next);
        return next;
      });
    },
    [favKey]
  );

  const recordRecent = useCallback(
    (item: Omit<BookmarkItem, "updatedAt">) => {
      if (!recKey) return;
      setRecents((prev) => {
        const filtered = prev.filter((r) => r.key !== item.key);
        const next = [{ ...item, updatedAt: Date.now() }, ...filtered].slice(0, MAX_RECENTS);
        saveList(recKey, next);
        return next;
      });
    },
    [recKey]
  );

  return {
    favorites,
    recents,
    isFavorite,
    toggleFavorite,
    removeFavorite,
    recordRecent,
  };
}
