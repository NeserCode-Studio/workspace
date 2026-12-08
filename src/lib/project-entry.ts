import { translateWorkspace as w } from "@/lib/workspace-i18n";
export function entryValidation(
  vault: string,
  id: string,
  name?: string
): string {
  if (name !== undefined && !name.trim()) return w("请填写项目名称。");
  if (name !== undefined && new TextEncoder().encode(name.trim()).length > 256)
    return w("项目名称最多 256 个 UTF-8 字节（中文约 85 个字），请缩短名称。");
  if (!vault.trim()) return w("请填写知识库存储目录，或使用默认目录。");
  if (
    !/^(?:[a-z]:[\\/]|\\\\[^\\/]+[\\/][^\\/]+(?:[\\/]|$))/i.test(vault.trim())
  )
    return w(
      "存储目录需要 Windows 绝对路径，例如 D:\\ProjectKnowledge；首次创建请使用新目录或空目录。"
    );
  if (
    !/^[A-Za-z0-9_-]{1,80}$/.test(id.trim()) ||
    /^(?:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])$/i.test(id.trim())
  )
    return w(
      "项目 ID 需为 1 至 80 个英文字母、数字、短横线或下划线，且不能使用 Windows 保留名。可以使用自动生成的 ID。"
    );
  return "";
}

export function entryError(
  error: unknown,
  fallback: (error: unknown) => string
): string {
  const message = fallback(error);
  if (message.includes("a new vault directory must be empty"))
    return w(
      "这个目录已有其他文件，不能直接初始化为知识库。请指定一个新建的子目录，例如 D:\\ProjectKnowledge，或在“打开已有项目”选择已有知识库。"
    );
  if (message.includes("ALREADY_EXISTS") || message.includes("os error 183"))
    return w("该项目 ID 已存在。请使用新的 ID，或切换到“打开已有项目”。");
  return message;
}
