import React, { createContext, useContext } from "react";
import type { LocaleKey } from "./api/client";

export type Dict = Record<string, string>;

export interface I18nValue {
  locale: LocaleKey;
  isEn: boolean;
  /** Translate a TOML i18n key with `{name}` placeholder interpolation. */
  t: (key: string, vars?: Record<string, string | number>) => string;
  /** Translate with a runtime fallback (for server-supplied provider/tool names). */
  tr: (key: string, fallback: string) => string;
}

const fallback: I18nValue = {
  locale: "zh-CN",
  isEn: false,
  t: (key) => key,
  tr: (_key, fallback) => fallback,
};

const I18nContext = createContext<I18nValue>(fallback);

export function resolveLocale(i18n: Record<string, Dict> | undefined, locale: LocaleKey): Dict {
  const table = i18n ?? {};
  return { ...(table["zh-CN"] ?? {}), ...(table[locale] ?? {}) };
}

export function makeTranslator(
  i18n: Record<string, Dict> | undefined,
  locale: LocaleKey
): I18nValue["t"] {
  const zh = i18n?.["zh-CN"] ?? {};
  const active = i18n?.[locale] ?? {};
  return (key, vars) => {
    let text = active[key] ?? zh[key] ?? key;
    if (vars) {
      for (const [name, value] of Object.entries(vars)) {
        text = text.replaceAll(`{${name}}`, String(value));
      }
    }
    return text;
  };
}

/** Detect host/browser locale; Chinese browsers -> zh-CN, everything else -> en-US. */
export function detectHostLocale(): LocaleKey {
  if (typeof navigator === "undefined") return "zh-CN";
  const langs = navigator.languages?.length ? navigator.languages : [navigator.language];
  const first = (langs[0] ?? "zh-CN").toLowerCase();
  return first.startsWith("zh") ? "zh-CN" : "en-US";
}

export const I18nProvider: React.FC<{
  i18n: Record<string, Dict> | undefined;
  locale: LocaleKey;
  children: React.ReactNode;
}> = ({ i18n, locale, children }) => {
  const translate = makeTranslator(i18n, locale);
  const value: I18nValue = {
    locale,
    isEn: locale === "en-US",
    t: translate,
    tr: (key, fallback) => {
      const hit = translate(key);
      return hit === key ? fallback : hit;
    },
  };
  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
};

export function useI18n(): I18nValue {
  return useContext(I18nContext);
}
