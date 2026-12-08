import { translateWorkspace as w } from "./workspace-i18n";

export interface MermaidBlock {
  source: string;
  startLine: number;
  endLine: number;
  closed: boolean;
}

export function mermaidBlocks(body: string): {
  blocks: MermaidBlock[];
  truncated: boolean;
} {
  const blocks: MermaidBlock[] = [];
  const lines = body.split("\n");
  let fence: {
    marker: string;
    size: number;
    mermaid: boolean;
    start: number;
  } | null = null;
  let truncated = false;
  function push(end: number, closed: boolean) {
    if (!fence?.mermaid) return;
    if (blocks.length === 16) {
      truncated = true;
      return;
    }
    blocks.push({
      source: lines.slice(fence.start + 1, end).join("\n"),
      startLine: fence.start + 2,
      endLine: end,
      closed,
    });
  }
  for (let index = 0; index < lines.length; index++) {
    const match = /^ {0,3}(`{3,}|~{3,})(.*)\r?$/.exec(lines[index]);
    if (!match) continue;
    if (!fence) {
      fence = {
        marker: match[1][0],
        size: match[1].length,
        mermaid: match[2].trim().toLowerCase() === "mermaid",
        start: index,
      };
    } else if (
      match[1][0] === fence.marker &&
      match[1].length >= fence.size &&
      !match[2].trim()
    ) {
      push(index, true);
      fence = null;
    }
  }
  if (fence) push(lines.length, false);
  return { blocks, truncated };
}

export function validateMermaidSource(source: string): void {
  if (!source.trim() || new TextEncoder().encode(source).length > 16384) {
    throw new Error(w("图源需为非空文本，单图最多 16 KiB。"));
  }
  const first =
    source
      .split(/\r?\n/)
      .find((line) => line.trim() && !line.trimStart().startsWith("%%"))
      ?.trim() ?? "";
  if (
    !/^(?:flowchart(?:\s|$)|graph(?:\s|$)|sequenceDiagram(?:\s|$)|stateDiagram(?:-v2)?(?:\s|$)|classDiagram(?:\s|$))/.test(
      first
    )
  ) {
    throw new Error(
      w(
        "当前预览支持流程图、时序图、状态图和类图，暂不支持 frontmatter 或其他图种。"
      )
    );
  }
  if (
    /%%\s*\{|^\s*---\s*$|\bclick\b|(?:^|[;\n])\s*(?:style|classDef|linkStyle|cssClass)\b|@\{|!\[|<\s*[a-z/!]|(?:https?|file|data|javascript|vbscript):|url\s*\(|&(?:#\d+|#x[0-9a-f]+|colon);/im.test(
      source
    )
  ) {
    throw new Error(
      w(
        "预览不支持配置指令、点击交互、HTML、图片或外部资源；请保留纯图形语法。"
      )
    );
  }
}
