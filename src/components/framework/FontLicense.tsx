import { useEffect, useState } from "react";
import { FileText } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";

export default function FontLicense() {
  const w = useWorkspaceI18n();
  const [open, setOpen] = useState(false);
  const [license, setLicense] = useState("");
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (!open) return;
    const controller = new AbortController();
    setFailed(false);
    fetch("/fonts/harmonyos-sans-sc/LICENSE.txt", { signal: controller.signal })
      .then((response) => {
        if (!response.ok) throw new Error("Font license unavailable");
        return response.text();
      })
      .then((text) => setLicense(text.replace(/\0/g, "")))
      .catch(() => {
        if (!controller.signal.aborted) setFailed(true);
      });
    return () => controller.abort();
  }, [open]);
  return (
    <>
      <Button
        variant="ghost"
        size="sm"
        onClick={() => setOpen(true)}
        aria-label={`HarmonyOS Sans SC · ${w("字体许可")}`}
      >
        <FileText />
        HarmonyOS Sans SC
      </Button>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent className="max-h-[80vh] min-h-0 grid-rows-[auto_auto_minmax(0,1fr)] sm:max-w-2xl">
          <DialogTitle>{w("字体许可")} · HarmonyOS Sans SC</DialogTitle>
          <p className="text-sm">Copyright 2021 Huawei Device Co., Ltd.</p>
          <div className="min-h-0 overflow-y-auto text-xs leading-relaxed break-words whitespace-pre-wrap">
            {failed ? w("字体许可加载失败") : license || "…"}
          </div>
        </DialogContent>
      </Dialog>
    </>
  );
}
