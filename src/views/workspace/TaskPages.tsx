import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { useEffect, useState } from "react";
import {
  Link,
  useLocation,
  useNavigate,
  useParams,
  useSearchParams,
} from "react-router";
import { Button } from "@/components/ui/button";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { Choice, FormSelect } from "./controls";
import {
  errorText,
  scoped,
  getTaskStatuses,
  type Document,
  type TaskDetail,
  type TaskPage,
} from "@/lib/plan-api";
import TaskEditor from "./TaskEditor";
import TaskHistory from "./TaskHistory";
import { useTableLayout } from "./TableLayout";
import { RefreshCw } from "lucide-react";
import { Hint, IconAction } from "./feedback";
import TablePager from "./TablePager";
import { useCursorJump } from "./useCursorJump";

export function TaskList({ session, base }: { session: string; base: string }) {
  const w = useWorkspaceI18n();
  const layout = useTableLayout(base, "tasks", [
    { id: "title", label: w("任务"), width: 320 },
    { id: "status", label: w("状态"), width: 128 },
    { id: "dependency", label: w("依赖"), width: 112 },
    { id: "review", label: w("验收"), width: 144 },
  ]);
  const [params, setParams] = useSearchParams();
  const [page, setPage] = useState<TaskPage | null>(null);
  const [error, setError] = useState("");
  const [epoch, setEpoch] = useState(0);
  const status = params.get("status") ?? "";
  const ready = params.get("ready") ?? "";
  const cursor = params.get("cursor");
  const jump = useCursorJump<string>(
    JSON.stringify([session, status, ready, cursor, epoch]),
    async (cursor) => {
      const result = await scoped<TaskPage>(session, "task_list", {
        filter: {
          status: Object.prototype.hasOwnProperty.call(
            getTaskStatuses(),
            status
          )
            ? status
            : null,
          dependency_ready:
            ready === "yes" ? true : ready === "no" ? false : null,
          cursor,
          limit: 30,
        },
      });
      return { next: result.next_cursor, hasItems: result.items.length > 0 };
    },
    (cursor) => {
      const next = new URLSearchParams(params);
      if (cursor) next.set("cursor", cursor);
      else next.delete("cursor");
      setParams(next);
    },
    !page || !!error
  );
  useEffect(() => {
    let live = true;
    setPage(null);
    setError("");
    void scoped<TaskPage>(session, "task_list", {
      filter: {
        status: Object.prototype.hasOwnProperty.call(getTaskStatuses(), status)
          ? status
          : null,
        dependency_ready:
          ready === "yes" ? true : ready === "no" ? false : null,
        cursor,
        limit: 30,
      },
    })
      .then((value) => {
        if (live) setPage(value);
      })
      .catch((e) => {
        if (live) setError(errorText(e));
      });
    return () => {
      live = false;
    };
  }, [session, status, ready, cursor, epoch]);
  function filter(key: string, value: string) {
    const next = new URLSearchParams(params);
    next.set(key, value);
    next.delete("cursor");
    setParams(next, { replace: true });
  }
  return (
    <section className="grid gap-3">
      <header className="flex items-center justify-between">
        <h1 className="text-xl font-semibold">{w("任务")}</h1>
        <Button asChild size="sm">
          <Link to={`${base}/documents/new/edit?kind=task`}>
            {w("新建任务计划")}
          </Link>
        </Button>
      </header>
      <div className="plan-table-toolbar">
        {error && <Hint error>{error}</Hint>}
        {page?.scan_limited && (
          <Hint>{w("当前结果达到扫描上限，可继续翻页。")}</Hint>
        )}
        <FormSelect
          aria-label={w("任务状态")}
          value={status || "all"}
          onValueChange={(v) => filter("status", v === "all" ? "" : v)}
        >
          <Choice value="all">{w("全部状态")}</Choice>
          {Object.entries(getTaskStatuses()).map(([key, label]) => (
            <Choice key={key} value={key}>
              {label}
            </Choice>
          ))}
        </FormSelect>
        <FormSelect
          aria-label={w("前置依赖")}
          value={ready || "all"}
          onValueChange={(v) => filter("ready", v === "all" ? "" : v)}
        >
          <Choice value="all">{w("全部依赖")}</Choice>
          <Choice value="yes">{w("依赖已满足")}</Choice>
          <Choice value="no">{w("依赖未满足")}</Choice>
        </FormSelect>
        <IconAction
          label={w("刷新任务")}
          onClick={() => setEpoch((v) => v + 1)}
        >
          <RefreshCw />
        </IconAction>
        {layout.controls}
        <TablePager
          key={JSON.stringify([session, status, ready, cursor, epoch])}
          jump={jump}
          previousLabel={w("第一页")}
          previousDisabled={!cursor}
          nextDisabled={!page?.next_cursor}
          previous={() => {
            const next = new URLSearchParams(params);
            next.delete("cursor");
            setParams(next);
          }}
          next={() => {
            if (!page?.next_cursor) return;
            const next = new URLSearchParams(params);
            next.set("cursor", page.next_cursor);
            setParams(next);
          }}
        />
      </div>
      <Table
        style={layout.style}
        className="[&_td]:break-words [&_td]:whitespace-normal"
      >
        {layout.colgroup}
        <TableHeader>
          <TableRow>
            <TableHead>{w("任务")}</TableHead>
            <TableHead>{w("状态")}</TableHead>
            <TableHead>{w("依赖")}</TableHead>
            <TableHead>{w("验收")}</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {page?.items.map((task) => (
            <TableRow key={task.task_id}>
              <TableCell>
                <Button variant="link" asChild className="h-auto p-0">
                  <Link
                    to={`${base}/tasks/${encodeURIComponent(task.task_id)}`}
                  >
                    {task.title}
                  </Link>
                </Button>
                {!task.document_is_current && (
                  <p className="text-muted-foreground text-xs">
                    {w("执行依据已过期")}
                  </p>
                )}
              </TableCell>
              <TableCell>
                {getTaskStatuses()[task.status] ?? task.status}
              </TableCell>
              <TableCell>
                {task.dependency_ready ? w("已满足") : w("未满足")}
              </TableCell>
              <TableCell>
                {task.user_reviewed ? w("已人工确认") : w("未人工确认")}
              </TableCell>
            </TableRow>
          ))}
          {!page?.items.length && (
            <TableRow>
              <TableCell
                colSpan={4}
                className="text-muted-foreground h-32 text-center"
              >
                {page
                  ? w("暂无匹配任务")
                  : error
                    ? w("任务读取失败")
                    : w("正在读取任务…")}
              </TableCell>
            </TableRow>
          )}
        </TableBody>
      </Table>
    </section>
  );
}

