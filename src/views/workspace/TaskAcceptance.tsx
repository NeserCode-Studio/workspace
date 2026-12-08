import { useEffect, useState } from "react";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import {
  scoped,
  errorText,
  type AcceptanceItem,
  type AcceptanceResult,
  type Document,
  type Reference,
} from "@/lib/plan-api";
import { canAcceptTask, validTaskEvidence } from "@/lib/task-workflow";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { FormCheckbox } from "./controls";
import { Hint } from "./feedback";
import MarkdownContent from "./MarkdownContent";

export default function TaskAcceptance({
  session,
  criteria,
  results,
  review = false,
  disabled,
  onReady,
  onReviewChange,
  onRead,
}: {
  session: string;
  criteria: AcceptanceItem[];
  results: AcceptanceResult[];
  review?: boolean;
  disabled: boolean;
  onReady?: (ready: boolean) => void;
  onReviewChange?: () => void;
  onRead: (reference: Reference) => void;
}) {
  const w = useWorkspaceI18n();
  const [documents, setDocuments] = useState<Record<string, Document>>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [checked, setChecked] = useState<string[]>([]);
  const [retry, setRetry] = useState(0);
  const references = JSON.stringify(results.map((row) => row.evidence));
  const criteriaKey = JSON.stringify(criteria);
  useEffect(() => {
    let live = true;
    setDocuments({});
    setErrors({});
    setChecked([]);
    const refs = JSON.parse(references) as Reference[];
    const unique = new Map(
      refs
        .filter((ref) => ref.document_id)
        .map((ref) => [`${ref.document_id}:${ref.revision}`, ref])
    );
    void Promise.allSettled(
      [...unique].map(async ([key, ref]) => {
        try {
          const value = await scoped<Document>(session, "get", { ...ref });
          if (live) setDocuments((rows) => ({ ...rows, [key]: value }));
        } catch (error) {
          if (live) setErrors((rows) => ({ ...rows, [key]: errorText(error) }));
        }
      })
    );
    return () => {
      live = false;
    };
  }, [session, references, criteriaKey, retry]);
  const ready = canAcceptTask(criteria, results, checked, documents);
  useEffect(() => {
    onReady?.(ready);
  }, [ready, onReady]);
  return (
    <div className="plan-form">
      <h4>{w("验收条件与证据")}</h4>
      <ol className="plan-acceptance-list">
        {criteria.map((item, index) => {
          const result = results.find((row) => row.criterion_id === item.id);
          const ref = result?.evidence;
          const key = ref ? `${ref.document_id}:${ref.revision}` : "";
          const doc = documents[key];
          const valid = validTaskEvidence(doc);
          return (
            <li key={item.id}>
              <strong>
                {index + 1}. {item.description}
              </strong>
              <p className="plan-muted">
                {item.requires_user ? w("需人工验收") : w("按证据验收")}
              </p>
              {!ref?.document_id ? (
                <Hint>
                  {w(
                    review
                      ? "Agent 尚未关联此项证据，请退回补齐后再验收。"
                      : "Agent 尚未关联此项证据；提交待验收前由 Agent 补齐。"
                  )}
                </Hint>
              ) : (
                <>
                  <p className="plan-muted plan-break">
                    {doc?.title ?? ref.document_id} · {ref.document_id} / r
                    {ref.revision}
                  </p>
                  {errors[key] ? (
                    <Hint error>{errors[key]}</Hint>
                  ) : !doc ? (
                    <p role="status">{w("正在读取固定证据…")}</p>
                  ) : (
                    <>
                      {!valid && (
                        <Hint error>
                          {w(
                            "证据已过期或不可用于验收，请退回 Agent 更新引用。"
                          )}
                        </Hint>
                      )}
                      <p className="plan-muted">
                        {result?.passed
                          ? w(
                              review
                                ? "交付记录：通过，仍需用户核对"
                                : "记录结果：通过"
                            )
                          : w("交付记录：未通过")}
                      </p>
                      <details>
                        <summary>{w("展开证据正文")}</summary>
                        <MarkdownContent body={doc.body} />
                      </details>
                    </>
                  )}
                  <Button
                    size="sm"
                    type="button"
                    variant="ghost"
                    disabled={disabled}
                    onClick={() => onRead(ref)}
                  >
                    {w("查看固定证据修订")}
                  </Button>
                </>
              )}
              {review && (
                <Label className="plan-check">
                  <FormCheckbox
                    disabled={disabled || !valid}
                    checked={checked.includes(item.id)}
                    onCheckedChange={(value) => {
                      setChecked((rows) =>
                        value === true
                          ? [...rows.filter((id) => id !== item.id), item.id]
                          : rows.filter((id) => id !== item.id)
                      );
                      onReviewChange?.();
                    }}
                  />
                  {w("我已核对此项证据，确认符合验收条件")}
                </Label>
              )}
            </li>
          );
        })}
      </ol>
      {Object.keys(errors).length > 0 && (
        <Button
          type="button"
          variant="outline"
          disabled={disabled}
          onClick={() => setRetry((value) => value + 1)}
        >
          {w("重试读取证据")}
        </Button>
      )}
      {review && (
        <p role="status" className="plan-muted">
          {w("已核对 {0} / {1} 项", [checked.length, criteria.length])}
        </p>
      )}
    </div>
  );
}
