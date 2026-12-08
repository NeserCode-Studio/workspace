# 建立与推进计划

用户在外部 Agent 中解释目标并授权。先识别目标、约束、范围、验收要求与未知项，结合 project_bootstrap、task_list、context_get 获取已有事实。needs_expansion=true 时补读延迟的必需引用；不要以搜索未命中推断约束不存在。

先保存设计和任务草稿，通过 changes_apply 的 document 操作建立文档，再通过 task 操作登记执行和验收项。可在同一批次内按依赖顺序完成。不需要向用户重复提供一份供手工粘贴入库的长计划。

持续协作以当前计划库的文档和修订为依据。source 只记录外部来源，不表示文件是最新正文，也不授予文件读取权限。导入是一次快照；不要读取旧的 .agent 文件后静默覆盖库内新修订，也不要把同一份计划继续在文件和库内各维护一次。需要保留仓库内计划索引时，仅记录项目、文档 ID 和访问方式，受当前仓库规则约束。

从旧文件迁入或再次采用文件内容时，先读取库内当前版本、相关批注与任务，再比较文件内容。差异通过正常修订或提案提交，沿用 expected_revision 和审批边界。桌面重新导入已有不同正文要求用户明确核对与确认；这是新草稿修订，不能当作历史被覆盖或批注自动解决。

文档审阅状态与任务执行状态不同。已接受内容不可由 Agent 直接覆盖。跨文档或架构关系修改使用 proposal 提交候选，按 review 指南读取审批结果。提交候选不修改当前计划，只有本地用户批准后生效；尚未批准时不能声称结构图已经更新。

实施前核对当前任务、依赖、验收项和未处理批注。新修订改变任务依据时必须按现有任务契约重置执行，不可沿用过期证据证明完成。库外的仓库代码、命令和文件操作遵循用户在外部 Agent 中的授权。

组织资料时区分可复用知识、执行记录和评估资料；kind与用途各自独立，不按ID前缀推断分类。规则正文以明确主题分节，写清真实API符号、条件和依据；执行过程/评分记录引用知识，避免把大量过程文本混入设计正文。对混合资料提出分节或拆分候选，保留原修订、引用及批注，已接受内容仍按提案审阅。

Agent 负责创建和维护用途，不把常规分类交给用户。新建和更新文档使用 changes_apply 的 classified_document 操作：change 为文档字段，purpose 为 knowledge/execution_record/evaluation，expected_purpose_revision 为 knowledge_get 返回的 current_retrieval_purpose.revision（新建为 0）。正文和用途原子提交；更新时重新判断正文用途，即使用途不变也要声明。交接自动归入 execution_record。

历史资料由 Agent 阅读正文后使用 retrieval_purpose 操作补齐：change 包含 document_id、expected_document_revision、expected_revision（用途版本）和 purpose。该操作只改用途，不改正文修订、引用、任务证据或审阅状态，使用 document 写权限。知识正文与评估混合时保留 knowledge，需要拆分已接受正文则走原提案流程；只有无法依据正文判断的实质歧义才询问用户。约束和决策只允许 knowledge。旧 document 写法兼容保留，更新后 needs_review=true 表示用途尚未对新正文复核，Agent 应补齐；不得把未分类或过期分类视为完成治理。
