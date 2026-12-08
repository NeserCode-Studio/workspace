import { translateWorkspace as w } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { useCallback, useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { Label } from "@/components/ui/label";
import { Badge } from "@/components/ui/badge";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import {
  errorText,
  scoped,
  getStatuses,
  getKinds,
  getRelationKinds,
  type Proposal,
  type ProposalPage,
  type AnnotationDetail,
  type AnnotationPage,
} from "@/lib/plan-api";
import {
  ActionDialog,
  DetailHoverCard,
  FormCheckbox,
  SearchCombobox,
} from "./controls";
import MarkdownContent from "./MarkdownContent";
import Annotations from "./Annotations";
import useAnnotationReader from "./useAnnotationReader";
import useOperation from "./useOperation";
import ProposalDiff from "./ProposalDiff";
import type { DiffTarget } from "@/lib/plan-diff";
import { selectSourceLines } from "@/lib/text-selection";
import RoutePanel from "./RoutePanel";
import {
  draftList,
  saveDraft,
  removeDraft,
  type LocalDraft,
} from "@/lib/route-state";

const getProposalStatuses = () => ({
  pending: w("待审阅"),
  approved: w("已生效"),
  returned: w("已退回"),
});

export default function ProposalReview({
  session,
  initialId,
  onClose,
  onChanged,
  onBusy,
  onDirty,
  guard,
  routeMode,
  onSelect,
  projectKey,
}: {
  session: string;
  initialId: string;
  onClose: () => void;
  onChanged: () => void;
  onBusy: (busy: boolean) => void;
  onDirty: (dirty: boolean) => void;
  guard: (action: () => void) => void;
  routeMode?: boolean;
  onSelect?: (id: string) => void;
  projectKey?: string;
}) {
  const w = useWorkspaceI18n();
  const Container = routeMode ? RoutePanel : ActionDialog;
  const [selected, setSelected] = useState(initialId);
  const [page, setPage] = useState<ProposalPage | null>(null);
  const [detail, setDetail] = useState<Proposal | null>(null);
  const [documentId, setDocumentId] = useState("");
  const [preview, setPreview] = useState<Proposal["preview"]>(undefined);
  const [feedback, setFeedback] = useState("");
  const [feedbackSaved, setFeedbackSaved] = useState(false);
  const [feedbackDrafts, setFeedbackDrafts] = useState<LocalDraft<string>[]>(
    []
  );
  const [draftNotice, setDraftNotice] = useState("");
  const draftId = useRef<string>(crypto.randomUUID());
  const draftRevision = useRef(0);
  const restored = useRef<LocalDraft<string> | null>(null);
  const draftObject = `proposal-feedback:${selected}`;
  useEffect(() => {
    draftId.current = crypto.randomUUID();
    draftRevision.current = 0;
    restored.current = null;
    setFeedback("");
    setFeedbackSaved(false);
    setDraftNotice("");
    setFeedbackDrafts(
      projectKey
        ? draftList(
            localStorage,
            projectKey,
            draftObject,
            (value): value is string =>
              typeof value === "string" && value.length <= 16384
          )
        : []
    );
  }, [projectKey, draftObject]);
  function editFeedback(value: string) {
    setFeedback(value);
    setConfirmed(false);
    const stored =
      !!projectKey &&
      !!detail &&
      saveDraft(localStorage, projectKey, draftObject, {
        id: draftId.current,
        revision: draftRevision.current + 1,
        base: detail.revision,
        value,
        saved: Date.now(),
      });
    if (stored) draftRevision.current++;
    setFeedbackSaved(stored);
    setDraftNotice(
      stored
        ? w("意见已保存为本机草稿，未提交。")
        : w("意见尚未保存到本机，请保留当前页面。")
    );
  }
  const [confirmed, setConfirmed] = useState(false);
  const [loading, setLoading] = useState(false);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [error, setError] = useState("");
  const [previewError, setPreviewError] = useState("");
  const [refresh, setRefresh] = useState(0);
  const [annotation, setAnnotation] = useState<AnnotationDetail | null>(null);
  const [annotationDirty, setAnnotationDirty] = useState(false);
  const [annotationBusy, setAnnotationBusy] = useState(false);
  const [hasOpenNotes, setHasOpenNotes] = useState(false);
  const [notesReload, setNotesReload] = useState(0);
  const [notesError, setNotesError] = useState("");
  const [mode, setMode] = useState("diff");
  const [locateTarget, setLocateTarget] = useState<DiffTarget | null>(null);
  const [sourceSide, setSourceSide] = useState<"before" | "after">("after");
  const [selectionNotice, setSelectionNotice] = useState("");
  const notesChanged = useCallback(() => {
    setConfirmed(false);
    setNotesReload((value) => value + 1);
  }, []);
  const candidateReader = useRef<HTMLDivElement>(null);
  const annotations = useAnnotationReader(
    JSON.stringify([
      session,
      selected,
      documentId,
      preview?.after?.expected_revision,
      sourceSide,
    ])
  );
  const requestKey = useRef<{ fingerprint: string; key: string } | null>(null);
  const writing = useRef(false);
  const op = useOperation(() => {});
  const busy = op.busy || annotationBusy;
  const readerSource =
    preview &&
    (sourceSide === "before"
      ? preview.before
      : {
          ...preview.after,
          revision: preview.after.expected_revision + 1,
        });
  const canAnnotate =
    detail?.status === "pending" &&
    (sourceSide === "after" || !!preview?.before?.is_current);
  useEffect(() => {
    if (mode !== "full" || !locateTarget || !preview) return;
    const body =
      locateTarget.side === "before"
        ? preview.before?.body
        : preview.after.body;
    if (body === undefined) return;
    const root = candidateReader.current;
    const frame = requestAnimationFrame(() => {
      if (!root) return;
      const selection = selectSourceLines(
        root,
        body,
        locateTarget.startLine,
        locateTarget.endLine
      );
      if (!selection) {
        setSelectionNotice(
          w("这处修改没有可选择的显示文字，请在原文中选择需要说明的内容。")
        );
        return;
      }
      const shown =
        canAnnotate &&
        annotations.controller.current?.showSelection(selection.anchor);
      setSelectionNotice(
        selection.clipped
          ? w(
              "已高亮对应正文块；内容较长，先选中前 8192 字节，可手动调整选区。"
            )
          : shown
            ? w("已高亮并选中对应正文块，可直接批注或调整选区。")
            : w(
                "已高亮并选中对应正文块；历史原文仅供核对，请在当前版本添加批注。"
              )
      );
    });
    return () => {
      cancelAnimationFrame(frame);
      root
        ?.querySelectorAll<HTMLElement>("[data-review-target]")
        .forEach((node) => {
          delete node.dataset.reviewTarget;
        });
    };
  }, [mode, locateTarget, preview, canAnnotate, annotations.controller, w]);
  useEffect(() => {
    onBusy(busy);
    return () => onBusy(false);
  }, [busy, onBusy]);
  useEffect(() => {
    onDirty((!!feedback.trim() && !feedbackSaved) || annotationDirty);
  }, [feedback, feedbackSaved, annotationDirty, onDirty]);
  useEffect(() => () => onDirty(false), [onDirty]);
  useEffect(() => {
    let live = true;
    setHasOpenNotes(false);
    setNotesError("");
    if (selected)
      void scoped<AnnotationPage>(session, "annotation_list", {
        filter: { proposal_id: selected, status: "open", limit: 1 },
      })
        .then((value) => {
          if (live) setHasOpenNotes(value.items.length > 0);
        })
        .catch((cause) => {
          if (live) setNotesError(errorText(cause));
        });
    return () => {
      live = false;
    };
  }, [session, selected, notesReload, refresh]);
  useEffect(() => {
    let live = true;
    void scoped<ProposalPage>(session, "proposal_list", {
      filter: { limit: 30 },
    })
      .then((value) => {
        if (live) setPage(value);
      })
      .catch((cause) => {
        if (live) setError(errorText(cause));
      });
    return () => {
      live = false;
    };
  }, [session, refresh]);
  useEffect(() => {
    setDetail(null);
    setDocumentId("");
    setPreview(undefined);
    setError("");
    if (!selected) {
      setLoading(false);
      return;
    }
    let live = true;
    setLoading(true);
    void scoped<Proposal>(session, "proposal_get", {
      proposal_id: selected,
      document_id: null,
    })
      .then((value) => {
        if (live) {
          setDetail(value);
          setDocumentId(value.documents[0]?.document_id ?? "");
        }
      })
      .catch((cause) => {
        if (live) setError(errorText(cause));
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [session, selected, refresh]);
  useEffect(() => {
    setPreview(undefined);
    setPreviewError("");
    setMode("diff");
    setLocateTarget(null);
    setSourceSide("after");
    setSelectionNotice("");
    if (!documentId || !selected) {
      setPreviewLoading(false);
      return;
    }
    let live = true;
    setPreviewLoading(true);
    void scoped<Proposal>(session, "proposal_get", {
      proposal_id: selected,
      document_id: documentId,
    })
      .then((value) => {
        if (live) {
          setPreview(value.preview);
          setDetail((current) =>
            current
              ? {
                  ...current,
                  status: value.status,
                  revision: value.revision,
                  can_approve: value.can_approve,
                  conflicts: value.conflicts,
                }
              : current
          );
        }
      })
      .catch((cause) => {
        if (live) setPreviewError(errorText(cause));
      })
      .finally(() => {
        if (live) setPreviewLoading(false);
      });
    return () => {
      live = false;
    };
  }, [session, selected, documentId, refresh]);

  async function review(decision: "approve" | "return") {
    if (
      writing.current ||
      busy ||
      annotationDirty ||
      loading ||
      !detail ||
      detail.status !== "pending" ||
      (decision === "approve"
        ? !confirmed || !detail.can_approve || previewLoading || !!previewError
        : !feedback.trim() && !hasOpenNotes)
    )
      return;
    const change = {
      action: "review",
      proposal_id: detail.proposal_id,
      expected_revision: detail.revision,
      decision,
      feedback:
        feedback.trim() ||
        (decision === "return"
          ? w("请按本方案中已保存的未解决批注修订。")
          : ""),
    };
    const fingerprint = JSON.stringify(change);
    if (requestKey.current?.fingerprint !== fingerprint)
      requestKey.current = { fingerprint, key: crypto.randomUUID() };
    writing.current = true;
    try {
      await op.run(async () => {
        await scoped(session, "apply_changes", {
          changeset: {
            idempotency_key: requestKey.current!.key,
            actor: "desktop-user",
            operations: [{ op: "proposal", change }],
          },
        });
        requestKey.current = null;
        if (projectKey) {
          removeDraft(
            localStorage,
            projectKey,
            draftObject,
            draftId.current,
            draftRevision.current
          );
          if (restored.current)
            removeDraft(
              localStorage,
              projectKey,
              draftObject,
              restored.current.id,
              restored.current.revision
            );
        }
        setFeedbackDrafts([]);
        setDraftNotice("");
        setFeedback("");
        setConfirmed(false);
        onDirty(false);
        op.setMessage(
          decision === "approve"
            ? w("方案已整体生效；任务验收与批注状态保持独立。")
            : w("已退回，Agent 可读取意见后提交新方案。")
        );
        setRefresh((value) => value + 1);
        onChanged();
      });
    } finally {
      writing.current = false;
    }
  }
  const items = [
    ...(detail &&
    !page?.items.some((item) => item.proposal_id === detail.proposal_id)
      ? [detail]
      : []),
    ...(page?.items ?? []),
  ];
  return (
    <>
      <Container
        open
        onOpenChange={(open) => {
          if (!open) guard(onClose);
        }}
        title={w("方案变更审阅")}
        description={w("核对增删差异，按需查看全文或选区批注。")}
        busy={busy}
        className="h-[calc(100dvh-1rem)] sm:h-[min(52rem,calc(100dvh-3rem))] sm:max-w-5xl"
        toolbar={
          <div className="space-y-2">
            <div className="flex flex-wrap items-end gap-2">
              <div className="min-w-0 flex-1 basis-48 sm:max-w-72">
                <SearchCombobox
                  label={w("选择方案")}
                  value={selected}
                  placeholder={w("选择待审或历史方案")}
                  searchPlaceholder={w("搜索方案标题、状态或 ID…")}
                  disabled={busy}
                  groups={[
                    {
                      label: w("方案"),
                      items: items.map((item) => ({
                        value: item.proposal_id,
                        label: item.title,
                        detail: getProposalStatuses()[item.status],
                        keywords: [item.proposal_id],
                      })),
                    },
                  ]}
                  onValueChange={(id) =>
                    guard(() => {
                      setSelected(id);
                      onSelect?.(id);
                      setFeedback("");
                      setConfirmed(false);
                      op.setError("");
                      op.setMessage("");
                    })
                  }
                />
              </div>
              {!!detail?.documents.length && (
                <div className="min-w-0 flex-1 basis-48 sm:max-w-80">
                  <SearchCombobox
                    label={w("修改的文档")}
                    placeholder={w("选择要核对的文档")}
                    value={documentId}
                    disabled={busy}
                    groups={[
                      {
                        label: w("文档修改"),
                        items: detail.documents.map((doc) => ({
                          value: doc.document_id,
                          label: doc.title,
                          detail: `${getKinds()[doc.kind]} · ${doc.expected_revision ? `r${doc.expected_revision} → r${doc.expected_revision + 1}` : w("新增")}`,
                          keywords: [doc.document_id],
                        })),
                      },
                    ]}
                    onValueChange={(id) =>
                      guard(() => {
                        setConfirmed(false);
                        setDocumentId(id);
                      })
                    }
                  />
                </div>
              )}
              <Button
                size="sm"
                variant="outline"
                disabled={busy || loading || annotationDirty}
                onClick={() => {
                  setConfirmed(false);
                  setRefresh((value) => value + 1);
                }}
              >
                {w("刷新")}
              </Button>
              {page?.has_more && (
                <Button
                  size="sm"
                  variant="outline"
                  disabled={busy}
                  onClick={() =>
                    void op.run(async () => {
                      const next = await scoped<ProposalPage>(
                        session,
                        "proposal_list",
                        { filter: { limit: 30, cursor: page.next_cursor } }
                      );
                      setPage({
                        ...next,
                        items: [...page.items, ...next.items],
                      });
                    })
                  }
                >
                  {w("更多方案")}
                </Button>
              )}
            </div>
            {detail && (
              <div className="flex flex-wrap items-center gap-2">
                <Badge variant="secondary">
                  {getProposalStatuses()[detail.status]}
                </Badge>
                <span className="text-muted-foreground text-xs">
                  {detail.documents.length} {w("份文档，")}
                  {detail.relations.length} {w("项关系修改")}
                </span>
                <DetailHoverCard
                  title={w("方案说明")}
                  description={w("提交说明与审批范围")}
                >
                  <MarkdownContent body={detail.summary} />
                  <p>
                    {w(
                      "批准应用整份方案的计划与关系修改，不代表任务完成或代码执行授权。"
                    )}
                  </p>
                </DetailHoverCard>
                {!!detail.documents.length && (
                  <Tabs
                    value={mode}
                    onValueChange={(value) =>
                      guard(() => {
                        setMode(value);
                        setLocateTarget(null);
                        setSelectionNotice("");
                      })
                    }
                    className="plan-review-tabs w-full min-w-0 sm:ml-auto sm:w-auto sm:shrink-0"
                  >
                    <TabsList className="grid h-auto min-h-8 w-full grid-cols-2 sm:w-auto">
                      <TabsTrigger
                        value="diff"
                        disabled={busy}
                        className="h-auto min-h-7 min-w-max shrink-0 px-3 py-1"
                      >
                        {w("变更差异")}
                      </TabsTrigger>
                      <TabsTrigger
                        value="full"
                        disabled={busy}
                        className="h-auto min-h-7 min-w-max shrink-0 px-3 py-1"
                      >
                        {w("全文批注")}
                      </TabsTrigger>
                    </TabsList>
                  </Tabs>
                )}
              </div>
            )}
          </div>
        }
        footer={
          <>
            {op.error && (
              <Hint error>
                {op.error}
                {w("。意见已保留；请刷新核对当前状态。")}
              </Hint>
            )}
            {op.message && <p role="status">{op.message}</p>}
            {detail?.status === "pending" && (
              <>
                <Label className="plan-check text-xs">
                  <FormCheckbox
                    checked={confirmed}
                    disabled={
                      busy ||
                      annotationDirty ||
                      loading ||
                      previewLoading ||
                      !!previewError ||
                      !detail.can_approve
                    }
                    onCheckedChange={(value) => setConfirmed(value === true)}
                  />
                  {w("已核对全部修改，同意整份方案生效")}
                </Label>
                <div className="plan-row">
                  <Button
                    size="sm"
                    disabled={
                      busy ||
                      annotationDirty ||
                      loading ||
                      previewLoading ||
                      !!previewError ||
                      !confirmed ||
                      !detail.can_approve
                    }
                    onClick={() => void review("approve")}
                  >
                    {w("批准整份方案")}
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={
                      busy ||
                      annotationDirty ||
                      loading ||
                      (!feedback.trim() && !hasOpenNotes)
                    }
                    onClick={() => void review("return")}
                  >
                    {hasOpenNotes && !feedback.trim()
                      ? w("按批注退回")
                      : w("退回并附意见")}
                  </Button>
                  <Popover>
                    <PopoverTrigger asChild>
                      <Button size="sm" variant="ghost" disabled={busy}>
                        {feedback.trim() ? w("修改补充意见") : w("补充意见")}
                      </Button>
                    </PopoverTrigger>
                    <PopoverContent
                      className="w-80 max-w-[calc(100vw-2rem)] space-y-2"
                      side="top"
                      align="start"
                    >
                      <Label htmlFor="proposal-feedback">
                        {w("整份方案的补充说明（可选）")}
                      </Label>
                      {draftNotice && (
                        <p role="status" className="text-xs">
                          {draftNotice}
                        </p>
                      )}
                      {feedbackDrafts.map((draft) => (
                        <div
                          key={draft.id}
                          className="grid gap-1 border-b pb-2 text-xs"
                        >
                          <p>
                            {w("本机意见 · 方案 r")}
                            {draft.base}
                            {draft.base !== detail?.revision
                              ? w(" · 基线已变化，请复制后核对")
                              : ""}
                          </p>
                          <p className="max-h-24 overflow-auto whitespace-pre-wrap">
                            {draft.value}
                          </p>
                          <div className="flex gap-1">
                            <Button
                              size="sm"
                              variant="outline"
                              disabled={busy || draft.base !== detail?.revision}
                              onClick={() => {
                                restored.current = draft;
                                editFeedback(draft.value);
                                setFeedbackDrafts([]);
                              }}
                            >
                              {w("恢复")}
                            </Button>
                            <Button
                              size="sm"
                              variant="ghost"
                              onClick={() =>
                                void navigator.clipboard
                                  .writeText(draft.value)
                                  .then(
                                    () => setDraftNotice(w("旧意见已复制。")),
                                    () =>
                                      setDraftNotice(
                                        w("复制失败，请手动选择意见。")
                                      )
                                  )
                              }
                            >
                              {w("复制")}
                            </Button>
                            <Button
                              size="sm"
                              variant="ghost"
                              onClick={() => {
                                if (
                                  projectKey &&
                                  removeDraft(
                                    localStorage,
                                    projectKey,
                                    draftObject,
                                    draft.id,
                                    draft.revision
                                  )
                                )
                                  setFeedbackDrafts((old) =>
                                    old.filter((item) => item.id !== draft.id)
                                  );
                              }}
                            >
                              {w("删除")}
                            </Button>
                          </div>
                        </div>
                      ))}
                      <Textarea
                        id="proposal-feedback"
                        rows={3}
                        value={feedback}
                        disabled={busy}
                        onChange={(event) => {
                          editFeedback(event.target.value);
                        }}
                        placeholder={w("具体修改请在候选全文中选区批注。")}
                        maxLength={16384}
                      />
                    </PopoverContent>
                  </Popover>
                  {hasOpenNotes && (
                    <span className="text-muted-foreground text-xs">
                      {w("已有未解决批注")}
                    </span>
                  )}
                </div>
              </>
            )}
          </>
        }
      >
        {loading && <p role="status">{w("正在读取方案…")}</p>}
        {error && <Hint error>{error}</Hint>}
        {!selected && !loading && (
          <p className="plan-muted py-6 text-center">
            {w("选择一份方案查看修改。")}
          </p>
        )}
        {detail && (
          <>
            {detail.feedback && (
              <section className="plan-panel">
                <h4>{w("审阅意见")}</h4>
                <MarkdownContent body={detail.feedback} />
              </section>
            )}
            {!!detail.conflicts.length && detail.status === "pending" && (
              <Hint>
                {w("原始依据已变化：")}
                {detail.conflicts.join("、")}
                {w("。请退回调整；不会覆盖当前内容。")}
              </Hint>
            )}
            {detail.supersedes && (
              <p className="plan-muted">
                {w("修订自退回方案")}
                {detail.supersedes}
              </p>
            )}
            {!!detail.documents.length && (
              <>
                {previewLoading && (
                  <p role="status">{w("正在读取修改片段…")}</p>
                )}
                {previewError && <Hint error>{previewError}</Hint>}
                {preview && (
                  <section className="space-y-3">
                    <DetailHoverCard
                      title={w("文档属性")}
                      description={w("核对候选的类型、状态及来源变化。")}
                    >
                      <p>
                        {w("文档：")}
                        {preview.after.document_id}
                      </p>
                      <p>
                        {w("类型：")}
                        {getKinds()[preview.after.kind]}
                      </p>
                      <p>
                        {w("来源：")}
                        {preview.before?.source || w("未记录")} →{" "}
                        {preview.after.source || w("未记录")}
                      </p>
                    </DetailHoverCard>
                    <div className="flex flex-wrap gap-x-4 gap-y-1 text-xs">
                      {(
                        [
                          [
                            w("标题"),
                            preview.before?.title,
                            preview.after.title,
                          ],
                          [
                            w("类型"),
                            preview.before
                              ? getKinds()[preview.before.kind]
                              : undefined,
                            getKinds()[preview.after.kind],
                          ],
                          [
                            w("状态"),
                            preview.before
                              ? getStatuses()[preview.before.status]
                              : undefined,
                            getStatuses()[preview.after.status],
                          ],
                          [
                            w("来源"),
                            preview.before?.source ?? w("未记录"),
                            preview.after.source ?? w("未记录"),
                          ],
                        ] as const
                      )
                        .filter(([, before, after]) => before !== after)
                        .map(([label, before, after]) => (
                          <span key={label}>
                            {label}：{before ?? w("未创建")} → {after}
                          </span>
                        ))}
                    </div>
                    {mode === "diff" && (
                      <ProposalDiff
                        key={`${selected}:${documentId}:${refresh}`}
                        before={preview.before?.body ?? ""}
                        after={preview.after.body}
                        disabled={busy}
                        onLocate={(target) =>
                          guard(() => {
                            setMode("full");
                            setSourceSide(target.side);
                            setLocateTarget(target);
                            setSelectionNotice("");
                          })
                        }
                      />
                    )}
                    <div hidden={mode !== "full"} className="space-y-3">
                      <div className="plan-row">
                        {(["after", "before"] as const)
                          .filter((side) => side === "after" || preview.before)
                          .map((side) => (
                            <Button
                              key={side}
                              size="sm"
                              variant={
                                sourceSide === side ? "secondary" : "ghost"
                              }
                              disabled={busy}
                              onClick={() =>
                                guard(() => {
                                  setSourceSide(side);
                                  setLocateTarget(null);
                                  setSelectionNotice("");
                                })
                              }
                            >
                              {side === "after"
                                ? w("候选正文")
                                : w("修改前原文")}
                            </Button>
                          ))}
                        {readerSource && (
                          <Annotations
                            key={`${selected}:${documentId}:${sourceSide}`}
                            session={session}
                            source={readerSource}
                            proposalId={
                              sourceSide === "after" ? selected : undefined
                            }
                            reader={candidateReader}
                            controller={annotations.controller}
                            onThreadsChange={annotations.setThreads}
                            disabled={busy}
                            canCreate={canAnnotate}
                            onBusy={setAnnotationBusy}
                            onDirty={setAnnotationDirty}
                            onSaved={notesChanged}
                            guard={guard}
                          />
                        )}
                      </div>
                      <p className="plan-muted">
                        {selectionNotice ||
                          w(
                            "选中需要调整的文字后添加批注。候选正文仅在方案批准后生效。"
                          )}
                      </p>
                      <div
                        ref={candidateReader}
                        className="plan-reading-content"
                      >
                        <MarkdownContent
                          body={readerSource?.body ?? ""}
                          selectable
                          annotations={annotations.threads}
                          onAnnotationOpen={annotations.openThread}
                        />
                      </div>
                    </div>
                  </section>
                )}
              </>
            )}
            {!!detail.relations.length && (
              <section className="plan-panel plan-form">
                <h4>{w("关系修改")}</h4>
                <ul className="plan-plain-list">
                  {detail.relations.map(({ change, before }) => (
                    <li key={change.relation_id}>
                      <span>
                        {before
                          ? `${before.source_id} → ${before.target_id} · ${getRelationKinds()[before.kind]} · ${before.active ? w("有效") : w("停用")}`
                          : w("新增关系")}
                      </span>
                      <span className="block">
                        {w("改为")}
                        {change.source_id} → {change.target_id} ·{" "}
                        {getRelationKinds()[change.kind]} ·{" "}
                        {change.active ? w("有效") : w("停用")}
                      </span>
                    </li>
                  ))}
                </ul>
              </section>
            )}
            {!!detail.annotations.length && (
              <div className="plan-row">
                <span>{w("相关批注")}</span>
                {detail.annotations.map((reference) => (
                  <Button
                    key={reference.thread_id}
                    size="sm"
                    variant="outline"
                    disabled={busy}
                    onClick={() =>
                      void op.run(async () => {
                        setAnnotation(
                          await scoped<AnnotationDetail>(
                            session,
                            "annotation_get",
                            {
                              thread_id: reference.thread_id,
                              after_revision: 0,
                              limit: 100,
                            }
                          )
                        );
                      })
                    }
                  >
                    {reference.thread_id}
                  </Button>
                ))}
              </div>
            )}
            {notesError && (
              <Hint>
                {w("批注状态读取失败：")}
                {notesError}
                {w("。可刷新，或填写补充意见后退回。")}
              </Hint>
            )}
          </>
        )}
      </Container>
      <ActionDialog
        open={!!annotation}
        onOpenChange={(open) => {
          if (!open) setAnnotation(null);
        }}
        title={w("相关批注")}
        description={w("供核对方案依据，继续讨论可进入计划正文的批注入口。")}
        className="sm:max-w-3xl"
      >
        {annotation && (
          <>
            <p className="plan-muted">
              {w("原文")}
              {annotation.thread.document_id} r
              {annotation.thread.document_revision}
            </p>
            {annotation.thread.quote && (
              <blockquote className="border-l-2 pl-3 whitespace-pre-wrap">
                {annotation.thread.quote}
              </blockquote>
            )}
            {annotation.entries.map((entry) => (
              <div className="plan-panel" key={entry.revision}>
                <p className="plan-muted">
                  {entry.origin === "agent" ? "Agent" : w("本地用户")}
                </p>
                <MarkdownContent
                  body={
                    entry.body ||
                    (entry.kind === "resolve"
                      ? w("讨论已解决")
                      : w("讨论重新打开"))
                  }
                />
              </div>
            ))}
            {annotation.has_more && (
              <Hint>
                {w("这里只展示前 100 条讨论，请到原计划批注继续读取。")}
              </Hint>
            )}
          </>
        )}
      </ActionDialog>
    </>
  );
}
