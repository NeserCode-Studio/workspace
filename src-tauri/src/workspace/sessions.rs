use super::{ProjectSessions, WorkspaceState};
use std::sync::MutexGuard;
use workspace_service::{ServiceError, ServiceResult};

impl WorkspaceState {
    fn sessions(&self) -> ServiceResult<MutexGuard<'_, ProjectSessions>> {
        self.0
            .lock()
            .map_err(|_| ServiceError::new("SESSION_LOCK", "session state unavailable"))
    }

    pub fn reset_page_sessions(&self, window: &str) -> ServiceResult<()> {
        if window == "main" {
            let mut sessions = self.sessions()?;
            sessions.page = sessions.page.wrapping_add(1);
            sessions.entries.clear();
        }
        Ok(())
    }

    pub(super) fn page(&self) -> ServiceResult<u64> {
        Ok(self.sessions()?.page)
    }

    pub(super) fn insert_session(&self, page: u64, key: String) -> ServiceResult<String> {
        let mut sessions = self.sessions()?;
        // A reload can finish while registration/bootstrap is still awaiting the service.
        if page != sessions.page {
            return Err(ServiceError::new(
                "PROJECT_SCOPE_DENIED",
                "project page was reloaded",
            ));
        }
        if sessions.entries.len() >= 8 {
            return Err(ServiceError::new(
                "SESSION_LIMIT",
                "close an existing project",
            ));
        }
        let session = uuid::Uuid::new_v4().to_string();
        sessions.entries.insert(session.clone(), key);
        Ok(session)
    }

    pub(super) fn close_session(&self, session: &str) -> ServiceResult<()> {
        self.sessions()?.entries.remove(session);
        Ok(())
    }

    pub(super) fn session_key(&self, session: &str) -> ServiceResult<String> {
        self.sessions()?
            .entries
            .get(session)
            .cloned()
            .ok_or_else(|| ServiceError::new("PROJECT_SCOPE_DENIED", "unknown project session"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_full_page_reloads_release_abandoned_sessions() {
        let state = WorkspaceState::default();
        for _ in 0..32 {
            let page = state.page().unwrap();
            let session = state.insert_session(page, "project-a".into()).unwrap();
            assert_eq!(state.session_key(&session).unwrap(), "project-a");
            state.reset_page_sessions("main").unwrap();
            assert_eq!(
                state.session_key(&session).unwrap_err().code,
                "PROJECT_SCOPE_DENIED"
            );
            assert!(state.sessions().unwrap().entries.is_empty());
        }
    }

    #[test]
    fn reload_recovers_even_when_all_session_slots_are_occupied() {
        let state = WorkspaceState::default();
        let page = state.page().unwrap();
        for _ in 0..8 {
            state.insert_session(page, "project-a".into()).unwrap();
        }
        assert_eq!(
            state
                .insert_session(page, "project-b".into())
                .unwrap_err()
                .code,
            "SESSION_LIMIT"
        );
        state.reset_page_sessions("main").unwrap();
        let session = state
            .insert_session(state.page().unwrap(), "project-b".into())
            .unwrap();
        assert_eq!(state.session_key(&session).unwrap(), "project-b");
    }

    #[test]
    fn pending_open_from_previous_page_cannot_leak_into_the_new_page() {
        let state = WorkspaceState::default();
        let old_page = state.page().unwrap();
        state.reset_page_sessions("main").unwrap();
        assert_eq!(
            state
                .insert_session(old_page, "stale-project".into())
                .unwrap_err()
                .code,
            "PROJECT_SCOPE_DENIED"
        );
        assert!(state.sessions().unwrap().entries.is_empty());
    }

    #[test]
    fn tray_page_load_keeps_main_project_sessions_alive() {
        let state = WorkspaceState::default();
        let page = state.page().unwrap();
        let session = state.insert_session(page, "project-a".into()).unwrap();
        state.reset_page_sessions("tray").unwrap();
        assert_eq!(state.page().unwrap(), page);
        assert_eq!(state.session_key(&session).unwrap(), "project-a");
    }

    #[test]
    fn stale_or_duplicate_close_does_not_release_the_current_session() {
        let state = WorkspaceState::default();
        let old = state
            .insert_session(state.page().unwrap(), "project-a".into())
            .unwrap();
        state.reset_page_sessions("main").unwrap();
        let current = state
            .insert_session(state.page().unwrap(), "project-a".into())
            .unwrap();
        state.close_session(&old).unwrap();
        state.close_session(&old).unwrap();
        assert_eq!(state.session_key(&current).unwrap(), "project-a");
        state.close_session(&current).unwrap();
        assert_eq!(
            state.session_key(&current).unwrap_err().code,
            "PROJECT_SCOPE_DENIED"
        );
    }
}
