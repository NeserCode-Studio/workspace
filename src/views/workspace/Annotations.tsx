import { formatWorkspaceDate } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { useEffect, useId, useRef, useState, type RefObject } from "react";
import { MessageSquare, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";
import {
  Popover,
  PopoverAnchor,
  PopoverContent,
} from "@/components/ui/popover";
import {
  errorText,
  scoped,
  type AnnotationDetail,
  type AnnotationPage,
  type Diff,
  type Document,
  type Reference,
  type TextSelection,
  type AnnotationThread,
} from "@/lib/plan-api";
import {
  readTextSelection,
  revealTextSelection,
  selectionRange,
} from "@/lib/text-selection";
import { ActionDialog, DetailDialog, SearchCombobox } from "./controls";
import MarkdownContent from "./MarkdownContent";
import useOperation from "./useOperation";
import type { AnnotationController } from "./useAnnotationReader";
import { annotationsForSource } from "@/lib/annotation-content";

interface Props {
  session: string;
  source: Pick<Document, "document_id" | "revision" | "body">;
  reader: RefObject<HTMLDivElement | null>;
  disabled: boolean;
  onBusy: (busy: boolean) => void;
  onDirty: (dirty: boolean) => void;
  guard: (action: () => void) => void;
  proposalId?: string;
  canCreate?: boolean;
  onSaved?: () => void;
  controller?: RefObject<AnnotationController | null>;
  onThreadsChange?: (threads: AnnotationThread[]) => void;
}

export default function Annotations({
  session,
  source,
  reader,
  disabled,
  onBusy,
  onDirty,
  guard,
  proposalId,
  canCreate = true,
  onSaved,
  controller,
  onThreadsChange,
}: Props) {
  const w = useWorkspaceI18n();
  const [open, setOpen] = useState(false);
  const [selected, setSelected] = useState("");
  const [page, setPage] = useState<AnnotationPage | null>(null);
  const [detail, setDetail] = useState<AnnotationDetail | null>(null);
  const [locatedThread, setLocatedThread] = useState<AnnotationThread | null>(
    null
  );
  const [loading, setLoading] = useState(false);
  const [listError, setListError] = useState("");
  const [detailError, setDetailError] = useState("");
  const [refresh, setRefresh] = useState(0);
  const [draft, setDraft] = useState("");
  const [anchor, setAnchor] = useState({
    revision: source.revision,
    quote: null as string | null,
    selection: null as TextSelection | null,
  });
  const [notice, setNotice] = useState("");
  const [view, setView] = useState<{
    document: Document;
    diff: Diff | null;
    selection?: TextSelection | null;
  } | null>(null);
  const historicalReader = useRef<HTMLDivElement>(null);
  const selection = useRef<TextSelection | null>(null);
  const [picked, setPicked] = useState<TextSelection | null>(null);
  const virtualAnchor = useRef<{
    getBoundingClientRect: () => DOMRect;
    contextElement?: Element;
  }>({ getBoundingClientRect: () => new DOMRect() });
  const retry = useRef<{ payload: string; key: string } | null>(null);
  const writing = useRef(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const returnTarget = useRef<HTMLElement | null>(null);
  const formId = useId();
  const op = useOperation(onBusy);
  useEffect(() => {
    onDirty(draft.trim().length > 0);
  }, [draft, onDirty]);
  useEffect(() => () => onDirty(false), [onDirty]);
  useEffect(() => {
    const threads = page?.items ?? [];
    onThreadsChange?.(
      annotationsForSource(
        locatedThread &&
          !threads.some(
            (thread) => thread.thread_id === locatedThread.thread_id
          )
          ? [...threads, locatedThread]
          : threads,
        source.document_id,
        source.revision,
        proposalId
      )
    );
  }, [
    page,
    locatedThread,
    source.document_id,
    source.revision,
    proposalId,
    onThreadsChange,
  ]);
  useEffect(() => {
    if (!controller) return;
    controller.current = {
      openThread(id, target) {
        if (disabled || op.busy) return;
        guard(() => {
          returnTarget.current = target;
          setDraft("");
          setSelected(id);
          setPicked(null);
          setOpen(true);
        });
      },
      showSelection(value) {
        if (disabled || op.busy || !canCreate || open || !reader.current)
          return false;
        const range = selectionRange(reader.current, value);
        if (
          !range ||
          !range.getBoundingClientRect().width ||
          !range.getBoundingClientRect().height
        )
          return false;
        virtualAnchor.current = {
          getBoundingClientRect: () => range.getBoundingClientRect(),
          contextElement: reader.current,
        };
        selection.current = value;
        setPicked(value);
        setNotice("");
        return true;
      },
    };
    return () => {
      controller.current = null;
    };
  }, [controller, disabled, op.busy, guard, canCreate, open, reader]);
  useEffect(() => {
    if (open) {
      setPicked(null);
      selection.current = null;
      window.getSelection()?.removeAllRanges();
    }
  }, [open]);
  useEffect(() => {
    if (!view?.selection) return;
    const frame = requestAnimationFrame(() => {
      if (historicalReader.current)
        revealTextSelection(historicalReader.current, view.selection!);
    });
    return () => cancelAnimationFrame(frame);
  }, [view]);
  useEffect(() => {
    const root = reader.current;
    if (!root) return;
    const update = () => {
      const value = readTextSelection(root, window.getSelection());
      if (open) return;
      if (value) {
        const range = selectionRange(root, value);
        if (
          range &&
          range.getBoundingClientRect().width > 0 &&
          range.getBoundingClientRect().height > 0
        )
          virtualAnchor.current = {
            getBoundingClientRect: () => range.getBoundingClientRect(),
            contextElement: root,
          };
        else {
          setPicked(null);
          selection.current = null;
          return;
        }
        selection.current = value;
        setPicked(value);
        setNotice("");
      } else {
        selection.current = null;
        setPicked(null);
        if (window.getSelection()?.toString())
          setNotice(
            w(
              "请在同一正文内选择具体文字（最多 8192 字节），此选区尚未创建批注。"
            )
          );
      }
    };
    root.addEventListener("pointerup", update);
    root.addEventListener("keyup", update);
    return () => {
      root.removeEventListener("pointerup", update);
      root.removeEventListener("keyup", update);
    };
  }, [reader, source.body, open, w]);

  useEffect(() => {
    let live = true;
    setListError("");
    void scoped<AnnotationPage>(session, "annotation_list", {
      filter: {
        document_id: source.document_id,
        proposal_id: proposalId,
        limit: 30,
      },
    })
      .then((value) => {
        if (live) setPage(value);
      })
      .catch((error) => {
        if (live) setListError(errorText(error));
      });
    return () => {
      live = false;
    };
  }, [session, source.document_id, source.revision, proposalId, refresh]);

  useEffect(() => {
    if (!open || !selected) {
      setDetail(null);
      setLoading(false);
      setDetailError("");
      return;
    }
    let live = true;
    setLoading(true);
    setDetailError("");
    setDetail(null);
    void scoped<AnnotationDetail>(session, "annotation_get", {
      thread_id: selected,
      after_revision: 0,
      limit: 50,
    })
      .then((value) => {
        if (live) {
          setDetail(value);
          setLocatedThread(value.thread);
        }
      })
      .catch((error) => {
        if (live) setDetailError(errorText(error));
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [open, session, selected, refresh]);

  function startNew(value: TextSelection) {
    returnTarget.current = null;
    setSelected("");
    setDraft("");
    setAnchor({
      revision: source.revision,
      quote: value.quote,
      selection: value,
    });
    setNotice("");
    op.setError("");
    op.setMessage("");
  }
  function changeThread(id: string) {
    guard(() => {
      setDraft("");
      setSelected(id);
      op.setError("");
      op.setMessage("");
    });
  }
  async function save(action: "message" | "resolve" | "reopen") {
    if (
      disabled ||
      writing.current ||
      op.busy ||
      loading ||
      (selected && !detail) ||
      (action === "message" && !selected && (!anchor.selection || !canCreate))
    )
      return;
    const threadId = selected || `note-${crypto.randomUUID()}`;
    const change =
      action === "message"
        ? selected
          ? {
              thread_id: threadId,
              expected_revision: detail!.thread.revision,
              action: "reply",
              body: draft.trim(),
              changes: [],
            }
          : {
              thread_id: threadId,
              expected_revision: 0,
              action: "create_selection",
              document_id: source.document_id,
              document_revision: anchor.revision,
              proposal_id: proposalId ?? null,
              selection: anchor.selection,
              body: draft.trim(),
            }
        : {
            thread_id: threadId,
            expected_revision: detail!.thread.revision,
            action,
          };
    // Keep a lost-response retry identical, including the generated thread ID.
    const fingerprint = JSON.stringify({
      ...change,
      thread_id: selected || "new",
    });
    if (!retry.current || retry.current.payload !== fingerprint) {
      retry.current = { payload: fingerprint, key: crypto.randomUUID() };
      pending.current = change;
    }
    const request = {
      idempotency_key: retry.current.key,
      actor: "desktop-user",
      operations: [{ op: "annotation", change: pending.current }],
    };
    writing.current = true;
    try {
      await op.run(async () => {
        await scoped(session, "apply_changes", { changeset: request });
        const savedId = pending.current!.thread_id;
        retry.current = null;
        pending.current = null;
        setDraft("");
        onDirty(false);
        setSelected(savedId);
        setRefresh((n) => n + 1);
        onSaved?.();
        op.setMessage(
          action === "message"
            ? w("批注已保存。")
            : action === "resolve"
              ? w("讨论已标记解决，不改变计划审批或任务验收状态。")
              : w("讨论已重新打开。")
        );
      });
    } finally {
      writing.current = false;
    }
  }
  const pending = useRef<
    (Record<string, unknown> & { thread_id: string }) | null
  >(null);

  async function showReference(reference: Reference, compare = false) {
    await op.run(async () => {
      const document = await scoped<Document>(session, "get", { ...reference });
      const original = detail?.thread;
      const diff =
        compare &&
        original &&
        reference.document_id === original.document_id &&
        reference.revision !== original.document_revision
          ? await scoped<Diff>(session, "diff", {
              document_id: reference.document_id,
              before: original.document_revision,
              after: reference.revision,
            })
          : null;
      setView({
        document,
        diff,
        selection:
          !diff && original?.document_revision === document.revision
            ? original.selection
            : null,
      });
    });
  }

  return (
    <>
      {picked && !disabled && canCreate && !open && (
        <Popover
          open
          onOpenChange={(value) => {
            if (!value) setPicked(null);
          }}
        >
          <PopoverAnchor virtualRef={virtualAnchor} />
          <PopoverContent
            side="top"
            align="start"
            className="w-auto p-1"
            onOpenAutoFocus={(event) => event.preventDefault()}
            onCloseAutoFocus={(event) => event.preventDefault()}
          >
            <Button
              size="sm"
              onPointerDown={(event) => event.preventDefault()}
              onClick={() =>
                guard(() => {
                  startNew(picked);
                  setOpen(true);
                })
              }
            >
              <MessageSquare size={14} aria-hidden="true" />
              {w("批注所选内容")}
            </Button>
          </PopoverContent>
        </Popover>
      )}
      <Button
        ref={trigger}
        size="sm"
        variant="outline"
        disabled={disabled || op.busy}
        onPointerDown={() => {
          selection.current = reader.current
            ? readTextSelection(reader.current, window.getSelection())
            : null;
        }}
        onClick={() => {
          const value = selection.current;
          selection.current = null;
          if (value && canCreate)
            guard(() => {
              startNew(value);
              setOpen(true);
            });
          else setOpen(true);
        }}
      >
        <MessageSquare size={16} aria-hidden="true" />
        {w("查看批注")}
      </Button>
      {!open && (notice || listError || page?.has_more) && (
        <span role="status" className="plan-muted">
          {notice ||
            (listError
              ? w("批注暂未载入，可打开批注列表重试。")
              : w("已载入前 30 条批注，更多请打开批注列表。"))}
        </span>
      )}
      <ActionDialog
        open={open}
        onOpenChange={(value) => {
          setPicked(null);
          setOpen(value);
        }}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          setPicked(null);
          const link = [
            ...(reader.current?.querySelectorAll<HTMLElement>(
              "[data-annotation-id]"
            ) ?? []),
          ].find((node) => node.dataset.annotationId === selected);
          const target =
            link ??
            (returnTarget.current?.isConnected
              ? returnTarget.current
              : trigger.current);
          target?.focus({ preventScroll: true });
          link?.scrollIntoView({ block: "nearest", inline: "nearest" });
        }}
        title={w("计划批注")}
        description={
          canCreate
            ? w(
                "在正文选中具体内容后添加批注，Agent 在同一讨论中回复并关联修改。"
              )
            : w("查看和回复此固定修订的已有批注；新增批注请打开当前计划。")
        }
        busy={op.busy}
        className="sm:max-w-3xl"
        footer={
          <>
            {op.error && (
              <Hint error>
                {op.error}
                {w("。留言已保留；冲突时刷新讨论后再处理。")}
              </Hint>
            )}
            {op.message && <p role="status">{op.message}</p>}
            <div className="plan-row">
              <Button
                size="sm"
                type="submit"
                form={formId}
                disabled={
                  op.busy ||
                  loading ||
                  !draft.trim() ||
                  (!selected && !anchor.selection) ||
                  (!selected && !canCreate) ||
                  (!!selected && (!detail || detail.thread.status !== "open"))
                }
              >
                {w("发送")}
                {selected ? w("回复") : w("批注")}
              </Button>
              {detail && (
                <Button
                  size="sm"
                  variant="outline"
                  disabled={op.busy || loading || !!draft.trim()}
                  onClick={() =>
                    void save(
                      detail.thread.status === "open" ? "resolve" : "reopen"
                    )
                  }
                >
                  {detail.thread.status === "open"
                    ? w("标记讨论已解决")
                    : w("重新打开讨论")}
                </Button>
              )}
            </div>
          </>
        }
      >
        <div className="plan-row">
          <SearchCombobox
            label={w("选择批注")}
            value={selected}
            placeholder={w("选择已有讨论")}
            searchPlaceholder={w("搜索批注内容、状态或 ID…")}
            disabled={op.busy}
            groups={[
              {
                label: w("计划批注"),
                items: [
                  ...(detail &&
                  !page?.items.some(
                    (thread) => thread.thread_id === detail.thread.thread_id
                  )
                    ? [detail.thread]
                    : []),
                  ...(page?.items ?? []),
                ].map((thread) => ({
                  value: thread.thread_id,
                  label: thread.subject || thread.quote || w("整份计划"),
                  detail: `${thread.status === "open" ? w("未解决") : w("已解决")} · ${thread.proposal_id ? w("候选稿") : w("原文")} r${thread.document_revision}`,
                  keywords: [thread.thread_id],
                })),
              },
            ]}
            onValueChange={changeThread}
          />
          <Button
            size="sm"
            variant="outline"
            disabled={op.busy || loading}
            onClick={() => setRefresh((n) => n + 1)}
          >
            <RefreshCw size={14} aria-hidden="true" />
            {w("刷新讨论")}
          </Button>
        </div>
        {listError && <Hint error>{listError}</Hint>}
        {page?.has_more && (
          <Button
            size="sm"
            variant="outline"
            disabled={op.busy}
            onClick={() =>
              void op.run(async () => {
                const next = await scoped<AnnotationPage>(
                  session,
                  "annotation_list",
                  {
                    filter: {
                      document_id: source.document_id,
                      proposal_id: proposalId,
                      limit: 30,
                      cursor: page.next_cursor,
                    },
                  }
                );
                setPage({ ...next, items: [...page.items, ...next.items] });
              })
            }
          >
            {w("加载更多批注")}
          </Button>
        )}
        {loading && <p role="status">{w("正在读取讨论…")}</p>}
        {detailError && <Hint error>{detailError}</Hint>}
        {notice && selected && <Hint>{notice}</Hint>}
        {detail && (
          <>
            <div className="plan-row plan-spread">
              <span>
                {detail.thread.status === "open" ? w("讨论中") : w("已解决")}
                {w("，")}
                {detail.thread.proposal_id ? w("候选稿") : w("原文")} r
                {detail.thread.document_revision}
              </span>
              <Button
                size="sm"
                variant="outline"
                disabled={op.busy}
                onClick={() =>
                  detail.thread.selection &&
                  detail.thread.document_id === source.document_id &&
                  detail.thread.document_revision === source.revision &&
                  (detail.thread.proposal_id ?? undefined) === proposalId
                    ? (() => {
                        setPicked(null);
                        setOpen(false);
                      })()
                    : detail.thread.proposal_id
                      ? setNotice(w("请打开对应方案的候选文档查看此批注。"))
                      : void showReference({
                          document_id: detail.thread.document_id,
                          revision: detail.thread.document_revision,
                        })
                }
              >
                {detail.thread.selection
                  ? w("定位所选内容")
                  : w("查看批注原文")}
              </Button>
            </div>
            {detail.thread.quote && (
              <blockquote className="border-l-2 pl-3 whitespace-pre-wrap">
                {detail.thread.quote}
              </blockquote>
            )}
            {detail.anchor_state === "revision_changed" && (
              <Hint>
                {w("计划已更新至 r")}
                {detail.current_document_revision}
                {w("。此批注仍引用原版本，请核对位置和修改结果。")}
              </Hint>
            )}
            {detail.anchor_state === "ambiguous" && (
              <Hint>
                {w(
                  "引用文字在原文出现多次，尚未指定唯一位置；请结合上下文核对。"
                )}
              </Hint>
            )}
            <ol className="m-0 list-none divide-y p-0">
              {detail.entries.map((entry) => (
                <li key={entry.revision} className="space-y-2 py-3">
                  <p className="plan-muted">
                    {entry.origin === "local_review" ? w("本地用户") : "Agent"}{" "}
                    · {formatWorkspaceDate(entry.created_at * 1000)}
                  </p>
                  {entry.kind === "resolve" || entry.kind === "reopen" ? (
                    <p>
                      {entry.kind === "resolve"
                        ? w("标记讨论已解决")
                        : w("重新打开讨论")}
                    </p>
                  ) : (
                    <MarkdownContent body={entry.body} />
                  )}
                  {!!entry.changes.length && (
                    <div className="plan-row">
                      {entry.changes.map((reference) => (
                        <Button
                          key={`${reference.document_id}-${reference.revision}`}
                          size="sm"
                          variant="outline"
                          disabled={op.busy}
                          onClick={() => void showReference(reference, true)}
                        >
                          {w("查看关联修改")}
                          {reference.document_id} r{reference.revision}
                        </Button>
                      ))}
                    </div>
                  )}
                </li>
              ))}
            </ol>
            {detail.has_more && (
              <Button
                size="sm"
                variant="outline"
                disabled={op.busy}
                onClick={() =>
                  void op.run(async () => {
                    let next = await scoped<AnnotationDetail>(
                      session,
                      "annotation_get",
                      {
                        thread_id: selected,
                        after_revision: detail.next_revision,
                        limit: 50,
                      }
                    );
                    if (next.thread.revision !== detail.thread.revision) {
                      next = await scoped<AnnotationDetail>(
                        session,
                        "annotation_get",
                        { thread_id: selected, after_revision: 0, limit: 50 }
                      );
                      setDetail(next);
                    } else
                      setDetail({
                        ...next,
                        entries: [...detail.entries, ...next.entries],
                      });
                  })
                }
              >
                {w("继续读取回复")}
              </Button>
            )}
          </>
        )}
        {!selected && (
          <>
            <p className="plan-muted">
              {anchor.selection
                ? w("批注关联{0} r{1} 的所选内容。", [
                    proposalId ? w("候选稿") : w("原文"),
                    anchor.revision,
                  ])
                : w("请返回正文，选中需要说明的内容，再点击“批注所选内容”。")}
            </p>
            {anchor.quote && (
              <blockquote className="border-l-2 pl-3 whitespace-pre-wrap">
                {anchor.quote}
              </blockquote>
            )}
            {notice && <Hint>{notice}</Hint>}
          </>
        )}
        {((!selected && !!anchor.selection) ||
          (detail && detail.thread.status === "open")) && (
          <form
            id={formId}
            onSubmit={(event) => {
              event.preventDefault();
              if (draft.trim()) void save("message");
            }}
            className="plan-form"
          >
            <Label htmlFor={`${formId}-body`}>
              {selected ? w("回复讨论") : w("意见或期望结果")}
            </Label>
            <Textarea
              id={`${formId}-body`}
              value={draft}
              disabled={op.busy || loading}
              rows={4}
              maxLength={16384}
              placeholder={w("说明哪里需要调整、为什么，或希望达到什么效果…")}
              onChange={(event) => setDraft(event.target.value)}
            />
          </form>
        )}
      </ActionDialog>
      <ActionDialog
        open={!!view}
        onOpenChange={(value) => {
          if (!value) setView(null);
        }}
        title={view?.diff ? w("关联修改对比") : w("批注原文")}
        description={w("读取固定修订，核对讨论依据与改动。")}
        className="sm:max-w-4xl"
      >
        {view && (
          <>
            <p>
              {view.document.title}
              {w("，")}r{view.document.revision}
            </p>
            {view.diff ? (
              <>
                <div className="plan-columns">
                  <div>
                    <h4>
                      {w("原文 r")}
                      {view.diff.before.revision}
                    </h4>
                    <pre className="plan-diff plan-removed">
                      {view.diff.removed.join("") || w("（无正文变化）")}
                    </pre>
                  </div>
                  <div>
                    <h4>
                      {w("修改后 r")}
                      {view.diff.after.revision}
                    </h4>
                    <pre className="plan-diff plan-added">
                      {view.diff.added.join("") || w("（无正文变化）")}
                    </pre>
                  </div>
                </div>
                <DetailDialog
                  title={w("查看完整正文")}
                  description={w("查看关联版本的完整内容。")}
                >
                  <MarkdownContent body={view.document.body} />
                </DetailDialog>
              </>
            ) : (
              <div ref={historicalReader}>
                <MarkdownContent body={view.document.body} selectable />
              </div>
            )}
          </>
        )}
      </ActionDialog>
    </>
  );
}
