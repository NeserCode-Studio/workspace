import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import DOMPurify from "dompurify";
import { useMemo, useState } from "react";
import { open } from "@tauri-apps/plugin-shell";
import {
  markdownHtml,
  markdownLink,
  selectableMarkdownHtml,
} from "@/lib/markdown-content";
import { errorText, type AnnotationThread } from "@/lib/plan-api";
import AnnotatedText from "./AnnotatedText";

export default function MarkdownContent({
  body,
  selectable = false,
  annotations,
  onAnnotationOpen,
}: {
  body: string;
  selectable?: boolean;
  annotations?: AnnotationThread[];
  onAnnotationOpen?: (id: string, trigger: HTMLElement) => void;
}) {
  const w = useWorkspaceI18n();
  const imageLabel = w("图片");
  const [error, setError] = useState("");
  const html = useMemo(
    () =>
      DOMPurify.sanitize(
        selectable
          ? selectableMarkdownHtml(body, imageLabel)
          : markdownHtml(body, imageLabel),
        {
          ALLOWED_TAGS: [
            "p",
            "div",
            "br",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "ul",
            "ol",
            "li",
            "blockquote",
            "pre",
            "code",
            "strong",
            "em",
            "del",
            "hr",
            "table",
            "thead",
            "tbody",
            "tr",
            "th",
            "td",
            "a",
            "span",
            "input",
          ],
          ALLOWED_ATTR: [
            "href",
            "title",
            "class",
            "align",
            "start",
            "type",
            "checked",
            "disabled",
            ...(selectable ? ["data-plan-start", "data-plan-end"] : []),
          ],
          ALLOW_DATA_ATTR: false,
          ALLOW_ARIA_ATTR: false,
        }
      ),
    [body, selectable, imageLabel]
  );
  return (
    <div className="plan-form">
      <div
        className="plan-markdown-content"
        onClick={(event) => {
          const anchor = (event.target as Element).closest("a");
          if (!anchor) return;
          event.preventDefault();
          const href = markdownLink(anchor.getAttribute("href") ?? "");
          if (href) {
            setError("");
            void open(href).catch((error) => setError(errorText(error)));
          }
        }}
        {...(annotations && onAnnotationOpen
          ? {}
          : {
              dangerouslySetInnerHTML: {
                __html: html || w("<p>暂无正文。</p>"),
              },
            })}
      >
        {annotations && onAnnotationOpen ? (
          <AnnotatedText
            html={html || w("<p>暂无正文。</p>")}
            threads={annotations}
            onOpen={onAnnotationOpen}
          />
        ) : undefined}
      </div>
      {error && (
        <Hint error>
          {w("无法打开链接：")}
          {error}
        </Hint>
      )}
    </div>
  );
}
