import { validateMermaidSource } from "./mermaid-source";
import { translateWorkspace as w, workspaceLanguage } from "./workspace-i18n";

let pending: Promise<void> = Promise.resolve();

/** Mermaid uses shared configuration and a temporary DOM; serialize calls and isolate final SVG. */
export function renderMermaid(source: string): Promise<string> {
  validateMermaidSource(source);
  const result = pending.then(async () => {
    const [{ default: mermaid }, { default: purify }] = await Promise.all([
      import("mermaid"),
      import("dompurify"),
    ]);
    mermaid.initialize({
      startOnLoad: false,
      securityLevel: "strict",
      suppressErrorRendering: true,
      htmlLabels: false,
      maxTextSize: 16384,
      maxEdges: 200,
      theme: document.documentElement.classList.contains("dark")
        ? "dark"
        : "neutral",
      fontFamily: getComputedStyle(document.documentElement)
        .getPropertyValue("--plan-font")
        .trim(),
      secure: [
        "secure",
        "securityLevel",
        "startOnLoad",
        "maxTextSize",
        "maxEdges",
        "htmlLabels",
        "fontFamily",
        "theme",
        "themeVariables",
        "dompurifyConfig",
      ],
    });
    const container = document.createElement("div");
    container.className = "plan-mermaid-measure";
    container.setAttribute("aria-hidden", "true");
    document.body.append(container);
    try {
      const { svg } = await mermaid.render(
        `plan-mermaid-${crypto.randomUUID()}`,
        source,
        container
      );
      const sanitized = purify.sanitize(svg, {
        USE_PROFILES: { svg: true },
        ADD_TAGS: ["style"],
        FORBID_TAGS: [
          "foreignObject",
          "script",
          "image",
          "a",
          "use",
          "iframe",
          "audio",
          "video",
          "animate",
          "set",
        ],
        FORBID_ATTR: ["href", "xlink:href", "src"],
      });
      const parsed = new DOMParser().parseFromString(
        sanitized,
        "image/svg+xml"
      );
      if (
        parsed.documentElement.localName !== "svg" ||
        parsed.querySelector("parsererror")
      )
        throw new Error(w("图形结果不是有效 SVG。"));
      const cleanSvg = new XMLSerializer().serializeToString(
        parsed.documentElement
      );
      return `<!doctype html><html lang="${workspaceLanguage()}"><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src 'none'; connect-src 'none'; font-src 'none'; base-uri 'none'; form-action 'none'"><style>body{margin:0;padding:16px;overflow:auto}svg{display:block;max-width:100%;height:auto;margin:auto}</style></head><body>${cleanSvg}</body></html>`;
    } finally {
      container.remove();
    }
  });
  pending = result.then(
    () => undefined,
    () => undefined
  );
  return result;
}
