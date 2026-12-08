import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Button } from "@/components/ui/button";
import { FormInput as Input } from "./controls";
import { Label } from "@/components/ui/label";
import { useEffect, useState } from "react";
import {
  getKinds,
  getStatuses,
  scoped,
  errorText,
  type Summary,
} from "@/lib/plan-api";
import { SearchCombobox } from "./controls";

export default function PlanCatalog({
  session,
  id,
  selected,
  query,
  disabled,
  refresh,
  onSelect,
  onQuery,
}: {
  session: string;
  id: string | null;
  selected: Summary | null;
  query: string;
  disabled: boolean;
  refresh: number;
  onSelect: (id: string) => void;
  onQuery: (query: string) => void;
}) {
  const w = useWorkspaceI18n();
  const [offset, setOffset] = useState(0);
  const [input, setInput] = useState(query);
  const [rows, setRows] = useState<Summary[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [retry, setRetry] = useState(0);
  useEffect(() => {
    setInput(query);
    setOffset(0);
  }, [query]);
  useEffect(() => {
    let live = true;
    setLoading(true);
    setError("");
    setRows([]);
    const request = query
      ? scoped<
          (Omit<Summary, "revision"> & { citation: { revision: number } })[]
        >(session, "search", { query }).then((rows) =>
          rows.map((row) => ({ ...row, revision: row.citation.revision }))
        )
      : scoped<Summary[]>(session, "list", { offset, limit: 100 });
    void request
      .then((rows) => {
        if (live) setRows(rows);
      })
      .catch((error) => {
        if (live) setError(errorText(error));
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [session, query, offset, refresh, retry]);
  const outside =
    id && !rows.some((row) => row.document_id === id)
      ? [
          {
            value: id,
            label: selected?.document_id === id ? selected.title : id,
          },
        ]
      : [];
  return (
    <div className="w-full min-w-0 [&_[role=combobox]]:w-full">
      <SearchCombobox
        label={w("选择计划")}
        value={id ?? ""}
        placeholder={loading ? w("正在读取计划…") : w("搜索并选择计划")}
        searchPlaceholder={w("搜索当前页标题、类型或 ID…")}
        emptyText={w("没有匹配项，可翻页或在下方搜索全文。")}
        disabled={disabled}
        allowCustomValue
        groups={[
          { label: w("当前计划"), items: outside },
          {
            label: query
              ? w("全文搜索结果（最多 50 条）")
              : w("计划目录第 {0} 页", [offset / 100 + 1]),
            items: rows.map((row) => ({
              value: row.document_id,
              label: row.title,
              detail: `${getKinds()[row.kind]} · ${getStatuses()[row.status]}`,
              keywords: [row.document_id],
            })),
          },
        ]}
        onValueChange={onSelect}
        footer={
          <div className="plan-form">
            <form
              className="plan-inline-search"
              onSubmit={(event) => {
                event.preventDefault();
                event.stopPropagation();
                if (!disabled) onQuery(input.trim());
              }}
            >
              <Label className="sr-only" htmlFor="plan-fulltext-query">
                {w("搜索计划全文")}
              </Label>
              <Input
                id="plan-fulltext-query"
                value={input}
                disabled={disabled}
                onChange={(event) => setInput(event.target.value)}
                placeholder={w("搜索整个项目的正文…")}
              />
              <Button
                type="submit"
                size="sm"
                variant="outline"
                disabled={disabled || loading}
              >
                {w("全文搜索")}
              </Button>
            </form>
            <div className="plan-row plan-spread">
              <span className="plan-muted" role="status">
                {loading
                  ? w("正在读取…")
                  : query
                    ? w("找到 {0} 项", [rows.length])
                    : w("第 {0} 页，共 {1} 项", [
                        offset / 100 + 1,
                        rows.length,
                      ])}
              </span>
              <div className="plan-row">
                {query ? (
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={disabled || loading}
                    onClick={() => onQuery("")}
                  >
                    {w("返回目录")}
                  </Button>
                ) : (
                  <>
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={disabled || loading || offset === 0}
                      onClick={() => setOffset((n) => Math.max(0, n - 100))}
                    >
                      {w("上一页")}
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={disabled || loading || rows.length !== 100}
                      onClick={() => setOffset((n) => n + 100)}
                    >
                      {w("下一页")}
                    </Button>
                  </>
                )}
              </div>
            </div>
          </div>
        }
      />
      {error && (
        <p role="alert" className="plan-error">
          {error}
          <Button
            size="sm"
            variant="ghost"
            disabled={disabled || loading}
            onClick={() => setRetry((n) => n + 1)}
          >
            {w("重试")}
          </Button>
        </p>
      )}
    </div>
  );
}
