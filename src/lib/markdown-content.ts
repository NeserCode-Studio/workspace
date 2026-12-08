import { Marked, Renderer } from "marked";
import { translateWorkspace } from "./workspace-i18n";

function escape(text: string) {
  return text.replace(
    /[&<>"']/g,
    (char) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        char
      ]!
  );
}

export function markdownLink(href: string): string | null {
  try {
    const url = new URL(href);
    return ["http:", "https:"].includes(url.protocol) &&
      !url.username &&
      !url.password
      ? url.href
      : null;
  } catch {
    return null;
  }
}

function createMarkdown(imageLabel: string) {
  const renderer = new Renderer();
  renderer.html = ({ text }) => escape(text);
  renderer.image = ({ text }) => `<span>${escape(text || imageLabel)}</span>`;
  renderer.link = function ({ href, title, tokens }) {
    const label = this.parser.parseInline(tokens);
    const safe = markdownLink(href);
    return safe
      ? `<a href="${escape(safe)}"${title ? ` title="${escape(title)}"` : ""}>${label}</a>`
      : label;
  };
  return new Marked({ renderer, gfm: true, async: false });
}

export function markdownHtml(
  body: string,
  imageLabel = translateWorkspace("图片")
): string {
  return createMarkdown(imageLabel).parse(body, { async: false });
}

export function selectableMarkdownHtml(
  body: string,
  imageLabel = translateWorkspace("图片")
): string {
  const markdown = createMarkdown(imageLabel);
  const normalized = body.replace(/\r\n?/g, "\n");
  const originalOffsets: number[] = [];
  for (let i = 0; i < body.length; i++) {
    originalOffsets.push(i);
    if (body[i] === "\r" && body[i + 1] === "\n") i++;
  }
  originalOffsets.push(body.length);
  const byteOffsets = new Uint32Array(body.length + 1);
  let bytes = 0;
  for (let index = 0; index < body.length;) {
    const code = body.codePointAt(index)!;
    const width = code > 0xffff ? 2 : 1;
    bytes += code <= 0x7f ? 1 : code <= 0x7ff ? 2 : code <= 0xffff ? 3 : 4;
    index += width;
    byteOffsets[index] = bytes;
  }
  let cursor = 0;
  return markdown
    .lexer(normalized)
    .map((token) => {
      const start = normalized.indexOf(token.raw, cursor);
      const html = markdown.parser([token]);
      if (start < 0) return html;
      cursor = start + token.raw.length;
      if (!html) return "";
      const from = byteOffsets[originalOffsets[start]];
      const to = byteOffsets[originalOffsets[cursor]];
      return `<div data-plan-start="${from}" data-plan-end="${to}">${html}</div>`;
    })
    .join("");
}
