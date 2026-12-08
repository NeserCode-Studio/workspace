import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import {
  useLayoutEffect,
  useState,
  type CSSProperties,
  type ReactNode,
  type RefObject,
} from "react";
import { useSearchParams } from "react-router";
import { Button } from "@/components/ui/button";
import { ScrollArea } from "@/components/ui/scroll-area";
import {
  ResizableHandle,
  ResizablePanel,
  ResizablePanelGroup,
} from "@/components/ui/resizable";
import { readState, stateKey, writeState } from "@/lib/route-state";
import { Hint } from "./feedback";

interface Heading {
  title: string;
  level: number;
  occurrence: number;
}

function jumpToHeading(element: HTMLElement, focus = false) {
  const viewport = element.closest<HTMLElement>(
    "[data-radix-scroll-area-viewport]"
  );
  if (viewport)
    viewport.scrollTop +=
      element.getBoundingClientRect().top -
      viewport.getBoundingClientRect().top -
      Array.from(
        viewport.querySelectorAll<HTMLElement>(
          ".plan-page-header, .plan-reader-actions, .plan-heading"
        )
      )
        .filter(
          (header) =>
            header.getBoundingClientRect().top <=
            element.getBoundingClientRect().top
        )
        .reduce(
          (height, header) =>
            Math.max(height, header.getBoundingClientRect().height),
          0
        ) -
      12;
  else element.scrollIntoView({ block: "nearest" });
  if (focus) {
    element.setAttribute("tabindex", "-1");
    element.focus({ preventScroll: true });
  }
}

