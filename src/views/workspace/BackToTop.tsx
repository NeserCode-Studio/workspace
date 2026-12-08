import { useEffect, useState, type RefObject } from "react";
import { ArrowUp } from "lucide-react";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { IconAction } from "./feedback";

export default function BackToTop({
  container,
}: {
  container: RefObject<HTMLDivElement | null>;
}) {
  const w = useWorkspaceI18n();
  const [visible, setVisible] = useState(false);
  useEffect(() => {
    const viewport = container.current?.querySelector<HTMLElement>(
      "[data-radix-scroll-area-viewport]"
    );
    if (!viewport) return;
    const update = () =>
      setVisible(
        viewport.scrollTop > Math.min(240, viewport.clientHeight / 2) &&
          viewport.scrollHeight > viewport.clientHeight
      );
    update();
    viewport.addEventListener("scroll", update, { passive: true });
    const observer = new ResizeObserver(update);
    observer.observe(viewport);
    if (viewport.firstElementChild)
      observer.observe(viewport.firstElementChild);
    return () => {
      viewport.removeEventListener("scroll", update);
      observer.disconnect();
    };
  }, [container]);
  if (!visible) return null;
  return (
    <div className="absolute right-6 bottom-4 z-20">
      <IconAction
        label={w("返回顶部")}
        className="bg-background border shadow-sm"
        onClick={() => {
          const viewport = container.current?.querySelector<HTMLElement>(
            "[data-radix-scroll-area-viewport]"
          );
          viewport?.scrollTo({
            top: 0,
            behavior: window.matchMedia("(prefers-reduced-motion: reduce)")
              .matches
              ? "instant"
              : "smooth",
          });
        }}
      >
        <ArrowUp aria-hidden="true" />
      </IconAction>
    </div>
  );
}
