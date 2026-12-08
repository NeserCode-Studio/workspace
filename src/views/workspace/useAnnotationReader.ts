import { useCallback, useRef, useState } from "react";
import type { AnnotationThread, TextSelection } from "@/lib/plan-api";

export interface AnnotationController {
  openThread: (id: string, trigger: HTMLElement) => void;
  showSelection: (selection: TextSelection) => boolean;
}

export default function useAnnotationReader(scope: string) {
  const controller = useRef<AnnotationController | null>(null);
  const [data, setData] = useState<{
    scope: string;
    threads: AnnotationThread[];
  }>({ scope, threads: [] });
  const setThreads = useCallback(
    (threads: AnnotationThread[]) => {
      setData({ scope, threads });
    },
    [scope]
  );
  const openThread = useCallback((id: string, trigger: HTMLElement) => {
    controller.current?.openThread(id, trigger);
  }, []);
  return {
    controller,
    threads: data.scope === scope ? data.threads : [],
    setThreads,
    openThread,
  };
}
