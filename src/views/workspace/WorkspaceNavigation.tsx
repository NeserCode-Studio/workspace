import { translateWorkspace as w } from "@/lib/workspace-i18n";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  Archive,
  BookOpen,
  Bot,
  ChevronDown,
  GitFork,
  History,
  LayoutDashboard,
  ListTodo,
  Network,
  Search,
  Settings2,
} from "lucide-react";

const getPrimary = () => [
  { id: "overview", label: w("概览"), icon: LayoutDashboard },
  { id: "knowledge", label: w("计划"), icon: BookOpen },
  { id: "graph", label: w("图形"), icon: Network },
  { id: "tasks", label: w("任务与审批"), icon: ListTodo },
];
const getSettings = () => [
  { id: "models", label: w("模型与索引"), icon: Settings2 },
  { id: "maintenance", label: w("导入、备份与项目维护"), icon: Archive },
];
const getAdvanced = () => [
  { id: "activity", label: w("Agent 连接与操作"), icon: Bot },
  { id: "agent", label: w("Agent 上下文与交接"), icon: Bot },
  { id: "relations", label: w("实体关系"), icon: GitFork },
  { id: "events", label: w("变更记录"), icon: History },
];

export default function WorkspaceNavigation({
  view,
  busy,
  dirty,
  navigate,
}: {
  view: string;
  busy: boolean;
  dirty: boolean;
  navigate: (view: string) => void;
}) {
  const w = useWorkspaceI18n();
  const secondary = [...getSettings(), ...getAdvanced()].find(
    (item) => item.id === view
  );
  return (
    <nav
      className="mx-auto mb-2 flex w-full max-w-[1480px] flex-wrap items-center justify-between gap-x-2 gap-y-1 border-b pb-2 sm:mb-3"
      aria-label={w("项目视图")}
    >
      <div className="grid min-w-0 flex-1 grid-cols-4 gap-0.5 sm:flex sm:flex-none sm:gap-1">
        {getPrimary().map(({ id, label, icon: Icon }) => (
          <Button
            size="sm"
            className="h-7 gap-1 px-1.5 text-xs sm:h-8 sm:gap-2 sm:px-3 sm:text-sm"
            variant={view === id ? "secondary" : "ghost"}
            key={id}
            disabled={busy}
            aria-label={label}
            aria-current={view === id ? "page" : undefined}
            onClick={() => navigate(id)}
          >
            <Icon size={16} aria-hidden="true" className="hidden sm:block" />
            <span className="sm:hidden">
              {id === "tasks" ? w("任务") : label}
            </span>
            <span className="hidden sm:inline">{label}</span>
          </Button>
        ))}
      </div>
      <div className="ml-auto flex shrink-0 items-center gap-1">
        {dirty && (
          <span className="plan-muted" role="status">
            {w("未保存")}
          </span>
        )}
        <Button
          size="sm"
          variant={view === "retrieval" ? "secondary" : "ghost"}
          disabled={busy}
          aria-current={view === "retrieval" ? "page" : undefined}
          aria-label={w("搜索")}
          className="h-7 gap-1 px-2 sm:h-8"
          onClick={() => navigate("retrieval")}
        >
          <Search size={16} aria-hidden="true" />
          <span className="hidden md:inline">{w("搜索")}</span>
        </Button>
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              size="sm"
              className="h-7 gap-1 px-2 sm:h-8"
              variant={secondary ? "secondary" : "ghost"}
              disabled={busy}
              aria-label={
                secondary
                  ? w("设置与工具：{0}", [secondary.label])
                  : w("设置与工具")
              }
            >
              <Settings2 size={16} aria-hidden="true" />
              <span className="hidden max-w-40 truncate md:inline">
                {secondary?.label ?? w("设置与工具")}
              </span>
              <ChevronDown size={14} aria-hidden="true" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuLabel>{w("设置")}</DropdownMenuLabel>
            {getSettings().map(({ id, label, icon: Icon }) => (
              <DropdownMenuItem
                key={id}
                disabled={busy}
                aria-current={view === id ? "page" : undefined}
                onSelect={() => {
                  if (!busy) navigate(id);
                }}
              >
                <Icon aria-hidden="true" />
                {label}
              </DropdownMenuItem>
            ))}
            <DropdownMenuSeparator />
            <DropdownMenuLabel>{w("高级工具")}</DropdownMenuLabel>
            {getAdvanced().map(({ id, label, icon: Icon }) => (
              <DropdownMenuItem
                key={id}
                disabled={busy}
                aria-current={view === id ? "page" : undefined}
                onSelect={() => {
                  if (!busy) navigate(id);
                }}
              >
                <Icon aria-hidden="true" />
                {label}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
    </nav>
  );
}
