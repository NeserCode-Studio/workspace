import { formatWorkspaceDate } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { FormInput as Input } from "./controls";
import { Textarea } from "@/components/ui/textarea";
import {
  FormFieldset,
  FormSelect,
  Choice,
  DetailDialog,
  DetailHoverCard,
  ActionDialog,
  SearchCombobox,
} from "./controls";
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { Save, Copy, Pencil } from "lucide-react";
import {
  errorText,
  getKinds,
  scoped,
  getStatuses,
  type Change,
  type Diff,
  type Document,
  type Revision,
} from "@/lib/plan-api";
import MermaidPreview from "./MermaidPreview";
import MarkdownContent from "./MarkdownContent";
import Annotations from "./Annotations";
import useAnnotationReader from "./useAnnotationReader";
import RetrievalPurposeEditor from "./RetrievalPurposeEditor";
import RoutePanel from "./RoutePanel";
import { useReadingMemory } from "./useReadingMemory";
import { useEditorMemory } from "./useEditorMemory";
import ReadingLayout from "./ReadingLayout";
import {
  draftList,
  saveDraft,
  removeDraft,
  type LocalDraft,
} from "@/lib/route-state";

interface Props {
  session: string;
  id: string | null;
  initialKind?: string;
  onDirty: (dirty: boolean) => void;
  onSaved: (id: string) => void;
  guard: (action: () => void) => void;
  onBusy: (busy: boolean) => void;
  onRead?: (document: Document) => void;
  onCancel?: () => void;
  projectKey?: string;
  routeEditing?: boolean;
  onEdit?: () => void;
  onOpenRevision?: (revision: number) => void;
  onOpenCompare?: (from: number, to: number) => void;
}

function isDocumentDraft(value: unknown): value is Change {
  if (!value || typeof value !== "object") return false;
  const draft = value as Change;
  return (
    typeof draft.document_id === "string" &&
    /^[A-Za-z0-9_-]{1,80}$/.test(draft.document_id) &&
    Number.isSafeInteger(draft.expected_revision) &&
    draft.expected_revision >= 0 &&
    typeof draft.title === "string" &&
    typeof draft.body === "string" &&
    typeof draft.kind === "string" &&
    Object.prototype.hasOwnProperty.call(getKinds(), draft.kind) &&
    typeof draft.status === "string" &&
    Object.prototype.hasOwnProperty.call(getStatuses(), draft.status) &&
    (draft.source === null || typeof draft.source === "string") &&
    typeof draft.idempotency_key === "string"
  );
}

