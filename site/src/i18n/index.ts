/** Translation lookup for the landing page. */
import en from "./en";
import id from "./id";

export const languages = { en: "English", id: "Bahasa Indonesia" } as const;
export type Locale = keyof typeof languages;
export type Key = keyof typeof en;

const dictionaries: Record<Locale, Record<Key, string>> = { en, id };

/** Returns `t(key, vars)` for a locale; `{name}` placeholders are filled from `vars`. */
export function useTranslations(locale: Locale) {
  return (key: Key, vars: Record<string, string> = {}) =>
    dictionaries[locale][key].replace(/\{(\w+)\}/g, (_, name: string) => vars[name] ?? `{${name}}`);
}

/** Narrows Astro's `currentLocale` to a supported locale, defaulting to English. */
export function toLocale(value: string | undefined): Locale {
  return value === "id" ? "id" : "en";
}
