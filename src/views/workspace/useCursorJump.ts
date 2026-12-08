import { useEffect, useRef } from "react";
import { findCursorPage } from "@/lib/cursor-pagination";

export function useCursorJump<C extends string | number>(
  scope: string,
  load: (cursor: C | null) => Promise<{ next: C | null; hasItems: boolean }>,
  navigate: (cursor: C | null) => void,
  disabled = false
) {
  const generation = useRef({ active: true, request: 0 });
  useEffect(() => {
    const scope = { active: true, request: 0 };
    generation.current = scope;
    return () => {
      scope.active = false;
    };
  }, [scope]);
  return {
    disabled,
    onJump: async (page: number) => {
      const scope = generation.current;
      const request = ++scope.request;
      const active = () => scope.active && request === scope.request;
      try {
        const result = await findCursorPage(page, load, active);
        if (result && active()) navigate(result.cursor);
      } catch (error) {
        if (active()) throw error;
      }
    },
  };
}