export default function DocumentEditor({
  session,
  id,
  initialKind = "design",
  onDirty,
  onSaved,
  guard,
  onBusy,
  onRead,
  onCancel,
  projectKey,
  routeEditing,
  onEdit,
  onOpenRevision,
  onOpenCompare,
}: Props) {
  const w = useWorkspaceI18n();
  const [base, setBase] = useState<Document | null>(null);
  const [form, setForm] = useState<Change>({
    document_id: `doc-${crypto.randomUUID()}`,
    expected_revision: 0,
    title: "",
    kind: getKinds()[initialKind] ? initialKind : "design",
    status: "draft",
    body: "",
    source: null,
    idempotency_key: crypto.randomUUID(),
  });
  const [history, setHistory] = useState<Revision[]>([]);
  const [historyMore, setHistoryMore] = useState(false);
  const [diff, setDiff] = useState<Diff | null>(null);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(!!id);
  const [busy, setBusy] = useState(false);
  const [reload, setReload] = useState(0);
  const [copied, setCopied] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [editing, setEditing] = useState(routeEditing ?? !id);
  const EditorContainer =
    routeEditing !== undefined ? RoutePanel : ActionDialog;
  const draftId = useRef<string>(crypto.randomUUID());
  const draftRevision = useRef(0);
  const restoredDraft = useRef<{ id: string; revision: number } | null>(null);
  const [drafts, setDrafts] = useState<LocalDraft<Change>[]>([]);
  const [draftNotice, setDraftNotice] = useState("");
  useEffect(() => {
    if (projectKey)
      setDrafts(
        draftList<Change>(
          localStorage,
          projectKey,
          id ?? "new-document",
          isDocumentDraft
        ).filter((draft) => !id || draft.value.document_id === id)
      );
  }, [projectKey, id]);
  const persistDraft = useCallback(
    (value: Change) => {
      if (!projectKey) return false;
      const stored = saveDraft(localStorage, projectKey, id ?? "new-document", {
        id: draftId.current,
        base: value.expected_revision,
        revision: draftRevision.current + 1,
        value,
        saved: Date.now(),
      });
      if (stored) draftRevision.current++;
      setDraftNotice(
        stored
          ? w("已保存到本机草稿")
          : w("本机草稿保存失败，请复制正文保留；当前输入仍在页面中")
      );
      return stored;
    },
    [projectKey, id, w]
  );
  const formId = useId();
  const mounted = useRef(true);
  const reader = useRef<HTMLDivElement>(null);
  const editor = useRef<HTMLTextAreaElement>(null);
  useEditorMemory(
    projectKey ?? "",
    id ?? "new-document",
    `${base?.revision ?? 0}:${draftId.current}`,
    editing && !loading,
    editor
  );
  const readingNotice = useReadingMemory(
    projectKey ?? "",
    `${id}:${base?.revision}`,
    !!base && !loading && !editing,
    reader,
    id ?? undefined
  );
  const annotations = useAnnotationReader(
    JSON.stringify([session, base?.document_id, base?.revision])
  );
  const documentDirty = useRef(false);
  const annotationDirty = useRef(false);
  const purposeDirty = useRef(false);
  const reportPurposeDirty = useCallback(
    (dirty: boolean) => {
      purposeDirty.current = dirty;
      onDirty(dirty || documentDirty.current || annotationDirty.current);
    },
    [onDirty]
  );
  const [annotationEpoch, setAnnotationEpoch] = useState(0);
  const reportDocumentDirty = useCallback(
    (dirty: boolean) => {
      documentDirty.current = dirty;
      onDirty(dirty || annotationDirty.current || purposeDirty.current);
    },
    [onDirty]
  );
  const reportAnnotationDirty = useCallback(
    (dirty: boolean) => {
      annotationDirty.current = dirty;
      onDirty(dirty || documentDirty.current || purposeDirty.current);
    },
    [onDirty]
  );
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  useEffect(() => {
    if (!id) return;
    let active = true;
    setLoading(true);
    setError("");
    void Promise.all([
      scoped<Document>(session, "get", { document_id: id, revision: null }),
      scoped<Revision[]>(session, "history", { document_id: id, offset: 0 }),
    ])
      .then(([doc, versions]) => {
        if (!active) return;
        setBase(doc);
        onRead?.(doc);
        setForm({
          document_id: doc.document_id,
          expected_revision: doc.revision,
          title: doc.title,
          kind: doc.kind,
          status: doc.status,
          body: doc.body,
          source: doc.source,
          idempotency_key: crypto.randomUUID(),
        });
        setHistory(versions);
        setHistoryMore(versions.length === 100);
        setDiff(null);
        reportDocumentDirty(false);
      })
      .catch((error) => {
        if (active) setError(errorText(error));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [session, id, reload, reportDocumentDirty, onRead]);

  function edit(patch: Partial<Change>) {
    const next = {
      ...form,
      ...patch,
      idempotency_key: crypto.randomUUID(),
    };
    setForm(next);
    reportDocumentDirty(!persistDraft(next));
  }
  async function act(operation: () => Promise<void>) {
    setBusy(true);
    onBusy(true);
    setError("");
    try {
      await operation();
    } catch (error) {
      if (mounted.current) toast.error(errorText(error));
    } finally {
      onBusy(false);
      if (mounted.current) setBusy(false);
    }
  }
  function closeEditor() {
    if (busy) return;
    guard(() => {
      if (base)
        setForm({
          document_id: base.document_id,
          expected_revision: base.revision,
          title: base.title,
          kind: base.kind,
          status: base.status,
          body: base.body,
          source: base.source,
          idempotency_key: crypto.randomUUID(),
        });
      setEditing(false);
      setError("");
      reportDocumentDirty(false);
      if (routeEditing !== undefined) onCancel?.();
      else if (!base) onCancel?.();
    });
  }
  if (loading)
    return (
      <section className="plan-editor plan-loading" aria-busy="true">
        <p role="status">{w("读取正文与修订记录…")}</p>
        <div className="plan-placeholder" />
      </section>
    );
  if (id && !base)
    return (
      <section className="plan-editor">
        <Hint error>{error}</Hint>
        <Button variant="outline" onClick={() => setReload((n) => n + 1)}>
          {w("重新读取")}
        </Button>
      </section>
    );
  return (
    <section
      className="flex min-w-0 flex-col gap-2"
      aria-label={editing ? w("文档编辑器") : w("计划正文")}
    >
      {base && (
        <>
          <div className="plan-row plan-spread">
            <h2>{base.title}</h2>
            <span className="plan-muted">
              {getKinds()[base.kind]} · {getStatuses()[base.status]}
            </span>
          </div>
          <p className="text-muted-foreground text-xs">
            {base.review_state === "reviewed"
              ? w("此修订 r{0} 已人工确认", [base.revision])
              : base.reviewed_revision
                ? w("最后人工确认 r{0}；当前内容有未审阅改动", [
                    base.reviewed_revision,
                  ])
                : w("尚无可核验的人工确认记录")}
          </p>
        </>
      )}
      {editing && (
        <EditorContainer
          open
          title={base ? w("编辑计划") : w("新建计划")}
          description={w(
            "编辑 Markdown 正文并保存为新修订。关闭前会保护未保存的修改。"
          )}
          busy={busy}
          className="sm:max-w-5xl"
          footer={
            <>
              {error && (
                <Hint error>
                  {error}
                  {w("。输入已保留；冲突后可重新读取再整理。")}
                </Hint>
              )}
              <div className="plan-row" role="group" aria-label={w("编辑操作")}>
                <Button
                  type="submit"
                  form={formId}
                  size="sm"
                  disabled={busy || !form.title.trim() || !form.document_id}
                >
                  <Save size={16} aria-hidden="true" />
                  {busy ? w("保存中…") : w("保存修订")}
                </Button>
                <Button
                  size="sm"
                  variant="outline"
                  disabled={busy}
                  onClick={closeEditor}
                >
                  {w("返回阅读")}
                </Button>
                {base && (
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={busy}
                    onClick={() => guard(() => setReload((n) => n + 1))}
                  >
                    {w("重新读取")}
                  </Button>
                )}
                <DetailDialog
                  title={w("预览修改")}
                  description={w("查看尚未保存的 Markdown 内容。")}
                  busy={busy}
                >
                  <MarkdownContent body={form.body} />
                </DetailDialog>
                <DetailDialog
                  title={w("预览 Mermaid 图形")}
                  description={w("查看编辑区图源，不修改已保存计划。")}
                  busy={busy}
                >
                  <MermaidPreview
                    body={form.body}
                    label={w("尚未保存的修改")}
                  />
                </DetailDialog>
              </div>
            </>
          }
          onOpenChange={(open) => {
            if (!open) closeEditor();
          }}
        >
          <form
            id={formId}
            onSubmit={(e) => {
              e.preventDefault();
              if (!/^[A-Za-z0-9_-]{1,80}$/.test(form.document_id)) {
                setError(w("文档 ID 需要 1–80 个字母、数字、下划线或连字符。"));
                return;
              }
              void act(async () => {
                await scoped(session, "save", { change: form });
                toast.success(w("资料修订已保存"));
                if (mounted.current) {
                  if (projectKey) {
                    removeDraft(
                      localStorage,
                      projectKey,
                      id ?? "new-document",
                      draftId.current,
                      draftRevision.current
                    );
                    if (restoredDraft.current)
                      removeDraft(
                        localStorage,
                        projectKey,
                        id ?? "new-document",
                        restoredDraft.current.id,
                        restoredDraft.current.revision
                      );
                  }
                  reportDocumentDirty(false);
                  onBusy(false);
                  onSaved(form.document_id);
                }
              });
            }}
          >
            {(draftNotice || drafts.length > 0) && (
              <div className="mb-3 grid gap-2 rounded-md border p-3">
                <p role="status" className="text-muted-foreground text-sm">
                  {draftNotice ||
                    w("发现未提交的本机草稿。恢复不会提交到项目库。")}
                </p>
                {drafts.map((draft) => (
                  <div
                    key={draft.id}
                    className="flex flex-wrap items-center gap-2"
                  >
                    <span className="text-sm">
                      {formatWorkspaceDate(draft.saved)} {w("· 基于 r")}
                      {draft.base}
                      {base && base.revision !== draft.base
                        ? w(" · 与当前版本不同")
                        : ""}
                    </span>
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      onClick={() => {
                        restoredDraft.current = {
                          id: draft.id,
                          revision: draft.revision,
                        };
                        draftId.current = crypto.randomUUID();
                        draftRevision.current = 0;
                        setForm({
                          ...draft.value,
                          idempotency_key: crypto.randomUUID(),
                        });
                        reportDocumentDirty(true);
                        persistDraft(draft.value);
                        setDrafts([]);
                      }}
                    >
                      {w("恢复此草稿")}
                    </Button>
                    <Button
                      type="button"
                      size="sm"
                      variant="ghost"
                      onClick={() => {
                        if (
                          projectKey &&
                          removeDraft(
                            localStorage,
                            projectKey,
                            id ?? "new-document",
                            draft.id
                          )
                        )
                          setDrafts((current) =>
                            current.filter((item) => item.id !== draft.id)
                          );
                      }}
                    >
                      {w("删除草稿")}
                    </Button>
                  </div>
                ))}
                {form.expected_revision !== (base?.revision ?? 0) && (
                  <div className="grid gap-2">
                    <p className="text-destructive text-sm">
                      {w(
                        "草稿基线已变化。比较后整理内容，保存仍受版本检查保护。"
                      )}
                    </p>
                    <DetailDialog
                      title={w("比较草稿与当前正文")}
                      description={w(
                        "左侧为当前正文，右侧为本机草稿。不会自动合并或保存。"
                      )}
                      busy={busy}
                    >
                      <div className="grid gap-3 md:grid-cols-2">
                        <div>
                          <h3>
                            {w("当前 r")}
                            {base?.revision}
                          </h3>
                          <MarkdownContent body={base?.body ?? ""} />
                        </div>
                        <div>
                          <h3>{w("本机草稿")}</h3>
                          <MarkdownContent body={form.body} />
                        </div>
                      </div>
                    </DetailDialog>
                    <Button
                      type="button"
                      variant="outline"
                      onClick={() =>
                        void act(async () => {
                          await navigator.clipboard.writeText(form.body);
                          setDraftNotice(
                            w("草稿正文已复制；可重新读取当前版本后合并。")
                          );
                        })
                      }
                    >
                      {w("复制草稿正文")}
                    </Button>
                  </div>
                )}
              </div>
            )}
            <FormFieldset disabled={busy} className="plan-form">
              <div className="plan-row plan-spread">
                <h2>{base ? w("编辑文档") : w("新建文档")}</h2>
                <span className="plan-muted">
                  {base ? w("当前修订 r{0}", [base.revision]) : w("尚未保存")}
                </span>
              </div>
              <Label className="plan-field-wide">
                {w("标题")}
                <Input
                  required
                  value={form.title}
                  onChange={(e) => edit({ title: e.target.value })}
                />
              </Label>
              <div className="plan-fields">
                <Label>
                  {w("类型")}
                  <FormSelect
                    aria-label={w("类型")}
                    value={form.kind}
                    disabled={!!base || busy}
                    onValueChange={(value) => edit({ kind: value })}
                  >
                    {Object.entries(getKinds()).map(([id, name]) => (
                      <Choice key={id} value={id}>
                        {name}
                      </Choice>
                    ))}
                  </FormSelect>
                </Label>
                <Label>
                  {w("状态")}
                  <FormSelect
                    aria-label={w("状态")}
                    value={form.status}
                    onValueChange={(value) => edit({ status: value })}
                  >
                    {Object.entries(getStatuses()).map(([id, name]) => (
                      <Choice key={id} value={id}>
                        {name}
                      </Choice>
                    ))}
                  </FormSelect>
                </Label>
              </div>
              <DetailDialog
                title={w("文档标识与来源")}
                description={w("ID 用于 Agent 和关系引用，创建后不可修改。")}
                busy={busy}
              >
                <Label>
                  {w("稳定 ID")}
                  <Input
                    form={formId}
                    required
                    value={form.document_id}
                    disabled={!!base || busy}
                    pattern="[A-Za-z0-9_-]{1,80}"
                    onChange={(e) => edit({ document_id: e.target.value })}
                  />
                </Label>
                {form.source && (
                  <p className="plan-muted plan-break">
                    {w("来源记录：")}
                    {form.source}
                    {w("（不会自动同步）")}
                  </p>
                )}
              </DetailDialog>
              <Label>
                {w("Markdown 正文")}
                <Textarea
                  ref={editor}
                  className="plan-markdown"
                  value={form.body}
                  onChange={(e) => edit({ body: e.target.value })}
                  spellCheck={false}
                />
              </Label>
            </FormFieldset>
          </form>
        </EditorContainer>
      )}
      {error && !editing && (
        <div role="alert" className="plan-error">
          <p>{error}</p>
          <p>
            {w(
              "修订冲突时，先复制未保存内容，再重新读取当前修订并整理后保存。"
            )}
          </p>
        </div>
      )}
      {!editing && (
        <div
          className="plan-page-header flex flex-wrap items-center gap-1 border-y py-1.5 sm:gap-1.5 [&>[data-slot=button]]:h-7 [&>[data-slot=button]]:min-h-7 [&>[data-slot=button]]:px-2 [&>[data-slot=button]]:text-xs"
          role="group"
          aria-label={w("文档操作")}
        >
          {base && (
            <Annotations
              key={annotationEpoch}
              session={session}
              source={base}
              reader={reader}
              controller={annotations.controller}
              onThreadsChange={annotations.setThreads}
              disabled={busy || editing}
              onBusy={onBusy}
              onDirty={reportAnnotationDirty}
              guard={guard}
            />
          )}
          <Button
            size="sm"
            disabled={busy}
            onClick={() => {
              const begin = () => {
                setAnnotationEpoch((n) => n + 1);
                if (onEdit) onEdit();
                else setEditing(true);
              };
              if (annotationDirty.current || purposeDirty.current) guard(begin);
              else begin();
            }}
          >
            <Pencil size={16} aria-hidden="true" />
            {w("编辑计划")}
          </Button>
          {base && (
            <Button
              variant="outline"
              size="sm"
              type="button"
              disabled={busy}
              onClick={() => guard(() => setReload((n) => n + 1))}
            >
              {w("重新读取")}
            </Button>
          )}
          <DetailDialog
            title={<>{w("查看 Mermaid 图形")}</>}
            description={w("查看当前选择的图源、历史正文与修订。")}
            busy={busy}
          >
            <MermaidPreview
              body={form.body}
              label={
                !editing && base
                  ? w("正文 r{0}", [base.revision])
                  : base
                    ? w("编辑区内容（基于 r{0}，尚未保存为新修订）", [
                        base.revision,
                      ])
                    : w("尚未保存的编辑区内容")
              }
            />
          </DetailDialog>
          {!editing && base && (
            <RetrievalPurposeEditor
              key={JSON.stringify([session, base.document_id, base.revision])}
              session={session}
              document={base}
              disabled={busy}
              onBusy={(next) => {
                setBusy(next);
                onBusy(next);
              }}
              onDirty={reportPurposeDirty}
            />
          )}
          {!editing && base && (
            <DetailHoverCard
              title={w("文档信息")}
              description={w("查看文档标识、修订和来源。")}
              busy={busy}
            >
              <p className="plan-break">
                ID：{base.document_id} {w("· 修订 r")}
                {base.revision}
              </p>
              {base.source && (
                <p className="plan-break">
                  {w("来源记录：")}
                  {base.source}
                  {w("。当前内容以库内 r")}
                  {base.revision} {w("为准，来源文件不会自动同步。")}
                </p>
              )}
            </DetailHoverCard>
          )}
          {base && (
            <DetailDialog
              title={w("修订历史")}
              description={w(
                "查看历史修订、比较变化，并选择是否将旧内容带入草稿。"
              )}
              open={historyOpen}
              onOpenChange={setHistoryOpen}
              busy={busy}
              className="sm:max-w-4xl"
              footer={
                diff && (
                  <Button
                    variant="outline"
                    disabled={busy}
                    onClick={() =>
                      guard(() => {
                        setEditing(true);
                        edit({
                          title: diff.before.title,
                          body: diff.before.body,
                          status: "draft",
                        });
                        setHistoryOpen(false);
                      })
                    }
                  >
                    {w("将旧版内容带入草稿")}
                  </Button>
                )
              }
            >
              <div className="plan-row">
                <Button
                  variant="outline"
                  disabled={busy}
                  onClick={() =>
                    void act(async () => {
                      await navigator.clipboard.writeText(base.citation.uri);
                      setCopied(true);
                      toast.success(w("引用已复制"));
                    })
                  }
                >
                  <Copy size={14} aria-hidden="true" />
                  {copied ? w("引用已复制") : w("复制引用")}
                </Button>
              </div>
              <p className="plan-muted plan-break">{base.citation.uri}</p>
              {error && <Hint error>{error}</Hint>}
              {busy && <p role="status">{w("正在读取修订…")}</p>}
              <SearchCombobox
                label={w("选择历史修订")}
                value={diff ? String(diff.before.revision) : ""}
                placeholder={w("搜索并选择修订")}
                disabled={busy}
                groups={[
                  {
                    label: w("历史修订"),
                    items: history.map((v) => ({
                      value: String(v.revision),
                      label: `r${v.revision} · ${getStatuses()[v.status]}`,
                      detail: formatWorkspaceDate(v.created_at * 1000),
                    })),
                  },
                ]}
                onValueChange={(revision) =>
                  void act(async () =>
                    setDiff(
                      await scoped(session, "diff", {
                        document_id: id,
                        before: Number(revision),
                        after: base.revision,
                      })
                    )
                  )
                }
              />
              {historyMore && (
                <Button
                  variant="outline"
                  disabled={busy}
                  onClick={() =>
                    void act(async () => {
                      const next = await scoped<Revision[]>(
                        session,
                        "history",
                        {
                          document_id: id,
                          offset: history.length,
                        }
                      );
                      setHistory((previous) => [...previous, ...next]);
                      setHistoryMore(next.length === 100);
                    })
                  }
                >
                  {w("更多修订")}
                </Button>
              )}
              {diff && onOpenCompare && (
                <Button
                  variant="outline"
                  onClick={() =>
                    onOpenCompare(diff.before.revision, diff.after.revision)
                  }
                >
                  {w("打开完整修订比较 r")}
                  {diff.before.revision} → r{diff.after.revision}
                </Button>
              )}
              {diff && !onOpenCompare && (
                <div className="plan-form">
                  {onOpenRevision && (
                    <Button
                      variant="outline"
                      onClick={() => onOpenRevision(diff.before.revision)}
                    >
                      {w("阅读固定修订 r")}
                      {diff.before.revision}
                    </Button>
                  )}
                  <h3>
                    r{diff.before.revision} {w("与 r")}
                    {diff.after.revision} {w("的差异")}
                  </h3>
                  <p>
                    {w("标题：")}
                    {diff.before.title} → {diff.after.title}
                    <br />
                    {w("状态：")}
                    {getStatuses()[diff.before.status]} →{" "}
                    {getStatuses()[diff.after.status]}
                  </p>
                  <p className="plan-muted">
                    {w("共同前缀")}
                    {diff.common_prefix_lines} {w("行，共同后缀")}{" "}
                    {diff.common_suffix_lines} {w("行。显示中间变化块。")}
                  </p>
                  {diff.removed.length || diff.added.length ? (
                    <div className="plan-columns">
                      <div>
                        <h4>{w("旧版变化块")}</h4>
                        <pre className="plan-diff plan-removed">
                          {diff.removed.join("") || w("（空）")}
                        </pre>
                      </div>
                      <div>
                        <h4>{w("当前变化块")}</h4>
                        <pre className="plan-diff plan-added">
                          {diff.added.join("") || w("（空）")}
                        </pre>
                      </div>
                    </div>
                  ) : (
                    <p>{w("正文相同。")}</p>
                  )}
                  <DetailDialog
                    title={<>{w("查看完整旧版正文")}</>}
                    description={w("查看当前选择的图源、历史正文与修订。")}
                    busy={busy}
                  >
                    <MermaidPreview
                      body={diff.before.body}
                      label={w("历史正文 r{0}", [diff.before.revision])}
                    />
                    <MarkdownContent body={diff.before.body} />
                  </DetailDialog>
                </div>
              )}
            </DetailDialog>
          )}
        </div>
      )}
      {base && !editing && (
        <p role="status" className="text-muted-foreground text-xs">
          {readingNotice}
        </p>
      )}
      {base && !editing && (
        <ReadingLayout
          key={id}
          scope={projectKey ?? session}
          object={id ?? "new-document"}
          body={base.body}
          reader={reader}
        >
          <MarkdownContent
            body={base.body}
            selectable
            annotations={annotations.threads}
            onAnnotationOpen={annotations.openThread}
          />
        </ReadingLayout>
      )}
    </section>
  );
}
