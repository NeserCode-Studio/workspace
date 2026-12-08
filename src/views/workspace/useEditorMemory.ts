import { useLayoutEffect } from "react";
import {
  readState,
  stateKey,
  validScroll,
  writeState,
} from "@/lib/route-state";

interface EditorPosition {
  signature: string;
  start: number;
  end: number;
  direction: "forward" | "backward" | "none";
  top: number;
  left: number;
}

function signature(value: string) {
  let hash = 2166136261;
  for (let i = 0; i < value.length; i++)
    hash = Math.imul(hash ^ value.charCodeAt(i), 16777619);
  return `${value.length}:${hash >>> 0}`;
}

export function useEditorMemory(
  scope: string,
  object: string,
  restoreKey: string,
  ready: boolean,
  ref: React.RefObject<HTMLTextAreaElement | null>
) {
  useLayoutEffect(() => {
    const element = ref.current;
    if (!ready || !scope || !element) return;
    const key = stateKey(scope, "editor", object);
    const positions = readState<EditorPosition[]>(
      localStorage,
      key,
      [],
      (value): value is EditorPosition[] =>
        Array.isArray(value) &&
        value.length <= 8 &&
        value.every((item) => item && typeof item.signature === "string")
    );
    const previous = positions.find(
      (item) => item.signature === signature(element.value)
    );
    if (previous) {
      const start = Math.min(element.value.length, validScroll(previous.start));
      const end = Math.max(
        start,
        Math.min(element.value.length, validScroll(previous.end))
      );
      element.setSelectionRange(
        start,
        end,
        ["forward", "backward", "none"].includes(previous.direction)
          ? previous.direction
          : "none"
      );
      element.scrollTop = validScroll(previous.top);
      element.scrollLeft = validScroll(previous.left);
    }
    let position: EditorPosition;
    const save = () => {
      position = {
        signature: signature(element.value),
        start: element.selectionStart,
        end: element.selectionEnd,
        direction: element.selectionDirection,
        top: element.scrollTop,
        left: element.scrollLeft,
      };
      const retained = positions.filter(
        (item) => item.signature !== position.signature
      );
      positions.splice(0, positions.length, position, ...retained.slice(0, 7));
      writeState(localStorage, key, positions);
    };
    save();
    element.addEventListener("select", save);
    element.addEventListener("input", save);
    element.addEventListener("scroll", save, { passive: true });
    window.addEventListener("pagehide", save);
    return () => {
      writeState(localStorage, key, positions);
      element.removeEventListener("select", save);
      element.removeEventListener("input", save);
      element.removeEventListener("scroll", save);
      window.removeEventListener("pagehide", save);
    };
  }, [scope, object, restoreKey, ready, ref]);
}
