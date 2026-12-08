import { translateWorkspace as w } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Hint, IconAction } from "./feedback";
import { RefreshCw, ShieldOff } from "lucide-react";
import { useTableLayout } from "./TableLayout";
import TablePager from "./TablePager";
import { usePageQuery } from "./usePageQuery";
import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { projectCommand, service } from "@/lib/desktop-api";
import { errorText } from "@/lib/plan-api";
import { DetailDialog, FormCheckbox } from "./controls";

interface Policy {
  revision: number;
  config: {
    write_paused: boolean;
    document_limit: number;
    relation_limit: number;
    percentage: number;
    document_floor: number;
    relation_floor: number;
  };
  protections?: {
    document_id: string;
    revision: number;
    enabled: boolean;
    reason: string;
  }[];
}
interface Principal {
  principal_id: string;
  revision: number;
  enabled: boolean;
  operations: string[];
}
const getCategories = () => ({
  document: w("资料"),
  relation: w("关系"),
  task: w("任务"),
  annotation: w("批注"),
  proposal: w("提案"),
  handoff: w("交接"),
  index: w("索引"),
});
const getThresholds = () =>
  ({
    document_limit: w("资料数量阈值"),
    relation_limit: w("关系数量阈值"),
    percentage: w("项目占比阈值（%）"),
    document_floor: w("资料占比最少数量"),
    relation_floor: w("关系占比最少数量"),
  }) as const;

