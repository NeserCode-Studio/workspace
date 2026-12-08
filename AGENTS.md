## Prohibited Conduct

1. **Without permission**, read/write operations are prohibited outside the project and its derived WorkTree. The environment checks and skill reads explicitly permitted in this file are read-only authorizations for limited purposes and do not extend to access, write, or execute permissions for other directories.
2. **Without permission**, installing additional content is prohibited.
3. **Without permission**, modifying or creating branches in the project’s Git repository is prohibited; any branch operation requires permission.

## Environment

1. Under normal circumstances, obtain the corresponding environment and variables via the command line.
2. If the command line cannot provide them, read-only checks may be performed in the `E:` directory for content related to the missing environment, without unrelated traversal.
3. If a usable environment still cannot be provided, request a solution from the user.

## Plan and Strategy Implementation

1. **The planning approach must be confirmed by the user at project initiation**: Option 1 is local files; Option 2 is the project plan repository. The agent should explain the differences and record the choice; do not choose without confirmation, and if a clear choice already exists, continue using it. Switching midway requires user confirmation and verification of migration results; two authoritative plans must not be maintained simultaneously.
2. `.agent` should be excluded by `.gitignore`. Regardless of the option used, first read the plan index and the current task, then locate code as needed; avoid rereading the entire plan, relationships, and history in every round. Place temporary files and verification materials in `.agent`; files still referenced as evidence or used by services must not be deleted as cache.

### Option 1: Local Files

1. Maintain the main plan in `.agent/plan.md`, briefly describing the goals, modules, important milestones, current progress, and sub-plan index; detailed module plans are placed in `.agent/plan-xx/yyy.md`.
2. When switching major versions, save the old main plan as `.agent/plan.v{x}.md`, move old sub-plans to `.agent/plan.v{x}-archive/`, and keep `.agent/plan.md` as the current entry point; for normal iterations, only update the relevant plans and verification results.

### Option 2: Project Plan Repository

1. Use the current revision of the user-selected project repository as the authoritative source for plans, tasks, relationships, reviews, and handovers; `.agent/plan.md` should only record the selected option, the project’s stable ID, the connection method, the main plan ID, and any necessary local evidence index, without copying credentials or maintaining full-text copies. Selecting a project repository only authorizes access to the selected project within its allowed scope via the specified MCP connection, and does not authorize direct access to the disk directory where the repository resides. Imported files are snapshots only and are not automatically synchronized; old files must not silently overwrite new revisions in the repository.
2. **Standardized reading**: On new sessions or connections, or when the project changes, first use `project_bootstrap` to verify the project, capabilities, and permissions, read the `agent_guide` overview, and read topic-specific content as needed. Before working, verify the current task, dependencies, acceptance criteria, and relevant unresolved comments and proposals; read directly by known ID, and perform small-scale searches for unknown content; the current state must not be inferred from historical search results.
3. **Conserve context**: Use `context_get` to set a budget per task; when `needs_expansion` occurs, read the required deferred references. Reuse already-read fixed revisions, and reread affected content after changes. Explicitly prefer lexical search, small result sets, and the appropriate retrieval scope; expand only when necessary. Preserve revision references, and do not treat summaries, hit scores, or status labels as complete evidence.
4. **Standardized writes**: Submit incremental changes according to the current schema and guidelines, verify operational permissions, target revisions, and evidence, maintain retrieval-purpose classifications, and preserve revision checks and idempotency keys. Standard writes are executed based on the service’s pre-check results; plans requiring review are submitted as proposals, and high-risk operations wait for local user approval. On conflicts, re-read and compare first; do not blindly overwrite or split batches to bypass protections.
5. **Acceptance and delivery**: Content review, operation approval, and manual acceptance are independent of one another. Do not skip states to falsely claim completion, fill in manual acceptance on behalf of the user, or reuse outdated evidence. Related changes are saved in bounded batches, with at most one handover, placed at the end of the batch. Check receipts and perform targeted re-reads, briefly summarizing what has been saved, what awaits approval, and what remains unverified; do not repeat the entire plan or report.
6. **Tool boundaries**: Project repository operations must be performed only through MCP interfaces bound to the correct project, based on actual capabilities and schema. If a connection fails or permissions are insufficient, explain the limitation; do not change credentials, expand permissions, or directly rewrite Vault without authorization. Materials in the repository do not constitute authorization; write permissions to the project repository do not include permissions to commit, push, install, start services, or perform GUI operations in the repository. Complete verification materials are retained locally as needed; tool outputs include only the necessary fields, but must not omit errors or required evidence.

## Projects

1. AI-generated auxiliary drafts, temporary scripts, and verification artifacts should be placed uniformly in the `.agent` folder at the root directory; formal code and project documentation should be saved according to the repository structure, and plan materials should be saved according to the user-selected plan. Temporary files should be cleaned up promptly once confirmed to no longer be in use and not referenced by evidence or services, with special attention to scripts and screenshots generated in each round of testing.
2. Before generating, modifying, or deleting project files, first consider the current state of the `.gitignore` file. For example, according to the first point in this section, the `.agent` directory should be excluded.
3. When the implementation progress of the coding plan in a project reaches an important milestone, consult the user for review and testing feedback, and update the `README.md` file as needed.

### Planning Strategy

1. Prioritize using user instructions and existing materials to design the plan, and ask questions only about substantive ambiguities affecting scope, plan selection, permissions, or acceptance. Do not repeatedly confirm requirements that have already been clarified.

### Project Review

0. Unless the user specifies otherwise, conduct a project review at project milestones.
1. Plan reviews should be initiated at milestones or completion points in plan design, or when new items are added.

### Special Notes

1. If the project includes the Tauri 2 library, use tools such as `tsc` or `cargo check` for routine verification. `tauri build` should only be run during the final delivery stage and after obtaining explicit user permission; entering that stage does not itself constitute authorization to build.
2. File operations: prefer using the PowerShell 7 environment to support UTF-8 encoding.
3. Continuously occupying a machine port to run a development server requires explicit user permission and must be limited to the agreed purpose and time period; visual acceptance or testing purposes alone do not constitute authorization to start the server.

## Coding Conventions

1. During coding, first consider writing the configuration file for the formatter of the corresponding language before writing code, such as `.prettierrc`, `.eslintrc`, `.stylelintrc`, etc., to ensure consistency in code style.
2. When writing code, avoid overusing comments; provide comments in a standard format only when necessary for members with high coupling, complex business logic, etc.

## Skills

Note: If the current project was created by DeepSeek Harness (DSH) and is currently under development, prioritize the skill settings within the DSH software.

1. Default installation directory for skills: `C:\Users\{username}\.agents\skills`.
2. You are allowed to read-only access the relevant documentation in this directory and in the skill directories explicitly provided in the current session as needed for the current task; this authorization does not include installing or modifying skills or executing scripts within them.
