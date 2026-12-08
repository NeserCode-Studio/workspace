import { useCallback, useEffect, useState } from "react";
import { desktop, type ServiceStatus } from "@/lib/desktop-api";
import { errorText } from "@/lib/plan-api";
export function useServiceStatus() {
  const [status, setStatus] = useState<ServiceStatus | null>(null);
  const [error, setError] = useState("");
  const refresh = useCallback(async () => {
    try {
      setStatus(await desktop<ServiceStatus>("status"));
      setError("");
    } catch (error) {
      setError(errorText(error));
    }
  }, []);
  useEffect(() => {
    let alive = true;
    const poll = async () => {
      try {
        const next = await desktop<ServiceStatus>("status");
        if (alive) {
          setStatus(next);
          setError("");
        }
      } catch (error) {
        if (alive) setError(errorText(error));
      }
    };
    void poll();
    const timer = window.setInterval(() => void poll(), 3000);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, []);
  return { status, error, refresh };
}