export default function ReadingLayout({
  scope,
  object,
  body,
  reader,
  children,
}: {
  scope: string;
  object: string;
  body: string;
  reader: RefObject<HTMLDivElement | null>;
  children: ReactNode;
}) {
  const w = useWorkspaceI18n();
  const key = stateKey(scope, "reader-layout", object);
  const [params, setParams] = useSearchParams();
  const [preference, setPreference] = useState(() =>
    readState(
      localStorage,
      key,
      { open: true, width: 23 },
      (value): value is { open: boolean; width: number } =>
        !!value &&
        typeof value === "object" &&
        "open" in value &&
        typeof value.open === "boolean" &&
        "width" in value &&
        typeof value.width === "number" &&
        Number.isFinite(value.width) &&
        value.width >= 15 &&
        value.width <= 40
    )
  );
  const [headings, setHeadings] = useState<Heading[]>([]);
  const [truncated, setTruncated] = useState(false);
  const [notice, setNotice] = useState("");
  const [metrics, setMetrics] = useState({ top: 8, height: 600 });
  useLayoutEffect(() => {
    const viewport = reader.current?.closest<HTMLElement>(
      "[data-radix-scroll-area-viewport]"
    );
    const header = reader.current
      ?.closest("section")
      ?.querySelector<HTMLElement>(
        ":scope > .plan-page-header, :scope > .plan-reader-actions"
      );
    if (!viewport) return;
    const measure = () => {
      const top = (header?.getBoundingClientRect().height ?? 0) + 8;
      const height = viewport.clientHeight;
      setMetrics((previous) =>
        previous.top === top && previous.height === height
          ? previous
          : { top, height }
      );
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(viewport);
    if (header) observer.observe(header);
    return () => observer.disconnect();
  }, [reader, object]);
  const selectedHeading = params.get("heading");
  const occurrence = Number(params.get("occurrence") ?? 0);
  useLayoutEffect(() => {
    if (!reader.current) return;
    const entries = Array.from(
      reader.current.querySelectorAll<HTMLElement>("h1,h2,h3,h4,h5,h6")
    );
    const counts = new Map<string, number>();
    const next = entries.slice(0, 200).map((element) => {
      const title = element.textContent?.trim() ?? "";
      const occurrence = counts.get(title) ?? 0;
      counts.set(title, occurrence + 1);
      return {
        title,
        occurrence,
        level: Number(element.tagName.slice(1)),
      };
    });
    setHeadings(next);
    setTruncated(entries.length > 200);
  }, [reader, body, children]);
  useLayoutEffect(() => {
    if (!selectedHeading) {
      setNotice("");
      return;
    }
    const target = Array.from(
      reader.current?.querySelectorAll<HTMLElement>("h1,h2,h3,h4,h5,h6") ?? []
    ).filter((heading) => heading.textContent?.trim() === selectedHeading)[
      occurrence
    ];
    if (target) {
      // Run after saved position restoration so an explicit URL anchor wins.
      const frame = requestAnimationFrame(() => jumpToHeading(target));
      setNotice("");
      return () => cancelAnimationFrame(frame);
    }
    setNotice(w("此修订中未找到链接指定的章节，保留当前阅读位置。"));
  }, [reader, body, object, selectedHeading, occurrence, w]);
  const save = (next: typeof preference) => {
    setPreference(next);
    writeState(localStorage, key, next);
  };
  const content = (
    <div ref={reader} className="plan-reading-content">
      {children}
    </div>
  );
  const directoryToggle = (
    <div className="flex items-center gap-2">
      <Button
        size="sm"
        variant="ghost"
        aria-expanded={preference.open}
        onClick={() => save({ ...preference, open: !preference.open })}
      >
        {preference.open ? w("收起目录") : w("展开目录")}
      </Button>
      {notice && <Hint>{notice}</Hint>}
    </div>
  );
  return (
    <div
      className="grid min-w-0 gap-2"
      style={
        {
          "--plan-reading-top": `${metrics.top}px`,
          "--plan-reading-height": `${metrics.height}px`,
        } as CSSProperties
      }
    >
      {!preference.open && directoryToggle}
      <ResizablePanelGroup
        direction="horizontal"
        style={{ height: "auto", overflow: "visible" }}
        onLayout={(sizes) => {
          if (
            preference.open &&
            sizes.length === 2 &&
            sizes[0] >= 15 &&
            sizes[0] <= 40 &&
            Math.abs(sizes[0] - preference.width) > 0.1
          )
            save({ ...preference, width: sizes[0] });
        }}
      >
        {preference.open && (
          <>
            <ResizablePanel
              id="contents"
              order={1}
              defaultSize={preference.width}
              minSize={15}
              maxSize={40}
              style={{ overflow: "visible" }}
            >
              <div className="plan-reading-directory">
                {directoryToggle}
                <ScrollArea className="plan-reading-pane pr-2">
                  <nav
                    aria-label={w("正文目录")}
                    className="grid content-start gap-1 py-1"
                  >
                    {headings.map((heading) => (
                      <Button
                        key={`${heading.title}:${heading.occurrence}`}
                        variant="ghost"
                        size="sm"
                        className="h-8 w-full min-w-0 justify-start overflow-hidden text-left"
                        title={heading.title || w("未命名章节")}
                        style={{ paddingLeft: 8 + (heading.level - 1) * 10 }}
                        onClick={() => {
                          const next = new URLSearchParams(params);
                          next.set("heading", heading.title);
                          next.set("occurrence", String(heading.occurrence));
                          setParams(next, { replace: true });
                          const element = Array.from(
                            reader.current?.querySelectorAll<HTMLElement>(
                              "h1,h2,h3,h4,h5,h6"
                            ) ?? []
                          ).filter(
                            (item) => item.textContent?.trim() === heading.title
                          )[heading.occurrence];
                          if (element) jumpToHeading(element, true);
                        }}
                      >
                        <span className="min-w-0 truncate">
                          {heading.title || w("未命名章节")}
                        </span>
                      </Button>
                    ))}
                    {!headings.length && (
                      <p className="text-muted-foreground p-2 text-xs">
                        {w("正文没有章节标题。")}
                      </p>
                    )}
                    {truncated && (
                      <p className="text-muted-foreground p-2 text-xs">
                        {w("目录显示前 200 个标题。")}
                      </p>
                    )}
                  </nav>
                </ScrollArea>
              </div>
            </ResizablePanel>
            <ResizableHandle
              className="w-2 bg-transparent after:w-2"
              aria-label={w("调整目录宽度")}
            />
          </>
        )}
        <ResizablePanel
          id="body"
          order={2}
          defaultSize={100 - preference.width}
          minSize={60}
          style={{ overflow: "visible" }}
        >
          {content}
        </ResizablePanel>
      </ResizablePanelGroup>
    </div>
  );
}
