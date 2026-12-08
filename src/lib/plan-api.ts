import { translateWorkspace as w } from "@/lib/workspace-i18n";
import { invoke } from "@tauri-apps/api/core";

export interface Project {
  project_id: string;
  name: string;
  project_sequence: number;
  document_count: number;
  allow_cloud: boolean;
  schema_version: number;
}
export interface Session {
  session: string;
  project: Project;
  project_key: string;
  vault_id: string;
  vault: string;
}
export interface Summary {
  document_id: string;
  title: string;
  kind: string;
  status: string;
  revision: number;
}
export interface Document extends Summary {
  reviewed_revision?: number | null;
  review_state?: "reviewed" | "changed_since_review" | "unknown";
  body: string;
  source: string | null;
  current_revision: number;
  current_status: string;
  is_current: boolean;
  citation: { uri: string; content_hash: string };
}
export interface Revision {
  revision: number;
  title: string;
  status: string;
  content_hash: string;
  created_at: number;
}
export interface Diff {
  before: Document;
  after: Document;
  removed: string[];
  added: string[];
  common_prefix_lines: number;
  common_suffix_lines: number;
}
export interface Change {
  document_id: string;
  expected_revision: number;
  title: string;
  kind: string;
  status: string;
  body: string;
  source: string | null;
  idempotency_key: string;
}
export interface Preview {
  expected_revision: number;
  source: string;
  title: string;
  body: string;
  content_hash: string;
  suggested_id: string;
  current_document: Document | null;
}
export interface Relation {
  relation_id: string;
  source_id: string;
  target_id: string;
  kind: string;
  active: boolean;
  revision: number;
}
export interface Audit {
  database_ok: boolean;
  checked_revisions: number;
  missing: string[];
  corrupt: string[];
  orphan_bodies: string[];
  temporary_files: string[];
}
export interface Event {
  sequence: number;
  request_key: string;
  receipt: unknown;
  created_at: number;
}

export interface AgentConnection {
  id: number;
  session_id: string;
  started_at: number;
  last_seen_at: number;
  ended_at: number | null;
  state:
    "connecting" | "connected" | "closed" | "connection_failed" | "unknown";
  client_name: string | null;
  client_version: string | null;
  process_id: number;
  policy: { mode: string; allowed_operations: string[] };
  operation_count: number;
  failure_count: number;
}

export interface AgentOperation {
  id: number;
  method: string;
  kind: "read" | "write" | "discovery";
  targets: Record<string, string | number>[];
  started_at: number;
  duration_ms: number | null;
  outcome: "running" | "success" | "failed" | "denied" | "unknown";
  error_code: string | null;
  project_sequence: number | null;
}

export interface AgentConnectionPage {
  items: AgentConnection[];
  next_before: number | null;
  active_count: number;
  recording_available: boolean;
}

export interface AgentOperationPage {
  items: AgentOperation[];
  next_before: number | null;
}