export function TaskRoute({
  session,
  base,
  onBusy,
  onDirty,
  guard,
}: {
  session: string;
  base: string;
  onBusy: (value: boolean) => void;
  onDirty: (value: boolean) => void;
  guard: (action: () => void) => void;
}) {
  const w = useWorkspaceI18n();
  const { taskId = "" } = useParams();
  const location = useLocation();
  const navigate = useNavigate();
  const [record, setRecord] = useState<{
    document: Document;
    detail: TaskDetail | null;
  } | null>(null);
  const [error, setError] = useState("");
  const [epoch, setEpoch] = useState(0);
  useEffect(() => {
    let live = true;
    setRecord(null);
    setError("");
    void (async () => {
      try {
        const detail = await scoped<TaskDetail>(session, "task_get", {
          task_id: taskId,
          revision: null,
        });
        if (live) setRecord({ document: detail.document, detail });
      } catch (e) {
        if (!(
          e &&
          typeof e === "object" &&
          "code" in e &&
          e.code === "NOT_FOUND"
        ))
          throw e;
        const document = await scoped<Document>(session, "get", {
          document_id: taskId,
          revision: null,
        });
        if (document.kind !== "task")
          throw new Error(w("该资料不是任务计划。"));
        if (live) setRecord({ document, detail: null });
      }
    })().catch((e) => {
      if (live) setError(errorText(e));
    });
    return () => {
      live = false;
    };
  }, [session, taskId, epoch, w]);
  const path = `${base}/tasks/${encodeURIComponent(taskId)}`;
  if (!record)
    return (
      <section className="plan-empty">
        <p role={error ? "alert" : "status"}>{error || w("正在读取任务…")}</p>
        {error && (
          <Button variant="outline" onClick={() => setEpoch((v) => v + 1)}>
            {w("重试")}
          </Button>
        )}
      </section>
    );
  return (
    <section className="grid gap-3">
      <Button asChild variant="link" className="w-fit p-0">
        <Link to={`${base}/tasks`}>{w("返回任务列表")}</Link>
      </Button>
      <TaskEditor
        key={location.pathname + epoch}
        session={session}
        {...record}
        projectKey={base}
        blocked={false}
        onBusy={onBusy}
        onDirty={onDirty}
        guard={guard}
        onOpen={(id) => navigate(`${base}/documents/${encodeURIComponent(id)}`)}
        routeEditing={location.pathname.endsWith("/edit")}
        onEdit={() => navigate(`${path}/edit`)}
        onCancel={() => navigate(path)}
        onSaved={(detail) => {
          setRecord({ document: detail.document, detail });
          navigate(path);
        }}
      />
      {record.detail && !location.pathname.endsWith("/edit") && (
        <TaskHistory
          session={session}
          taskId={taskId}
          currentRevision={record.detail.task.revision}
          blocked={false}
          onBusy={onBusy}
          onOpen={(id) =>
            navigate(`${base}/documents/${encodeURIComponent(id)}`)
          }
        />
      )}
    </section>
  );
}
