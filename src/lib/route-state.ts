const PREFIX = "workspace.ui.v2.";
const MAX_ENTRIES = 150;
const MAX_AGE = 90 * 86400000;
const MAX_ENTRY_LENGTH = 2 * 1024 * 1024;

export interface StateStorage {
  readonly length: number;
  key(index: number): string | null;
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
}

interface Entry<T> {
  version: 2;
  saved: number;
  value: T;
}

export function stateKey(scope: string, route: string, variant = ""): string {
  return PREFIX + JSON.stringify([scope, route, variant]);
}

export function readState<T>(
  storage: StateStorage,
  key: string,
  fallback: T,
  validate?: (value: unknown) => value is T
): T {
  try {
    const raw = storage.getItem(key);
    if (!raw || raw.length > MAX_ENTRY_LENGTH) return fallback;
    const entry = JSON.parse(raw) as Entry<T> | null;
    if (
      entry?.version === 2 &&
      Number.isFinite(entry.saved) &&
      entry.saved > 0 &&
      entry.saved <= Date.now() + 60000 &&
      (key.includes('"draft"') || Date.now() - entry.saved < MAX_AGE) &&
      (!validate || validate(entry.value))
    )
      return entry.value;
  } catch {
    /* Corrupt local view state must not block project access. */
  }
  return fallback;
}

export function writeState<T>(
  storage: StateStorage,
  key: string,
  value: T
): boolean {
  try {
    const raw = JSON.stringify({ version: 2, saved: Date.now(), value });
    if (raw.length > MAX_ENTRY_LENGTH) return false;
    storage.setItem(key, raw);
    const entries: { key: string; saved: number }[] = [];
    for (let i = 0; i < storage.length; i++) {
      const candidate = storage.key(i);
      if (!candidate?.startsWith(PREFIX) || candidate.includes('"draft"'))
        continue;
      try {
        entries.push({
          key: candidate,
          saved: JSON.parse(storage.getItem(candidate)!).saved ?? 0,
        });
      } catch {
        storage.removeItem(candidate);
      }
    }
    entries
      .sort((a, b) => b.saved - a.saved)
      .slice(MAX_ENTRIES)
      .forEach((entry) => storage.removeItem(entry.key));
    return true;
  } catch {
    return false;
  }
}

export function safeRoute(path: unknown): path is string {
  return (
    typeof path === "string" &&
    /^\/(projects(?:\/[A-Za-z0-9_/-]+)?|reviews|services|settings\/[a-z-]+)(?:\?[^#]*)?$/.test(
      path
    ) &&
    path.length <= 4096
  );
}

export function canonicalQuery(search: string): string {
  const params = new URLSearchParams(search);
  params.sort();
  return params.toString();
}

export function validScroll(value: unknown): number {
  return typeof value === "number" && Number.isFinite(value)
    ? Math.max(0, Math.min(value, 10000000))
    : 0;
}

export interface LocalDraft<T> {
  id: string;
  base: number;
  revision: number;
  value: T;
  saved: number;
}

export function draftList<T>(
  storage: StateStorage,
  scope: string,
  object: string,
  validate?: (value: unknown) => value is T
): LocalDraft<T>[] {
  const prefix = stateKey(scope, "draft", object) + ".";
  const drafts: LocalDraft<T>[] = [];
  try {
    for (let i = 0; i < storage.length; i++) {
      const key = storage.key(i);
      if (!key?.startsWith(prefix)) continue;
      const draft = readState<LocalDraft<T> | null>(storage, key, null);
      if (
        draft &&
        validDraft(draft) &&
        key === prefix + draft.id &&
        (!validate || validate(draft.value))
      )
        drafts.push(draft);
    }
  } catch {
    /* Unavailable storage must not block editing. */
  }
  return drafts.sort((a, b) => b.saved - a.saved);
}

export function saveDraft<T>(
  storage: StateStorage,
  scope: string,
  object: string,
  draft: LocalDraft<T>
): boolean {
  try {
    if (!validDraft(draft)) return false;
    const key = stateKey(scope, "draft", object) + "." + draft.id;
    const raw = storage.getItem(key);
    const current = readState<LocalDraft<T> | null>(storage, key, null);
    if (raw && (!current || !validDraft(current))) return false;
    if (
      current ? current.revision !== draft.revision - 1 : draft.revision !== 1
    )
      return false;
    return writeState(storage, key, draft);
  } catch {
    return false;
  }
}

function validDraft(value: LocalDraft<unknown>): boolean {
  return (
    typeof value.id === "string" &&
    /^[A-Za-z0-9_-]{1,100}$/.test(value.id) &&
    Number.isSafeInteger(value.base) &&
    value.base >= 0 &&
    Number.isSafeInteger(value.revision) &&
    value.revision > 0 &&
    Number.isFinite(value.saved) &&
    value.saved > 0 &&
    value.saved <= Date.now() + 60000
  );
}

export function removeDraft(
  storage: StateStorage,
  scope: string,
  object: string,
  id: string,
  revision?: number
): boolean {
  try {
    const key = stateKey(scope, "draft", object) + "." + id;
    if (
      revision !== undefined &&
      readState<LocalDraft<unknown> | null>(storage, key, null)?.revision !==
        revision
    )
      return false;
    storage.removeItem(key);
    return true;
  } catch {
    return false;
  }
}
