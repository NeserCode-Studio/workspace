import { formatWorkspaceDate } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { useEffect, useState } from "react";
import { FileText, RefreshCw } from "lucide-react";
import {
  Table,
  TableHeader,
  TableRow,
  TableHead,
  TableBody,
  TableCell,
} from "@/components/ui/table";
import { errorText, scoped, type Event } from "@/lib/plan-api";
import { ActionDialog } from "./controls";
import { Hint, IconAction } from "./feedback";
import { useTableLayout } from "./TableLayout";
import TablePager from "./TablePager";
import { useCursorJump } from "./useCursorJump";
import { useViewQuery } from "./useViewQuery";
import { useParams } from "react-router";

export default function Events({ session }: { session: string }) {
  const w = useWorkspaceI18n();
  const { projectKey } = useParams();
  const [rows, setRows] = useState<Event[] | null>(null);
  const [params, update] = useViewQuery();
  const candidate = Number(params.get("before"));
  const before =
    Number.isSafeInteger(candidate) && candidate > 0 ? candidate : 1e15;
  const setBefore = (value: number) =>
    update({ before: value === 1e15 ? null : String(value) });
  const [history, setHistory] = useState<number[]>([]);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const [detail, setDetail] = useState<Event | null>(null);
  const jump = useCursorJump<number>(
    JSON.stringify([session, before, refresh]),
    async (cursor) => {
      const result = await scoped<Event[]>(session, "events", {
        before_sequence: cursor ?? 1e15,
      });
      return {
        next: result.length === 100 ? result[result.length - 1].sequence : null,
        hasItems: result.length > 0,
      };
    },
    (cursor) => {
      setHistory([]);
      setBefore(cursor ?? 1e15);
    },
    busy || !!error
  );
  const layout = useTableLayout(projectKey ?? session, "events", [
    { id: "sequence", label: w("项目序列"), width: 100 },
    { id: "request", label: w("请求标识"), width: 260 },
    { id: "time", label: w("时间"), width: 180 },
    { id: "detail", label: w("详情"), width: 80 },
  ]);
  useEffect(() => {
    let live = true;
    setBusy(true);
    setError("");
    void scoped<Event[]>(session, "events", { before_sequence: before })
      .then((value) => {
        if (live) setRows(value);
      })
      .catch((failure) => {
        if (live) setError(errorText(failure));
      })
      .finally(() => {
        if (live) setBusy(false);
      });
    return () => {
      live = false;
    };
  }, [session, before, refresh]);
  return (
    <section className="plan-section">
      <div className="plan-table-toolbar">
        <h2 className="mr-auto">{w("变更记录")}</h2>
        {error && <Hint error>{error}</Hint>}
        <IconAction
          label={w("刷新最新记录")}
          disabled={busy}
          onClick={() => {
            setHistory([]);
            setBefore(1e15);
            setRefresh((n) => n + 1);
          }}
        >
          <RefreshCw />
        </IconAction>
        {layout.controls}
        <TablePager
          key={JSON.stringify([session, before, refresh])}
          jump={jump}
          previousLabel={history.length ? w("上一页") : w("最新记录")}
          previousDisabled={busy || before === 1e15}
          nextDisabled={busy || !!error || rows?.length !== 100}
          previous={() => {
            setBefore(history.at(-1) ?? 1e15);
            setHistory((items) => items.slice(0, -1));
          }}
          next={() => {
            if (!rows?.length) return;
            setHistory((items) => [...items, before]);
            setBefore(rows[rows.length - 1].sequence);
          }}
        />
      </div>
      <Table style={layout.style} aria-busy={busy}>
        {layout.colgroup}
        <TableHeader>
          <TableRow>
            <TableHead>{w("项目序列")}</TableHead>
            <TableHead>{w("请求标识")}</TableHead>
            <TableHead>{w("时间")}</TableHead>
            <TableHead>
              <span className="sr-only">{w("详情")}</span>
            </TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {rows?.map((row) => (
            <TableRow key={row.sequence}>
              <TableCell className="tabular-nums">{row.sequence}</TableCell>
              <TableCell className="text-muted-foreground">
                {row.request_key}
              </TableCell>
              <TableCell>
                {formatWorkspaceDate(row.created_at * 1000)}
              </TableCell>
              <TableCell>
                <IconAction
                  label={w("查看序列 {0} 的回执", [row.sequence])}
                  onClick={() => setDetail(row)}
                >
                  <FileText />
                </IconAction>
              </TableCell>
            </TableRow>
          ))}
          {!rows?.length && (
            <TableRow>
              <TableCell
                colSpan={4}
                className="text-muted-foreground h-24 text-center"
              >
                {busy
                  ? w("正在读取记录…")
                  : error
                    ? w("读取失败，请重试")
                    : w("尚无变更记录")}
              </TableCell>
            </TableRow>
          )}
        </TableBody>
      </Table>
      <ActionDialog
        open={!!detail}
        onOpenChange={(open) => {
          if (!open) setDetail(null);
        }}
        title={w("变更回执 · {0}", [detail?.sequence ?? ""])}
        description={w("此项目序列对应的完整变更回执。")}
        className="sm:max-w-3xl"
      >
        <pre className="plan-diff">
          {JSON.stringify(detail?.receipt, null, 2)}
        </pre>
      </ActionDialog>
    </section>
  );
}
