import { useSyncExternalStore } from "react";

export const interfaceStyles = [
  { id: "new-york", label: "New York" },
  { id: "vega", label: "Vega" },
  { id: "nova", label: "Nova" },
  { id: "maia", label: "Maia" },
  { id: "lyra", label: "Lyra" },
  { id: "mira", label: "Mira" },
  { id: "luma", label: "Luma" },
  { id: "rhea", label: "Rhea" },
  { id: "sera", label: "Sera" },
] as const;
export type InterfaceStyle = (typeof interfaceStyles)[number]["id"];
const storageKey = "interface-style";
const listeners = new Set<() => void>();
let current: InterfaceStyle = "new-york";
let initialized = false;

function normalize(value: unknown): InterfaceStyle {
  return interfaceStyles.find((style) => style.id === value)?.id ?? "new-york";
}

function apply(value: unknown) {
  current = normalize(value);
  document.documentElement.dataset.interfaceStyle = current;
  listeners.forEach((listener) => listener());
}

export function initializeInterfaceStyle() {
  if (initialized) return;
  initialized = true;
  try {
    apply(localStorage.getItem(storageKey));
  } catch {
    apply(null);
  }
  window.addEventListener("storage", (event) => {
    if (
      event.storageArea === localStorage &&
      (event.key === storageKey || event.key === null)
    )
      apply(event.newValue);
  });
}

export function setInterfaceStyle(value: string): boolean {
  apply(value);
  try {
    localStorage.setItem(storageKey, current);
    return true;
  } catch {
    return false;
  }
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useInterfaceStyle() {
  return useSyncExternalStore(
    subscribe,
    () => current,
    () => "new-york" as const
  );
}
