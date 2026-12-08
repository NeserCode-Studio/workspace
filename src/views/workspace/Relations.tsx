import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { toast } from "sonner";
import { IconAction } from "./feedback";
import { RefreshCw, FilePenLine } from "lucide-react";
import { useTableLayout } from "./TableLayout";
import TablePager from "./TablePager";
import { usePageQuery } from "./usePageQuery";
import {
  Table,
  TableHeader,
  TableRow,
  TableHead,
  TableBody,
  TableCell,
} from "@/components/ui/table";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import {
  FormFieldset,
  Choice,
  FormSelect,
  FormCheckbox,
  SearchCombobox,
  DetailDialog,
  ActionDialog,
} from "./controls";
import { useEffect, useRef, useState, useId } from "react";
import { useParams } from "react-router";
import {
  draftList,
  saveDraft,
  removeDraft,
  type LocalDraft,
} from "@/lib/route-state";
import {
  errorText,
  getRelationKinds,
  scoped,
  type Relation,
  type Summary,
} from "@/lib/plan-api";

interface RelationDraft {
  relation_id: string | null;
  expected_revision: number;
  source: string;
  target: string;
  kind: string;
  active: boolean;
}
function isRelationDraft(value: unknown): value is RelationDraft {
  if (!value || typeof value !== "object") return false;
  const draft = value as RelationDraft;
  return (
    (draft.relation_id === null || typeof draft.relation_id === "string") &&
    Number.isSafeInteger(draft.expected_revision) &&
    draft.expected_revision >= 0 &&
    typeof draft.source === "string" &&
    typeof draft.target === "string" &&
    typeof draft.active === "boolean" &&
    Object.prototype.hasOwnProperty.call(getRelationKinds(), draft.kind)
  );
}

