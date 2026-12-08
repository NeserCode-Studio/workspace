import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import { useState, useContext, useEffect, useRef } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { FolderOpen } from "lucide-react";
import { toast } from "sonner";
import { Input } from "@/components/ui/input";
import { errorText } from "@/lib/plan-api";
import { IconAction } from "./feedback";
import { DisabledContext } from "./form-context";

export default function PathInput({
  value,
  onValueChange,
  mode = "directory",
  disabled,
  placeholder,
  required,
  label: suppliedLabel,
}: {
  value: string;
  onValueChange: (value: string) => void;
  mode?: "directory" | "file" | "new-directory";
  disabled?: boolean;
  placeholder?: string;
  required?: boolean;
  label?: string;
}) {
  const w = useWorkspaceI18n();
  const label = suppliedLabel ?? w("选择路径");
  const [picking, setPicking] = useState(false);
  const inherited = useContext(DisabledContext);
  const request = useRef(0);
  const active = useRef(false);
  useEffect(() => {
    const generation = request;
    request.current++;
    active.current = false;
    setPicking(false);
    return () => {
      generation.current++;
    };
  }, [value, mode, disabled, inherited]);
  const locked = disabled || picking || inherited;
  async function choose() {
    if (locked || active.current) return;
    active.current = true;
    const ticket = ++request.current;
    setPicking(true);
    try {
      const selected =
        mode === "new-directory"
          ? await save({
              title: w("指定新的目标目录名称"),
              defaultPath: value || undefined,
            })
          : await open({
              title: label,
              directory: mode === "directory",
              multiple: false,
              defaultPath: value || undefined,
            });
      if (request.current === ticket && typeof selected === "string")
        onValueChange(selected);
    } catch (error) {
      if (request.current === ticket) toast.error(errorText(error));
    } finally {
      if (request.current === ticket) {
        active.current = false;
        setPicking(false);
      }
    }
  }
  return (
    <div className="flex min-w-0 items-center gap-1">
      <Input
        className="h-8 min-w-0 flex-1"
        value={value}
        onChange={(e) => onValueChange(e.target.value)}
        disabled={locked}
        placeholder={placeholder}
        required={required}
      />
      <IconAction label={label} disabled={locked} onClick={() => void choose()}>
        <FolderOpen />
      </IconAction>
    </div>
  );
}
