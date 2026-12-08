import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { FormInput as Input } from "./controls";
import { Textarea } from "@/components/ui/textarea";
import {
  FormFieldset,
  FormCheckbox,
  DetailDialog,
  ActionDialog,
} from "./controls";
import { useState } from "react";
import {
  scoped,
  getKinds,
  type AgentContext,
  type Reference,
} from "@/lib/plan-api";
import RevisionDialog from "./RevisionDialog";
import HandoffCard from "./HandoffCard";
import Handoffs from "./Handoffs";
import useOperation from "./useOperation";
import MarkdownContent from "./MarkdownContent";
import LocalPlanMigrationGuide from "./LocalPlanMigrationGuide";
import { Tabs, TabsList, TabsTrigger, TabsContent } from "@/components/ui/tabs";

export default function AgentView({
  session,
  onBusy,
  onDirty,
  guard,
  onOpen,
}: {
  session: string;
  onBusy: (busy: boolean) => void;
  onDirty: (dirty: boolean) => void;
  guard: (action: () => void) => void;
  onOpen: (id: string) => void;
}) {
  const w = useWorkspaceI18n();
  const [tab, setTab] = useState("context");
  const [handoffBusy, setHandoffBusy] = useState(false);
  const [task, setTask] = useState("");
  const [query, setQuery] = useState("");
  const [budget, setBudget] = useState(8000);
  const [lexical, setLexical] = useState(true);
  const [context, setContext] = useState<AgentContext | null>(null);
  const [instructions, setInstructions] = useState("");
  const [instructionsOpen, setInstructionsOpen] = useState(false);
  const [reference, setReference] = useState<Reference | null>(null);
  const op = useOperation(onBusy);
  return (
    <section className="plan-section">
      <div className="plan-title">
        <h2>{w("Agent 工作台")}</h2>
        <Hint>
          {w(
            "通过通用 MCP 提供项目依据。在这里检查上下文，并维护跨会话的交接。"
          )}
        </Hint>
        {op.error && <Hint error>{op.error}</Hint>}
      </div>
      <Tabs
        value={tab}
        onValueChange={(id) =>
          guard(() => {
            onDirty(false);
            setTab(id);
          })
        }
      >
        <TabsList
          aria-label={w("Agent 功能")}
          className="h-auto min-h-8 max-w-full flex-wrap justify-start"
        >
          {Object.entries({
            context: w("上下文预览"),
            handoff: w("会话交接"),
            instructions: w("接入指引"),
          }).map(([id, label]) => (
            <TabsTrigger value={id} key={id} disabled={op.busy || handoffBusy}>
              {label}
            </TabsTrigger>
          ))}
        </TabsList>
        <TabsContent value="context" className="space-y-3">
          <form
            className="plan-form"
            onSubmit={(e) => {
              e.preventDefault();
              void op.run(async () => {
                setContext(null);
                setReference(null);
                setContext(
                  await scoped<AgentContext>(session, "agent_context", {
                    context: {
                      task_id: task.trim() || null,
                      query: query.trim() || null,
                      token_budget: budget,
                      limit: 8,
                      lexical_only: lexical,
                    },
                  })
                );
              });
            }}
          >
            <FormFieldset disabled={op.busy} className="plan-form">
              <div className="plan-fields">
                <Label>
                  {w("任务 ID（与问题至少填写一项）")}
                  <Input
                    value={task}
                    onChange={(e) => setTask(e.target.value)}
                    placeholder={w("已登记执行记录的 TASK-001")}
                  />
                </Label>
                <Label>
                  {w("检索问题")}
                  <Input
                    value={query}
                    maxLength={1024}
                    onChange={(e) => setQuery(e.target.value)}
                    placeholder={w("本次需要哪些设计依据？")}
                  />
                </Label>
              </div>
              <div className="plan-fields">
                <Label>
                  {w("上下文预算")}
                  <Input
                    type="number"
                    required
                    min={512}
                    max={64000}
                    step={1}
                    value={budget}
                    onChange={(e) => setBudget(Number(e.target.value))}
                  />
                </Label>
                <Label className="plan-check">
                  <FormCheckbox
                    checked={lexical}
                    onCheckedChange={(checked) => setLexical(checked === true)}
                  />
                  {w("仅关键词，不调用模型")}
                </Label>
                <Button
                  variant="default"

                  disabled={!task.trim() && !query.trim()}
                >
                  {op.busy ? w("生成中…") : w("生成上下文预览")}
                </Button>
              </div>
            </FormFieldset>
          </form>
          {context && (
            <>
              <dl className="plan-metrics">
                <div>
                  <dt>{w("读取项目序列")}</dt>
                  <dd>{context.project_sequence}</dd>
                </div>
                <div>
                  <dt>{w("保守估算 / 预算")}</dt>
                  <dd className="plan-metric-text">
                    {context.budget.estimated_tokens} /{" "}
                    {context.budget.requested_tokens}
                  </dd>
                </div>
                <div>
                  <dt>{w("检索模式")}</dt>
                  <dd className="plan-metric-text">
                    {context.mode === "hybrid" ? w("混合") : w("关键词")}
                  </dd>
                </div>
              </dl>
              <Hint>
                {context.needs_expansion
                  ? w("上下文未完整展开：行动前先补读必需项与任务资料。")
                  : w("当前预算容纳已返回内容。")}{" "}
                {w("预算按 UTF-8 字节保守估算。")}
                {context.budget.metadata_may_exceed_budget
                  ? w("引用元数据已超出预算。")
                  : ""}
              </Hint>
              {context.task && (
                <section className="plan-panel plan-form">
                  <h3>{w("当前任务")}</h3>
                  {context.task.content_deferred ? (
                    <p>
                      {w("任务正文延迟加载：")}
                      {context.task.task_id}
                      {w("，请通过任务工作台打开执行记录。")}
                    </p>
                  ) : (
                    <>
                      <p>
                        {context.task.document?.title} {w("· 执行 r")}
                        {context.task.execution?.revision} ·{" "}
                        {context.task.dependency_ready
                          ? w("依赖满足")
                          : w("依赖未满足")}
                      </p>
                      <MarkdownContent
                        body={context.task.document?.body ?? ""}
                      />
                      <ul className="plan-plain-list">
                        {context.task.execution?.acceptance.map((item) => (
                          <li key={item.id}>
                            {item.description}
                            {item.requires_user ? w("（人工验收）") : ""}
                          </li>
                        ))}
                      </ul>
                    </>
                  )}
                </section>
              )}
              <section className="plan-form">
                <h3>
                  {w("必需约束与决策 ·")}
                  {context.mandatory.length}
                </h3>
                {context.mandatory.length === 0 && (
                  <p className="plan-muted">{w("暂无已确认的约束或决策。")}</p>
                )}
                {context.mandatory.map((item) => (
                  <article
                    className="plan-panel plan-form"
                    key={item.document_id}
                  >
                    <div className="plan-row plan-spread">
                      <h4>{item.title}</h4>
                      <span className="plan-muted">
                        {getKinds()[item.kind]} · r{item.revision}
                      </span>
                    </div>
                    {item.body_deferred ? (
                      <Hint>{w("正文受预算限制，必须补读。")}</Hint>
                    ) : (
                      <MarkdownContent body={item.body ?? ""} />
                    )}
                    <Button
                      variant="outline"
                      onClick={() => setReference(item)}
                    >
                      {w("读取固定修订")}
                    </Button>
                  </article>
                ))}
              </section>
              <section className="plan-form">
                <h3>
                  {w("相关知识 ·")}
                  {context.relevant.length}
                </h3>
                {context.relevant.map((item) => (
                  <article
                    className="plan-panel plan-form"
                    key={item.citation.chunk_uri ?? item.citation.uri}
                  >
                    <h4>
                      {item.title} · r{item.revision}
                    </h4>
                    <MarkdownContent body={item.excerpt} />
                    <p className="plan-muted plan-break">
                      {item.citation.chunk_uri ?? item.citation.uri}
                    </p>
                    <Button
                      variant="outline"
                      onClick={() =>
                        setReference({
                          document_id: item.document_id,
                          revision: item.citation.revision,
                        })
                      }
                    >
                      {w("读取固定修订")}
                    </Button>
                  </article>
                ))}
              </section>
              {!!context.deferred.length && (
                <section className="plan-panel plan-form">
                  <h3>{w("需要补读")}</h3>
                  {context.deferred.map((item, index) => (
                    <div key={index} className="plan-row plan-spread">
                      <p>
                        {item.type} ·{" "}
                        {item.task_id ??
                          item.citation?.document_id ??
                          w("最新交接")}{" "}
                        · {item.read_tool}
                      </p>
                      {item.citation && (
                        <Button
                          variant="outline"
                          onClick={() => setReference(item.citation!)}
                        >
                          {w("补读引用正文")}
                        </Button>
                      )}
                      {!!context.related?.length && (
                        <section className="plan-panel plan-form">
                          <h3>{w("关系补充引用")}</h3>
                          {context.related.map((item) => (
                            <div
                              className="plan-row plan-spread"
                              key={item.document_id}
                            >
                              <p>
                                {item.title} · r{item.revision}
                              </p>
                              <Button
                                variant="outline"
                                onClick={() => setReference(item)}
                              >
                                {w("读取固定修订")}
                              </Button>
                            </div>
                          ))}
                        </section>
                      )}
                    </div>
                  ))}
                </section>
              )}
              {context.handoff &&
                ("content_deferred" in context.handoff ? (
                  <Hint>{w("最新交接受预算限制，请切换“会话交接”读取。")}</Hint>
                ) : (
                  <HandoffCard value={context.handoff} />
                ))}
              <DetailDialog
                title={<>{w("上下文提示与原始交付包")}</>}
                description={w("检查本次上下文的提示和原始交付数据。")}
                busy={op.busy || handoffBusy}
              >
                <ul className="plan-plain-list">
                  {context.warnings.map((warning, index) => (
                    <li key={index}>{warning}</li>
                  ))}
                </ul>
                <pre className="plan-diff">
                  {JSON.stringify(context, null, 2)}
                </pre>
              </DetailDialog>
            </>
          )}
          <RevisionDialog
            session={session}
            reference={reference}
            onClose={() => setReference(null)}
            busy={op.busy || handoffBusy}
            onEdit={onOpen}
          />
        </TabsContent>
        <TabsContent value="handoff">
          <Handoffs
            session={session}
            onBusy={(busy) => {
              setHandoffBusy(busy);
              onBusy(busy);
            }}
            onDirty={onDirty}
          />
        </TabsContent>
        <TabsContent value="instructions">
          <section className="plan-form">
            <h3>{w("通用 MCP 接入")}</h3>
            <ol className="plan-plain-list">
              <li>
                {w(
                  "在“权限与保护”中创建 Agent 连接并选择操作范围，再将生成的 serve --credential 和 --project 参数配置到客户端。 未授予写入类别时为只读；连接后核对 operation_policy。"
                )}
              </li>
              <li>
                {w(
                  "先读取 project_bootstrap 和 agent_guide，再读取任务上下文、开放批注与 相关方案。保留引用修订，并补读 deferred。"
                )}
              </li>
              <li>
                {w(
                  "结束时用 changes_apply 一次写回变更，最后一项保存 handoff。 方案审批与人工验收由用户在软件中完成。"
                )}
              </li>
            </ol>
            <Button
              variant="outline"
              disabled={op.busy}
              onClick={() => {
                setInstructionsOpen(true);
                setInstructions("");
                void op.run(async () => {
                  const value = await scoped<{ text: string }>(
                    session,
                    "agent_instructions"
                  );
                  setInstructions(value.text);
                });
              }}
            >
              {w("读取此项目的 Agent 指令")}
            </Button>
            <ActionDialog
              open={instructionsOpen}
              onOpenChange={setInstructionsOpen}
              title={w("项目 Agent 指令")}
              description={w("读取此项目的指令，供客户端复制使用。")}
              busy={op.busy}
              className="sm:max-w-3xl"
            >
              {op.busy && <p role="status">{w("正在读取指令…")}</p>}
              {op.error && <Hint error>{op.error}</Hint>}
              {instructions && (
                <Label>
                  {w("可复制到客户端的指令")}
                  <Textarea readOnly rows={9} value={instructions} />
                </Label>
              )}
            </ActionDialog>
            <p className="plan-muted">
              {w(
                "stdio 不占用网络端口。此页面不会改动客户端配置或 AGENTS.md。完整启动配置见 README。"
              )}
            </p>
            <LocalPlanMigrationGuide />
          </section>
        </TabsContent>
      </Tabs>
    </section>
  );
}