export default function PermissionsPage({
  projectKey,
  onBusy,
}: {
  projectKey: string;
  onBusy: (value: boolean) => void;
}) {
  const w = useWorkspaceI18n();
  const [policy, setPolicy] = useState<Policy | null>(null);
  const [principals, setPrincipals] = useState<Principal[]>([]);
  const [page, setPage] = usePageQuery();
  const [protectionPage, setProtectionPage] = usePageQuery("protectionPage");
  const currentPage = Math.min(
    page,
    Math.max(0, Math.ceil(principals.length / 20) - 1)
  );
  const protections = policy?.protections ?? [];
  const currentProtectionPage = Math.min(
    protectionPage,
    Math.max(0, Math.ceil(protections.length / 20) - 1)
  );
  const layout = useTableLayout(projectKey, "principals", [
    { id: "id", label: w("连接标识"), width: 240 },
    { id: "operations", label: w("操作范围"), width: 280 },
    { id: "state", label: w("状态"), width: 100 },
    { id: "action", label: w("操作"), width: 80 },
  ]);
  const protectionLayout = useTableLayout(projectKey, "protections", [
    { id: "id", label: w("资料 ID"), width: 240 },
    { id: "state", label: w("保护"), width: 100 },
    { id: "reason", label: w("原因"), width: 300 },
  ]);
  const [error, setError] = useState("");
  const setNotice = (value: string) => {
    if (value) toast.success(value);
  };
  const [busy, setBusy] = useState(false);
  const [epoch, setEpoch] = useState(0);
  const [operations, setOperations] = useState<string[]>([
    "document",
    "relation",
    "task",
    "annotation",
    "proposal",
    "handoff",
  ]);
  const [credential, setCredential] = useState<{
    credential_path: string;
    project_id: string;
  } | null>(null);
  const [target, setTarget] = useState("");
  const [reason, setReason] = useState("");
  const [pending, setPending] = useState<{
    title: string;
    description: string;
    run: () => Promise<unknown>;
  } | null>(null);
  const active = useRef(false);
  useEffect(() => {
    let live = true;
    setError("");
    void Promise.all([
      projectCommand<Policy>(projectKey, "policy"),
      service<Principal[]>("principals", { project_key: projectKey }),
    ])
      .then(([policy, principals]) => {
        if (live) {
          setPolicy(policy);
          setPrincipals(principals);
        }
      })
      .catch((e) => {
        if (live) setError(errorText(e));
      });
    return () => {
      live = false;
    };
  }, [projectKey, epoch]);
  async function execute() {
    if (!pending || active.current) return;
    active.current = true;
    setBusy(true);
    onBusy(true);
    setError("");
    setNotice("");
    try {
      await pending.run();
      setPending(null);
      setEpoch((v) => v + 1);
      setNotice(w("设置已生效；旧操作授权仍须通过当前策略和权限复核。"));
    } catch (e) {
      toast.error(errorText(e));
      setPending(null);
    } finally {
      active.current = false;
      setBusy(false);
      onBusy(false);
    }
  }
  return (
    <section className="grid gap-3">
      <header className="plan-title">
        <h1 className="text-xl font-semibold">{w("Agent 权限与保护")}</h1>
        <Hint>
          {w(
            "连接范围、项目策略、对象保护和单次授权共同生效。任务人工验收单独保留。"
          )}
        </Hint>
        {error && <Hint error>{error}</Hint>}
      </header>
      <div className="plan-table-toolbar">
        <DetailDialog
          title={w("创建 Agent 连接")}
          className="sm:max-w-xl"
          description={w(
            "仅授予勾选的操作类别。凭证使用当前用户保护存储，界面不会显示密钥。"
          )}
          busy={busy}
          footer={
            <Button
              disabled={busy}
              onClick={() =>
                setPending({
                  title: w("创建此范围的连接？"),
                  description: operations.length
                    ? w("允许：{0}。不会授予批准操作或人工验收权限。", [
                        operations
                          .map(
                            (id) =>
                              getCategories()[
                                id as keyof ReturnType<typeof getCategories>
                              ]
                          )
                          .join("、"),
                      ])
                    : w("创建只读连接。"),
                  run: async () =>
                    setCredential(
                      await service("issue_agent", {
                        project_key: projectKey,
                        operations,
                      })
                    ),
                })
              }
            >
              {w("确认范围并创建")}
            </Button>
          }
        >
          <div className="grid grid-cols-2 gap-x-6 gap-y-2 sm:grid-cols-3">
            {Object.entries(getCategories()).map(([id, name]) => (
              <Label key={id} className="plan-check">
                <FormCheckbox
                  checked={operations.includes(id)}
                  onCheckedChange={(value) =>
                    setOperations((old) =>
                      value ? [...old, id] : old.filter((v) => v !== id)
                    )
                  }
                />
                {name}
              </Label>
            ))}
          </div>
        </DetailDialog>
        <div className="flex-1" />
        <IconAction
          label={w("刷新权限")}
          disabled={busy}
          onClick={() => setEpoch((v) => v + 1)}
        >
          <RefreshCw />
        </IconAction>
        {layout.controls}
        <TablePager
          jump={{
            current: currentPage + 1,
            total: Math.ceil(principals.length / 20),
            disabled: busy,
            onJump: (page) => setPage(page - 1),
          }}
          previous={() => setPage(Math.max(0, currentPage - 1))}
          next={() => setPage(currentPage + 1)}
          previousDisabled={busy || currentPage === 0}
          nextDisabled={busy || (currentPage + 1) * 20 >= principals.length}
        />
      </div>
      {credential && (
        <div className="grid gap-2 rounded-md border p-3">
          <p className="text-sm">
            {w(
              "在客户端配置中使用以下参数。凭证路径仅在本机使用，未写入项目资料。"
            )}
          </p>
          <pre className="text-xs break-all whitespace-pre-wrap">
            {JSON.stringify(
              {
                args: [
                  "serve",
                  "--credential",
                  credential.credential_path,
                  "--project",
                  credential.project_id,
                ],
              },
              null,
              2
            )}
          </pre>
          <Button
            size="sm"
            variant="ghost"
            className="w-fit"
            onClick={() => setCredential(null)}
          >
            {w("收起")}
          </Button>
        </div>
      )}
      <Table style={layout.style}>
        {layout.colgroup}
        <TableHeader>
          <TableRow>
            <TableHead>{w("连接标识")}</TableHead>
            <TableHead>{w("操作范围")}</TableHead>
            <TableHead>{w("状态")}</TableHead>
            <TableHead />
          </TableRow>
        </TableHeader>
        <TableBody>
          {principals
            .slice(currentPage * 20, (currentPage + 1) * 20)
            .map((principal) => (
              <TableRow key={principal.principal_id}>
                <TableCell className="text-xs">
                  {principal.principal_id}
                </TableCell>
                <TableCell>
                  {principal.operations
                    .map(
                      (id) =>
                        getCategories()[
                          id as keyof ReturnType<typeof getCategories>
                        ] ?? id
                    )
                    .join("、") || w("只读")}
                </TableCell>
                <TableCell>
                  {principal.enabled ? w("有效") : w("已撤销")}
                </TableCell>
                <TableCell>
                  <IconAction
                    label={w("撤销连接权限")}
                    disabled={!principal.enabled || busy}
                    onClick={() =>
                      setPending({
                        title: w("撤销连接权限？"),
                        description: w(
                          "在途操作排空后，现有连接和未执行授权都会重新校验；撤销后不能使用原凭证重连。"
                        ),
                        run: () =>
                          service("revoke", {
                            principal_id: principal.principal_id,
                          }),
                      })
                    }
                  >
                    <ShieldOff />
                  </IconAction>
                </TableCell>
              </TableRow>
            ))}
          {!principals.length && (
            <TableRow>
              <TableCell
                colSpan={4}
                className="text-muted-foreground h-24 text-center"
              >
                {w("尚无 Agent 连接")}
              </TableCell>
            </TableRow>
          )}
        </TableBody>
      </Table>
      {policy && (
        <>
          <div className="flex items-center justify-between rounded-md border p-3">
            <Label htmlFor="project-write-pause">
              {w("暂停项目 Agent 写入")}
            </Label>
            <Switch
              id="project-write-pause"
              checked={policy.config.write_paused}
              disabled={busy}
              onCheckedChange={(value) =>
                setPending({
                  title: value ? w("暂停项目写入？") : w("恢复项目写入？"),
                  description: w(
                    "修改项目策略版本；此前准备的操作需要按新策略重新准备。"
                  ),
                  run: () =>
                    projectCommand(projectKey, "set_policy", {
                      expected_revision: policy.revision,
                      policy: { ...policy.config, write_paused: value },
                    }),
                })
              }
            />
          </div>
          <DetailDialog
            title={w("批量风险阈值 · 策略 r{0}", [policy.revision])}
            description={w(
              "达到数量阈值，或同时达到占比与最少数量时，破坏性操作需要用户批准。保护对象始终单独判断。"
            )}
            busy={busy}
            footer={
              <Button
                disabled={busy}
                onClick={() =>
                  setPending({
                    title: w("保存风险策略？"),
                    description: w(
                      "阈值变更会使旧策略下尚未执行的授权失效；新请求将按这里的阈值判定。"
                    ),
                    run: () =>
                      projectCommand(projectKey, "set_policy", {
                        expected_revision: policy.revision,
                        policy: policy.config,
                      }),
                  })
                }
              >
                {w("审阅并保存策略")}
              </Button>
            }
          >
            <div className="grid grid-cols-2 gap-3">
              {Object.entries(getThresholds()).map(([key, label]) => (
                <Label key={key} className="grid gap-2">
                  {label}
                  <Input
                    type="number"
                    min={1}
                    max={key === "percentage" ? 100 : 100000}
                    value={
                      policy.config[
                        key as keyof ReturnType<typeof getThresholds>
                      ]
                    }
                    onChange={(e) =>
                      setPolicy({
                        ...policy,
                        config: {
                          ...policy.config,
                          [key]: Number(e.target.value),
                        },
                      })
                    }
                  />
                </Label>
              ))}
            </div>
          </DetailDialog>
          <div className="plan-table-toolbar">
            <h2 className="mr-auto font-medium">{w("对象保护")}</h2>
            <Hint>
              {w(
                "生效约束和决定默认受保护。显式保护设置优先，解除保护需要在这里确认。"
              )}
            </Hint>
            {protectionLayout.controls}
            <TablePager
              jump={{
                current: currentProtectionPage + 1,
                total: Math.ceil(protections.length / 20),
                disabled: busy,
                onJump: (page) => setProtectionPage(page - 1),
              }}
              previous={() =>
                setProtectionPage(Math.max(0, currentProtectionPage - 1))
              }
              next={() => setProtectionPage(currentProtectionPage + 1)}
              previousDisabled={busy || currentProtectionPage === 0}
              nextDisabled={
                busy || (currentProtectionPage + 1) * 20 >= protections.length
              }
            />
          </div>
          <Table style={protectionLayout.style}>
            {protectionLayout.colgroup}
            <TableHeader>
              <TableRow>
                <TableHead>{w("资料 ID")}</TableHead>
                <TableHead>{w("保护")}</TableHead>
                <TableHead>{w("原因")}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {protections
                .slice(
                  currentProtectionPage * 20,
                  (currentProtectionPage + 1) * 20
                )
                .map((item) => (
                  <TableRow key={item.document_id}>
                    <TableCell>{item.document_id}</TableCell>
                    <TableCell>
                      {item.enabled ? w("已开启") : w("显式关闭")}
                    </TableCell>
                    <TableCell>{item.reason}</TableCell>
                  </TableRow>
                ))}
            </TableBody>
          </Table>
          <div className="flex flex-wrap items-end gap-2">
            <Label className="grid gap-1">
              {w("资料 ID")}
              <Input
                value={target}
                onChange={(e) => setTarget(e.target.value)}
              />
            </Label>
            <Label className="grid gap-1">
              {w("变更原因")}
              <Input
                value={reason}
                onChange={(e) => setReason(e.target.value)}
              />
            </Label>
            {[true, false].map((enabled) => (
              <Button
                key={String(enabled)}
                size="sm"
                variant="outline"
                disabled={busy || !target.trim() || !reason.trim()}
                onClick={() =>
                  setPending({
                    title: w("{0}此资料保护？", [
                      enabled ? w("开启") : w("解除"),
                    ]),
                    description: w(
                      "对象 {0}；原因：{1}。此操作只改变保护策略，保留历史与人工验收记录。",
                      [target, reason]
                    ),
                    run: () =>
                      projectCommand(projectKey, "protect", {
                        document_id: target.trim(),
                        expected_revision:
                          policy.protections?.find(
                            (item) => item.document_id === target.trim()
                          )?.revision ?? 0,
                        enabled,
                        reason: reason.trim(),
                      }),
                  })
                }
              >
                {enabled ? w("开启保护") : w("解除保护")}
              </Button>
            ))}
          </div>
        </>
      )}
      <AlertDialog
        open={!!pending}
        onOpenChange={(open) => {
          if (!open && !busy) setPending(null);
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{pending?.title}</AlertDialogTitle>
            <AlertDialogDescription>
              {pending?.description}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={busy}>{w("取消")}</AlertDialogCancel>
            <AlertDialogAction
              disabled={busy}
              onClick={(e) => {
                e.preventDefault();
                void execute();
              }}
            >
              {busy ? w("处理中…") : w("确认")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  );
}
