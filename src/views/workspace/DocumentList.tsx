import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { useEffect, useState } from "react";
import { Link, useSearchParams } from "react-router";
import { Plus, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import {
  scoped,
  getKinds,
  getStatuses,
  errorText,
  type Summary,
} from "@/lib/plan-api";
import { Choice, FormSelect } from "./controls";
import { useTableLayout } from "./TableLayout";
import { Hint, IconAction } from "./feedback";
import TablePager from "./TablePager";
import { useCursorJump } from "./useCursorJump";

export default function DocumentList({
  session,
  base,
}: {
  session: string;
  base: string;
}) {
  const w = useWorkspaceI18n();
  const layout = useTableLayout(base, "documents", [
    { id: "title", label: w("标题"), width: 320 },
    { id: "kind", label: w("类型"), width: 120 },
    { id: "status", label: w("状态"), width: 120 },
    { id: "revision", label: w("修订"), width: 88 },
  ]);
  const [params, setParams] = useSearchParams();
  const q = params.get("q") ?? "";
  const kind = params.get("kind") ?? "all";
  const status = params.get("status") ?? "all";
  const offset = Math.max(0, Number(params.get("offset")) || 0);
  const [rows, setRows] = useState<Summary[]>([]);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [epoch, setEpoch] = useState(0);
  const cursorJump = useCursorJump<number>(
    JSON.stringify([session, q, kind, status, offset, epoch]),
    async (cursor) => {
      const offset = cursor ?? 0;
      const items = await scoped<Summary[]>(session, "list", {
        offset,
        limit: 50,
      });
      return {
        next: items.length === 50 ? offset + 50 : null,
        hasItems: items.length > 0,
      };
    },
    (offset) => {
      const next = new URLSearchParams(params);
      next.set("offset", String(offset ?? 0));
      setParams(next);
    },
    loading || !!error
  );
  useEffect(() => {
    let live = true;
    setLoading(true);
    setError("");
    setRows([]);
    const result = q
      ? scoped<
          (Omit<Summary, "revision"> & { citation: { revision: number } })[]
        >(session, "search", { query: q }).then((items) =>
          items.map((item) => ({ ...item, revision: item.citation.revision }))
        )
      : scoped<Summary[]>(session, "list", { offset, limit: 50 });
    void result
      .then((items) => {
        if (live) setRows(items);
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
  }, [session, q, offset, epoch]);
  const filtered = rows.filter(
    (row) =>
      (kind === "all" || row.kind === kind) &&
      (status === "all" || row.status === status)
  );
  function filter(key: string, value: string) {
    const next = new URLSearchParams(params);
    next.set(key, value);
    next.delete("offset");
    setParams(next, { replace: true });
  }
  return (
    <div className="grid gap-3">
      <header className="flex items-center justify-between">
        <h1 className="text-xl font-semibold">{w("资料")}</h1>
        <Button size="sm" asChild>
          <Link to={`${base}/documents/new/edit`}>
            <Plus />
            {w("新建资料")}
          </Link>
        </Button>
      </header>
      <div className="plan-table-toolbar">
        <Input
          className="h-8 max-w-64 min-w-20 flex-1"
          aria-label={w("搜索资料")}
          placeholder={w("关键词搜索")}
          value={q}
          onChange={(event) => filter("q", event.target.value)}
        />
        <FormSelect
          value={kind}
          aria-label={w("资料类型")}
          onValueChange={(value) => filter("kind", value)}
        >
          <Choice value="all">{w("全部类型")}</Choice>
          {Object.entries(getKinds()).map(([value, label]) => (
            <Choice key={value} value={value}>
              {label}
            </Choice>
          ))}
        </FormSelect>
        <FormSelect
          value={status}
          aria-label={w("资料状态")}
          onValueChange={(value) => filter("status", value)}
        >
          <Choice value="all">{w("全部状态")}</Choice>
          {Object.entries(getStatuses()).map(([value, label]) => (
            <Choice key={value} value={value}>
              {label}
            </Choice>
          ))}
        </FormSelect>
        <IconAction
          label={w("刷新资料")}
          onClick={() => setEpoch((value) => value + 1)}
        >
          <RefreshCw className="size-4" />
        </IconAction>
        {layout.controls}
        <Hint>
          {q
            ? w("搜索最多返回 50 条")
            : w("已加载 {0}–{1} 条", [
                offset + (rows.length ? 1 : 0),
                offset + rows.length,
              ])}
          {w("；类型和状态筛选当前加载范围。")}
        </Hint>
        {!q && (
          <TablePager
            key={JSON.stringify([session, q, kind, status, offset, epoch])}
            jump={{ ...cursorJump, current: Math.floor(offset / 50) + 1 }}
            previousDisabled={!offset || loading}
            nextDisabled={rows.length < 50 || loading}
            previous={() => {
              const next = new URLSearchParams(params);
              next.set("offset", String(Math.max(0, offset - 50)));
              setParams(next);
            }}
            next={() => {
              const next = new URLSearchParams(params);
              next.set("offset", String(offset + 50));
              setParams(next);
            }}
          />
        )}
      </div>
      {error && <Hint error>{error}</Hint>}
      <Table
        style={layout.style}
        className="[&_td]:break-words [&_td]:whitespace-normal"
      >
        {layout.colgroup}
        <TableHeader>
          <TableRow>
            <TableHead>{w("标题")}</TableHead>
            <TableHead>{w("类型")}</TableHead>
            <TableHead>{w("状态")}</TableHead>
            <TableHead>{w("修订")}</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {filtered.map((row) => (
            <TableRow key={row.document_id}>
              <TableCell>
                <Button variant="link" asChild className="h-auto p-0">
                  <Link
                    to={`${base}/documents/${encodeURIComponent(row.document_id)}`}
                  >
                    {row.title}
                  </Link>
                </Button>
              </TableCell>
              <TableCell>{getKinds()[row.kind] ?? row.kind}</TableCell>
              <TableCell>
                <Badge variant="outline">
                  {getStatuses()[row.status] ?? row.status}
                </Badge>
              </TableCell>
              <TableCell>r{row.revision}</TableCell>
            </TableRow>
          ))}
          {!filtered.length && (
            <TableRow>
              <TableCell
                colSpan={4}
                className="text-muted-foreground h-32 text-center"
              >
                {loading ? w("正在读取资料…") : w("当前范围没有匹配资料")}
              </TableCell>
            </TableRow>
          )}
        </TableBody>
      </Table>
    </div>
  );
}
