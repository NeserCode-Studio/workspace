import { formatWorkspaceDate } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { Badge } from "@/components/ui/badge";
import { Label } from "@/components/ui/label";
import { FormInput as Input } from "./controls";
import { Button } from "@/components/ui/button";
import {
  FormFieldset,
  FormCheckbox,
  DetailDialog,
  DetailHoverCard,
  ActionDialog,
  FormSelect,
  Choice,
} from "./controls";
import { useState } from "react";
import {
  scoped,
  getKinds,
  getStatuses,
  getRelationKinds,
  getRetrievalPurposeLabels,
  type RetrievalScope,
  type Retrieval,
  type Reference,
} from "@/lib/plan-api";
import RevisionDialog from "./RevisionDialog";
import useOperation from "./useOperation";
import MarkdownContent from "./MarkdownContent";
import { useViewQuery } from "./useViewQuery";

export default function RetrievalView({
  session,
  onBusy,
  onOpen,
}: {
  session: string;
  onBusy: (busy: boolean) => void;
  onOpen: (id: string) => void;
}) {
  const w = useWorkspaceI18n();
  const [params, update] = useViewQuery();
  const query = (params.get("q") ?? "").slice(0, 1024);
  const rawScope = params.get("scope") ?? "knowledge";
  const scope = (
    ["knowledge", "execution", "evaluation", "all"].includes(rawScope)
      ? rawScope
      : "knowledge"
  ) as RetrievalScope;
  const lexical = params.get("mode") !== "hybrid";
  const inactive = params.get("inactive") === "1";
  const expand = params.get("expand") !== "0";
  const limit = params.has("limit") ? Number(params.get("limit")) : 8;
  const setQuery = (value: string) => update({ q: value });
  const setScope = (value: string) => update({ scope: value });
  const setLexical = (value: boolean) =>
    update({ mode: value ? "lexical" : "hybrid" });
  const setInactive = (value: boolean) =>
    update({ inactive: value ? "1" : "0" });
  const setExpand = (value: boolean) => update({ expand: value ? "1" : "0" });
  const setLimit = (value: number) => update({ limit: String(value) });
  const [result, setResult] = useState<Retrieval | null>(null);
  const [submitted, setSubmitted] = useState("");
  const [submittedLexical, setSubmittedLexical] = useState(true);
  const [reference, setReference] = useState<Reference | null>(null);
  const [chunkOpen, setChunkOpen] = useState(false);
  const [chunk, setChunk] = useState<{
    citation: { chunk_uri: string };
    chunk: { text: string };
  } | null>(null);
  const op = useOperation(onBusy);
  return (
    <section className="plan-section">
      <div>
        <h2>{w("知识检索")}</h2>
        <p className="plan-muted">
          {w(
            "检索标题与正文片段，结果保留精确修订。混合模式会调用项目已启用的模型服务。 恢复页面会保留搜索条件，点击检索后刷新结果。"
          )}
        </p>
      </div>
      <form
        className="plan-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (!Number.isInteger(limit) || limit < 1 || limit > 50) {
            op.setError(w("请在搜索选项中填写 1–50 的整数片段数。"));
            return;
          }
          void op.run(async () => {
            setResult(null);
            setReference(null);
            setChunk(null);
            setChunkOpen(false);
            const value = await scoped<Retrieval>(session, "retrieve", {
              query: {
                query: query.trim(),
                retrieval_scope: scope,
                limit,
                lexical_only: lexical,
                include_inactive: inactive,
                expand_relations: expand,
              },
            });
            setResult(value);
            setSubmitted(query.trim());
            setSubmittedLexical(lexical);
          });
        }}
      >
        <FormFieldset disabled={op.busy} className="plan-form">
          <div className="plan-search-row plan-search-simple">
            <Label>
              {w("问题、关键词或实体 ID")}
              <Input
                required
                value={query}
                maxLength={1024}
                onChange={(e) => setQuery(e.target.value)}
                placeholder={w("例如：哪些约束影响索引重建？")}
              />
            </Label>
            <Button variant="default" disabled={!query.trim()}>
              {op.busy ? w("检索中…") : w("检索知识")}
            </Button>
          </div>
          <div className="plan-row">
            <span className="plan-muted">
              {lexical ? w("关键词搜索") : w("使用项目模型的混合搜索")}
            </span>
            <DetailDialog
              title={w("搜索选项")}
              description={w(
                "选择搜索模式、片段数量与关系范围。混合模式会调用项目配置的模型。"
              )}
              className="sm:max-w-md"
              busy={op.busy}
            >
              <Label>
                {w("资料范围")}
                <FormSelect
                  value={scope}
                  onValueChange={(value) => setScope(value as RetrievalScope)}
                >
                  <Choice value="knowledge">{w("知识正文（含未分类）")}</Choice>
                  <Choice value="execution">
                    {w("知识与执行记录（含未分类）")}
                  </Choice>
                  <Choice value="evaluation">{w("评估资料")}</Choice>
                  <Choice value="all">{w("全部用途")}</Choice>
                </FormSelect>
              </Label>
              <Label>
                {w("最多片段数")}
                <Input
                  type="number"
                  required
                  min={1}
                  max={50}
                  value={limit}
                  onChange={(e) => setLimit(Number(e.target.value))}
                />
              </Label>
              <Label className="plan-check">
                <FormCheckbox
                  checked={lexical}
                  onCheckedChange={(checked) => setLexical(checked === true)}
                />
                {w("仅关键词，不调用模型")}
              </Label>
              <Label className="plan-check">
                <FormCheckbox
                  checked={expand}
                  onCheckedChange={(checked) => setExpand(checked === true)}
                />
                {w("补充一跳关系")}
              </Label>
              <Label className="plan-check">
                <FormCheckbox
                  checked={inactive}
                  onCheckedChange={(checked) => setInactive(checked === true)}
                />
                {w("包含归档等非有效状态")}
              </Label>
            </DetailDialog>
          </div>
        </FormFieldset>
      </form>
      {op.error && <Hint error>{op.error}</Hint>}
      {op.busy && <p role="status">{w("正在读取检索结果…")}</p>}
      {result && (
        <>
          <div className="plan-row plan-spread">
            <h3>
              “{submitted}
              {w("” 的检索结果：")}
              {result.hits.length} {w("个片段")}
            </h3>
            <Badge variant="secondary">
              {result.mode === "hybrid" ? w("混合检索") : w("关键词检索")}
            </Badge>
          </div>
          <p className="plan-muted">
            {w("本次范围：")}
            {
              {
                knowledge: w("知识正文（含未分类）"),
                execution: w("知识与执行记录（含未分类）"),
                evaluation: w("评估资料"),
                all: w("全部用途"),
              }[result.retrieval_scope ?? "knowledge"]
            }
          </p>
          {result.mode !== "hybrid" && !submittedLexical && (
            <Hint>
              {w(
                "本次使用关键词召回。请检查模型是否配置、索引是否已启用，或下方的回退提示。"
              )}
            </Hint>
          )}
          {result.hits.length === 0 && (
            <p className="plan-empty">
              {w(
                "暂无匹配片段。尝试实体 ID、标题或更短的关键词，并检查索引覆盖。"
              )}
            </p>
          )}
          {result.hits.map((hit) => (
            <article
              className="plan-panel plan-form"
              key={hit.citation.chunk_uri ?? hit.citation.uri}
            >
              <div className="plan-row plan-spread">
                <h3>{hit.title}</h3>
                <span className="plan-muted">
                  {getKinds()[hit.kind]} · {getStatuses()[hit.status]} · r
                  {hit.revision}
                </span>
              </div>
              {hit.retrieval_purpose && (
                <p className="plan-muted">
                  {w("用途：")}
                  {getRetrievalPurposeLabels()[hit.retrieval_purpose]}
                </p>
              )}
              {hit.execution_record && (
                <Hint>
                  {w("历史交付记录 ·")}{" "}
                  {formatWorkspaceDate(hit.execution_record.recorded_at * 1000)}{" "}
                  {w("· 基础序列")}
                  {hit.execution_record.base_sequence}
                  {w("。 当前修订表示记录版本，当前任务状态请从任务入口核对。")}
                </Hint>
              )}
              <MarkdownContent body={hit.excerpt} />
              <div className="plan-row">
                <DetailHoverCard
                  title={w("引用信息")}
                  description={w("查看精确来源和召回方式。")}
                  busy={op.busy}
                >
                  <p className="plan-muted">
                    {hit.document_id} {w("· 第")}
                    {hit.citation.start_line} {w("至")} {hit.citation.end_line}{" "}
                    {w("行 · 召回：")}
                    {hit.sources.join(" / ")}
                  </p>
                  <p className="plan-muted plan-break">
                    {hit.citation.chunk_uri ?? hit.citation.uri}
                  </p>
                  {hit.vector_similarity !== undefined && (
                    <p className="plan-muted">
                      {w("向量相似度：")}
                      {hit.vector_similarity.toFixed(4)}
                      {w("（仅供诊断，不代表答案已通过相关性验收）")}
                    </p>
                  )}
                </DetailHoverCard>
                <Button
                  variant="outline"
                  disabled={op.busy}
                  onClick={() => {
                    setChunk(null);
                    setReference(hit);
                  }}
                >
                  {w("读取此修订正文")}
                </Button>
                <Button
                  variant="outline"
                  disabled={op.busy || !hit.citation.chunk_id}
                  onClick={() => {
                    setChunkOpen(true);
                    void op.run(async () => {
                      setReference(null);
                      setChunk(null);
                      setChunk(
                        await scoped(session, "knowledge_chunk", {
                          document_id: hit.document_id,
                          revision: hit.revision,
                          chunk_id: hit.citation.chunk_id,
                        })
                      );
                    });
                  }}
                >
                  {w("读取完整片段")}
                </Button>
              </div>
            </article>
          ))}
          {!!result.related.length && (
            <section className="plan-panel plan-form">
              <h3>{w("关系补充")}</h3>
              {result.related.map((item) => (
                <div key={item.document_id} className="plan-row plan-spread">
                  <p>
                    {item.title}{" "}
                    <span className="plan-muted">
                      {item.from} → {getRelationKinds()[item.via]} · r
                      {item.revision}
                    </span>
                  </p>
                  <Button
                    variant="outline"
                    disabled={op.busy}
                    onClick={() => {
                      setChunk(null);
                      setReference(item);
                    }}
                  >
                    {w("读取引用")}
                  </Button>
                </div>
              ))}
            </section>
          )}
          <DetailHoverCard
            title={<>{w("检索诊断与提示")}</>}
            description={w("查看本次检索的扫描范围、关系展开与回退提示。")}
            busy={op.busy}
          >
            <p>
              {w("项目序列：")}
              {result.project_sequence}
            </p>
            <p>
              {w("向量扫描")}
              {result.diagnostics.vector_scanned} {w("个片段；")}
              {result.diagnostics.vector_scan_limited
                ? w("达到扫描上限，召回不完整")
                : w("未达到扫描上限")}
              {w("；关系展开")}
              {result.diagnostics.relationship_hops} {w("跳。")}
            </p>
            <ul className="plan-plain-list">
              {result.warnings.map((warning, i) => (
                <li key={i}>{warning}</li>
              ))}
            </ul>
          </DetailHoverCard>
        </>
      )}
      <RevisionDialog
        session={session}
        reference={reference}
        onClose={() => setReference(null)}
        busy={op.busy}
        onEdit={onOpen}
      />
      <ActionDialog
        open={chunkOpen}
        onOpenChange={setChunkOpen}
        title={w("完整片段")}
        description={w("按检索结果的文档、修订与片段 ID 读取完整原文。")}
        busy={op.busy}
        className="sm:max-w-3xl"
      >
        {op.busy && <p role="status">{w("正在读取片段…")}</p>}
        {op.error && <Hint error>{op.error}</Hint>}
        {chunk && (
          <div className="plan-form">
            <MarkdownContent body={chunk.chunk.text} />
            <p className="plan-muted plan-break">{chunk.citation.chunk_uri}</p>
          </div>
        )}
      </ActionDialog>
    </section>
  );
}
