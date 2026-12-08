import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { Label } from "@/components/ui/label";
import { FormInput as Input } from "./controls";
import { Button } from "@/components/ui/button";
import { FormFieldset, DetailDialog } from "./controls";
import { useState } from "react";
import {
  scoped,
  getTaskStatuses,
  type Reference,
  type TaskDetail,
} from "@/lib/plan-api";
import RevisionDialog from "./RevisionDialog";
import useOperation from "./useOperation";

export default function TaskHistory({
  session,
  taskId,
  currentRevision,
  blocked,
  onBusy,
  onOpen,
}: {
  session: string;
  taskId: string;
  currentRevision: number;
  blocked: boolean;
  onBusy: (busy: boolean) => void;
  onOpen: (id: string) => void;
}) {
  const w = useWorkspaceI18n();
  const [revision, setRevision] = useState(currentRevision);
  const [value, setValue] = useState<TaskDetail | null>(null);
  const [reference, setReference] = useState<Reference | null>(null);
  const op = useOperation(onBusy);
  const locked = op.busy || blocked;
  return (
    <DetailDialog
      title={<>{w("查看执行修订历史")}</>}
      description={w("按执行修订号读取任务历史和当时的证据引用。")}
      busy={locked}
      footer={
        value && (
          <Button
            variant="outline"
            disabled={locked}
            onClick={() =>
              setReference({
                document_id: taskId,
                revision: value.task.document_revision,
              })
            }
          >
            {w("读取当时的任务正文")}
          </Button>
        )
      }
    >
      <div className="plan-form">
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void op.run(async () => {
              setValue(null);
              setReference(null);
              setValue(
                await scoped<TaskDetail>(session, "task_get", {
                  task_id: taskId,
                  revision,
                })
              );
            });
          }}
        >
          <FormFieldset disabled={locked} className="plan-fields">
            <Label>
              {w("执行修订号")}
              <Input
                type="number"
                required
                min={1}
                max={currentRevision}
                step={1}
                value={revision}
                onChange={(e) => setRevision(Number(e.target.value))}
              />
            </Label>
            <Button variant="outline">{w("读取执行修订")}</Button>
          </FormFieldset>
        </form>
        {op.error && <Hint error>{op.error}</Hint>}
        {value && (
          <>
            <h4>
              {getTaskStatuses()[value.task.status]} {w("· 执行 r")}
              {value.task.revision}
            </h4>
            <p className="plan-muted">
              {w("来源：")}
              {value.task.actor}
              {w("；正文依据 r")}
              {value.task.document_revision}
              {w("；")}
              {value.task.user_reviewed ? w("本地已确认") : w("无本地完成确认")}
              {w("。依赖满足情况始终按当前关系读取。")}
            </p>
            {value.task.blocked_reason && (
              <p>
                {w("阻塞：")}
                {value.task.blocked_reason}
              </p>
            )}
            <ul className="plan-plain-list">
              {value.task.acceptance.map((item) => {
                const result = value.task.results.find(
                  (result) => result.criterion_id === item.id
                );
                return (
                  <li key={item.id}>
                    <p>
                      {item.description}
                      {item.requires_user ? w("（人工验收）") : ""} ·{" "}
                      {result
                        ? result.passed
                          ? w("通过")
                          : w("未通过")
                        : w("未记录结果")}
                    </p>
                    {result && (
                      <Button
                        variant="outline"
                        disabled={locked}
                        onClick={() => setReference(result.evidence)}
                      >
                        {w("证据")}
                        {result.evidence.document_id}@{result.evidence.revision}
                      </Button>
                    )}
                  </li>
                );
              })}
            </ul>
          </>
        )}
        <RevisionDialog
          session={session}
          reference={reference}
          onClose={() => setReference(null)}
          busy={locked}
          onEdit={onOpen}
        />
      </div>
    </DetailDialog>
  );
}
