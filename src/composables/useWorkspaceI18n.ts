import { useCallback, useContext, useRef } from "react";
import { I18nContext } from "@/contexts/i18n";
import { translateWorkspace, workspaceLanguage } from "@/lib/workspace-i18n";

export function useWorkspaceI18n() {
  // Startup/error views also render before the application provider exists.
  const context = useContext(I18nContext);
  const language = context?.lang ?? workspaceLanguage();
  const currentLanguage = useRef(language);
  currentLanguage.current = language;
  // Keep effects that save drafts or restore reading positions independent of locale changes.
  return useCallback(
    (message: string, values: readonly unknown[] = []) =>
      translateWorkspace(message, values, currentLanguage.current),
    []
  );
}