export default function Relations({
  session,
  onBusy,
  onDirty,
  guard,
}: {
  session: string;
  onBusy: (busy: boolean) => void;
  onDirty: (dirty: boolean) => void;
  guard: (action: () => void) => void;
}) {
  const w = useWorkspaceI18n();
  const formId = useId();
  const { projectKey } = useParams();
  const [page, setPage] = usePageQuery();
  const layout = useTableLayout(projectKey ?? session, "relations", [
    { id: "source", label: w("来源"), width: 240 },
    { id: "kind", label: w("关系"), width: 120 },
    { id: "target", label: w("目标"), width: 240 },
    { id: "state", label: w("状态"), width: 100 },
    { id: "action", label: w("操作"), width: 80 },
  ]);
  const draftId = useRef<string>(crypto.randomUUID());
  const draftRevision = useRef(0);
  const restoredDraft = useRef<LocalDraft<RelationDraft> | null>(null);
  const [drafts, setDrafts] = useState<LocalDraft<RelationDraft>[]>([]);
  const [draftNotice, setDraftNotice] = useState("");
  const [rows, setRows] = useState<Relation[] | null>(null);
  const currentPage = Math.min(
    page,
    Math.max(0, Math.ceil((rows?.length ?? 0) / 30) - 1)
  );
  const [docs, setDocs] = useState<Summary[]>([]);
  const [selected, setSelected] = useState<Relation | null>(null);
  const [source, setSource] = useState("");
  const [target, setTarget] = useState("");
  const [kind, setKind] = useState("depends_on");
  const [active, setActive] = useState(true);
  const [versions, setVersions] = useState<Relation[]>([]);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const [key, setKey] = useState(crypto.randomUUID());
  const [editorOpen, setEditorOpen] = useState(false);
  const [dirty, setDirty] = useState(false);
  const activeOperation = useRef(false);
  useEffect(() => {
    if (projectKey)
      setDrafts(
        draftList(localStorage, projectKey, "relation-editor", isRelationDraft)
      );
  }, [projectKey]);
  useEffect(() => {
    if (!dirty || !projectKey) return;
    const stored = saveDraft(localStorage, projectKey, "relation-editor", {
      id: draftId.current,
      base: selected?.revision ?? 0,
      revision: draftRevision.current + 1,
      saved: Date.now(),
      value: {
        relation_id: selected?.relation_id ?? null,
        expected_revision: selected?.revision ?? 0,
        source,
        target,
        kind,
        active,
      },
    });
    if (stored) draftRevision.current++;
    onDirty(!stored);
    setDraftNotice(
      stored
        ? w("关系草稿已保存到本机，尚未提交。")
        : w("关系草稿保存失败，请保留当前输入。")
    );
  }, [dirty, projectKey, selected, source, target, kind, active, onDirty, w]);
  useEffect(() => {
    let live = true;
    setError("");
    void Promise.all([
      scoped<Relation[]>(session, "relations"),
      scoped<Summary[]>(session, "list", { offset: 0, limit: 200 }),
    ])
      .then(([rows, docs]) => {
        if (live) {
          setRows(rows);
          setDocs(docs);
        }
      })
      .catch((error) => {
        if (live) setError(errorText(error));
      });
    return () => {
      live = false;
    };
  }, [session, refresh]);
  async function act(operation: () => Promise<void>) {
    if (activeOperation.current) return;
    activeOperation.current = true;
    setBusy(true);
    onBusy(true);
    setError("");
    try {
      await operation();
    } catch (e) {
      toast.error(errorText(e));
    } finally {
      activeOperation.current = false;
      setBusy(false);
      onBusy(false);
    }
  }
  function reset() {
    setDirty(false);
    setSelected(null);
    setSource("");
    setTarget("");
    setKind("depends_on");
    setActive(true);
    setVersions([]);
    setKey(crypto.randomUUID());
    onDirty(false);
    draftId.current = crypto.randomUUID();
    draftRevision.current = 0;
    restoredDraft.current = null;
    if (projectKey)
      setDrafts(
        draftList(localStorage, projectKey, "relation-editor", isRelationDraft)
      );
  }
  function changed() {
    setDirty(true);
    setKey(crypto.randomUUID());
    onDirty(true);
  }
  return (
    <section className="plan-section">
      <div className="plan-row plan-spread">
        <div className="plan-title">
          <h2>{w("实体关系")}</h2>
          <Hint>
            {w("依赖与包含关系在保存时检查环路。停用关系保留全部历史。")}
          </Hint>
          {draftNotice && <Hint>{draftNotice}</Hint>}
        </div>
        <div className="plan-row">
          <Button
            variant="outline"
            disabled={busy}
            onClick={() => {
              setError("");
              setEditorOpen(true);
            }}
          >
            {dirty
              ? w("继续编辑关系草稿")
              : selected
                ? w("编辑关系")
                : w("建立关系")}
          </Button>
        </div>
      </div>
      <div className="plan-table-toolbar">
        <span className="text-muted-foreground mr-auto text-xs">
          {rows?.length ?? 0} {w("条关系")}
        </span>
        {error && <Hint error>{error}</Hint>}
        <IconAction
          label={w("刷新关系")}
          disabled={busy}
          onClick={() => setRefresh((n) => n + 1)}
        >
          <RefreshCw />
        </IconAction>
        {layout.controls}
        <TablePager
          jump={{
            current: currentPage + 1,
            total: Math.ceil((rows?.length ?? 0) / 30),
            disabled: busy,
            onJump: (page) => setPage(page - 1),
          }}
          label={`${currentPage + 1}/${Math.max(1, Math.ceil((rows?.length ?? 0) / 30))}`}
          previous={() => setPage(Math.max(0, currentPage - 1))}
          next={() => setPage(currentPage + 1)}
          previousDisabled={busy || currentPage === 0}
          nextDisabled={busy || (currentPage + 1) * 30 >= (rows?.length ?? 0)}
        />
      </div>
      {!!drafts.length && (
        <DetailDialog
          title={w("本机关系草稿 · {0}", [drafts.length])}
          description={w("恢复只回填表单，保存前仍需校验当前关系版本。")}
          busy={busy}
        >
          {drafts.map((draft) => {
            const current = rows?.find(
              (row) => row.relation_id === draft.value.relation_id
            );
            const stale =
              !!draft.value.relation_id && current?.revision !== draft.base;
            return (
              <div key={draft.id} className="grid gap-2 border-b pb-2">
                <p>
                  {draft.value.source || w("未选来源")} →{" "}
                  {draft.value.target || w("未选目标")} ·{" "}
                  {getRelationKinds()[draft.value.kind]} · r{draft.base}
                  {stale ? w("（基线变化）") : ""}
                </p>
                <div className="flex gap-2">
                  <Button
                    size="sm"
                    disabled={stale || !rows}
                    onClick={() =>
                      guard(() => {
                        restoredDraft.current = draft;
                        draftId.current = crypto.randomUUID();
                        draftRevision.current = 0;
                        setSelected(current ?? null);
                        setSource(draft.value.source);
                        setTarget(draft.value.target);
                        setKind(draft.value.kind);
                        setActive(draft.value.active);
                        changed();
                        setEditorOpen(true);
                        setDrafts([]);
                      })
                    }
                  >
                    {w("恢复")}
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() =>
                      void act(async () => {
                        await navigator.clipboard.writeText(
                          JSON.stringify(draft.value, null, 2)
                        );
                        setDraftNotice(
                          w("关系草稿已复制，可按当前版本重新整理。")
                        );
                      })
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
                          "relation-editor",
                          draft.id,
                          draft.revision
                        )
                      )
                        setDrafts((old) =>
                          old.filter((item) => item.id !== draft.id)
                        );
                    }}
                  >
                    {w("删除")}
                  </Button>
                </div>
              </div>
            );
          })}
        </DetailDialog>
      )}
      {!rows && !error && <p role="status">{w("读取关系…")}</p>}
      {rows?.length === 0 && (
        <p className="plan-empty">
          {w(
            "尚无关系。在知识中建立模块、任务等实体后，使用“建立关系”连接它们。"
          )}
        </p>
      )}
      {!!rows?.length && (
        <div className="min-w-0">
          <Table style={layout.style}>
            {layout.colgroup}
            <TableHeader>
              <TableRow>
                <TableHead>{w("来源")}</TableHead>
                <TableHead>{w("关系")}</TableHead>
                <TableHead>{w("目标")}</TableHead>
                <TableHead>{w("状态")}</TableHead>
                <TableHead>{w("操作")}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {rows
                .slice(currentPage * 30, (currentPage + 1) * 30)
                .map((row) => (
                  <TableRow key={row.relation_id}>
                    <TableCell>{row.source_id}</TableCell>
                    <TableCell>{getRelationKinds()[row.kind]}</TableCell>
                    <TableCell>{row.target_id}</TableCell>
                    <TableCell>
                      {row.active ? w("生效") : w("停用")} r{row.revision}
                    </TableCell>
                    <TableCell className="px-0">
                      <IconAction
                        label={w("编辑与历史")}
                        disabled={busy}
                        onClick={() =>
                          guard(() => {
                            setEditorOpen(true);
                            void act(async () => {
                              setSelected(row);
                              setSource(row.source_id);
                              setTarget(row.target_id);
                              setKind(row.kind);
                              setActive(row.active);
                              setVersions([]);
                              setDirty(false);
                              setKey(crypto.randomUUID());
                              onDirty(false);
                              setVersions(
                                await scoped<Relation[]>(
                                  session,
                                  "relation_history",
                                  { relation_id: row.relation_id }
                                )
                              );
                            });
                          })
                        }
                      >
                        <FilePenLine />
                      </IconAction>
                    </TableCell>
                  </TableRow>
                ))}
            </TableBody>
          </Table>
        </div>
      )}
      {dirty && (
        <p className="plan-muted">
          {w("有未保存的关系草稿，可重新打开继续编辑。")}
        </p>
      )}
      <ActionDialog
        open={editorOpen}
        onOpenChange={setEditorOpen}
        title={
          selected ? w("修改关系 · {0}", [selected.relation_id]) : w("建立关系")
        }
        footer={
          <div className="plan-row">
            <Button
              variant="default"
              disabled={busy || !source.trim() || !target.trim()}
              type="submit"
              form={formId}
            >
              {busy ? w("正在处理…") : w("保存关系修订")}
            </Button>
            <Button
              variant="outline"
              type="button"
              disabled={busy}
              onClick={() => guard(reset)}
            >
              {w("清空表单")}
            </Button>
          </div>
        }
        description={w(
          "选择来源、目标与关系类型，保存为新的关系修订。关闭弹窗会保留本页输入。"
        )}
        busy={busy}
        className="sm:max-w-3xl"
      >
        <form
          id={formId}
          className="plan-form"
          onSubmit={(e) => {
            e.preventDefault();
            void act(async () => {
              await scoped(session, "save_relation", {
                change: {
                  relation_id: selected?.relation_id ?? `rel-${key}`,
                  expected_revision: selected?.revision ?? 0,
                  source_id: source,
                  target_id: target,
                  kind,
                  active,
                  idempotency_key: key,
                },
              });
              if (projectKey) {
                removeDraft(
                  localStorage,
                  projectKey,
                  "relation-editor",
                  draftId.current,
                  draftRevision.current
                );
                if (restoredDraft.current)
                  removeDraft(
                    localStorage,
                    projectKey,
                    "relation-editor",
                    restoredDraft.current.id,
                    restoredDraft.current.revision
                  );
              }
              reset();
              toast.success(w("关系修订已保存"));
              setEditorOpen(false);
              setRefresh((n) => n + 1);
            });
          }}
        >
          <FormFieldset disabled={busy} className="plan-form">
            <legend>
              {selected ? w("修改 {0}", [selected.relation_id]) : w("建立关系")}
            </legend>
            <div className="plan-fields">
              <Label>
                {w("来源 ID")}
                <SearchCombobox
                  label={w("来源 ID")}
                  placeholder={w("搜索或输入来源 ID")}
                  searchPlaceholder={w("搜索标题或输入实体 ID…")}
                  allowCustomValue
                  groups={[
                    {
                      label: w("项目实体"),
                      items: docs.map((doc) => ({
                        value: doc.document_id,
                        label: doc.title,
                        detail: doc.document_id,
                      })),
                    },
                  ]}
                  value={source}
                  onValueChange={(value) => {
                    setSource(value);
                    changed();
                  }}
                />
              </Label>
              <Label>
                {w("目标 ID")}
                <SearchCombobox
                  label={w("目标 ID")}
                  placeholder={w("搜索或输入目标 ID")}
                  searchPlaceholder={w("搜索标题或输入实体 ID…")}
                  allowCustomValue
                  groups={[
                    {
                      label: w("项目实体"),
                      items: docs.map((doc) => ({
                        value: doc.document_id,
                        label: doc.title,
                        detail: doc.document_id,
                      })),
                    },
                  ]}
                  value={target}
                  onValueChange={(value) => {
                    setTarget(value);
                    changed();
                  }}
                />
              </Label>
            </div>
            <Label>
              {w("关系")}
              <FormSelect
                aria-label={w("关系")}
                value={kind}
                onValueChange={(value) => {
                  setKind(value);
                  changed();
                }}
              >
                {Object.entries(getRelationKinds()).map(([id, label]) => (
                  <Choice key={id} value={id}>
                    {label}
                  </Choice>
                ))}
              </FormSelect>
            </Label>
            <Label className="plan-check">
              <FormCheckbox
                checked={active}
                onCheckedChange={(checked) => {
                  setActive(checked === true);
                  changed();
                }}
              />
              {w("关系生效")}
            </Label>
            <p className="plan-muted">
              {w("可搜索前 200 个实体，或手动指定其他已存在的实体 ID。")}
            </p>
          </FormFieldset>
        </form>
        {error && (
          <Hint error>
            {error}
            {w("。输入已保留。")}
          </Hint>
        )}
        {busy && <p role="status">{w("正在处理关系…")}</p>}
        {!!versions.length && (
          <DetailDialog
            title={<>{w("关系历史（最近 100 条）")}</>}
            description={w("查看当前关系的历史修订。")}
            busy={busy}
          >
            <ol className="plan-form">
              {versions.map((row) => (
                <li key={row.revision}>
                  r{row.revision}：{row.source_id}{" "}
                  {getRelationKinds()[row.kind]} {row.target_id}
                  {w("，")}
                  {row.active ? w("生效") : w("停用")}
                </li>
              ))}
            </ol>
          </DetailDialog>
        )}
      </ActionDialog>
    </section>
  );
}
