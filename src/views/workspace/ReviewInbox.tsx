import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { useEffect, useState } from "react";
import { Link } from "react-router";
import { Button } from "@/components/ui/button";
import {
  Table,
  TableHeader,
  TableHead,
  TableBody,
  TableRow,
  TableCell,
} from "@/components/ui/table";
import { projectCommand, type RegisteredProject } from "@/lib/desktop-api";
import { errorText, type ProposalPage, type TaskPage } from "@/lib/plan-api";
import { Choice, FormSelect } from "./controls";
import { useViewQuery } from "./useViewQuery";
import { useTableLayout } from "./TableLayout";
import { Hint, IconAction } from "./feedback";
import { RefreshCw } from "lucide-react";
import TablePager from "./TablePager";

interface Item {
  project: RegisteredProject;
  id: string;
  title: string;
  kind: "operations" | "proposals" | "tasks";
}
export default function ReviewInbox({
  projects,
}: {
  projects: RegisteredProject[];
}) {
  const w = useWorkspaceI18n();
  const layout = useTableLayout("desktop", "reviews", [
    { id: "project", label: w("项目"), width: 224 },
    { id: "kind", label: w("类型"), width: 128 },
    { id: "title", label: w("待审内容"), width: 360 },
  ]);
  const [params, update] = useViewQuery();
  const projectKey = params.get("project") ?? "all";
  const page = Math.max(0, Math.floor(Number(params.get("page")) || 0));
  const selected =
    projectKey === "all"
      ? projects
      : projects.filter((project) => project.project_key === projectKey);
  const [items, setItems] = useState<Item[]>([]);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  const [epoch, setEpoch] = useState(0);
  useEffect(() => {
    let live = true;
    setLoading(true);
    setItems([]);
    setError("");
    const selected = (
      projectKey === "all"
        ? projects
        : projects.filter((project) => project.project_key === projectKey)
    ).slice(page * 10, page * 10 + 10);
    void Promise.allSettled(
      selected.map(async (project) => {
        const [operations, proposals, tasks] = await Promise.all([
          projectCommand<{
            items: { intent_id: string; state: string; reason: string }[];
          }>(project.project_key, "operations", { limit: 50 }),
          projectCommand<ProposalPage>(project.project_key, "read", {
            command: {
              method: "proposal_list",
              filter: { status: "pending", limit: 30 },
            },
          }),
          projectCommand<TaskPage>(project.project_key, "read", {
            command: {
              method: "task_list",
              filter: { status: "ready_for_review", limit: 30 },
            },
          }),
        ]);
        return [
          ...operations.items
            .filter((item) => item.state === "pending")
            .map((item) => ({
              project,
              id: item.intent_id,
              title: item.reason,
              kind: "operations" as const,
            })),
          ...proposals.items.map((item) => ({
            project,
            id: item.proposal_id,
            title: item.title,
            kind: "proposals" as const,
          })),
          ...tasks.items.map((item) => ({
            project,
            id: item.task_id,
            title: item.title,
            kind: "tasks" as const,
          })),
        ];
      })
    )
      .then((results) => {
        if (!live) return;
        setItems(
          results.flatMap((result) =>
            result.status === "fulfilled" ? result.value : []
          )
        );
        const failures = results.filter(
          (result) => result.status === "rejected"
        );
        if (failures.length)
          setError(
            w("{0} 个项目无法读取；其他项目结果仍可查看。{1}", [
              failures.length,
              failures[0].status === "rejected"
                ? errorText(failures[0].reason)
                : "",
            ])
          );
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [projects, projectKey, page, epoch, w]);
  return (
    <section className="grid gap-3">
      <header className="flex items-center justify-between">
        <h1 className="text-xl font-semibold">{w("审批收件箱")}</h1>
      </header>
      <div className="plan-table-toolbar">
        <FormSelect
          aria-label={w("按项目筛选")}
          value={projectKey}
          onValueChange={(value) => update({ project: value, page: null })}
        >
          <Choice value="all">{w("全部项目")}</Choice>
          {projects.map((project) => (
            <Choice key={project.project_key} value={project.project_key}>
              {project.name}
            </Choice>
          ))}
        </FormSelect>
        <Hint>
          {w("本页读取")}
          {selected.slice(page * 10, page * 10 + 10).length}{" "}
          {w("个项目，各取最近 50 条操作、30 条待审方案及 30 条待验收任务。")}
        </Hint>
        {error && <Hint error>{error}</Hint>}
        <IconAction
          label={w("刷新待审内容")}
          disabled={loading}
          onClick={() => setEpoch((value) => value + 1)}
        >
          <RefreshCw />
        </IconAction>
        {layout.controls}
        <TablePager
          jump={{
            current: page + 1,
            total: Math.ceil(selected.length / 10),
            onJump: (page) => update({ page: String(page - 1) }),
          }}
          previousDisabled={page === 0}
          nextDisabled={(page + 1) * 10 >= selected.length}
          previous={() => update({ page: String(page - 1) })}
          next={() => update({ page: String(page + 1) })}
        />
      </div>
      <Table
        style={layout.style}
        className="[&_td]:break-words [&_td]:whitespace-normal"
      >
        {layout.colgroup}
        <TableHeader>
          <TableRow>
            <TableHead>{w("项目")}</TableHead>
            <TableHead>{w("类型")}</TableHead>
            <TableHead>{w("待审内容")}</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {items.map((item) => (
            <TableRow
              key={`${item.project.project_key}:${item.kind}:${item.id}`}
            >
              <TableCell>
                <Button variant="link" asChild className="h-auto p-0">
                  <Link
                    to={`/projects/${item.project.project_key}/${item.kind === "tasks" ? "tasks?status=ready_for_review" : "reviews"}`}
                  >
                    {item.project.name}
                  </Link>
                </Button>
              </TableCell>
              <TableCell>
                {item.kind === "operations"
                  ? w("操作批准")
                  : item.kind === "tasks"
                    ? w("任务验收")
                    : w("方案审阅")}
              </TableCell>
              <TableCell>
                <Button variant="link" asChild className="h-auto p-0">
                  <Link
                    to={
                      item.kind === "tasks"
                        ? `/projects/${item.project.project_key}/tasks/${encodeURIComponent(item.id)}/edit`
                        : `/projects/${item.project.project_key}/reviews/${item.kind}/${encodeURIComponent(item.id)}`
                    }
                  >
                    {item.title || item.id}
                  </Link>
                </Button>
              </TableCell>
            </TableRow>
          ))}
          {!items.length && (
            <TableRow>
              <TableCell
                colSpan={3}
                className="text-muted-foreground h-24 text-center"
              >
                {loading
                  ? w("正在读取待审内容…")
                  : error
                    ? w("部分项目读取失败，请查看错误详情")
                    : w("本页已读取范围内暂无待审事项")}
              </TableCell>
            </TableRow>
          )}
        </TableBody>
      </Table>
    </section>
  );
}
