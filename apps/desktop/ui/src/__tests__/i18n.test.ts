import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { translations } from "../i18n/translations";

function collectSourceFiles(dir: string): string[] {
  const results: string[] = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    const stat = statSync(full);
    if (stat.isDirectory()) {
      if (entry === "__tests__") continue;
      results.push(...collectSourceFiles(full));
    } else if (/\.(ts|tsx)$/.test(entry)) {
      if (full.endsWith(join("i18n", "translations.ts"))) continue;
      results.push(full);
    }
  }
  return results;
}

describe("i18n translations parity and hygiene", () => {
  const enKeys = Object.keys(translations.en).sort();
  const frKeys = Object.keys(translations.fr).sort();

  it("has identical EN and FR key sets", () => {
    const missingInFr = enKeys.filter((k) => !(k in translations.fr));
    const missingInEn = frKeys.filter((k) => !(k in translations.en));
    expect(missingInFr, `Missing in FR: ${missingInFr.join(", ")}`).toEqual([]);
    expect(missingInEn, `Missing in EN: ${missingInEn.join(", ")}`).toEqual([]);
    expect(enKeys).toEqual(frKeys);
  });

  it("has no empty values and no stale previous-release version string", () => {
    const emptyEn = enKeys.filter((k) => translations.en[k as keyof typeof translations.en].trim() === "");
    const emptyFr = frKeys.filter((k) => translations.fr[k as keyof typeof translations.fr].trim() === "");
    expect(emptyEn).toEqual([]);
    expect(emptyFr).toEqual([]);

    const staleVersion = /\b0\.(?:3\.\d+|4\.0)\b/;
    for (const key of enKeys) {
      expect(translations.en[key as keyof typeof translations.en]).not.toMatch(staleVersion);
      expect(translations.fr[key as keyof typeof translations.fr]).not.toMatch(staleVersion);
    }
  });

  it("has zero unused (dead) translation keys across src/", () => {
    const srcDir = resolve(process.cwd(), "src");
    const files = collectSourceFiles(srcDir);
    const referenced = new Set<string>();
    const callRegex = /\bt\(\s*["']([^"']+)["']\s*\)/g;
    const genericKeyRegex = /["']([a-z]+\.[a-zA-Z0-9_]+)["']/g;

    for (const file of files) {
      const content = readFileSync(file, "utf8");
      let m: RegExpExecArray | null;
      while ((m = callRegex.exec(content)) !== null) {
        referenced.add(m[1]);
      }
      // Also recognize TranslationKey literal references passed to helper tables (e.g. labelKey: "foo.bar")
      while ((m = genericKeyRegex.exec(content)) !== null) {
        if (m[1] in translations.en) {
          referenced.add(m[1]);
        }
      }
    }

    const unused = enKeys.filter((k) => !referenced.has(k));
    expect(unused, `Unused translation keys: ${unused.join(", ")}`).toEqual([]);
  });
});
