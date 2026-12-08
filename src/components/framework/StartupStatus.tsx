import { useWorkspaceI18n } from "@/composables/useWorkspaceI18n";
import type { CSSProperties } from "react";
import { useRouteError } from "react-router";
import { Button } from "@/components/ui/button";

const containerStyle: CSSProperties = {
  boxSizing: "border-box",
  minHeight: "100vh",
  padding: "48px 32px",
  background: "#171717",
  color: "#f5f5f5",
  fontFamily: "system-ui, sans-serif",
  lineHeight: 1.6,
};

export function StartupLoading() {
  const w = useWorkspaceI18n();
  return (
    <main style={containerStyle} role="status">
      {w("正在加载项目知识库…")}
    </main>
  );
}

export function StartupError() {
  const w = useWorkspaceI18n();
  const error = useRouteError();
  const detail = error instanceof Error ? error.message : String(error);
  return (
    <main style={containerStyle} role="alert">
      <h1 style={{ fontSize: 22 }}>{w("界面加载失败")}</h1>
      <p>{w("请保留下方错误信息和开发终端输出，供排查使用。")}</p>
      <pre style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>
        {detail}
      </pre>
      <Button
        type="button"
        onClick={() => window.location.reload()}
        style={{ padding: "8px 16px", cursor: "pointer" }}
      >
        {w("重新加载")}
      </Button>
    </main>
  );
}
