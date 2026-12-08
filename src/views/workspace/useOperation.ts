import { useEffect, useRef, useState } from "react";
import { errorText } from "@/lib/plan-api";
import { toast } from "sonner";

export default function useOperation(onBusy: (busy: boolean) => void) {
  const [busy, setBusy] = useState(false);
  const [error, updateError] = useState("");
  const message = "";
  const setError = (value: string) => {
    updateError(value);
    if (value) toast.error(value);
  };
  const setMessage = (value: string) => {
    if (value) toast.success(value);
  };
  const mounted = useRef(true);
  const active = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  async function run<T>(operation: () => Promise<T>): Promise<T | undefined> {
    if (active.current) return undefined;
    active.current = true;
    setBusy(true);
    onBusy(true);
    setError("");
    setMessage("");
    try {
      return await operation();
    } catch (error) {
      if (mounted.current) setError(errorText(error));
      return undefined;
    } finally {
      active.current = false;
      if (mounted.current) setBusy(false);
      onBusy(false);
    }
  }
  return { busy, error, setError, message, setMessage, run };
}
