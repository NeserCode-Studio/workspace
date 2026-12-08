import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { useLayoutEffect, useState } from "react";
import {
  readState,
  stateKey,
  validScroll,
  writeState,
} from "@/lib/route-state";

interface ReadingPosition {
  top: number;
  heading: string;
  occurrence: number;
  offset: number;
  version: string;
}

export function useReadingMemory(
  scope: string,
  object: string,
  ready: boolean,
  container: React.RefObject<HTMLDivElement | null>,
  family?: string
) {
  const w = useWorkspaceI18n();
  const [notice, setNotice] = useState("");
  useLayoutEffect(() => {
    if (!ready || !scope) return;
    const element = container.current?.closest<HTMLElement>(
      "[data-radix-scroll-area-viewport]"
    );
    if (!element) return;
    const key = stateKey(scope, "reading", object);
    const familyKey = family ? stateKey(scope, "reading-anchor", family) : null;
    const exact = readState<number | ReadingPosition | null>(
      localStorage,
      key,
      null
    );
    const previous =
      exact ??
      (familyKey
        ? readState<ReadingPosition | null>(localStorage, familyKey, null)
        : null);
    const headings = Array.from(
      container.current?.querySelectorAll<HTMLElement>("h1,h2,h3,h4,h5,h6") ??
        []
    );
    const text = (heading: HTMLElement) => heading.textContent?.trim() ?? "";
    const top = (heading: HTMLElement) =>
      heading.getBoundingClientRect().top -
      element.getBoundingClientRect().top +
      element.scrollTop;
    setNotice("");
    if (typeof previous === "number") element.scrollTop = validScroll(previous);
    else if (previous && previous.version === object)
      element.scrollTop = validScroll(previous.top);
    else if (previous && typeof previous.heading === "string") {
      const match = headings.filter(
        (heading) => text(heading) === previous.heading
      )[previous.occurrence];
      element.scrollTop = match
        ? validScroll(top(match) + validScroll(previous.offset))
        : 0;
      setNotice(
        match
          ? w("正文已更新，已定位至「{0}」。", [previous.heading])
          : w("正文已更新，原阅读章节无法定位，已返回顶部。")
      );
    } else element.scrollTop = 0;
    let position: ReadingPosition;
    const save = () => {
      const heading = headings
        .filter((heading) => top(heading) <= element.scrollTop + 8)
        .at(-1);
      position = {
        top: element.scrollTop,
        heading: heading ? text(heading) : "",
        occurrence: heading
          ? headings
              .filter((item) => text(item) === text(heading))
              .indexOf(heading)
          : 0,
        offset: heading ? element.scrollTop - top(heading) : 0,
        version: object,
      };
      writeState(localStorage, key, position);
      if (familyKey) writeState(localStorage, familyKey, position);
    };
    save();
    element.addEventListener("scroll", save, { passive: true });
    window.addEventListener("pagehide", save);
    return () => {
      writeState(localStorage, key, position);
      if (familyKey) writeState(localStorage, familyKey, position);
      element.removeEventListener("scroll", save);
      window.removeEventListener("pagehide", save);
    };
  }, [scope, object, ready, container, family, w]);
  return notice;
}
