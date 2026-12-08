use super::*;

pub(super) const CAPABILITY_DOCS_VERSION: &str = "2.0";

impl Store {
    pub fn agent_guide(&self, topic: &str) -> Result<serde_json::Value> {
        let markdown = match topic {
            "overview" => include_str!("../guides/overview.md"),
            "planning" => include_str!("../guides/planning.md"),
            "review" => include_str!("../guides/review.md"),
            "closing" => include_str!("../guides/closing.md"),
            "safety" => include_str!("../guides/safety.md"),
            _ => return Err(Error::InvalidInput("unknown guide topic".into())),
        };
        Ok(
            serde_json::json!({"project_id":self.project_id,"version":CAPABILITY_DOCS_VERSION,"topic":topic,
            "read_only":self.access==Access::ReadOnly,"markdown":markdown,
            "topics":["overview","planning","review","closing","safety"]}),
        )
    }
}
