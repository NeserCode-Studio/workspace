import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { FormInput as Input } from "./controls";
import {
  FormFieldset,
  FormSelect,
  Choice,
  DetailDialog,
  SearchCombobox,
} from "./controls";
import { useEffect, useState } from "react";
import { ListTodo, Plus, RefreshCw } from "lucide-react";
import {
  scoped,
  errorText,
  getTaskStatuses,
  type Document,
  type TaskDetail,
  type TaskPage,
} from "@/lib/plan-api";
import TaskEditor from "./TaskEditor";
import useOperation from "./useOperation";
import DocumentPicker from "./DocumentPicker";
import TaskHistory from "./TaskHistory";

interface Props {
  session: string;
  onBusy: (busy: boolean) => void;
  onDirty: (dirty: boolean) => void;
  guard: (action: () => void) => void;
  onOpen: (id: string | null) => void;
  initialTaskId?: string | null;
  initialStatus?: string;
}
export default function TasksView({
  session,
  onBusy,
  onDirty,
  guard,
  onOpen,
  initialTaskId,
  initialStatus = "",
}: Props) {
  const w = useWorkspaceI18n();
  const [status, setStatus] = useState(
    Object.prototype.hasOwnProperty.call(getTaskStatuses(), initialStatus)
      ? initialStatus
      : ""
  );
  const [ready, setReady] = useState("");
  const [cursor, setCursor] = useState<string | null>(null);
  const [page, setPage] = useState<TaskPage | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [entryError, setEntryError] = useState("");
  const [refresh, setRefresh] = useState(0);
  const [id, setId] = useState("");
  const [idOpen, setIdOpen] = useState(false);
  const [pickerOpen, setPickerOpen] = useState(false);
  const [editorBusy, setEditorBusy] = useState(false);
  const [editor, setEditor] = useState<{
    document: Document;
    detail: TaskDetail | null;
    key: number;
  } | null>(null);
  const op = useOperation(onBusy);
  useEffect(() => {
    if (!initialTaskId) return;
    let live = true;
    setEntryError("");
    setEditorBusy(true);
    onBusy(true);
    void scoped<TaskDetail>(session, "task_get", {
      task_id: initialTaskId,
      revision: null,
    })
      .then((detail) => {
        if (live) {
          setEditor({ document: detail.document, detail, key: Date.now() });
          onDirty(false);
        }
      })
      .catch((error) => {
        if (live) setEntryError(errorText(error));
      })
      .finally(() => {
        if (live) {
          setEditorBusy(false);
          onBusy(false);
        }
      });
    return () => {
      live = false;
      onBusy(false);
    };
  }, [session, initialTaskId, onBusy, onDirty]);
  useEffect(() => {
    let live = true;
    setLoading(true);
    setError("");
    setPage(null);
    void scoped<TaskPage>(session, "task_list", {
      filter: {
        status: status || null,
        dependency_ready: ready === "" ? null : ready === "yes",
        cursor,
        limit: 30,
      },
    })
      .then((value) => {
        if (live) setPage(value);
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
  }, [session, status, ready, cursor, refresh]);
  function load(taskId: string, registration = false) {
    guard(
      () =>
        void op.run(async () => {
          if (registration) {
            const document = await scoped<Document>(session, "get", {
              document_id: taskId,
              revision: null,
            });
            if (
              document.kind !== "task" ||
              ["archived", "superseded", "rejected"].includes(document.status)
            )
              throw new Error(
                w("请选择有效的任务类型文档。先在“计划”中创建或修改任务文档。")
              );
            let detail: TaskDetail | null = null;
            try {
              detail = await scoped<TaskDetail>(session, "task_get", {
                task_id: taskId,
                revision: null,
              });
            } catch (error) {
              if (
                !error ||
                typeof error !== "object" ||
                !("code" in error) ||
                error.code !== "NOT_FOUND"
              )
                throw error;
            }
            setEditor({
              document: detail?.document ?? document,
              detail,
              key: Date.now(),
            });
          } else {
            const detail = await scoped<TaskDetail>(session, "task_get", {
              task_id: taskId,
              revision: null,
            });
            setEditor({ document: detail.document, detail, key: Date.now() });
          }
          onDirty(false);
          setIdOpen(false);
          setPickerOpen(false);
        })
    );
  }
  return (
    <section className="plan-section gap-2 sm:gap-3">
      <div className="plan-row plan-spread">
        <div>
          <h2>{w("任务与审批")}</h2>
          <p className="plan-muted">
            {w("查看任务进度，核对证据并确认验收结果。")}
          </p>
        </div>
        <Button
          size="sm"
          variant="outline"
          disabled={op.busy || editorBusy}
          onClick={() => onOpen(null)}
        >
          <Plus size={16} aria-hidden="true" />
          {w("新建任务文档")}
        </Button>
      </div>
      <div className="plan-task-compact">
        <div className="plan-task-browser">
          {entryError && (
            <div className="plan-form" role="alert">
              <Hint error>{entryError}</Hint>
              <Button
                size="sm"
                variant="outline"
                disabled={op.busy || editorBusy}
                onClick={() => {
                  if (initialTaskId) {
                    setEntryError("");
                    load(initialTaskId);
                  }
                }}
              >
                {w("重新打开指定任务")}
              </Button>
            </div>
          )}
          {editorBusy && !editor && (
            <p role="status">{w("正在读取指定任务…")}</p>
          )}
          <FormFieldset
            disabled={op.busy || editorBusy}
            className="plan-task-controls"
          >
            <legend className="sr-only">{w("执行记录")}</legend>
            <div className="grid grid-cols-2 items-end gap-2 md:grid-cols-[minmax(12rem,24rem)_minmax(7rem,9rem)_minmax(7rem,9rem)_auto] md:justify-start [&_button]:h-8 [&_button]:min-h-8 [&_button[role=combobox]]:w-full">
              <Label className="col-span-2 md:col-span-1">
                {w("任务")}
                <SearchCombobox
                  label={w("选择任务")}
                  value={editor?.document.document_id ?? ""}
                  placeholder={
                    loading ? w("正在读取任务…") : w("搜索并选择任务")
                  }
                  searchPlaceholder={w("搜索当前页任务标题、状态或 ID…")}
                  emptyText={w("没有匹配的任务，可调整筛选或翻页。")}
                  disabled={loading || op.busy || editorBusy}
                  groups={[
                    {
                      label: w("当前任务"),
                      items:
                        editor &&
                        !page?.items.some(
                          (task) => task.task_id === editor.document.document_id
                        )
                          ? [
                              {
                                value: editor.document.document_id,
                                label: editor.document.title,
                                detail: editor.detail
                                  ? getTaskStatuses()[editor.detail.task.status]
                                  : w("尚未登记"),
                              },
                            ]
                          : [],
                    },
                    {
                      label: w("当前页任务"),
                      items: (page?.items ?? []).map((task) => ({
                        value: task.task_id,
                        label: task.title,
                        detail:
                          getTaskStatuses()[task.status] +
                          (!task.document_is_current ? w(" · 计划已变化") : ""),
                        keywords: [task.task_id],
                      })),
                    },
                  ]}
                  onValueChange={(taskId) => load(taskId)}
                />
              </Label>
              <Label>
                {w("执行状态")}
                <FormSelect
                  aria-label={w("执行状态")}
                  value={status}
                  onValueChange={(value) => {
                    setStatus(value);
                    setCursor(null);
                  }}
                >
                  <Choice value="">{w("全部状态")}</Choice>
                  {Object.entries(getTaskStatuses()).map(([id, label]) => (
                    <Choice value={id} key={id}>
                      {label}
                    </Choice>
                  ))}
                </FormSelect>
              </Label>
              <Label>
                {w("前置依赖")}
                <FormSelect
                  aria-label={w("前置依赖")}
                  value={ready}
                  onValueChange={(value) => {
                    setReady(value);
                    setCursor(null);
                  }}
                >
                  <Choice value="">{w("全部")}</Choice>
                  <Choice value="yes">{w("已满足")}</Choice>
                  <Choice value="no">{w("尚未满足")}</Choice>
                </FormSelect>
              </Label>
              <Button
                size="sm"
                className="justify-self-start"
                variant="outline"
                disabled={loading}
                onClick={() => {
                  setCursor(null);
                  setRefresh((n) => n + 1);
                }}
              >
                <RefreshCw size={16} aria-hidden="true" />
                {w("从第一页刷新")}
              </Button>
            </div>
          </FormFieldset>
          {loading && <p role="status">{w("读取执行列表…")}</p>}
          {error && (
            <Hint error>
              {error}
              {w("。项目变化可能使游标失效，请从第一页刷新。")}
            </Hint>
          )}
          {page?.scan_limited && (
            <p className="plan-muted">
              {w("还有未扫描的任务，请继续下一页。")}
            </p>
          )}
          {page && !page.items.length && editor && (
            <p className="plan-muted">
              {w("当前筛选下没有任务，可调整筛选或登记已有计划。")}
            </p>
          )}
          <div className="plan-task-actions">
            <div className="plan-row">
              <DetailDialog
                title={w("通过任务 ID 打开")}
                description={w(
                  "打开执行记录或为已有任务文档首次登记验收条件。"
                )}
                open={idOpen}
                onOpenChange={(open) => {
                  setIdOpen(open);
                  if (open) op.setError("");
                }}
                busy={op.busy || editorBusy}
              >
                <form
                  className="plan-form"
                  onSubmit={(e) => {
                    e.preventDefault();
                    load(id.trim());
                  }}
                >
                  <FormFieldset
                    disabled={op.busy || editorBusy}
                    className="plan-form"
                  >
                    <Label>
                      {w("任务文档 ID")}
                      <Input
                        required
                        value={id}
                        onChange={(e) => setId(e.target.value)}
                        placeholder="TASK-001"
                      />
                    </Label>
                    <div className="plan-row">
                      <Button variant="outline" disabled={!id.trim()}>
                        {w("打开执行记录")}
                      </Button>
                      <Button
                        variant="outline"
                        type="button"
                        disabled={!id.trim()}
                        onClick={() => load(id.trim(), true)}
                      >
                        {w("首次登记验收条件")}
                      </Button>
                    </div>
                    <p className="plan-muted">
                      {w(
                        "首次登记要求已有任务文档。已有执行记录请使用“打开执行记录”，避免重复登记。"
                      )}
                    </p>
                  </FormFieldset>
                  {op.error && <Hint error>{op.error}</Hint>}
                  {op.busy && <p role="status">{w("正在读取任务…")}</p>}
                </form>
              </DetailDialog>
              <DetailDialog
                title={<>{w("从任务文档选择并登记")}</>}
                description={w("从有效任务文档中选择并登记执行记录。")}
                busy={op.busy || editorBusy}
                open={pickerOpen}
                onOpenChange={(open) => {
                  setPickerOpen(open);
                  if (open) op.setError("");
                }}
              >
                <DocumentPicker
                  session={session}
                  kind="task"
                  disabled={op.busy || editorBusy}
                  onChoose={(row) => load(row.document_id, true)}
                />
                {op.error && <Hint error>{op.error}</Hint>}
                {op.busy && <p role="status">{w("正在读取任务…")}</p>}
              </DetailDialog>
            </div>
            {page && (
              <nav className="plan-row" aria-label={w("任务分页")}>
                <Button
                  size="sm"
                  variant="outline"
                  disabled={op.busy || editorBusy || !cursor}
                  onClick={() => setCursor(null)}
                >
                  {w("第一页")}
                </Button>
                <Button
                  size="sm"
                  variant="outline"
                  disabled={
                    op.busy || editorBusy || !page.has_more || !page.next_cursor
                  }
                  onClick={() => setCursor(page.next_cursor)}
                >
                  {w("下一页")}
                </Button>
              </nav>
            )}
          </div>
        </div>
        <div className="plan-form">
          {op.error && <Hint error>{op.error}</Hint>}
          {op.busy && <p role="status">{w("正在读取任务…")}</p>}
          {editor ? (
            <>
              <TaskEditor
                key={editor.key}
                session={session}
                document={editor.document}
                detail={editor.detail}
                blocked={op.busy || editorBusy}
                onBusy={(busy) => {
                  setEditorBusy(busy);
                  onBusy(busy);
                }}
                onDirty={onDirty}
                guard={guard}
                onOpen={onOpen}
                onSaved={(detail) => {
                  setEditor({
                    document: detail.document,
                    detail,
                    key: Date.now(),
                  });
                  setCursor(null);
                  setRefresh((n) => n + 1);
                }}
              />
              {editor.detail && (
                <TaskHistory
                  key={`history-${editor.key}`}
                  session={session}
                  taskId={editor.document.document_id}
                  currentRevision={editor.detail.task.revision}
                  blocked={op.busy || editorBusy}
                  onBusy={(busy) => {
                    setEditorBusy(busy);
                    onBusy(busy);
                  }}
                  onOpen={onOpen}
                />
              )}
            </>
          ) : (
            <section className="plan-panel plan-empty">
              <ListTodo size={32} aria-hidden="true" />
              <h3>
                {page && !page.items.length
                  ? w("当前筛选下暂无任务")
                  : w("选择任务查看进度与证据")}
              </h3>
              <p>
                {w(
                  "从上方选择任务，核对验收条件和结果后确认完成。也可调整筛选、新建任务文档或登记已有计划。"
                )}
              </p>
            </section>
          )}
        </div>
      </div>
    </section>
  );
}
