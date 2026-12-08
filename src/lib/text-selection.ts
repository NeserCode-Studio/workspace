import type { TextSelection } from "./plan-api";

export function sourceLineRange(body: string, start: number, end: number) {
  const lines = body.split("\n");
  if (
    !Number.isInteger(start) ||
    !Number.isInteger(end) ||
    start < 1 ||
    end < start ||
    end > lines.length
  )
    return null;
  const encoder = new TextEncoder();
  const prefix = lines.slice(0, start - 1).join("\n") + (start > 1 ? "\n" : "");
  const selected = lines.slice(start - 1, end).join("\n");
  const from = encoder.encode(prefix).length;
  return { start: from, end: from + encoder.encode(selected).length };
}

// Markdown syntax is absent from the rendered text. Select the rendered blocks
// intersecting the source lines, retaining the canonical source/text offsets.
export function selectSourceLines(
  root: HTMLElement,
  body: string,
  start: number,
  end: number
) {
  const source = sourceLineRange(body, start, end);
  if (!source) return null;
  const blocks = [
    ...root.querySelectorAll<HTMLElement>("[data-plan-start]"),
  ].filter(
    (block) =>
      Number(block.dataset.planStart) < source.end &&
      Number(block.dataset.planEnd) > source.start
  );
  if (!blocks.length) return null;
  const nodes = blocks.flatMap((block) => {
    const walker = root.ownerDocument.createTreeWalker(
      block,
      NodeFilter.SHOW_TEXT
    );
    const result: Text[] = [];
    for (let node = walker.nextNode(); node; node = walker.nextNode())
      if (!node.parentElement?.closest("[data-plan-annotation]"))
        result.push(node as Text);
    return result;
  });
  if (!nodes.length) return null;
  const range = root.ownerDocument.createRange();
  range.setStart(nodes[0], 0);
  let budget = 8192,
    last = nodes[0],
    offset = 0,
    clipped = false;
  const encoder = new TextEncoder();
  outer: for (const node of nodes) {
    last = node;
    offset = 0;
    for (const char of node.data) {
      const length = encoder.encode(char).length;
      if (length > budget) {
        clipped = true;
        break outer;
      }
      budget -= length;
      offset += char.length;
    }
  }
  range.setEnd(last, offset);
  if (!rangeText(range).trim()) return null;
  const selected = window.getSelection();
  if (!selected) return null;
  selected.removeAllRanges();
  selected.addRange(range);
  const anchor = readTextSelection(root, selected);
  if (!anchor) {
    selected.removeAllRanges();
    return null;
  }
  blocks.forEach((block) => {
    block.dataset.reviewTarget = "true";
  });
  blocks[0].scrollIntoView({ block: "center" });
  return { anchor, clipped };
}

export function rangeText(range: Range): string {
  const fragment = range.cloneContents();
  fragment
    .querySelectorAll("[data-plan-annotation]")
    .forEach((node) => node.remove());
  return fragment.textContent ?? "";
}

function blockFor(root: HTMLElement, node: Node) {
  const element =
    node.nodeType === Node.ELEMENT_NODE
      ? (node as Element)
      : node.parentElement;
  const block = element?.closest<HTMLElement>("[data-plan-start]");
  return block && root.contains(block) ? block : null;
}

function blocksFor(
  root: HTMLElement,
  anchor: Pick<TextSelection, "source_start" | "source_end">
) {
  const blocks = [...root.querySelectorAll<HTMLElement>("[data-plan-start]")];
  const first = blocks.findIndex(
    (b) => Number(b.dataset.planStart) === anchor.source_start
  );
  const last = blocks.findIndex(
    (b) => Number(b.dataset.planEnd) === anchor.source_end
  );
  return first < 0 || last < first ? [] : blocks.slice(first, last + 1);
}

export function readTextSelection(
  root: HTMLElement,
  selected: Selection | null
): TextSelection | null {
  if (!selected || selected.isCollapsed || !selected.rangeCount) return null;
  const range = selected.getRangeAt(0);
  if (
    [range.startContainer, range.endContainer].some((node) =>
      (node.nodeType === Node.ELEMENT_NODE
        ? (node as Element)
        : node.parentElement
      )?.closest("[data-plan-annotation]")
    )
  )
    return null;
  const first = blockFor(root, range.startContainer);
  const last = blockFor(root, range.endContainer);
  if (!first || !last || first.parentElement !== last.parentElement)
    return null;
  const source = {
    source_start: Number(first.dataset.planStart),
    source_end: Number(last.dataset.planEnd),
  };
  const blocks = blocksFor(root, source);
  if (!blocks.length) return null;
  // Text offsets count DOM text nodes (UTF-16), independent of visual line wrapping.
  const prefix = range.cloneRange();
  prefix.setStart(first, 0);
  const text_end = rangeText(prefix).length;
  prefix.setEnd(range.startContainer, range.startOffset);
  const text_start = rangeText(prefix).length;
  const quote = rangeText(range);
  if (
    !quote.trim() ||
    new TextEncoder().encode(quote).length > 8192 ||
    text_end - text_start !== quote.length
  )
    return null;
  return { ...source, text_start, text_end, quote };
}

export function selectionRange(
  root: HTMLElement,
  anchor: TextSelection
): Range | null {
  if (
    !Number.isSafeInteger(anchor.text_start) ||
    !Number.isSafeInteger(anchor.text_end) ||
    anchor.text_start < 0 ||
    anchor.text_end <= anchor.text_start
  )
    return null;
  const blocks = blocksFor(root, anchor);
  if (!blocks.length) return null;
  const nodes = blocks.flatMap((block) => {
    const walker = root.ownerDocument.createTreeWalker(
      block,
      NodeFilter.SHOW_TEXT
    );
    const result: Text[] = [];
    for (let node = walker.nextNode(); node; node = walker.nextNode())
      if (!node.parentElement?.closest("[data-plan-annotation]"))
        result.push(node as Text);
    return result;
  });
  const locate = (offset: number): [Text, number] | null => {
    for (const node of nodes) {
      if (offset <= node.length) return [node, offset];
      offset -= node.length;
    }
    return null;
  };
  const start = locate(anchor.text_start),
    end = locate(anchor.text_end);
  if (!start || !end) return null;
  const range = root.ownerDocument.createRange();
  range.setStart(...start);
  range.setEnd(...end);
  return rangeText(range) === anchor.quote ? range : null;
}

export function revealTextSelection(
  root: HTMLElement,
  anchor: TextSelection
): boolean {
  const range = selectionRange(root, anchor);
  if (!range) return false;
  const selection = window.getSelection();
  selection?.removeAllRanges();
  selection?.addRange(range);
  blockFor(root, range.startContainer)?.scrollIntoView({ block: "center" });
  return true;
}
