import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { createElement, useMemo, useState, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import {
  HoverCard,
  HoverCardContent,
  HoverCardTrigger,
} from "@/components/ui/hover-card";
import { selectionRange } from "@/lib/text-selection";
import { annotationSegments } from "@/lib/annotation-content";
import type { AnnotationThread } from "@/lib/plan-api";

export function AnnotationLink({
  thread,
  number,
  onOpen,
}: {
  thread: AnnotationThread;
  number: number;
  onOpen: (id: string, trigger: HTMLElement) => void;
}) {
  const w = useWorkspaceI18n();
  const [open, setOpen] = useState(false);
  return (
    <span
      data-plan-annotation={thread.thread_id}
      className="inline whitespace-nowrap select-none"
    >
      <HoverCard open={open} onOpenChange={setOpen} openDelay={150}>
        <HoverCardTrigger asChild>
          <Button
            type="button"
            variant="link"
            size="sm"
            data-annotation-id={thread.thread_id}
            aria-label={w("批注 {0}：{1}", [
              number,
              thread.subject || thread.quote || w("查看说明"),
            ])}
            onFocus={() => setOpen(true)}
            onBlur={() => setOpen(false)}
            onKeyDown={(event) => {
              if (event.key === "Escape") {
                setOpen(false);
                event.stopPropagation();
              }
            }}
            onClick={(event) => {
              setOpen(false);
              onOpen(thread.thread_id, event.currentTarget);
            }}
            className="text-primary inline h-auto min-h-0 px-0.5 py-0 align-baseline text-xs font-medium underline decoration-dotted underline-offset-4"
          >
            [{number}]
          </Button>
        </HoverCardTrigger>
        <HoverCardContent
          align="start"
          className="w-72 max-w-[calc(100vw-2rem)] space-y-2 p-3 text-sm"
        >
          <p className="text-muted-foreground text-xs">
            {w("批注")}
            {number} · {thread.status === "open" ? w("讨论中") : w("已解决")}
          </p>
          <p className="line-clamp-4 break-words whitespace-pre-wrap">
            {thread.subject}
          </p>
          <p className="text-muted-foreground text-xs">
            {w("点击正文中的批注链接查看与回复")}
          </p>
        </HoverCardContent>
      </HoverCard>
    </span>
  );
}

function annotationMarkup(
  html: string,
  threads: AnnotationThread[]
): HTMLElement {
  const parsed = new DOMParser().parseFromString(html, "text/html");
  const root = parsed.body;
  const segments = new Map<Text, { start: number; end: number }[]>();
  const endpoints = new Map<
    Text,
    { offset: number; thread: AnnotationThread }[]
  >();
  for (const thread of threads) {
    if (!thread.selection) continue;
    const range = selectionRange(root, thread.selection);
    if (!range) continue;
    const walker = parsed.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (!range.intersectsNode(node)) continue;
      const text = node as Text;
      const start = node === range.startContainer ? range.startOffset : 0;
      const end = node === range.endContainer ? range.endOffset : text.length;
      if (end <= start) continue;
      segments.set(text, [...(segments.get(text) ?? []), { start, end }]);
    }
    const end = range.endContainer as Text;
    endpoints.set(end, [
      ...(endpoints.get(end) ?? []),
      { offset: range.endOffset, thread },
    ]);
  }
  for (const node of new Set([...segments.keys(), ...endpoints.keys()])) {
    const ranges = segments.get(node) ?? [];
    const markers = endpoints.get(node) ?? [];
    const parts = annotationSegments(
      node.length,
      ranges,
      markers.map((marker) => ({
        offset: marker.offset,
        id: marker.thread.thread_id,
      }))
    );
    const fragment = parsed.createDocumentFragment();
    for (const part of parts) {
      for (const id of part.markers) {
        const slot = parsed.createElement("span");
        slot.dataset.planAnnotation = id;
        fragment.append(slot);
      }
      if (part.end === part.start) continue;
      const text = parsed.createTextNode(node.data.slice(part.start, part.end));
      if (part.highlighted) {
        const mark = parsed.createElement("mark");
        mark.className =
          "bg-primary/10 text-inherit decoration-primary/40 underline decoration-dotted underline-offset-4";
        mark.append(text);
        fragment.append(mark);
      } else fragment.append(text);
    }
    node.replaceWith(fragment);
  }
  // Keep the annotation button out of Markdown links, preserving valid interactive HTML.
  root
    .querySelectorAll<HTMLElement>("[data-plan-annotation]")
    .forEach((slot) => {
      const link = slot.closest("a");
      if (link) link.after(slot);
    });
  return root;
}

export default function AnnotatedText({
  html,
  threads,
  onOpen,
}: {
  html: string;
  threads: AnnotationThread[];
  onOpen: (id: string, trigger: HTMLElement) => void;
}) {
  return useMemo(() => {
    const root = annotationMarkup(html, threads);
    const render = (node: Node, key: number): ReactNode => {
      if (node.nodeType === Node.TEXT_NODE) return node.textContent;
      if (node.nodeType !== Node.ELEMENT_NODE) return null;
      const element = node as HTMLElement;
      const threadId = element.dataset.planAnnotation;
      if (threadId) {
        const number = threads.findIndex(
          (thread) => thread.thread_id === threadId
        );
        return number < 0 ? null : (
          <AnnotationLink
            key={key}
            number={number + 1}
            thread={threads[number]}
            onOpen={onOpen}
          />
        );
      }
      const props: Record<string, unknown> = { key };
      for (const attr of element.attributes) {
        const name =
          (
            { class: "className", tabindex: "tabIndex" } as Record<
              string,
              string
            >
          )[attr.name] ?? attr.name;
        props[name] = ["checked", "disabled"].includes(name)
          ? true
          : attr.value;
      }
      const children = [...element.childNodes].map(render);
      return createElement(element.tagName.toLowerCase(), props, ...children);
    };
    return [...root.childNodes].map(render);
  }, [html, threads, onOpen]);
}
