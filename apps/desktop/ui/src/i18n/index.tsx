import React, { createContext, useContext, useEffect, useMemo, useState } from "react";
import { translations, type Locale, type LocalePreference, type TranslationKey } from "./translations";

const LANG_STORAGE_KEY = "vicevi.locale";

function detectOsLocale(): Locale {
  if (typeof navigator === "undefined") return "en";
  const lang = (navigator.language || navigator.languages?.[0] || "en").toLowerCase();
  return lang.startsWith("fr") ? "fr" : "en";
}

function readStoredPreference(): LocalePreference {
  try {
    const raw = window.localStorage.getItem(LANG_STORAGE_KEY);
    if (raw === "fr" || raw === "en" || raw === "auto") return raw;
  } catch {
    // ignore storage restrictions
  }
  return "auto";
}

interface I18nContextValue {
  preference: LocalePreference;
  locale: Locale;
  setPreference: (pref: LocalePreference) => void;
  t: (key: TranslationKey) => string;
}

const I18nContext = createContext<I18nContextValue>({
  preference: "auto",
  locale: "en",
  setPreference: () => {},
  t: (key) => translations.en[key],
});

export const I18nProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const [preference, setPreferenceState] = useState<LocalePreference>(readStoredPreference);

  const locale: Locale = preference === "auto" ? detectOsLocale() : preference;

  const setPreference = (pref: LocalePreference) => {
    setPreferenceState(pref);
    try {
      window.localStorage.setItem(LANG_STORAGE_KEY, pref);
    } catch {
      // ignore storage errors
    }
  };

  useEffect(() => {
    document.documentElement.lang = locale;
  }, [locale]);

  const value = useMemo<I18nContextValue>(
    () => ({
      preference,
      locale,
      setPreference,
      t: (key: TranslationKey) => translations[locale][key] ?? translations.en[key],
    }),
    [preference, locale]
  );

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
};

export function useI18n(): I18nContextValue {
  return useContext(I18nContext);
}
