import { formatWorkspaceDate } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { FormInput as Input } from "./controls";
import { Textarea } from "@/components/ui/textarea";
import {
  FormFieldset,
  FormSelect,
  Choice,
  FormCheckbox,
  DetailDialog,
  DetailHoverCard,
  ActionDialog,
  SearchCombobox,
} from "./controls";
import { useEffect, useId, useRef, useState } from "react";
import {
  scoped,
  getTaskStatuses,
  getStatuses,
  type AcceptanceItem,
  type AcceptanceResult,
  type Document,
  type Reference,
  type TaskChange,
  type TaskDetail,
} from "@/lib/plan-api";
import { taskTransitions } from "@/lib/plan-forms";
import { taskActionLabel, taskNextStep } from "@/lib/task-workflow";
import TaskAcceptance from "./TaskAcceptance";
import RevisionDialog from "./RevisionDialog";
import useOperation from "./useOperation";
import DocumentPicker from "./DocumentPicker";
import MarkdownContent from "./MarkdownContent";
import RoutePanel from "./RoutePanel";
import {
  draftList,
  removeDraft,
  saveDraft,
  type LocalDraft,
} from "@/lib/route-state";

interface TaskDraft {
  status: string;
  criteria: AcceptanceItem[];
  reason: string;
  documentRevision: number;
}
function isTaskDraft(value: unknown): value is TaskDraft {
  if (!value || typeof value !== "object") return false;
  const draft = value as TaskDraft;
  return (
    typeof draft.status === "string" &&
    Object.prototype.hasOwnProperty.call(getTaskStatuses(), draft.status) &&
    draft.status !== "done" &&
    typeof draft.reason === "string" &&
    Number.isSafeInteger(draft.documentRevision) &&
    draft.documentRevision > 0 &&
    Array.isArray(draft.criteria) &&
    draft.criteria.length <= 64 &&
    draft.criteria.every(
      (item) =>
        item &&
        typeof item.id === "string" &&
        typeof item.description === "string" &&
        typeof item.requires_user === "boolean"
    )
  );
}