export interface Reference {
  document_id: string;
  revision: number;
}
export interface AnnotationThread {
  thread_id: string;
  document_id: string;
  document_revision: number;
  quote: string | null;
  status: "open" | "resolved";
  revision: number;
  updated_sequence: number;
  subject: string;
  proposal_id?: string | null;
  selection?: TextSelection | null;
}
export interface TextSelection {
  source_start: number;
  source_end: number;
  text_start: number;
  text_end: number;
  quote: string;
}
export interface AnnotationPage {
  project_sequence: number;
  items: AnnotationThread[];
  has_more: boolean;
  next_cursor: string | null;
}
export interface AnnotationDetail {
  thread: AnnotationThread;
  entries: {
    revision: number;
    kind: "create" | "reply" | "resolve" | "reopen";
    body: string;
    changes: Reference[];
    actor: string;
    origin: "local_review" | "agent";
    project_sequence: number;
    created_at: number;
  }[];
  has_more: boolean;
  next_revision: number;
  anchor_state: "current" | "revision_changed" | "ambiguous" | "candidate";
  current_document_revision: number;
  source_citation: Citation;
}
export interface Citation extends Reference {
  uri: string;
  content_hash: string;
  chunk_id?: string;
  chunk_uri?: string;
  start_line?: number;
  end_line?: number;
}
export interface AcceptanceItem {
  id: string;
  description: string;
  requires_user: boolean;
}
export interface AcceptanceResult {
  criterion_id: string;
  passed: boolean;
  evidence: Reference;
}
export interface TaskChange {
  task_id: string;
  expected_revision: number;
  document_revision: number;
  status: string;
  acceptance: AcceptanceItem[];
  results: AcceptanceResult[];
  blocked_reason: string | null;
}
export interface TaskSnapshot extends Omit<TaskChange, "expected_revision"> {
  revision: number;
  user_reviewed: boolean;
  actor: string;
  project_sequence: number;
}
export interface TaskRow {
  task_id: string;
  title: string;
  revision: number;
  document_revision: number;
  status: string;
  dependency_ready: boolean;
  document_is_current: boolean;
  user_reviewed: boolean;
}
export interface TaskPage {
  project_sequence: number;
  items: TaskRow[];
  next_cursor: string | null;
  has_more: boolean;
  scanned: number;
  scan_limited: boolean;
}
export interface TaskDetail {
  task: TaskSnapshot;
  document: Document;
  current_revision: number;
  is_current: boolean;
  document_is_current: boolean;
  dependency_ready: boolean;
  dependencies: {
    task_id: string;
    revision: number | null;
    status: string | null;
    satisfied: boolean;
  }[];
  project_sequence: number;
}
export interface HandoffChange {
  handoff_id: string;
  base_sequence: number;
  summary: string;
  tasks: { task_id: string; revision: number }[];
  evidence: Reference[];
  completed: string[];
  remaining: string[];
  blockers: string[];
  next_steps: string[];
  unverified: string[];
  code_baseline: string | null;
}
export interface Handoff {
  handoff: HandoffChange;
  actor: string;
  project_sequence: number;
  current_sequence: number;
  sequence_changed: boolean;
  stale_references: string[];
  code_baseline: string;
  citation: Citation;
  warnings: string[];
  changes?: {
    documents: (Reference & { project_sequence: number; title?: string })[];
    proposals: {
      proposal_id: string;
      revision: number;
      status: string;
      title?: string;
    }[];
    annotations: { thread_id: string; revision: number }[];
    relations: { relation_id: string; revision: number }[];
  };
}
export interface HandoffPage {
  items: {
    handoff_id: string;
    project_sequence: number;
    created_at: number;
    summary: string;
  }[];
  has_more: boolean;
  next_before_sequence: number | null;
}
export interface ProposalSummary {
  proposal_id: string;
  title: string;
  status: "pending" | "approved" | "returned";
  revision: number;
  updated_sequence: number;
  created_sequence: number;
  created_at: number;
}
export interface ProposalPage {
  items: ProposalSummary[];
  has_more: boolean;
  next_cursor: string | null;
  project_sequence: number;
}
export interface Proposal extends ProposalSummary {
  summary: string;
  actor: string;
  origin: "agent" | "local_review";
  supersedes: string | null;
  feedback: string | null;
  conflicts: string[];
  can_approve: boolean;
  project_sequence: number;
  documents: {
    document_id: string;
    expected_revision: number;
    current_revision: number;
    title: string;
    kind: string;
    status: string;
    content_hash: string;
    source: string | null;
  }[];
  relations: {
    change: {
      relation_id: string;
      expected_revision: number;
      source_id: string;
      target_id: string;
      kind: string;
      active: boolean;
    };
    before: {
      source_id: string;
      target_id: string;
      kind: string;
      active: boolean;
    } | null;
    current_revision: number;
  }[];
  annotations: { thread_id: string; revision: number }[];
  preview?: {
    before: Document | null;
    after: {
      document_id: string;
      expected_revision: number;
      title: string;
      kind: string;
      status: string;
      body: string;
      source: string | null;
    };
    removed: string[];
    added: string[];
  };
}
export interface ModelConfig {
  endpoint: string;
  space: {
    provider: string;
    model: string;
    dimensions: number;
    preprocessing: string;
    location: "local" | "cloud";
  };
  api_key_env: string | null;
  timeout_ms: number;
}
export interface IndexStatus {
  config_revision: number;
  desired_generation: string | null;
  active_generation: string | null;
  generations: {
    id: string;
    state: string;
    config: ModelConfig;
    jobs: Record<string, number>;
  }[];
  lexical_uncovered: number;
  active_documents: number;
  vector_covered_documents: number;
  embedding_state: string;
  project_sequence: number;
  chunker: string;
  failures?: { document_id: string; revision: number; code: string }[];
}
export interface RetrievalHit extends Summary {
  vector_similarity?: number;
  retrieval_purpose?: RetrievalPurpose["purpose"];
  retrieval_purpose_revision?: number;
  execution_record?: {
    handoff_id: string;
    recorded_sequence: number;
    recorded_at: number;
    base_sequence: number;
    historical_record: boolean;
  };
  current_revision: number;
  is_current: boolean;
  excerpt: string;
  score: number;
  sources: string[];
  citation: Citation;
  document_locator_only?: boolean;
}
export interface RelatedDocument extends Summary {
  citation: Citation;
  via: string;
  from: string;
}
export interface Retrieval {
  retrieval_scope?: RetrievalScope;
  project_sequence: number;
  mode: string;
  hits: RetrievalHit[];
  related: RelatedDocument[];
  index: IndexStatus;
  warnings: string[];
  diagnostics: {
    fusion: string;
    vector_scanned: number;
    vector_scan_limited: boolean;
    relationship_hops: number;
    lexical_strategy?: string;
    fallback_used?: boolean;
    strict_candidates?: number;
    relaxed_candidates?: number;
    filtered_empty_candidates?: number;
    filtered_anchor_candidates?: number;
  };
}
export type RetrievalScope = "knowledge" | "execution" | "evaluation" | "all";
export interface RetrievalPurpose {
  document_id: string;
  document_revision: number;
  revision: number;
  purpose: "unclassified" | "knowledge" | "execution_record" | "evaluation";
  classified_document_revision?: number;
  available: boolean;
}
export const getRetrievalPurposeLabels = (): Record<
  RetrievalPurpose["purpose"],
  string
