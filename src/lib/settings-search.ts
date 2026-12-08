import { useSyncExternalStore } from "react";

export const settingsFeatures = [
  {
    id: "style",
    target: "interface-style",
    section: "general",
    label: "界面风格",
    keywords:
      "style preset 风格 外观 New York Vega Nova Maia Lyra Mira Luma Rhea Sera 字体 鸿蒙 HarmonyOS",
  },
  {
    id: "title",
    target: "window-title",
    section: "general",
    label: "窗口标题",
    keywords: "title window name 标题",
  },
  {
    id: "lang",
    target: "interface-language",
    section: "general",
    label: "语言",
    keywords: "language locale English 中文 国际化",
  },
  {
    id: "theme",
    target: "interface-theme",
    section: "general",
    label: "主题",
    keywords: "theme light dark 浅色 深色",
  },
  {
    id: "auto-complete",
    target: "auto-complete",
    section: "general",
    label: "表单自动补全",
    keywords: "autocomplete form 自动补全",
  },
  {
    id: "start_service_with_app",
    target: "start_service_with_app",
    section: "startup",
    label: "随软件启动服务",
    keywords: "agent service startup 服务 启动",
  },
  {
    id: "launch_at_login",
    target: "launch_at_login",
    section: "startup",
    label: "开机启动",
    keywords: "login autostart Windows 开机 登录",
  },
  {
    id: "keep_tray",
    target: "keep_tray",
    section: "startup",
    label: "关闭窗口后保留托盘",
    keywords: "close window tray 托盘 关闭",
  },
  {
    id: "restore_last_route",
    target: "restore_last_route",
    section: "startup",
    label: "启动时恢复上次页面",
    keywords: "route restore session 启动 页面 恢复",
  },
  {
    id: "page-state",
    target: "clear-page-state",
    section: "storage",
    label: "清理页面状态",
    keywords: "clear page state cache 清理 缓存",
  },
  {
    id: "drafts",
    target: "clear-local-drafts",
    section: "storage",
    label: "清理本机草稿…",
    keywords: "clear local drafts 草稿 清理",
  },
] as const;

export const settingsSections = {
  general: "常规",
  startup: "启动与窗口",
  storage: "本机状态",
};
export type SettingsFeature = (typeof settingsFeatures)[number];
interface ChangedSetting {
  id: string;
  label: string;
  group: string;
  at: number;
}
const eventName = "workspace-settings-history";
const searchKey = "settings-search-history";
const changedKey = "settings-changed-history";
function read(key: string): unknown[] {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(key) ?? "[]");
    return Array.isArray(value) ? value : [];
  } catch {
    return [];
  }
}
function write(key: string, value: unknown[]) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    return false;
  }
  window.dispatchEvent(new Event(eventName));
  return true;
}
export function recordSettingChange(id: string) {
  const feature = settingsFeatures.find((item) => item.id === id);
  if (!feature) return;
  write(
    changedKey,
    [
      { id, label: feature.label, group: feature.section, at: Date.now() },
      ...read(changedKey).filter(
        (item) =>
          typeof item === "object" &&
          item !== null &&
          "id" in item &&
          item.id !== id
      ),
    ].slice(0, 8)
  );
}
export function rememberSettingsSearch(query: string) {
  const term = query.trim();
  if (term)
    write(
      searchKey,
      [
        term,
        ...read(searchKey).filter(
          (item) => typeof item === "string" && item !== term
        ),
      ].slice(0, 8)
    );
}
export function clearSettingsHistory() {
  const searchesCleared = write(searchKey, []);
  const changesCleared = write(changedKey, []);
  return searchesCleared && changesCleared;
}
function subscribe(notify: () => void) {
  const onStorage = (event: StorageEvent) => {
    if (!event.key || event.key === searchKey || event.key === changedKey)
      notify();
  };
  window.addEventListener(eventName, notify);
  window.addEventListener("storage", onStorage);
  return () => {
    window.removeEventListener(eventName, notify);
    window.removeEventListener("storage", onStorage);
  };
}
const snapshot = () => {
  try {
    return JSON.stringify([
      localStorage.getItem(searchKey),
      localStorage.getItem(changedKey),
    ]);
  } catch {
    return "[]";
  }
};
export function useSettingsHistory() {
  useSyncExternalStore(subscribe, snapshot);
  return {
    searches: read(searchKey)
      .filter((item): item is string => typeof item === "string")
      .slice(0, 8),
    changed: read(changedKey)
      .filter(
        (item): item is ChangedSetting =>
          typeof item === "object" &&
          item !== null &&
          "id" in item &&
          typeof item.id === "string" &&
          "at" in item &&
          typeof item.at === "number"
      )
      .slice(0, 8),
  };
}
