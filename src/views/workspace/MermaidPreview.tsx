import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { Label } from "@/components/ui/label";
import { Button } from "@/components/ui/button";
import { FormSelect, Choice, DetailDialog } from "./controls";
import { useEffect, useMemo, useRef, useState } from "react";
import { mermaidBlocks } from "@/lib/mermaid-source";
import { errorText } from "@/lib/plan-api";

export default function MermaidPreview({
  body,
  label,
}: {
  body: string;
  label: string;
}) {
  const w = useWorkspaceI18n();
  const { blocks, truncated } = useMemo(() => mermaidBlocks(body), [body]);
  const [selection, setSelection] = useState(0);
  const block = blocks[selection] ?? blocks[0];
  const [result, setResult] = useState<{ source: string; html: string } | null>(
    null
  );
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const generation = useRef(0);
  useEffect(() => {
    generation.current += 1;
    setBusy(false);
    setError("");
    return () => {
      generation.current += 1;
    };
  }, [body, selection]);
  if (!block)
    return <p className="plan-muted">{w("正文中没有 Mermaid 围栏代码块。")}</p>;
  return (
    <div className="plan-form">
      <p className="plan-muted">
        {label}
        {w("。图源仅表达设计，不会创建实体或依赖。")}
      </p>
      <div className="plan-row">
        <Label>
          {w("图源")}
          <FormSelect
            aria-label={w("图源")}
            value={Math.min(selection, blocks.length - 1)}
            onValueChange={(value) => setSelection(Number(value))}
          >
            {blocks.map((item, index) => (
              <Choice key={index} value={index}>
                {w("第")}
                {index + 1} {w("图，正文第")}
                {item.startLine} {w("行")}
              </Choice>
            ))}
          </FormSelect>
        </Label>
        <Button
          variant="outline"
          type="button"
          disabled={busy || !block.closed}
          onClick={() => {
            const current = ++generation.current;
            const source = block.source;
            setBusy(true);
            setError("");
            setResult(null);
            void import("@/lib/mermaid-render")
              .then(({ renderMermaid }) => renderMermaid(source))
              .then((html) => {
                if (current === generation.current) setResult({ source, html });
              })
              .catch((error) => {
                if (current === generation.current) setError(errorText(error));
              })
              .finally(() => {
                if (current === generation.current) setBusy(false);
              });
          }}
        >
          {busy ? w("正在绘制…") : w("绘制预览")}
        </Button>
      </div>
      {!block.closed && (
        <Hint error>{w("此代码围栏尚未闭合，请先补齐结束围栏。")}</Hint>
      )}
      {truncated && (
        <Hint>{w("仅列出前 16 个图源，请拆分文档查看其余图形。")}</Hint>
      )}
      {error && <Hint error>{error}</Hint>}
      {busy && <p role="status">{w("正在处理选中的图源。")}</p>}
      {result?.source === block.source && (
        <iframe
          className="plan-mermaid-frame"
          title={w("{0}图形预览", [label])}
          sandbox=""
          referrerPolicy="no-referrer"
          srcDoc={result.html}
        />
      )}
      <DetailDialog
        title={<>{w("查看图源")}</>}
        description={w("查看当前选中的 Mermaid 图源。")}
        busy={busy}
      >
        <pre className="plan-diff">{block.source}</pre>
      </DetailDialog>
    </div>
  );
}
