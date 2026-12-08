import { translateWorkspace as w } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { Label } from "@/components/ui/label";
import { FormInput as Input } from "./controls";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { FormFieldset, DetailDialog } from "./controls";
import { useEffect, useState, useId } from "react";
import {
  scoped,
  errorText,
  type Handoff,
  type HandoffChange,
  type Project,
} from "@/lib/plan-api";
import { lines, parseReferences } from "@/lib/plan-forms";
import HandoffCard from "./HandoffCard";
import useOperation from "./useOperation";

const getFields = () =>
  ({
    completed: w("已完成"),
    remaining: w("待处理"),
    blockers: w("阻塞"),
    next_steps: w("下一步"),
    unverified: w("未验证"),
  }) as const;
export default function Handoffs({
  session,
  onBusy,
  onDirty,
}: {
  session: string;
  onBusy: (busy: boolean) => void;
  onDirty: (dirty: boolean) => void;
}) {
  const w = useWorkspaceI18n();
  const formId = useId();
  const [value, setValue] = useState<Handoff | null>(null);
  const [lookup, setLookup] = useState("");
  const [base, setBase] = useState<number | null>(null);
  const [loading, setLoading] = useState(true);
  const [summary, setSummary] = useState("");
  const [tasks, setTasks] = useState("");
  const [evidence, setEvidence] = useState("");
  const [baseline, setBaseline] = useState("");
  const [notes, setNotes] = useState({
    completed: "",
    remaining: "",
    blockers: "",
    next_steps: "",
    unverified: "",
  });
  const [key, setKey] = useState(crypto.randomUUID());
  const [handoffId, setHandoffId] = useState(crypto.randomUUID());
  const [initialError, setInitialError] = useState("");
  const [panel, setPanel] = useState<"lookup" | "compose" | null>(null);
  const [draft, setDraft] = useState(false);
  const op = useOperation(onBusy);
  const feedback = (
    <>
      {op.error && (
        <Hint error>
          {op.error}
          {w("。输入已保留。")}
        </Hint>
      )}
      {op.message && <Hint>{op.message}</Hint>}
    </>
  );
  function openPanel(next: "lookup" | "compose", open: boolean) {
    setPanel(open ? next : null);
    if (open) {
      op.setError("");
      op.setMessage("");
    }
  }
  useEffect(() => {
    let live = true;
    void Promise.all([
      scoped<Handoff | null>(session, "handoff_get", { handoff_id: null }),
      scoped<{ project: Project }>(session, "overview"),
    ])
      .then(([handoff, overview]) => {
        if (live) {
          setValue(handoff);
          setBase(overview.project.project_sequence);
        }
      })
      .catch((error) => {
        if (live) setInitialError(errorText(error));
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [session]);
  function changed() {
    setDraft(true);
    onDirty(true);
    setKey(crypto.randomUUID());
  }
  return (
    <section className="plan-form">
      <div>
        <h3>{w("会话交接")}</h3>
        <p className="plan-muted">
          {w(
            "交接保存为持久记录，并生成可引用的证据正文；不会自动改变任务执行状态。"
          )}
        </p>
      </div>
      <div className="plan-row">
        <DetailDialog
          title={w("读取交接")}
          description={w("按交接 ID 读取记录，留空读取最新交接。")}
          busy={op.busy}
          open={panel === "lookup"}
          onOpenChange={(open) => openPanel("lookup", open)}
        >
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void op.run(async () => {
                setValue(
                  await scoped<Handoff | null>(session, "handoff_get", {
                    handoff_id: lookup.trim() || null,
                  })
                );
                setPanel(null);
              });
            }}
            className="plan-fields"
          >
            <Label>
              {w("交接 ID（留空读取最新）")}
              <Input
                value={lookup}
                disabled={op.busy}
                onChange={(e) => setLookup(e.target.value)}
              />
            </Label>
            <Button variant="outline" disabled={op.busy || loading}>
              {w("读取交接")}
            </Button>
          </form>
          {feedback}
        </DetailDialog>
        <DetailDialog
          title={draft ? w("继续编辑交接草稿") : w("记录新的交接")}
          footer={
            <>
              {feedback}
              <Button
                variant="default"
                type="submit"
                form={formId}

                disabled={
                  op.busy || loading || base === null || !summary.trim()
                }
              >
                {op.busy ? w("记录中…") : w("保存交接记录")}
              </Button>
            </>
          }
          description={w(
            "记录本次进展与固定修订引用。关闭弹窗会保留本页草稿。"
          )}
          busy={op.busy}
          open={panel === "compose"}
          onOpenChange={(open) => openPanel("compose", open)}
        >
          <form
            id={formId}
            className="plan-form"
            aria-label={w("记录新的交接")}
            onSubmit={(e) => {
              e.preventDefault();
              void op.run(async () => {
                if (base === null) throw new Error(w("请先核对当前项目序列。"));
                const change: HandoffChange = {
                  handoff_id: handoffId,
                  base_sequence: base,
                  summary: summary.trim(),
                  tasks: parseReferences(tasks).map((item) => ({
                    task_id: item.document_id,
                    revision: item.revision,
                  })),
                  evidence: parseReferences(evidence),
                  completed: lines(notes.completed),
                  remaining: lines(notes.remaining),
                  blockers: lines(notes.blockers),
                  next_steps: lines(notes.next_steps),
                  unverified: lines(notes.unverified),
                  code_baseline: baseline.trim() || null,
                };
                const receipt = await scoped<{ project_sequence: number }>(
                  session,
                  "apply_changes",
                  {
                    changeset: {
                      idempotency_key: key,
                      expected_sequence: base,
                      actor: "desktop-local-review",
                      operations: [{ op: "handoff", change }],
                    },
                  }
                );
                onDirty(false);
                setDraft(false);
                op.setMessage(w("交接已记录。可以读取最新交接核对引用。"));
                setBase(receipt.project_sequence);
                setSummary("");
                setTasks("");
                setEvidence("");
                setNotes({
                  completed: "",
                  remaining: "",
                  blockers: "",
                  next_steps: "",
                  unverified: "",
                });
                setHandoffId(crypto.randomUUID());
                setKey(crypto.randomUUID());
                setValue(
                  await scoped<Handoff | null>(session, "handoff_get", {
                    handoff_id: handoffId,
                  })
                );
              });
            }}
          >
            <p className="plan-muted">
              {w("基础序列：")}
              {base ?? w("未读取")}
              {w(
                "。若发生序列冲突，先核对当前任务，再重新载入序列；表单会保留。"
              )}
            </p>
            <FormFieldset disabled={op.busy || loading} className="plan-form">
              <Button
                variant="outline"
                type="button"
                onClick={() =>
                  void op.run(async () => {
                    const overview = await scoped<{ project: Project }>(
                      session,
                      "overview"
                    );
                    setBase(overview.project.project_sequence);
                    setInitialError("");
                    setKey(crypto.randomUUID());
                    setHandoffId(crypto.randomUUID());
                    op.setMessage(
                      w(
                        "已载入当前序列。请核对表单内容与任务/证据修订后再记录。"
                      )
                    );
                  })
                }
              >
                {w("核对并载入当前项目序列")}
              </Button>
              <Label>
                {w("交接摘要")}
                <Textarea
                  required
                  rows={3}
                  value={summary}
                  onChange={(e) => {
                    setSummary(e.target.value);
                    changed();
                  }}
                />
              </Label>
              <div className="plan-columns">
                <Label>
                  {w("任务执行引用（每行 TASK-ID@执行修订）")}
                  <Textarea
                    rows={3}
                    value={tasks}
                    onChange={(e) => {
                      setTasks(e.target.value);
                      changed();
                    }}
                    placeholder="TASK-001@3"
                  />
                </Label>
                <Label>
                  {w("证据引用（每行 ID@正文修订）")}
                  <Textarea
                    rows={3}
                    value={evidence}
                    onChange={(e) => {
                      setEvidence(e.target.value);
                      changed();
                    }}
                    placeholder="EVIDENCE-001@1"
                  />
                </Label>
              </div>
              <div className="plan-columns">
                {Object.entries(getFields()).map(([id, label]) => (
                  <Label key={id}>
                    {label}
                    {w("（每行一项）")}
                    <Textarea
                      rows={3}
                      value={notes[id as keyof ReturnType<typeof getFields>]}
                      onChange={(e) => {
                        setNotes({ ...notes, [id]: e.target.value });
                        changed();
                      }}
                    />
                  </Label>
                ))}
              </div>
              <Label>
                {w("代码基线（可选，未知请留空）")}
                <Input
                  value={baseline}
                  onChange={(e) => {
                    setBaseline(e.target.value);
                    changed();
                  }}
                  placeholder={w("提交 SHA 或自行核对的工作区说明")}
                />
              </Label>
            </FormFieldset>
          </form>
        </DetailDialog>
      </div>
      {draft && (
        <p className="plan-muted">
          {w("有未保存的交接草稿，可重新打开继续编辑。")}
        </p>
      )}
      {loading && <p role="status">{w("读取交接与项目序列…")}</p>}
      {initialError && (
        <Hint error>
          {initialError}
          {w("。可在“记录新的交接”中重新核对项目序列。")}
        </Hint>
      )}
      {value ? (
        <HandoffCard value={value} />
      ) : (
        !loading && <p className="plan-muted">{w("没有匹配的交接记录。")}</p>
      )}
    </section>
  );
}