> => ({
  unclassified: w("未分类"),
  knowledge: w("知识正文"),
  execution_record: w("执行记录"),
  evaluation: w("评估资料"),
});
export interface AgentContext {
  project_sequence: number;
  mode: string;
  task: {
    execution?: TaskSnapshot;
    document?: Document;
    task_id?: string;
    revision?: number;
    content_deferred?: boolean;
    dependency_ready?: boolean;
  } | null;
  mandatory: (Summary & {
    body?: string;
    body_deferred?: boolean;
    citation: Citation;
  })[];
  relevant: RetrievalHit[];
  related?: RelatedDocument[];
  handoff: Handoff | { content_deferred: true } | null;
  citations: Citation[];
  deferred: {
    type: string;
    task_id?: string;
    revision?: number;
    citation?: Citation;
    read_tool: string;
  }[];
  needs_expansion: boolean;
  warnings: string[];
  budget: {
    requested_tokens: number;
    estimated_tokens: number;
    metadata_may_exceed_budget: boolean;
  };
}
export const getEmbeddingStates = (): Record<string, string> => ({
  not_configured: w("未配置模型 · 关键词可用"),
  building: w("新模型索引构建中"),
  lagging: w("索引待更新"),
  ready: w("向量索引已就绪"),
});

export type GraphMode = "architecture" | "tasks" | "trace" | "impact";
export interface GraphEvidence {
  document_id: string;
  revision: number;
  is_current: boolean;
  citation: Document["citation"];
}
export interface GraphNode extends Summary {
  citation: Document["citation"];
  task: {
    revision: number;
    document_revision: number;
    status: string;
    stale: boolean;
    user_reviewed: boolean;
    blocked_reason: string | null;
    evidence: GraphEvidence[];
    evidence_truncated: boolean;
  } | null;
}
export interface GraphSnapshot {
  project_id: string;
  project_sequence: number;
  captured_at: number;
  view: GraphMode;
  root: string | null;
  depth: number;
  nodes: GraphNode[];
  edges: Relation[];
  truncated: { nodes: boolean; edges: boolean; scan: boolean };
  limits: { nodes: number; edges: number; neighbor_scan: number };
}

export const getTaskStatuses = (): Record<string, string> => ({
  todo: w("待执行"),
  in_progress: w("执行中"),
  blocked: w("已阻塞"),
  ready_for_review: w("待验收"),
  done: w("已完成"),
  cancelled: w("已取消"),
});

export function request<T>(
  op: string,
  args: Record<string, unknown> = {}
): Promise<T> {
  return invoke<T>("workspace_request", { request: { op, ...args } });
}
export function scoped<T>(
  session: string,
  op: string,
  args: Record<string, unknown> = {}
): Promise<T> {
  return request<T>(op, { session, ...args });
}
export function errorText(error: unknown): string {
  if (error && typeof error === "object" && "message" in error) {
    const value = error as { message: unknown; code?: string };
    return `${value.code ? `${value.code}: ` : ""}${String(value.message)}`;
  }
  return String(error);
}
export const getKinds = (): Record<string, string> => ({
  design: w("设计"),
  constraint: w("约束"),
  decision: w("决策"),
  requirement: w("需求"),
  module: w("模块"),
  milestone: w("里程碑"),
  task: w("任务"),
  evidence: w("证据"),
});
export const getStatuses = (): Record<string, string> => ({
  draft: w("草稿"),
  proposed: w("待确认"),
  accepted: w("已确认"),
  superseded: w("已替代"),
  archived: w("已归档"),
  rejected: w("已拒绝"),
});
export const getRelationKinds = (
  language?: string
): Record<string, string> => ({
  depends_on: w("依赖", [], language),
  contains: w("包含", [], language),
  implements: w("实现", [], language),
  supports: w("支撑", [], language),
  relates_to: w("关联", [], language),
});
