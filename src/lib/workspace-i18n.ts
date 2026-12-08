import { workspaceEnglish } from "./workspace-messages";

export type WorkspaceLanguage = "zh-CN" | "en-US";
export function workspaceLanguage(): WorkspaceLanguage {
  try {
    return localStorage.getItem("app-language") === "en-US" ? "en-US" : "zh-CN";
  } catch {
    return "zh-CN";
  }
}

/** Values are substituted after translation, so user content is never translated. */
export function translateWorkspace(
  message: string,
  values: readonly unknown[] = [],
  language: string = workspaceLanguage()
): string {
  const template =
    language === "en-US" ? (workspaceEnglish[message] ?? message) : message;
  return template.replace(/\{(\d+)\}/g, (match, index: string) =>
    Number(index) < values.length ? String(values[Number(index)] ?? "") : match
  );
}

export function formatWorkspaceDate(value: number): string {
  return new Date(value).toLocaleString(workspaceLanguage());
}
