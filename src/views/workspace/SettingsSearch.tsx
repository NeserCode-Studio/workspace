import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { useState } from "react";
import { useNavigate } from "react-router";
import { useI18n } from "@/composables";
import { Search, History, Clock, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import {
  Command,
  CommandInput,
  CommandList,
  CommandEmpty,
  CommandGroup,
  CommandItem,
} from "@/components/ui/command";
import { ScrollArea } from "@/components/ui/scroll-area";
import {
  Tooltip,
  TooltipTrigger,
  TooltipContent,
} from "@/components/ui/tooltip";
import {
  clearSettingsHistory,
  rememberSettingsSearch,
  settingsFeatures,
  settingsSections,
  useSettingsHistory,
  type SettingsFeature,
} from "@/lib/settings-search";
import { IconAction } from "./feedback";

export default function SettingsSearch() {
  const w = useWorkspaceI18n();
  const { lang } = useI18n();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const { searches, changed } = useSettingsHistory();
  const navigate = useNavigate();
  const term = query.trim().toLowerCase();
  const matches = settingsFeatures.filter((item) =>
    `${w(item.label)} ${item.label} ${w(settingsSections[item.section])} ${item.keywords}`
      .toLowerCase()
      .includes(term)
  );
  const recent = changed.flatMap((item) => {
    const feature = settingsFeatures.find((feature) => feature.id === item.id);
    return feature ? [{ feature, at: item.at }] : [];
  });
  function choose(feature: SettingsFeature) {
    rememberSettingsSearch(query);
    setOpen(false);
    navigate(`/settings/${feature.section}?focus=${feature.id}`);
  }
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <Tooltip>
        <TooltipTrigger asChild>
          <PopoverTrigger asChild>
            <Button
              role="combobox"
              aria-expanded={open}
              aria-label={w("检索设置与历史")}
              size="icon"
              variant="ghost"
              className="size-8 shrink-0"
            >
              <Search />
            </Button>
          </PopoverTrigger>
        </TooltipTrigger>
        <TooltipContent>{w("检索设置与历史")}</TooltipContent>
      </Tooltip>
      <PopoverContent align="end" className="w-80 max-w-[calc(100vw-1rem)] p-0">
        <Command shouldFilter={false}>
          <CommandInput
            value={query}
            onValueChange={setQuery}
            placeholder={w("检索设置…")}
            aria-label={w("检索设置")}
          />
          <ScrollArea className="max-h-80 [&>[data-slot=scroll-area-viewport]]:max-h-80">
            <CommandList className="max-h-none overflow-visible">
              {!term && searches.length > 0 && (
                <CommandGroup heading={w("最近搜索")}>
                  {searches.map((item) => (
                    <CommandItem
                      key={item}
                      value={`search:${item}`}
                      onSelect={() => setQuery(item)}
                    >
                      <History />
                      <span className="min-w-0 break-words">{item}</span>
                    </CommandItem>
                  ))}
                </CommandGroup>
              )}
              {!term && recent.length > 0 && (
                <CommandGroup heading={w("最近修改")}>
                  {recent.map(({ feature, at }) => (
                    <CommandItem
                      key={feature.id}
                      value={`recent:${feature.id}`}
                      onSelect={() => choose(feature)}
                    >
                      <Clock />
                      <span className="min-w-0 flex-1">{w(feature.label)}</span>
                      <time className="text-muted-foreground text-xs">
                        {new Date(at).toLocaleDateString(lang)}
                      </time>
                    </CommandItem>
                  ))}
                </CommandGroup>
              )}
              <CommandGroup heading={term ? w("匹配设置") : w("全部设置")}>
                {matches.map((feature) => (
                  <CommandItem
                    key={feature.id}
                    value={feature.id}
                    onSelect={() => choose(feature)}
                  >
                    <span className="min-w-0 flex-1">{w(feature.label)}</span>
                    <span className="text-muted-foreground text-xs">
                      {w(settingsSections[feature.section])}
                    </span>
                  </CommandItem>
                ))}
              </CommandGroup>
              {!matches.length && (
                <CommandEmpty>{w("没有匹配的设置")}</CommandEmpty>
              )}
            </CommandList>
          </ScrollArea>
        </Command>
        {(searches.length > 0 || recent.length > 0) && (
          <div className="flex justify-end border-t px-1 py-0.5">
            <IconAction
              label={w("清理设置历史")}
              onClick={() => {
                if (clearSettingsHistory()) toast.success(w("设置历史已清理"));
                else toast.error(w("设置历史清理失败，请检查本机存储"));
              }}
            >
              <Trash2 />
            </IconAction>
          </div>
        )}
      </PopoverContent>
    </Popover>
  );
}
