import { useEffect, useLayoutEffect, useRef } from "react";
import { useLocation, useNavigate, useNavigationType } from "react-router";
import {
  canonicalQuery,
  readState,
  stateKey,
  validScroll,
  writeState,
} from "@/lib/route-state";

export function useRouteMemory(
  scope: string,
  viewport: React.RefObject<HTMLDivElement | null>
) {
  const location = useLocation();
  const navigate = useNavigate();
  const navigationType = useNavigationType();
  const latest = useRef(location);
  const initialKey = useRef(location.key);
  latest.current = location;
  useLayoutEffect(() => {
    const element = viewport.current?.querySelector<HTMLDivElement>(
      "[data-radix-scroll-area-viewport]"
    );
    if (!element) return;
    const variant = canonicalQuery(location.search);
    const key = stateKey(scope, location.pathname, variant);
    const historyKey = key + ".history." + location.key;
    const top = readState(
      sessionStorage,
      historyKey,
      readState(localStorage, key, 0)
    );
    const desired = validScroll(top);
    let restoring = true;
    let savedTop = desired;
    const restore = () => {
      if (!restoring) return;
      element.scrollTop = desired;
      if (element.scrollHeight - element.clientHeight >= desired)
        restoring = false;
    };
    restore();
    const observer = new ResizeObserver(restore);
    if (element.firstElementChild) observer.observe(element.firstElementChild);
    const interacted = () => {
      restoring = false;
    };
    element.addEventListener("wheel", interacted, { passive: true });
    element.addEventListener("pointerdown", interacted);
    element.addEventListener("keydown", interacted);
    const save = () => {
      if (restoring && element.scrollHeight - element.clientHeight < desired)
        return;
      savedTop = element.scrollTop;
      writeState(sessionStorage, historyKey, savedTop);
      writeState(localStorage, key, savedTop);
    };
    element.addEventListener("scroll", save, { passive: true });
    window.addEventListener("pagehide", save);
    return () => {
      // The shared viewport may already contain the next route's DOM at cleanup.
      writeState(sessionStorage, historyKey, savedTop);
      writeState(localStorage, key, savedTop);
      observer.disconnect();
      element.removeEventListener("wheel", interacted);
      element.removeEventListener("pointerdown", interacted);
      element.removeEventListener("keydown", interacted);
      element.removeEventListener("scroll", save);
      window.removeEventListener("pagehide", save);
    };
  }, [scope, location.key, location.pathname, location.search, viewport]);

  useEffect(() => {
    if (
      !/\/(projects|documents|tasks|graph|reviews|activity|search|events|services|relations|proposals|permissions|storage)$/.test(
        location.pathname
      )
    )
      return;
    const key = stateKey(scope, "query", location.pathname);
    if (location.search) writeState(localStorage, key, location.search);
    else {
      const search = readState(
        localStorage,
        key,
        "",
        (v): v is string =>
          typeof v === "string" && v.startsWith("?") && v.length <= 4096
      );
      if (
        search &&
        latest.current.key === location.key &&
        (navigationType !== "POP" || location.key === initialKey.current) &&
        !location.state?.resetView
      )
        navigate({ pathname: location.pathname, search }, { replace: true });
      else writeState(localStorage, key, "");
    }
  }, [
    scope,
    location.key,
    location.pathname,
    location.search,
    location.state,
    navigationType,
    navigate,
  ]);
}
