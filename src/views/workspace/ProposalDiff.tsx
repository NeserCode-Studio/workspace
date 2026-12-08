import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { useMemo, useState } from "react";
import { Button } from "@/components/ui/button";
import { planDiff, diffTarget, type DiffTarget } from "@/lib/plan-diff";

export default function ProposalDiff({
  before,
  after,
  onLocate,
  disabled,
}: {
  before: string;
  after: string;
  onLocate?: (target: DiffTarget) => void;
  disabled: boolean;
}) {
  const w = useWorkspaceI18n();
  const diff = useMemo(() => planDiff(before, after), [before, after]);
  const [limits, setLimits] = useState<Record<number, number>>({});
  return (
    <div className="space-y-3">
      <p className="plan-muted text-xs" role="status">
        {w("新增")}
        {diff.added} {w("行，删除")}
        {diff.removed} {w("行；仅显示变更及邻近上下文。")}
        {diff.coarse && w(" 大段重写已合并展示，可打开全文核对。")}
      </p>
      {!diff.hunks.length && (
        <p className="text-muted-foreground py-6 text-center text-sm">
          {w("正文未变，请核对文档属性修改。")}
        </p>
      )}
      {diff.hunks.map((hunk, index) => {
        const limit = limits[index] ?? 80;
        const target = diffTarget(hunk);
        return (
          <section key={hunk.start} className="min-w-0 space-y-1">
            {hunk.hiddenBefore > 0 && (
              <p className="text-muted-foreground py-1 text-center text-xs">
                {w("已折叠")}
                {hunk.hiddenBefore} {w("行未变内容")}
              </p>
            )}
            <div className="flex flex-wrap items-center justify-between gap-1">
              <span className="text-muted-foreground text-xs">
                {w("变更")}
                {index + 1}
              </span>
              {onLocate && (
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={disabled || !target}
                  onClick={() => target && onLocate(target)}
                >
                  {w("查看此处并批注")}
                </Button>
              )}
            </div>
            <div className="overflow-hidden rounded-md border font-mono text-xs leading-5">
              <div
                aria-hidden="true"
                className="text-muted-foreground bg-muted/40 grid grid-cols-[2.25rem_2.25rem_3rem_minmax(0,1fr)] border-b font-sans text-[11px] sm:grid-cols-[2.5rem_2.5rem_3rem_minmax(0,1fr)]"
              >
                <span className="pr-1 text-right">{w("原文")}</span>
                <span className="pr-1 text-right">{w("候选")}</span>
                <span className="border-r text-center">{w("变更")}</span>
                <span className="pl-2">{w("Markdown 正文")}</span>
              </div>
              {hunk.lines.slice(0, limit).map((row, i) => (
                <div
                  key={i}
                  className={`plan-diff-line plan-diff-${row.kind} grid grid-cols-[2.25rem_2.25rem_3rem_minmax(0,1fr)] items-start sm:grid-cols-[2.5rem_2.5rem_3rem_minmax(0,1fr)]`}
                >
                  <span
                    aria-label={
                      row.before ? w("原文行 {0}", [row.before]) : undefined
                    }
                    className="text-muted-foreground pr-1 text-right select-none"
                  >
                    {row.before}
                  </span>
                  <span
                    aria-label={
                      row.after ? w("候选行 {0}", [row.after]) : undefined
                    }
                    className="text-muted-foreground pr-1 text-right select-none"
                  >
                    {row.after}
                  </span>
                  <span
                    className="plan-diff-status flex justify-center self-stretch border-r px-1 font-sans text-[11px] font-medium select-none"
                    aria-label={
                      row.kind === "add"
                        ? w("新增")
                        : row.kind === "remove"
                          ? w("删除")
                          : w("未变")
                    }
                  >
                    {row.kind === "add"
                      ? w("新增")
                      : row.kind === "remove"
                        ? w("删除")
                        : " "}
                  </span>
                  <span className="min-w-0 px-2 [overflow-wrap:anywhere] whitespace-pre-wrap">
                    {row.text || "\u00a0"}
                  </span>
                </div>
              ))}
            </div>
            {hunk.lines.length > limit && (
              <Button
                size="sm"
                variant="outline"
                onClick={() =>
                  setLimits((value) => ({ ...value, [index]: limit + 160 }))
                }
              >
                {w("再显示")}
                {Math.min(160, hunk.lines.length - limit)} {w("行（剩余")}{" "}
                {hunk.lines.length - limit} {w("行）")}
              </Button>
            )}
          </section>
        );
      })}
      {diff.hunks.length > 0 && diff.hiddenAfter > 0 && (
        <p className="text-muted-foreground py-1 text-center text-xs">
          {w("已折叠")}
          {diff.hiddenAfter} {w("行未变内容")}
        </p>
      )}
    </div>
  );
}
