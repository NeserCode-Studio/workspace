import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Copy } from "lucide-react";
import { toast } from "sonner";
import { IconAction } from "./feedback";

export default function LocalPlanMigrationGuide() {
  const w = useWorkspaceI18n();
  const title = w("本地计划迁入项目库");
  const boundary = w(
    "适用于 AGENTS.md 中的本地文件方案转为项目计划库方案。这是资料导入，不是 Vault 存储位置迁移；此指引不会自动读写文件或执行导入。"
  );
  const steps = [
    {
      title: w("用户：确认目标与读取范围"),
      body: w(
        "确认改用项目计划库、目标项目及允许读取的本地目录。向 Agent 提供项目连接，从 .agent/plan.md 开始；未确认前只整理方案，不写入或切换。"
      ),
    },
    {
      title: w("Agent：盘点本地计划"),
      body: w(
        "按主计划索引读取当前分计划、任务、依赖和验收证据，区分现行内容、历史归档与临时产物。列出来源路径、拟用文档 ID、类型、用途及关系映射；不导入缓存、凭证或无关文件。"
      ),
    },
    {
      title: w("Agent：比较并提交迁入方案"),
      body: w(
        "读取 project_bootstrap、agent_guide 的 planning 专题及目标库当前资料、任务和相关批注。按 ID 与正文核对重复和冲突，将新增、保留、修订及暂不迁入项交给用户确认；旧文件不覆盖库内新修订。"
      ),
    },
    {
      title: w("确认后：按权限导入"),
      body: w(
        "方案确认后，Agent 通过授权 MCP 增量写入；或准备导入清单，由用户在“存储与维护”选择“按清单导入项目资料”并核对预览。按当前权限处理提案和高风险审批，保留版本校验、幂等键及来源；旧文本的“已完成”不能伪造人工验收。"
      ),
    },
    {
      title: w("Agent：回读并核对结果"),
      body: w(
        "逐项核对回执、正文、任务、依赖、固定证据引用与资料用途。分批导入可能部分成功，中断时核对已完成批次后续作，不重复创建。记录未迁入项和冲突，保存一份交接；未核验完成不得宣称迁移成功。"
      ),
    },
    {
      title: w("用户确认后：切换权威来源"),
      body: w(
        "用户确认迁入结果后，再将 AGENTS.md 的计划方案记录为项目计划库，.agent/plan.md 改为项目 ID、连接方式、主计划 ID 和本地证据索引。保留旧计划与证据，不自动删除；此后只维护库内计划，不再双份更新。"
      ),
    },
  ];
  const prompt = [
    title,
    w(
      "请按以下流程将本项目本地计划迁入当前连接的项目库。先仅做只读盘点与差异方案，等待我确认后再写入；不要启动 Vault 迁移作业。"
    ),
    boundary,
    ...steps.map((step, index) => `${index + 1}. ${step.title}\n${step.body}`),
  ].join("\n\n");

  return (
    <section className="plan-form border-t pt-4" aria-label={title}>
      <div className="plan-row plan-spread">
        <h3>{title}</h3>
        <IconAction
          label={w("复制迁移指令")}
          onClick={async () => {
            try {
              await navigator.clipboard.writeText(prompt);
              toast.success(w("迁移指令已复制"));
            } catch {
              toast.error(w("复制失败，请从本页选取迁移步骤"));
            }
          }}
        >
          <Copy size={16} aria-hidden="true" />
        </IconAction>
      </div>
      <p className="plan-muted">{boundary}</p>
      <ol className="list-decimal space-y-3 pl-5">
        {steps.map((step) => (
          <li key={step.title} className="space-y-1 pl-1">
            <h4 className="text-sm font-medium">{step.title}</h4>
            <p className="text-sm break-words">{step.body}</p>
          </li>
        ))}
      </ol>
    </section>
  );
}
