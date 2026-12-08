import { useState, useContext, useCallback, useEffect } from "react";
import { I18nTexts } from "../lib/i18n.resource";
import { I18nContext } from "@/contexts/i18n";
import { createLogger } from "@/lib/logger";

const log = createLogger("I18n");

// 自定义 Hook：封装语言逻辑
export function useI18nLogic() {
  const [lang, setLang] = useState<string>(
    localStorage.getItem("app-language") || "zh-CN"
  );
  useEffect(() => {
    const syncLanguage = (event: StorageEvent) => {
      if (
        event.key === "app-language" &&
        event.newValue &&
        event.newValue in I18nTexts
      )
        setLang(event.newValue);
    };
    window.addEventListener("storage", syncLanguage);
    return () => window.removeEventListener("storage", syncLanguage);
  }, []);
  useEffect(() => {
    document.documentElement.lang = lang;
  }, [lang]);

  const t = useCallback(
    (meaning: string) => {
      const texts =
        I18nTexts[lang as keyof typeof I18nTexts] || I18nTexts["zh-CN"];
      const hit = texts[meaning as keyof typeof texts];
      // 未命中时回退返回 key 本身；这属于开发期问题，需要留痕
      if (!hit) log.warn("missing i18n key", meaning, `lang=${lang}`);
      return hit || meaning;
    },
    [lang]
  );

  const setLanguage = useCallback((newLang: string) => {
    if (!Object.keys(I18nTexts).includes(newLang)) {
      log.warn("setLanguage: unsupported language", newLang);
      return;
    }
    log.info("language changed", newLang);
    setLang(newLang);
    localStorage.setItem("app-language", newLang);
  }, []);

  return { lang, t, setLanguage };
}

// 自定义 Hook 获取语言上下文
export function useI18n() {
  const context = useContext(I18nContext);
  if (!context) {
    throw new Error("useI18n must be used within an I18nProvider");
  }
  return context;
}
