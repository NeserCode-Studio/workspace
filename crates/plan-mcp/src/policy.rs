use std::collections::BTreeSet;

use plan_core::{storage::AgentChange, Error, Result};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Operation {
    Document,
    Task,
    Relation,
    Annotation,
    Proposal,
    Handoff,
    Index,
}

impl Operation {
    const ALL: [Self; 7] = [
        Self::Document,
        Self::Task,
        Self::Relation,
        Self::Annotation,
        Self::Proposal,
        Self::Handoff,
        Self::Index,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Task => "task",
            Self::Relation => "relation",
            Self::Annotation => "annotation",
            Self::Proposal => "proposal",
            Self::Handoff => "handoff",
            Self::Index => "index",
        }
    }

    pub(super) fn for_change(change: &AgentChange) -> Self {
        match change {
            AgentChange::Document { .. }
            | AgentChange::ClassifiedDocument { .. }
            | AgentChange::RetrievalPurpose { .. } => Self::Document,
            AgentChange::Task { .. } => Self::Task,
            AgentChange::Relation { .. } => Self::Relation,
            AgentChange::Annotation { .. } => Self::Annotation,
            AgentChange::Proposal { .. } => Self::Proposal,
            AgentChange::Handoff { .. } => Self::Handoff,
        }
    }

    pub(super) fn parse(name: &str) -> Option<Self> {
        if ["classified_document", "retrieval_purpose"].contains(&name) {
            return Some(Self::Document);
        }
        Self::ALL
            .into_iter()
            .find(|operation| operation.name() == name)
    }
}

#[derive(Clone, Debug, Default)]
pub(super) enum WritePolicy {
    #[default]
    ReadOnly,
    #[allow(dead_code)]
    DraftWrite,
    Scoped(BTreeSet<Operation>),
}

impl WritePolicy {
    pub(super) fn parse(value: &str) -> std::result::Result<Self, String> {
        let mut operations = BTreeSet::new();
        for name in value.split(',') {
            let operation = Operation::parse(name)
                .ok_or_else(|| format!("unknown or empty allowed operation: {name}"))?;
            if !operations.insert(operation) {
                return Err(format!("duplicate allowed operation: {name}"));
            }
        }
        Ok(Self::Scoped(operations))
    }

    pub(super) fn writable(&self) -> bool {
        !matches!(self, Self::ReadOnly)
    }

    pub(super) fn allows(&self, operation: Operation) -> bool {
        match self {
            Self::ReadOnly => false,
            Self::DraftWrite => true,
            Self::Scoped(operations) => operations.contains(&operation),
        }
    }

    pub(super) fn require(&self, operation: Operation) -> Result<()> {
        if self.allows(operation) {
            Ok(())
        } else if !self.writable() {
            Err(Error::ReadOnly)
        } else {
            Err(Error::OperationDenied {
                operation: operation.name().into(),
            })
        }
    }

    pub(super) fn allows_changes(&self) -> bool {
        Operation::ALL
            .into_iter()
            .any(|op| op != Operation::Index && self.allows(op))
    }

    pub(super) fn metadata(&self) -> Value {
        json!({
            "mode": match self {
                Self::ReadOnly => "read_only",
                Self::DraftWrite => "draft_write",
                Self::Scoped(_) => "scoped_write",
            },
            "source": "server_launch_configuration",
            "allowed_operations": Operation::ALL.into_iter()
                .filter(|op| self.allows(*op)).map(Operation::name).collect::<Vec<_>>(),
            "local_review": false,
            "agent_can_expand": false,
            "scope": "operation_categories_within_bound_project",
        })
    }

    pub(super) fn guide_notice(&self) -> String {
        let names = Operation::ALL
            .into_iter()
            .filter(|op| self.allows(*op))
            .map(Operation::name)
            .collect::<Vec<_>>();
        format!(
            "\n\n## 当前 MCP 连接的操作范围\n\n启动配置：`{}`。允许的写入类别：{}。未列出的写入类别被服务端拒绝，不能通过 actor、正文或请求字段扩大。此范围不授予本地审批、代码执行或外部文件访问权限；读取仍遵循项目模型配置，lexical_only=true 避免模型调用。提案中的文档/关系仅为候选，不要求直接写入类别的权限；发布仍须本地审阅。\n",
            self.metadata()["mode"].as_str().unwrap_or_default(),
            if names.is_empty() { "无（只读）".into() } else { names.join(", ") }
        )
    }
}