interface Props {
  session: string;
  document: Document;
  detail: TaskDetail | null;
  blocked: boolean;
  onBusy: (busy: boolean) => void;
  onDirty: (dirty: boolean) => void;
  guard: (action: () => void) => void;
  onOpen: (id: string) => void;
  onSaved: (detail: TaskDetail) => void;
  routeEditing?: boolean;
  onEdit?: () => void;
  onCancel?: () => void;
  projectKey?: string;
}
export default function TaskEditor({
  session,
  document,
  detail,
  blocked,
  onBusy,
  onDirty,
  guard,
  onOpen,
  onSaved,
  routeEditing,
  onEdit,
  onCancel,
  projectKey,
}: Props) {
  const w = useWorkspaceI18n();
  const [basis, setBasis] = useState(document);
  const submitted = detail?.task.status === "ready_for_review";
  const [mode, setMode] = useState<"review" | "return" | "progress">(
    submitted ? "review" : "progress"
  );
  const [reviewReady, setReviewReady] = useState(false);
  const [status, setStatus] = useState(
    submitted ? "done" : (detail?.task.status ?? "todo")
  );
  const [criteria, setCriteria] = useState<AcceptanceItem[]>(
    detail?.task.acceptance ?? [
      { id: "criterion-1", description: "", requires_user: true },
    ]
  );
  const [results, setResults] = useState<AcceptanceResult[]>(
    detail?.task.results ?? []
  );
  const [reason, setReason] = useState(detail?.task.blocked_reason ?? "");
  const [key, setKey] = useState(crypto.randomUUID());
  const [confirmed, setConfirmed] = useState(false);
  const [reference, setReference] = useState<Reference | null>(null);
  const [picking, setPicking] = useState<string | null>(null);
  const [editing, setEditing] = useState(routeEditing ?? !detail);
  const EditorContainer =
    routeEditing === undefined ? ActionDialog : RoutePanel;
  const [criterionIndex, setCriterionIndex] = useState(0);
  const formId = useId();
  const op = useOperation(onBusy);
  const locked = op.busy || blocked;
  const stale = !basis.is_current;
  const [owner, nextStep] = taskNextStep(detail?.task.status ?? "unregistered");
  const progressGate =
    !!detail &&
    !detail.dependency_ready &&
    ["in_progress", "ready_for_review", "done"].includes(status);
  const completionMissing =
    status === "done" &&
    (mode === "review"
      ? !reviewReady
      : criteria.some(
          (item) =>
            !results.some(
              (row) =>
                row.criterion_id === item.id &&
                row.passed &&
                row.evidence.document_id
            )
        ));
  const submissionMissing =
    status === "ready_for_review" &&
    criteria.some(
      (item) =>
        !results.some(
          (row) =>
            row.criterion_id === item.id &&
            row.evidence.document_id &&
            row.evidence.revision > 0
        )
    );
  const choices = (
    taskTransitions[detail?.task.status ?? "todo"] ?? ["todo"]
  ).filter((value) => value !== "done" || detail?.task.status === "done");
  const [changedDraft, setChangedDraft] = useState(false);
  const [draftNotice, setDraftNotice] = useState("");
  const draftId = useRef<string>(crypto.randomUUID());
  const draftRevision = useRef(0);
  const restoredDraft = useRef<LocalDraft<TaskDraft> | null>(null);
  const unsavedReview = useRef(false);
  const [drafts, setDrafts] = useState<LocalDraft<TaskDraft>[]>([]);
  const object = `task:${document.document_id}`;
  useEffect(() => {
    if (projectKey)
      setDrafts(draftList(localStorage, projectKey, object, isTaskDraft));
  }, [projectKey, object]);
  useEffect(() => {
    if (!projectKey || !changedDraft) return;
    const stored = saveDraft(localStorage, projectKey, object, {
      id: draftId.current,
      base: detail?.task.revision ?? 0,
      revision: draftRevision.current + 1,
      value: {
        status: status === "done" ? "ready_for_review" : status,
        criteria,
        reason,
        documentRevision: basis.revision,
      },
      saved: Date.now(),
    });
    if (stored) draftRevision.current++;
    onDirty(!stored || unsavedReview.current || status === "done");
    setDraftNotice(
      stored
        ? w(
            "验收条件与进度草稿已保存到本机。通过判断、验收确认和证据结果不会自动恢复。"
          )
        : w("草稿保存失败，请保留当前输入后重试。")
    );
  }, [
    projectKey,
    object,
    changedDraft,
    criteria,
    reason,
    status,
    basis.revision,
    detail?.task.revision,
    onDirty,
    w,
  ]);
  function changed() {
    setChangedDraft(true);
    onDirty(true);
    setKey(crypto.randomUUID());
    setConfirmed(false);
  }
  function criterion(index: number, value: Partial<AcceptanceItem>) {
    setCriteria(
      criteria.map((item, i) => (i === index ? { ...item, ...value } : item))
    );
    changed();
  }
  function result(id: string, value: Partial<AcceptanceResult>) {
    unsavedReview.current = true;
    const previous = results.find((item) => item.criterion_id === id) ?? {
      criterion_id: id,
      passed: false,
      evidence: { document_id: "", revision: 1 },
    };
    setResults([
      ...results.filter((item) => item.criterion_id !== id),
      { ...previous, ...value },
    ]);
    changed();
  }
  async function save() {
    if (
      stale ||
      progressGate ||
      completionMissing ||
      submissionMissing ||
      (mode === "return" && !reason.trim())
    ) {
      op.setError(w("请先处理页面列出的未满足条件。"));
      return;
    }
    if (status === "done" && !confirmed) {
      op.setError(w("请核对所有证据，并明确勾选本地验收确认。"));
      return;
    }
    await op.run(async () => {
      const change: TaskChange = {
        task_id: document.document_id,
        expected_revision: detail?.task.revision ?? 0,
        document_revision: basis.revision,
        status,
        acceptance: criteria,
        results:
          mode === "review"
            ? results.map((row) => ({ ...row, passed: true }))
            : results,
        blocked_reason: reason.trim() || null,
      };
      await scoped(session, "apply_changes", {
        changeset: {
          idempotency_key: key,
          actor: "desktop-local-review",
          operations: [{ op: "task", change }],
        },
      });
      onDirty(false);
      unsavedReview.current = false;
      setChangedDraft(false);
      if (projectKey) {
        removeDraft(
          localStorage,
          projectKey,
          object,
          draftId.current,
          draftRevision.current
        );
        if (restoredDraft.current)
          removeDraft(
            localStorage,
            projectKey,
            object,
            restoredDraft.current.id,
            restoredDraft.current.revision
          );
      }
      // A refresh failure must not turn a successful write into a new revision on retry.
      op.setMessage(w("执行修订已保存。若读取失败，请重新打开任务核对结果。"));
      const updated = await scoped<TaskDetail>(session, "task_get", {
        task_id: document.document_id,
        revision: null,
      });
      onBusy(false);
      onSaved(updated);
    });
  }
  function closeEditor() {
    if (locked) return;
    guard(() => {
      setBasis(document);
      unsavedReview.current = false;
      setChangedDraft(false);
      setStatus(detail?.task.status ?? "todo");
      setCriteria(
        detail?.task.acceptance ?? [
          { id: "criterion-1", description: "", requires_user: true },
        ]
      );
      setResults(detail?.task.results ?? []);
      setReason(detail?.task.blocked_reason ?? "");
      setKey(crypto.randomUUID());
      setConfirmed(false);
      setEditing(false);
      setCriterionIndex(0);
      onDirty(false);
      onCancel?.();
    });
  }
  return (
    <section className="plan-panel plan-form">
      <div className="plan-row plan-spread plan-page-header">
        <div>
          <h3>{document.title}</h3>
          <p className="plan-muted">
            {detail ? getTaskStatuses()[detail.task.status] : w("尚未登记")}
            {detail?.task.user_reviewed ? w(" · 已人工确认完成") : ""}
          </p>
        </div>
        <Button
          variant="outline"
          disabled={locked}
          onClick={() => onOpen(document.document_id)}
        >
          {w("查看任务计划")}
        </Button>
      </div>
      {stale && (
        <Hint>
          {w("执行依据已过期，当前正文为 r")}
          {basis.current_revision}
          {w("。重新绑定当前正文时必须重置为待执行并清除旧结果。")}
        </Hint>
      )}

      <div className="space-y-1 border-l-2 pl-3 text-sm" role="status">
        <strong>{w(owner)}</strong>
        <p className="plan-muted">{w(nextStep)}</p>
        {detail && !detail.document_is_current && (
          <p>{w("任务依据已变化，请先在进度管理中重新绑定正文。")}</p>
        )}
      </div>

      <div className="plan-row">
        <Button
          size="sm"
          disabled={locked}
          onClick={() => {
            setMode(submitted ? "review" : "progress");
            setStatus(submitted ? "done" : (detail?.task.status ?? "todo"));
            if (onEdit) onEdit();
            else setEditing(true);
          }}
        >
          {submitted
            ? w("审阅交付")
            : detail
              ? w("管理执行进度")
              : w("登记任务")}
        </Button>
        <DetailHoverCard
          title={w("任务记录信息")}
          description={w("查看任务标识、依据修订和执行来源。")}
          busy={locked}
        >
          <p className="plan-break">
            {w("任务 ID：")}
            {document.document_id}
          </p>
          <p>
            {w("正文：")}
            {getStatuses()[basis.status]} r{basis.revision} {w("· 执行 r")}
            {detail?.task.revision ?? 0}
          </p>
          {detail && (
            <p>
              {w("上次来源：")}
              {detail.task.actor} {w("· 读取序列")}
              {detail.project_sequence}
            </p>
          )}
        </DetailHoverCard>
        <DetailDialog
          title={
            <>
              {w("任务依据正文 r")}
              {basis.revision}
            </>
          }
          description={w("查看当前任务的固定正文与前置依赖详情。")}
          busy={locked}
        >
          <MarkdownContent body={basis.body} />
          <p className="plan-muted plan-break">{basis.citation.uri}</p>
        </DetailDialog>
        {detail && (
          <DetailDialog
            title={
              <>
                {w("前置依赖 ·")}
                {detail.dependency_ready ? w("已满足") : w("未满足")}
              </>
            }
            description={w("查看当前任务的固定正文与前置依赖详情。")}
            busy={locked}
          >
            {detail.dependencies.length ? (
              <ul className="plan-plain-list">
                {detail.dependencies.map((item) => (
                  <li key={item.task_id}>
                    <Button
                      variant="outline"
                      disabled={locked}
                      onClick={() => onOpen(item.task_id)}
                    >
                      {item.task_id}
                    </Button>{" "}
                    {item.status
                      ? getTaskStatuses()[item.status]
                      : w("尚未登记执行")}{" "}
                    · {item.satisfied ? w("已满足") : w("未满足或已过期")}
                  </li>
                ))}
              </ul>
            ) : (
              <p className="plan-muted">
                {w("没有前置依赖。在实体关系中维护任务依赖。")}
              </p>
            )}
          </DetailDialog>
        )}
        {detail && !detail.dependency_ready && (
          <Hint>{w("前置依赖尚未满足，请打开依赖详情核对后再推进状态。")}</Hint>
        )}
      </div>
      {detail && !editing && (
        <div className="plan-task-summary">
          <div className="plan-reading-content">
            {detail.task.blocked_reason && (
              <Hint>
                {w("阻塞原因：")}
                {detail.task.blocked_reason}
              </Hint>
            )}
            <TaskAcceptance
              session={session}
              criteria={detail.task.acceptance}
              results={detail.task.results}
              disabled={locked}
              onRead={setReference}
            />
          </div>
        </div>
      )}
      {editing && (
        <EditorContainer
          open
          title={
            mode === "review"
              ? w("审阅交付")
              : mode === "return"
                ? w("退回 Agent 修改")
                : detail
                  ? w("管理执行进度")
                  : w("登记任务")
          }
          description={w(
            mode === "progress"
              ? "Agent 负责开始执行、记录阻塞、关联证据和提交待验收；用户在待验收阶段审阅交付。"
              : "核对交付证据后确认完成；证据不足或结果有问题时填写说明退回。"
          )}
          busy={locked}
          className="sm:max-w-4xl"
          footer={
            <>
              {op.error && (
                <Hint error>
                  {op.error}
                  {w("。输入已保留。")}
                </Hint>
              )}
              <div
                className="plan-row"
                role="group"
                aria-label={w("任务编辑操作")}
              >
                <Button
                  variant="default"
                  type="submit"
                  form={formId}

                  disabled={
                    locked ||
                    stale ||
                    progressGate ||
                    completionMissing ||
                    submissionMissing ||
                    (mode === "return" && !reason.trim()) ||
                    (status === "done" && !confirmed)
                  }
                >
                  {op.busy
                    ? w("保存中…")
                    : mode === "return"
                      ? w(
                          status === "blocked"
                            ? "退回并记录阻塞"
                            : "退回并恢复执行"
                        )
                      : detail
                        ? status === "done"
                          ? w("确认验收并保存")
                          : w(taskActionLabel(status, detail.task.status))
                        : w("登记待执行与验收条件")}
                </Button>
                <Button
                  size="sm"
                  variant="outline"
                  disabled={locked}
                  onClick={closeEditor}
                >
                  {w("取消修改")}
                </Button>
              </div>
            </>
          }
          onOpenChange={(open) => {
            if (!open) closeEditor();
          }}
        >
          {detail && !detail.document_is_current && (
            <Button
              variant="outline"
              disabled={locked}
              onClick={() =>
                guard(
                  () =>
                    void op.run(async () => {
                      const latest = await scoped<Document>(session, "get", {
                        document_id: document.document_id,
                        revision: null,
                      });
                      setBasis(latest);
                      setMode("progress");
                      setStatus("todo");
                      setResults([]);
                      setReason("");
                      setEditing(true);
                      changed();
                    })
                )
              }
            >
              {w("载入当前正文并准备重置")}
            </Button>
          )}
          <form
            id={formId}
            className="plan-form"
            onSubmit={(e) => {
              e.preventDefault();
              void save();
            }}
          >
            {submitted && (
              <div
                className="plan-row"
                role="group"
                aria-label={w("交付处理方式")}
              >
                {(["review", "return", "progress"] as const).map((value) => (
                  <Button
                    key={value}
                    type="button"
                    variant={mode === value ? "default" : "outline"}
                    aria-pressed={mode === value}
                    disabled={locked}
                    onClick={() => {
                      setMode(value);
                      setStatus(
                        value === "review"
                          ? "done"
                          : value === "return"
                            ? detail.dependency_ready
                              ? "in_progress"
                              : "blocked"
                            : detail.task.status
                      );
                      setReason(
                        value === "return"
                          ? ""
                          : (detail.task.blocked_reason ?? "")
                      );
                      setConfirmed(false);
                      changed();
                    }}
                  >
                    {w(
                      value === "review"
                        ? "审阅交付"
                        : value === "return"
                          ? "退回 Agent 修改"
                          : "管理执行进度"
                    )}
                  </Button>
                ))}
              </div>
            )}
            {mode === "review" && (
              <>
                <TaskAcceptance
                  session={session}
                  criteria={criteria}
                  results={results}
                  review
                  disabled={locked || stale}
                  onReady={setReviewReady}
                  onReviewChange={() => {
                    unsavedReview.current = true;
                    changed();
                  }}
                  onRead={setReference}
                />
                <Label className="plan-check">
                  <FormCheckbox
                    disabled={locked || !reviewReady || stale}
                    checked={confirmed}
                    onCheckedChange={(value) => setConfirmed(value === true)}
                  />
                  {w(
                    "我已核对全部验收项及证据，确认此任务完成（保存本地审阅记录）。"
                  )}
                </Label>
                {!reviewReady && (
                  <Hint>
                    {w("完成前需逐项核对有效证据。缺少证据请退回 Agent 补齐。")}
                  </Hint>
                )}
              </>
            )}
            {mode === "return" && (
              <Label>
                {w("退回原因（必填）")}
                <Textarea
                  required
                  disabled={locked}
                  value={reason}
                  onChange={(event) => {
                    setReason(event.target.value);
                    changed();
                  }}
                  placeholder={w("说明哪项未满足、实际结果及需要补充的证据")}
                />
              </Label>
            )}
            {progressGate && (
              <Hint>
                {w("前置依赖未满足，暂不能推进执行或完成验收。请先核对依赖。")}
              </Hint>
            )}
            {submissionMissing && mode === "progress" && (
              <Hint>
                {w(
                  "提交前请由 Agent 为每项条件关联证据；不要求用户提前确认通过。"
                )}
              </Hint>
            )}
            {mode === "progress" && (
              <>
                {(draftNotice || drafts.length > 0) && (
                  <div className="grid gap-2 rounded-md border p-3">
                    <p role="status" className="text-muted-foreground text-sm">
                      {draftNotice ||
                        w("可恢复本机草稿；通过判断和验收确认仍需重新填写。")}
                    </p>
                    {drafts.map((draft) => (
                      <div key={draft.id} className="flex items-center gap-2">
                        <span className="text-xs">
                          {formatWorkspaceDate(draft.saved)} {w("· 执行 r")}
                          {draft.base}
                        </span>
                        <Button
                          type="button"
                          size="sm"
                          variant="outline"
                          disabled={
                            draft.base !== (detail?.task.revision ?? 0) ||
                            draft.value.documentRevision !== basis.revision
                          }
                          onClick={() => {
                            restoredDraft.current = draft;
                            setStatus(draft.value.status);
                            setCriteria(draft.value.criteria);
                            setReason(draft.value.reason);
                            setResults([]);
                            setConfirmed(false);
                            setDrafts([]);
                            changed();
                          }}
                        >
                          {w("恢复草稿")}
                        </Button>
                        {(draft.base !== (detail?.task.revision ?? 0) ||
                          draft.value.documentRevision !== basis.revision) && (
                          <DetailDialog
                            title={w("核对旧任务草稿")}
                            description={w(
                              "任务基线已变化。比较后手动整理，旧的通过结果和验收确认不会恢复。"
                            )}
                            busy={locked}
                          >
                            <div className="grid gap-3 md:grid-cols-2">
                              <div>
                                <h3>{w("当前任务")}</h3>
                                <pre className="text-sm whitespace-pre-wrap">
                                  {JSON.stringify(
                                    { status, criteria, reason },
                                    null,
                                    2
                                  )}
                                </pre>
                              </div>
                              <div>
                                <h3>{w("旧草稿")}</h3>
                                <pre className="text-sm whitespace-pre-wrap">
                                  {JSON.stringify(draft.value, null, 2)}
                                </pre>
                              </div>
                            </div>
                            <Button
                              type="button"
                              variant="outline"
                              onClick={() =>
                                void op.run(async () => {
                                  await navigator.clipboard.writeText(
                                    JSON.stringify(draft.value, null, 2)
                                  );
                                  op.setMessage(w("旧草稿已复制。"));
                                })
                              }
                            >
                              {w("复制旧草稿")}
                            </Button>
                          </DetailDialog>
                        )}
                        <Button
                          type="button"
                          size="sm"
                          variant="ghost"
                          onClick={() => {
                            if (
                              projectKey &&
                              removeDraft(
                                localStorage,
                                projectKey,
                                object,
                                draft.id,
                                draft.revision
                              )
                            )
                              setDrafts((items) =>
                                items.filter((item) => item.id !== draft.id)
                              );
                          }}
                        >
                          {w("删除")}
                        </Button>
                      </div>
                    ))}
                  </div>
                )}
                <FormFieldset disabled={locked} className="plan-form">
                  <div className="plan-fields">
                    <Label>
                      {w("执行动作")}
                      <FormSelect
                        aria-label={w("执行动作")}
                        value={status}
                        disabled={stale}
                        onValueChange={(value) => {
                          setStatus(value);
                          if (value === "todo") setResults([]);
                          changed();
                        }}
                      >
                        {(detail ? choices : ["todo"]).map((id) => (
                          <Choice key={id} value={id}>
                            {w(taskActionLabel(id, detail?.task.status))}
                          </Choice>
                        ))}
                      </FormSelect>
                    </Label>
                    <Label>
                      {w("阻塞原因")}
                      {status === "blocked" ? w("（必填）") : w("（可选）")}
                      <Input
                        required={status === "blocked"}
                        value={reason}
                        onChange={(e) => {
                          setReason(e.target.value);
                          changed();
                        }}
                      />
                    </Label>
                  </div>
                  <p className="plan-muted">
                    {w(
                      "开始、待验收和完成要求前置依赖已满足；回到待执行会清除本次表单中的验收结果。记录通过结果需要引用当前有效的证据文档。"
                    )}
                  </p>
                  <div className="plan-row plan-spread">
                    <h4>{w("验收条件与结果")}</h4>
                    <Button
                      variant="outline"
                      type="button"
                      disabled={criteria.length >= 64 || stale}
                      onClick={() => {
                        setCriteria([
                          ...criteria,
                          {
                            id: `criterion-${crypto.randomUUID().slice(0, 8)}`,
                            description: "",
                            requires_user: true,
                          },
                        ]);
                        setCriterionIndex(criteria.length);
                        changed();
                      }}
                    >
                      {w("增加验收项")}
                    </Button>
                  </div>
                  <SearchCombobox
                    label={w("选择验收项")}
                    value={String(
                      Math.min(criterionIndex, criteria.length - 1)
                    )}
                    placeholder={w("选择验收项")}
                    disabled={locked || stale}
                    groups={[
                      {
                        label: w("验收项"),
                        items: criteria.map((item, index) => ({
                          value: String(index),
                          label: `${index + 1}. ${item.description || w("尚未填写条件")}`,
                          detail: item.requires_user
                            ? w("需人工验收")
                            : w("按证据验收"),
                        })),
                      },
                    ]}
                    onValueChange={(value) => setCriterionIndex(Number(value))}
                  />
                  {criteria.map((item, index) => {
                    if (index !== Math.min(criterionIndex, criteria.length - 1))
                      return null;
                    const evidence = results.find(
                      (result) => result.criterion_id === item.id
                    );
                    return (
                      <FormFieldset
                        key={index}
                        className="plan-panel plan-form"
                        disabled={stale}
                      >
                        <legend>
                          {w("验收项")}
                          {index + 1}
                        </legend>
                        <p className="plan-prewrap">
                          {item.description || w("尚未填写验收条件")}
                        </p>
                        <span className="plan-muted">
                          {item.requires_user
                            ? w("需要人工验收")
                            : w("按证据验收")}
                        </span>
                        <DetailDialog
                          title={w("编辑验收条件")}
                          description={w(
                            "修改条件说明、人工验收要求或条件标识。"
                          )}
                          busy={locked || stale}
                        >
                          <div className="plan-row plan-spread">
                            <Label>
                              {w("条件 ID")}
                              <Input
                                required
                                value={item.id}
                                onChange={(e) => {
                                  const next = e.target.value;
                                  setResults(
                                    results.filter(
                                      (r) => r.criterion_id !== item.id
                                    )
                                  );
                                  criterion(index, { id: next });
                                }}
                              />
                            </Label>
                            <Button
                              variant="outline"
                              type="button"
                              disabled={criteria.length === 1}
                              onClick={() => {
                                setCriteria(
                                  criteria.filter((_, i) => i !== index)
                                );
                                setResults(
                                  results.filter(
                                    (r) => r.criterion_id !== item.id
                                  )
                                );
                                changed();
                              }}
                            >
                              {w("移除此项")}
                            </Button>
                          </div>
                          <Label>
                            {w("条件说明")}
                            <Textarea
                              required
                              rows={2}
                              value={item.description}
                              onChange={(e) =>
                                criterion(index, {
                                  description: e.target.value,
                                })
                              }
                            />
                          </Label>
                          <Label className="plan-check">
                            <FormCheckbox
                              checked={item.requires_user}
                              onCheckedChange={(checked) =>
                                criterion(index, {
                                  requires_user: checked === true,
                                })
                              }
                            />
                            {w("必须由用户验收")}
                          </Label>
                        </DetailDialog>
                        <Label>
                          {w("结果")}
                          <FormSelect
                            aria-label={w("结果")}
                            disabled={status === "todo"}
                            value={
                              evidence
                                ? evidence.passed
                                  ? "passed"
                                  : "failed"
                                : "none"
                            }
                            onValueChange={(value) => {
                              if (value === "none") {
                                unsavedReview.current = true;
                                setResults(
                                  results.filter(
                                    (r) => r.criterion_id !== item.id
                                  )
                                );
                                changed();
                              } else
                                result(item.id, {
                                  passed: value === "passed",
                                });
                            }}
                          >
                            <Choice value="none">{w("未记录")}</Choice>
                            <Choice value="passed">{w("已通过")}</Choice>
                            <Choice value="failed">{w("未通过")}</Choice>
                          </FormSelect>
                        </Label>
                        {!evidence && status !== "todo" && (
                          <Button
                            variant="outline"
                            type="button"
                            disabled={locked || stale}
                            onClick={() => setPicking(item.id)}
                          >
                            {w("从证据文档选择")}
                          </Button>
                        )}
                        {evidence && (
                          <div className="plan-row">
                            <Button
                              variant="outline"
                              type="button"
                              onClick={() => setPicking(item.id)}
                            >
                              {w("从证据文档选择")}
                            </Button>
                            <DetailDialog
                              title={w("证据引用")}
                              description={w(
                                "查看或手动修改证据文档与固定修订。"
                              )}
                              busy={locked || stale}
                            >
                              <div className="plan-fields">
                                <Label>
                                  {w("证据文档 ID")}
                                  <Input
                                    required
                                    value={evidence.evidence.document_id}
                                    onChange={(e) =>
                                      result(item.id, {
                                        evidence: {
                                          ...evidence.evidence,
                                          document_id: e.target.value,
                                        },
                                      })
                                    }
                                    placeholder="EVIDENCE-001"
                                  />
                                </Label>
                                <Label>
                                  {w("证据正文修订")}
                                  <Input
                                    required
                                    type="number"
                                    min={1}
                                    step={1}
                                    value={evidence.evidence.revision}
                                    onChange={(e) =>
                                      result(item.id, {
                                        evidence: {
                                          ...evidence.evidence,
                                          revision: Number(e.target.value),
                                        },
                                      })
                                    }
                                  />
                                </Label>
                              </div>
                            </DetailDialog>
                            <Button
                              variant="outline"
                              type="button"
                              disabled={
                                !evidence.evidence.document_id ||
                                evidence.evidence.revision < 1
                              }
                              onClick={() => setReference(evidence.evidence)}
                            >
                              {w("读取此证据修订")}
                            </Button>
                          </div>
                        )}
                      </FormFieldset>
                    );
                  })}
                  {status === "done" && (
                    <Label className="plan-check plan-notice">
                      <FormCheckbox
                        checked={confirmed}
                        onCheckedChange={(checked) =>
                          setConfirmed(checked === true)
                        }
                      />
                      {w(
                        "我已核对全部验收项及证据，确认此任务完成（保存本地审阅记录）。"
                      )}
                    </Label>
                  )}
                </FormFieldset>
              </>
            )}
          </form>
        </EditorContainer>
      )}
      {picking &&
        status !== "todo" &&
        criteria.some((item) => item.id === picking) && (
          <ActionDialog
            open
            onOpenChange={(open) => {
              if (!open) setPicking(null);
            }}
            title={w("为 {0} 选择证据", [picking])}
            description={w("选择证据文档后，将其当前修订填入验收结果。")}
            busy={locked}
            className="sm:max-w-3xl"
          >
            <DocumentPicker
              session={session}
              kind="evidence"
              relatedTo={document.document_id}
              disabled={locked || stale}
              onChoose={(row) => {
                result(picking, {
                  evidence: {
                    document_id: row.document_id,
                    revision: row.revision,
                  },
                });
                setPicking(null);
              }}
            />
          </ActionDialog>
        )}
      {op.error && !editing && (
        <Hint error>
          {op.error}
          {w("。输入已保留；修订冲突后请重新打开任务核对。")}
        </Hint>
      )}
      {op.message && <Hint>{op.message}</Hint>}
      <RevisionDialog
        session={session}
        reference={reference}
        onClose={() => setReference(null)}
        busy={locked}
        onEdit={onOpen}
      />
    </section>
  );
}
