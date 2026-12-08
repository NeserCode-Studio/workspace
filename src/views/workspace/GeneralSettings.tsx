import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { useContext, useState } from "react";
import { useLocalStorageState } from "ahooks";
import { toast } from "sonner";
import { Save } from "lucide-react";
import { TitleContext } from "@/contexts/title";
import { useThemeContext } from "@/contexts/theme";
import { useI18n } from "@/composables";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Label } from "@/components/ui/label";
import { recordSettingChange } from "@/lib/settings-search";
import { translateWorkspace } from "@/lib/workspace-i18n";
import { FormSelect, Choice } from "./controls";
import { Hint, IconAction } from "./feedback";
import {
  interfaceStyles,
  setInterfaceStyle,
  useInterfaceStyle,
} from "@/lib/interface-style";
import FontLicense from "@/components/framework/FontLicense";

export default function GeneralSettings() {
  const w = useWorkspaceI18n();
  const { title, setTitle } = useContext(TitleContext);
  const { lang, setLang } = useI18n();
  const { theme, setThemeMode } = useThemeContext();
  const style = useInterfaceStyle();
  const [draft, setDraft] = useState(title ?? "");
  const [autoComplete, setAutoComplete] = useLocalStorageState(
    "use-auto-complete",
    { defaultValue: true }
  );
  return (
    <section className="divide-y">
      <form
        className="plan-setting-row"
        onSubmit={(event) => {
          event.preventDefault();
          if (!draft.trim()) {
            toast.error(w("窗口标题不能为空"));
            return;
          }
          setTitle(draft.trim());
          recordSettingChange("title");
          toast.success(w("窗口标题已保存"));
        }}
      >
        <Label htmlFor="window-title">{w("窗口标题")}</Label>
        <div className="flex w-56 max-w-full min-w-0 items-center gap-1">
          <Input
            id="window-title"
            className="h-8 min-w-0 flex-1"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            autoComplete={autoComplete ? "on" : "off"}
          />
          <IconAction label={w("保存标题")} type="submit">
            <Save />
          </IconAction>
        </div>
      </form>
      <div className="plan-setting-row">
        <Label htmlFor="interface-language">{w("语言")}</Label>
        <FormSelect
          id="interface-language"
          aria-label={w("界面语言")}
          value={lang}
          onValueChange={(value) => {
            setLang(value);
            recordSettingChange("lang");
            toast.success(translateWorkspace("语言已保存", [], value));
          }}
        >
          <Choice value="zh-CN">{w("简体中文")}</Choice>
          <Choice value="en-US">English (US)</Choice>
        </FormSelect>
      </div>
      <div className="plan-setting-row">
        <Label htmlFor="interface-theme">{w("主题")}</Label>
        <FormSelect
          id="interface-theme"
          aria-label={w("界面主题")}
          value={theme}
          onValueChange={(value) => {
            setThemeMode(value as "light" | "dark");
            recordSettingChange("theme");
            toast.success(w("主题已保存"));
          }}
        >
          <Choice value="light">{w("浅色")}</Choice>
          <Choice value="dark">{w("深色")}</Choice>
        </FormSelect>
      </div>
      <div className="plan-setting-row">
        <Label htmlFor="interface-style">{w("界面风格")}</Label>
        <FormSelect
          id="interface-style"
          aria-label={w("界面风格")}
          value={style}
          onValueChange={(value) => {
            if (setInterfaceStyle(value)) {
              recordSettingChange("style");
              toast.success(w("界面风格已保存"));
            } else {
              toast.error(w("风格已应用，但无法保存到本机"));
            }
          }}
        >
          {interfaceStyles.map((item) => (
            <Choice key={item.id} value={item.id}>
              {item.label}
            </Choice>
          ))}
        </FormSelect>
      </div>
      <div className="plan-setting-row">
        <Label>{w("界面字体")}</Label>
        <FontLicense />
      </div>
      <div className="plan-setting-row">
        <div className="flex items-center gap-1">
          <Label htmlFor="auto-complete">{w("表单自动补全")}</Label>
          <Hint>{w("保留原设置，控制支持自动补全的输入框。")}</Hint>
        </div>
        <Switch
          id="auto-complete"
          checked={autoComplete ?? true}
          onCheckedChange={(value) => {
            setAutoComplete(value);
            recordSettingChange("auto-complete");
            toast.success(w("自动补全设置已保存"));
          }}
        />
      </div>
    </section>
  );
}
