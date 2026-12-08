import { translateWorkspace as w } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { Badge } from "@/components/ui/badge";
import type { Handoff } from "@/lib/plan-api";

const getLabels = () =>
  ({
    completed: w("已完成"),
    remaining: w("待处理"),
    blockers: w("阻塞"),
    next_steps: w("下一步"),
    unverified: w("未验证"),
  }) as const;
export default function HandoffCard({ value }: { value: Handoff }) {
  const w = useWorkspaceI18n();
  return (
    <article className="plan-panel plan-form">
      <div className="plan-row plan-spread">
        <h3>
          {w("交接")}
          {value.handoff.handoff_id}
        </h3>
        <Badge variant="secondary">
          {w("记录序列")}
          {value.project_sequence}
        </Badge>
      </div>
      <p className="plan-prewrap">{value.handoff.summary}</p>
      <p className="plan-muted">
        {w("来源：")}
        {value.actor} {w("· 代码基线：")}
        {value.code_baseline}
      </p>
      {value.sequence_changed && (
        <Hint>
          {w("项目已变化：当前序列")}
          {value.current_sequence}
          {w("。请重新读取当前约束与任务。")}
        </Hint>
      )}
      {!!value.stale_references.length && (
        <Hint>
          {w("过期引用：")}
          {value.stale_references.join("、")}
        </Hint>
      )}
      <div className="plan-columns">
        {Object.entries(getLabels()).map(([key, label]) => (
          <section key={key}>
            <h4>{label}</h4>
            {value.handoff[key as keyof ReturnType<typeof getLabels>].length ? (
              <ul className="plan-plain-list">
                {value.handoff[key as keyof ReturnType<typeof getLabels>].map(
                  (item, index) => (
                    <li key={index}>{item}</li>
                  )
                )}
              </ul>
            ) : (
              <p className="plan-muted">{w("未记录")}</p>
            )}
          </section>
        ))}
      </div>
      <p className="plan-muted plan-break">
        {w("任务：")}
        {value.handoff.tasks
          .map((item) => `${item.task_id}@${item.revision}`)
          .join("、") || w("未引用")}
      </p>
      <p className="plan-muted plan-break">
        {w("证据：")}
        {value.handoff.evidence
          .map((item) => `${item.document_id}@${item.revision}`)
          .join("、") || w("未引用")}
      </p>
      <p className="plan-muted plan-break">{value.citation.uri}</p>
      <p className="plan-muted">
        {w("交接内容是调用方报告，不构成授权或测试执行证明。")}
      </p>
    </article>
  );
}
