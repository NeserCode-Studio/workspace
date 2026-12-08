import type { AcceptanceItem, AcceptanceResult, Document } from "./plan-api";

export function validTaskEvidence(document: Document | undefined): boolean {
  return (
    !!document &&
    document.kind === "evidence" &&
    document.is_current &&
    !["archived", "superseded", "rejected"].includes(document.status)
  );
}

export function canAcceptTask(
  criteria: AcceptanceItem[],
  results: AcceptanceResult[],
  checked: string[],
  evidence: Record<string, Document>
): boolean {
  return (
    criteria.length > 0 &&
    criteria.every((item) => {
      const result = results.find((row) => row.criterion_id === item.id);
      return (
        checked.includes(item.id) &&
        !!result &&
        validTaskEvidence(
          evidence[`${result.evidence.document_id}:${result.evidence.revision}`]
        )
      );
    })
  );
}

export function taskNextStep(status: string): [string, string] {
  switch (status) {
    case "todo":
      return [
        "Agent · 准备执行",
        "Agent 核对任务依据与前置依赖后开始执行；用户等待交付，无需切换状态来验收。",
      ];
    case "in_progress":
      return [
        "Agent · 执行与整理交付",
        "Agent 完成工作，为每项验收条件关联证据并提交待验收；用户随后审阅交付。",
      ];
    case "blocked":
      return [
        "Agent · 处理阻塞",
        "先处理下方阻塞原因。Agent 确认问题解决后恢复执行，再准备交付。",
      ];
    case "ready_for_review":
      return [
        "用户 · 审阅交付",
        "逐项阅读已关联证据并确认符合条件；有问题或证据缺失时填写说明退回 Agent。",
      ];
    case "done":
      return [
        "已完成 · 保留验收记录",
        "本次执行已结束。需要继续修改时重新打开任务，再由 Agent 执行和提交交付。",
      ];
    case "cancelled":
      return [
        "已取消",
        "需要恢复工作时重新打开任务，再由 Agent 核对依据并开始执行。",
      ];
    default:
      return [
        "用户 · 登记任务",
        "先登记任务依据和验收条件，再由 Agent 开始执行。",
      ];
  }
}

export function taskActionLabel(status: string, current?: string): string {
  if (!current && status === "todo") return "登记为待执行";
  if (status === current) return "保留当前状态并更新记录";
  switch (status) {
    case "todo":
      return current === "done" || current === "cancelled"
        ? "重新打开任务"
        : "重置为待执行（清除验收结果）";
    case "in_progress":
      return "开始或恢复执行";
    case "ready_for_review":
      return "提交交付，等待用户验收";
    case "blocked":
      return "记录阻塞，等待处理";
    case "cancelled":
      return "取消此任务";
    default:
      return "保存执行修订";
  }
}
