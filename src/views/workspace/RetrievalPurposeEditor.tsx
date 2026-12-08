import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { useEffect, useState } from "react";
import { Label } from "@/components/ui/label";
import { Button } from "@/components/ui/button";
import { ActionDialog, Choice, FormSelect } from "./controls";
import {
  getRetrievalPurposeLabels,
  scoped,
  type Document,
  type RetrievalPurpose,
} from "@/lib/plan-api";
import useOperation from "./useOperation";

export default function RetrievalPurposeEditor({
  session,
  document,
  disabled = false,
  onBusy,
  onDirty,
}: {
  session: string;
  document: Document;
  disabled?: boolean;
  onBusy: (busy: boolean) => void;
  onDirty: (dirty: boolean) => void;
}) {
  const w = useWorkspaceI18n();
  const [open, setOpen] = useState(false);
  const [base, setBase] = useState<RetrievalPurpose | null>(null);
  const [purpose, setPurpose] = useState("knowledge");
  const [key, setKey] = useState(() => crypto.randomUUID());
  const op = useOperation(onBusy);
  const protectedKind = ["constraint", "decision"].includes(document.kind);
  const dirty = !!base && purpose !== base.purpose;
  useEffect(() => {
    onDirty(dirty);
    return () => onDirty(false);
  }, [dirty, onDirty]);

  function load() {
    void op.run(async () => {
      const result = await scoped<RetrievalPurpose>(
        session,
        "retrieval_purpose",
        { document_id: document.document_id }
      );
      setBase(result);
      setPurpose(result.purpose);
      setKey(crypto.randomUUID());
    });
  }
  function save() {
    if (
      !base?.available ||
      !dirty ||
      purpose === "unclassified" ||
      base.document_revision !== document.revision
    )
      return;
    void op.run(async () => {
      const result = await scoped<RetrievalPurpose>(
        session,
        "set_retrieval_purpose",
        {
          change: {
            document_id: document.document_id,
            expected_document_revision: base.document_revision,
            expected_revision: base.revision,
            purpose,
            idempotency_key: key,
          },
        }
      );
      setBase(result);
      setKey(crypto.randomUUID());
      setOpen(false);
    });
  }
  return (
    <ActionDialog
      title={w("检索用途")}
      description={w(
        "按文档实际用途设置普通搜索范围。固定引用始终可读，约束与决策始终保留。"
      )}
      trigger={
        <Button variant="outline" type="button" disabled={disabled || op.busy}>
          {w("检索用途")}
        </Button>
      }
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (next && !base) load();
      }}
      busy={op.busy}
      footer={
        <Button
          type="button"
          disabled={
            op.busy ||
            !base?.available ||
            !dirty ||
            purpose === "unclassified" ||
            base.document_revision !== document.revision
          }
          onClick={save}
        >
          {w("保存用途")}
        </Button>
      }
    >
      {op.error && <Hint error>{op.error}</Hint>}
      {!base && !op.busy && (
        <Button type="button" variant="outline" onClick={load}>
          {w("重试读取")}
        </Button>
      )}
      {base && (
        <>
          <p className="plan-muted">
            {w("当前：")}
            {getRetrievalPurposeLabels()[base.purpose]}
            {w("。只更新检索用途，正文修订保持不变。")}
          </p>
          {!base.available && (
            <p role="status">{w("请用新版应用重新打开项目以启用用途分类。")}</p>
          )}
          {base.document_revision !== document.revision && (
            <Hint>{w("正文已更新，请先重新读取文档再分类。")}</Hint>
          )}
          <Label>
            {w("资料用途")}
            <FormSelect
              value={purpose}
              disabled={
                op.busy ||
                !base.available ||
                base.document_revision !== document.revision
              }
              onValueChange={(value) => {
                setPurpose(value);
                setKey(crypto.randomUUID());
              }}
            >
              <Choice value="unclassified" disabled>
                {w("未分类（继续参与知识检索）")}
              </Choice>
              <Choice value="knowledge">{w("知识正文")}</Choice>
              <Choice value="execution_record" disabled={protectedKind}>
                {w("执行记录")}
              </Choice>
              <Choice value="evaluation" disabled={protectedKind}>
                {w("评估资料")}
              </Choice>
            </FormSelect>
          </Label>
          {protectedKind && (
            <p className="plan-muted">{w("约束与决策只能保留为知识正文。")}</p>
          )}
          {op.error && (
            <Button
              type="button"
              variant="outline"
              disabled={op.busy}
              onClick={load}
            >
              {w("重新读取用途（放弃本次选择）")}
            </Button>
          )}
        </>
      )}
    </ActionDialog>
  );
}
