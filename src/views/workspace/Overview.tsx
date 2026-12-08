import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint, IconAction } from "./feedback";
import { Button } from "@/components/ui/button";
import { Progress } from "@/components/ui/progress";
import { DetailHoverCard } from "./controls";
import { useEffect, useState } from "react";
import { ArrowRight, RefreshCw } from "lucide-react";
import CollaborationPanel from "./CollaborationPanel";
import {
  errorText,
  scoped,
  getTaskStatuses,
  type Project,
  type TaskPage,
} from "@/lib/plan-api";

export default function Overview({
  session,
  navigate,
  onBusy,
  onDirty,
  guard,
  onOpenDocument,
}: {
  session: string;
  navigate: (view: string, taskId?: string, status?: string) => void;
  onBusy?: (busy: boolean) => void;
  onDirty?: (dirty: boolean) => void;
  guard?: (action: () => void) => void;
  onOpenDocument?: (id: string) => void;
}) {
  const w = useWorkspaceI18n();
  const [data, setData] = useState<{
    project: Project;
    bindings: string[];
  } | null>(null);
  const [tasks, setTasks] = useState<TaskPage | null>(null);
  const [reviews, setReviews] = useState<TaskPage | null>(null);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [refresh, setRefresh] = useState(0);
  useEffect(() => {
    let live = true;
    setLoading(true);
    setError("");
    setData(null);
    setTasks(null);
    setReviews(null);
    void Promise.all([
      scoped<{ project: Project; bindings: string[] }>(session, "overview"),
      scoped<TaskPage>(session, "task_list", { filter: { limit: 100 } }),
      scoped<TaskPage>(session, "task_list", {
        filter: { status: "ready_for_review", limit: 5 },
      }),
    ])
      .then(([overview, tasks, reviews]) => {
        if (live) {
          setData(overview);
          setTasks(tasks);
          setReviews(reviews);
        }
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
  }, [session, refresh]);
  const complete =
    tasks?.items.filter(
      (task) => task.status === "done" && task.document_is_current
    ).length ?? 0;
  const active =
    tasks?.items.filter((task) => task.status === "in_progress").length ?? 0;
  const blocked =
    tasks?.items.filter((task) => task.status === "blocked").length ?? 0;
  const partial = tasks?.has_more || tasks?.scan_limited;
  return (
    <section className="plan-section gap-2 sm:gap-3">
      <div className="plan-row plan-spread">
        <h2>{w("项目进度")}</h2>
        <div className="plan-row">
          {error && <Hint error>{error}</Hint>}
          <Button
            size="sm"
            variant="outline"
            onClick={() => navigate("activity")}
          >
            {w("Agent 活动")}
          </Button>
          <DetailHoverCard
            title={w("项目信息")}
            description={w("查看项目标识和已绑定的仓库。")}
            busy={loading}
          >
            {data && (
              <p className="plan-break">
                {w("项目 ID：")}
                {data.project.project_id}
              </p>
            )}
            {data?.bindings.length ? (
              <ul className="plan-plain-list">
                {data.bindings.map((path) => (
                  <li className="plan-break" key={path}>
                    {path}
                  </li>
                ))}
              </ul>
            ) : (
              <p className="plan-muted">
                {w("尚无仓库绑定，可在设置与工具中管理。")}
              </p>
            )}
          </DetailHoverCard>
          <IconAction
            label={w("刷新")}
            disabled={loading}
            onClick={() => setRefresh((n) => n + 1)}
          >
            <RefreshCw size={16} aria-hidden="true" />
          </IconAction>
        </div>
      </div>
      {loading && <p role="status">{w("正在读取项目进度…")}</p>}
      <div className="grid items-start gap-2 sm:gap-3 lg:grid-cols-[minmax(0,1.6fr)_minmax(18rem,1fr)]">
        <CollaborationPanel
          session={session}
          refreshKey={refresh}
          onBusy={onBusy}
          onDirty={onDirty}
          guard={guard}
          onOpenDocument={onOpenDocument}
        />
        <div className="flex min-w-0 flex-col gap-2 rounded-lg border p-2.5 sm:gap-3 sm:p-3">
          {tasks && (
            <>
              <dl className="bg-muted/60 [&_dt]:text-muted-foreground grid grid-cols-4 gap-1 rounded-md p-2 text-center [&_dd]:mt-1 [&_dd]:text-xl [&_dd]:font-semibold [&_dd]:tabular-nums [&_dt]:text-xs">
                <div>
                  <dt>{partial ? w("已载入任务") : w("全部任务")}</dt>
                  <dd>{tasks.items.length}</dd>
                </div>
                <div>
                  <dt>{w("已完成")}</dt>
                  <dd>{complete}</dd>
                </div>
                <div>
                  <dt>{w("进行中")}</dt>
                  <dd>{active}</dd>
                </div>
                <div>
                  <dt>{w("受阻")}</dt>
                  <dd>{blocked}</dd>
                </div>
              </dl>
              {!!tasks.items.length && (
                <div className="plan-form">
                  <div className="plan-row plan-spread">
                    <span className="plan-muted">
                      {partial ? w("已载入范围内") : w("当前")}
                      {w("已完成")}
                      {complete} / {tasks.items.length} {w("项")}
                    </span>
                    <Button
                      size="sm"
                      variant="ghost"
                      onClick={() => navigate("tasks")}
                    >
                      {w("查看全部任务")}
                      <ArrowRight size={14} aria-hidden="true" />
                    </Button>
                  </div>
                  <Progress
                    value={(complete / tasks.items.length) * 100}
                    aria-label={
                      partial ? w("已载入任务完成进度") : w("任务完成进度")
                    }
                  />
                </div>
              )}
              {partial && (
                <p className="plan-muted">
                  {w("这里只统计已载入的前")} {tasks.items.length}{" "}
                  {w("项；完整列表请进入任务与审批。")}
                </p>
              )}
              {!tasks.items.length && (
                <p className="plan-muted">
                  {partial
                    ? w("当前扫描范围内没有任务，请到任务与审批中继续查看。")
                    : w(
                        "还没有已登记的任务。可以先阅读计划，任务登记后会显示进度。"
                      )}
                </p>
              )}
            </>
          )}
          <section className="flex min-w-0 flex-col gap-2 border-t pt-2">
            <div className="plan-row plan-spread">
              <h3>{w("待审批")}</h3>
              <Button
                size="sm"
                variant="ghost"
                onClick={() => navigate("tasks", undefined, "ready_for_review")}
              >
                {w("查看全部")}
                <ArrowRight size={14} aria-hidden="true" />
              </Button>
            </div>
            {reviews?.items.length ? (
              <ul className="plan-review-list">
                {reviews.items.map((task) => (
                  <li key={task.task_id}>
                    <Button
                      variant="ghost"
                      onClick={() =>
                        navigate("tasks", task.task_id, "ready_for_review")
                      }
                    >
                      <span>
                        <strong>{task.title}</strong>
                        <small>
                          {!task.document_is_current
                            ? w("计划已变化，需先核对依据")
                            : getTaskStatuses()[task.status]}
                        </small>
                      </span>
                      <ArrowRight size={16} aria-hidden="true" />
                    </Button>
                  </li>
                ))}
              </ul>
            ) : !loading && !error ? (
              <p className="plan-muted">{w("暂无待审批任务。")}</p>
            ) : null}
            {(reviews?.has_more || reviews?.scan_limited) && (
              <p className="plan-muted">
                {w("这里只显示前")}
                {reviews.items.length} {w("项，更多事项请查看全部。")}
              </p>
            )}
          </section>
          <div className="plan-row">
            <Button
              size="sm"
              variant="outline"
              onClick={() => navigate("graph")}
            >
              {w("查看项目图形")}
            </Button>
            <Button
              size="sm"
              variant="outline"
              onClick={() => navigate("knowledge")}
            >
              {w("阅读计划")}
            </Button>
          </div>
          <p className="plan-muted">
            {w("进度按读取时的任务状态展示，有新变更时可刷新。")}
          </p>
        </div>
      </div>
    </section>
  );
}
