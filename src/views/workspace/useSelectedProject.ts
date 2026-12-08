import { useEffect, useState } from "react";
import { readState, stateKey, writeState } from "@/lib/route-state";

export function useSelectedProject(routeProjectKey?: string) {
  const [selected, setSelected] = useState(() =>
    readState(
      localStorage,
      stateKey("desktop", "selected-project"),
      "",
      (value): value is string =>
        typeof value === "string" && /^[A-Za-z0-9_-]+$/.test(value)
    )
  );
  useEffect(() => {
    if (!routeProjectKey) return;
    setSelected(routeProjectKey);
    writeState(
      localStorage,
      stateKey("desktop", "selected-project"),
      routeProjectKey
    );
  }, [routeProjectKey]);
  return routeProjectKey ?? selected;
}
