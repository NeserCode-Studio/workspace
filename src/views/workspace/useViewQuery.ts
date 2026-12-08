import { useCallback, useRef } from "react";
import { useSearchParams } from "react-router";

type Patch = Record<string, string | null>;

export function useViewQuery() {
  const [params, setParams] = useSearchParams();
  const current = useRef(params);
  const setter = useRef(setParams);
  current.current = params;
  setter.current = setParams;
  const update = useCallback(
    (patch: Patch | ((value: URLSearchParams) => Patch)) => {
      const next = new URLSearchParams(current.current);
      for (const [key, value] of Object.entries(
        typeof patch === "function" ? patch(next) : patch
      )) {
        if (value === null) next.delete(key);
        else next.set(key, value);
      }
      current.current = next;
      setter.current(next, {
        replace: true,
        state: next.size === 0 ? { resetView: true } : undefined,
      });
    },
    []
  );
  return [params, update] as const;
}
