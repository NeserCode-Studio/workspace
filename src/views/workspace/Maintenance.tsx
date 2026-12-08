import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint } from "./feedback";
import { toast } from "sonner";
import { Label } from "@/components/ui/label";
import PathInput from "./PathInput";
import { Button } from "@/components/ui/button";
import { FormFieldset, FormCheckbox, DetailDialog } from "./controls";
import { useRef, useState } from "react";
import MarkdownContent from "./MarkdownContent";
import {
  errorText,
  request,
  scoped,
  getStatuses,
  type Audit,
  type Document,
  type Preview,
} from "@/lib/plan-api";

interface Props {
  session: string;
  projectId: string;
  onBusy: (busy: boolean) => void;
  onImported: (id: string) => void;
}

export default function Maintenance({
  session,
  projectId,
  onBusy,
  onImported,
}: Props) {
  const w = useWorkspaceI18n();
  const [path, setPath] = useState("");
  const [preview, setPreview] = useState<Preview | null>(null);
  const [confirmImport, setConfirmImport] = useState(false);
  const currentImport = preview?.current_document;
  const replacesImport =
    !!currentImport &&
    currentImport.citation.content_hash !== preview?.content_hash;
  const missingImportBasis = !!preview?.expected_revision && !currentImport;
  const protectedImport =
    replacesImport && !["draft", "proposed"].includes(currentImport.status);
  const [repository, setRepository] = useState("");
  const [replace, setReplace] = useState(false);
  const [output, setOutput] = useState("");
  const [snapshot, setSnapshot] = useState("");
  const [restoreOutput, setRestoreOutput] = useState("");
  const [audit, setAudit] = useState<Audit | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const notice = "";
  const setNotice = (value: string) => {
    if (value) toast.success(value);
  };
  const active = useRef(false);
  const feedback = (
    <>
      {error && <Hint error>{error}</Hint>}
      {notice && <Hint>{notice}</Hint>}
      {busy && <p role="status">{w("正在处理，请稍候…")}</p>}
    </>
  );
  function opened(open: boolean) {
    if (open) {
      setError("");
      setNotice("");
    }
  }
  async function act(operation: () => Promise<void>) {
    if (active.current) return;
    active.current = true;
    setBusy(true);
    onBusy(true);
    setError("");
    setNotice("");
    try {
      await operation();
    } catch (e) {
      toast.error(errorText(e));
    } finally {
      active.current = false;
      setBusy(false);
      onBusy(false);
    }
  }
  return (
    <section className="plan-section plan-form">
      <h2>{w("导入与维护")}</h2>
      <p className="plan-muted">
        {w("选择维护操作，在弹窗中填写路径并查看处理结果。")}
      </p>
      <div className="plan-row">
        <DetailDialog
          title={w("导入 Markdown")}
          footer={
            <>
              {feedback}
              {replacesImport && !protectedImport && (
                <Label className="plan-check">
                  <FormCheckbox
                    disabled={busy}
                    checked={confirmImport}
                    onCheckedChange={(checked) =>
                      setConfirmImport(checked === true)
                    }
                  />
                  {w("我已核对两份内容，替换库内 r")}
                  {currentImport.revision} {w("并生成新草稿修订")}
                </Label>
              )}
              {preview && (
                <Button
                  variant="default"
                  disabled={
                    busy ||
                    missingImportBasis ||
                    protectedImport ||
                    (replacesImport && !confirmImport)
                  }
                  onClick={() => {
                    if (
                      missingImportBasis ||
                      protectedImport ||
                      (replacesImport && !confirmImport)
                    )
                      return;
                    void act(async () => {
                      const doc = await scoped<Document>(session, "import", {
                        path,
                        expected_hash: preview.content_hash,
                        expected_revision: preview.expected_revision,
                        confirm_replace: replacesImport && confirmImport,
                      });
                      onImported(doc.document_id);
                    });
                  }}
                >
                  {replacesImport
                    ? w("替换为新草稿修订")
                    : currentImport
                      ? w("打开已有修订")
                      : w("导入为草稿")}
                </Button>
              )}
            </>
          }
          description={w(
            "文件作为导入来源，库内修订用于协作与检索；不会自动双向同步。"
          )}
          busy={busy}
          onOpenChange={(open) => {
            opened(open);
            setConfirmImport(false);
          }}
        >
          <FormFieldset disabled={busy} className="plan-form">
            <Label className="plan-field-wide">
              {w("文件绝对路径")}
              <PathInput
                mode="file"
                value={path}
                onValueChange={(value) => {
                  setPath(value);
                  setPreview(null);
                  setConfirmImport(false);
                }}
                placeholder={w("UTF-8 .md 文件，最大 256 KiB")}
              />
            </Label>
            <Button
              variant="outline"
              disabled={!path || busy}
              onClick={() =>
                void act(async () => {
                  setConfirmImport(false);
                  setPreview(null);
                  setPreview(await scoped(session, "preview_import", { path }));
                })
              }
            >
              {w("预览文件")}
            </Button>
            {preview && (
              <div className="plan-form">
                {missingImportBasis && (
                  <Hint error>
                    {w(
                      "当前服务未返回库内版本，请更新应用后重新预览，避免覆盖未核对的内容。"
                    )}
                  </Hint>
                )}
                <p className="plan-muted">
                  {w(
                    "相同正文直接打开已有修订；文件后续编辑不会自动更新计划库。"
                  )}
                </p>
                {protectedImport && (
                  <Hint>
                    {w(
                      "此计划已处于受保护状态，请通过计划变更提案审阅；不能直接重新导入覆盖。"
                    )}
                  </Hint>
                )}
                <div
                  className={
                    currentImport
                      ? "grid min-w-0 gap-3 lg:grid-cols-2"
                      : "min-w-0"
                  }
                >
                  {currentImport && (
                    <section
                      className="min-w-0 space-y-2"
                      aria-label={w("库内当前正文")}
                    >
                      <h3>
                        {w("库内 r")}
                        {currentImport.revision} ·{" "}
                        {getStatuses()[currentImport.status]}
                      </h3>
                      <p className="text-sm font-medium break-words">
                        {currentImport.title}
                      </p>
                      <MarkdownContent body={currentImport.body} />
                    </section>
                  )}
                  <section
                    className="min-w-0 space-y-2"
                    aria-label={w("文件待导入正文")}
                  >
                    <h3>
                      {w("文件内容 ·")}
                      {preview.title}
                    </h3>
                    <MarkdownContent body={preview.body} />
                  </section>
                </div>
              </div>
            )}
          </FormFieldset>
        </DetailDialog>
        <DetailDialog
          title={w("仓库绑定")}
          description={w("将当前项目关联到指定仓库，正文保存在 Vault。")}
          busy={busy}
          onOpenChange={opened}
        >
          <FormFieldset disabled={busy} className="plan-form">
            <Label className="plan-field-wide">
              {w("Git 仓库根目录")}
              <PathInput
                value={repository}
                onValueChange={setRepository}
                placeholder={w("粘贴仓库绝对路径")}
              />
            </Label>
            <p className="plan-muted">
              {w(
                "先在仓库忽略规则中加入 .agent/。这里只写轻量关联文件，正文仍保存在 Vault。"
              )}
            </p>
            <Label className="plan-check">
              <FormCheckbox
                checked={replace}
                onCheckedChange={(checked) => setReplace(checked === true)}
              />
              {w("替换该仓库现有的不同绑定")}
            </Label>
            <Button
              variant="outline"
              disabled={!repository || busy}
              onClick={() =>
                void act(async () => {
                  await scoped(session, "bind", {
                    repository,
                    replace_existing: replace,
                  });
                  setReplace(false);
                  setNotice(
                    w("绑定已保存。仓库移动后，在新根目录重新绑定即可。")
                  );
                })
              }
            >
              {w("保存绑定")}
            </Button>
          </FormFieldset>
          {feedback}
        </DetailDialog>
        <DetailDialog
          title={w("完整性检查")}
          description={w("核验数据库与正文修订，查看缺失、损坏和未引用文件。")}
          busy={busy}
          onOpenChange={opened}
        >
          <FormFieldset disabled={busy} className="plan-form">
            <Button
              variant="outline"
              onClick={() =>
                void act(async () => setAudit(await scoped(session, "audit")))
              }
            >
              {w("检查数据库与正文")}
            </Button>
            {audit && (
              <div>
                <p>
                  {audit.database_ok &&
                  !audit.missing.length &&
                  !audit.corrupt.length
                    ? w("完整性检查通过")
                    : w("检查发现问题")}
                  {w("，共核验")}
                  {audit.checked_revisions} {w("个修订。")}
                </p>
                <p>
                  {w("缺失")}
                  {audit.missing.length}
                  {w("，损坏")}
                  {audit.corrupt.length}
                  {w("，未引用正文")}
                  {audit.orphan_bodies.length}
                  {w("，临时文件")} {audit.temporary_files.length}
                  {w("。")}
                </p>
                {[
                  ...audit.missing,
                  ...audit.corrupt,
                  ...audit.orphan_bodies,
                  ...audit.temporary_files,
                ].length > 0 && (
                  <DetailDialog
                    title={<>{w("查看问题路径")}</>}
                    description={w("查看维护详情与通用 MCP 接入方式。")}
                    busy={busy}
                  >
                    <pre className="plan-diff">
                      {JSON.stringify(audit, null, 2)}
                    </pre>
                  </DetailDialog>
                )}
                <p className="plan-muted">
                  {w("检查不会自动删除或修复文件。")}
                </p>
              </div>
            )}
          </FormFieldset>
          {feedback}
        </DetailDialog>
        <DetailDialog
          title={w("创建备份")}
          description={w("将项目与全部正文修订保存到一个新的备份目录。")}
          busy={busy}
          onOpenChange={opened}
        >
          <FormFieldset disabled={busy} className="plan-form">
            <Label className="plan-field-wide">
              {w("新的备份目录")}
              <PathInput
                mode="new-directory"
                value={output}
                onValueChange={setOutput}
                placeholder={w("目标目录必须尚不存在")}
              />
            </Label>
            <Button
              variant="outline"
              disabled={!output || busy}
              onClick={() =>
                void act(async () => {
                  const result = await scoped<{ project_sequence: number }>(
                    session,
                    "backup",
                    { output }
                  );
                  setNotice(
                    w("备份完成，项目序列 {0}。目录：{1}", [
                      result.project_sequence,
                      output,
                    ])
                  );
                })
              }
            >
              {w("创建完整快照")}
            </Button>
          </FormFieldset>
          {feedback}
        </DetailDialog>
        <DetailDialog
          title={w("恢复到新目录")}
          description={w("校验指定备份，在新目录恢复独立 Vault。")}
          busy={busy}
          onOpenChange={opened}
        >
          <FormFieldset disabled={busy} className="plan-form">
            <p className="plan-muted">
              {w(
                "校验备份后创建独立 Vault。恢复完成后，从项目入口打开该目录。"
              )}
            </p>
            <Label className="plan-field-wide">
              {w("备份目录")}
              <PathInput value={snapshot} onValueChange={setSnapshot} />
            </Label>
            <Label className="plan-field-wide">
              {w("新的恢复目录")}
              <PathInput
                mode="new-directory"
                value={restoreOutput}
                onValueChange={setRestoreOutput}
                placeholder={w("目标目录必须尚不存在")}
              />
            </Label>
            <p>
              {w("恢复项目：")}
              {projectId}
            </p>
            <Button
              variant="outline"
              disabled={!snapshot || !restoreOutput || busy}
              onClick={() =>
                void act(async () => {
                  await request("restore", {
                    snapshot,
                    project_id: projectId,
                    output: restoreOutput,
                  });
                  setNotice(
                    w("恢复与校验已完成。切换项目后打开：{0}", [restoreOutput])
                  );
                })
              }
            >
              {w("恢复并校验")}
            </Button>
          </FormFieldset>
          {feedback}
        </DetailDialog>
        <DetailDialog
          title={<>{w("连接通用 MCP")}</>}
          description={w("查看维护详情与通用 MCP 接入方式。")}
          busy={busy}
        >
          <p className="plan-muted">
            {w(
              "独立运行 plan-mcp.exe，以 serve --vault <Vault 路径> --project"
            )}{" "}
            {projectId}{" "}
            {w(
              "启动只读 stdio 服务；加 --write 可提交草稿、任务执行与交接记录。"
            )}
          </p>
        </DetailDialog>
      </div>
    </section>
  );
}
