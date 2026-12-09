//! A window close checks every captured tab before retiring any of them.
use super::{Session, TabId, WindowId};
use crate::app::beforeunload::CloseCheck;

#[derive(Clone, Copy)]
pub(crate) struct CloseQuestion {
    pub(crate) tab: TabId,
    check: u64,
}

pub(crate) enum CloseProgress {
    Idle,
    Pending,
    Prompt(CloseQuestion),
    ClosedTab,
    ClosedWindow,
}

pub(super) struct ClosePlan {
    window_close: bool,
    targets: Vec<CloseQuestion>,
}

impl Session {
    pub(crate) fn request_close(&mut self, window: WindowId, tab: Option<TabId>) -> Result<(), String> {
        self.running()?;
        let index = self.window_index(window)?;
        let owner = &self.windows[index];
        if let Some(tab) = tab {
            if !owner.tabs.contains(&tab) {
                return Err("This tab is not in the requested browser window.".into());
            }
        }
        let mut members = Vec::new();
        members.try_reserve_exact(if tab.is_some() { 1 } else { owner.tabs.len() })
            .map_err(|_| "Cannot reserve close targets.")?;
        if let Some(tab) = tab {
            members.push(tab);
        } else {
            members.extend(owner.active);
            members.extend(owner.tabs.iter().copied().filter(|member| Some(*member) != owner.active));
        }
        if owner.close.as_ref().is_some_and(|plan| {
            plan.window_close == tab.is_none() && plan.targets.len() == members.len()
                && plan.targets.iter().all(|target| {
                    members.contains(&target.tab) && self.close_check_active(target)
                })
        }) {
            return Ok(());
        }
        let mut plan = ClosePlan { window_close: tab.is_none(), targets: Vec::new() };
        plan.targets.try_reserve_exact(members.len()).map_err(|_| "Cannot reserve close checks.")?;
        let previous = self.windows[index].close.take();
        for tab in members {
            let existing = previous.as_ref().and_then(|plan| plan.targets.iter().find(|target| target.tab == tab));
            if let Some(&existing) = existing.filter(|target| self.close_check_active(target)) {
                plan.targets.push(existing);
                continue;
            }
            match self.with_tab(tab, |app| app.start_close_preflight()).and_then(|result| result) {
                Ok(check) => plan.targets.push(CloseQuestion { tab, check }),
                Err(error) => {
                    self.release_close_plan_except(plan, previous.as_ref());
                    self.windows[index].close = previous;
                    return Err(error);
                }
            }
        }
        if let Some(previous) = previous {
            self.release_close_plan_except(previous, Some(&plan));
        }
        self.windows[index].close = Some(plan);
        Ok(())
    }

    pub(crate) fn has_requested_close(&self, window: WindowId) -> bool {
        self.window_index(window).is_ok_and(|index| self.windows[index].close.is_some())
    }

    fn close_check_active(&self, target: &CloseQuestion) -> bool {
        self.observe_tab(target.tab, |app| {
            !matches!(app.close_preflight_state(target.check), CloseCheck::Invalid)
        }).unwrap_or(false)
    }

    pub(crate) fn poll_requested_close(&mut self, window: WindowId, offer_prompt: bool) -> Result<CloseProgress, String> {
        let index = self.window_index(window)?;
        let owner = &self.windows[index];
        let Some(plan) = &owner.close else { return Ok(CloseProgress::Idle) };
        let mut valid = !plan.window_close || owner.tabs.len() == plan.targets.len();
        let mut pending = None;
        for &target in &plan.targets {
            if !owner.tabs.contains(&target.tab) {
                valid = false;
                break;
            }
            match self.observe_tab(target.tab, |app| app.close_preflight_state(target.check))? {
                CloseCheck::Invalid => { valid = false; break; }
                CloseCheck::Pending => { pending.get_or_insert(target); }
                CloseCheck::Allowed => {}
            }
        }
        if !valid {
            let plan = self.windows[index].close.take().unwrap();
            self.release_close_plan(plan);
            return Ok(CloseProgress::Idle);
        }
        if let Some(target) = pending {
            if offer_prompt && self.with_tab(target.tab, |app| app.take_close_preflight_prompt(target.check))? {
                return Ok(CloseProgress::Prompt(target));
            }
            return Ok(CloseProgress::Pending);
        }

        let plan = self.windows[index].close.take().unwrap();
        let close_window = plan.window_close || self.windows[index].tabs.len() == 1;
        let result = if close_window {
            self.close_window(window).map(|()| CloseProgress::ClosedWindow)
        } else {
            self.close_tab(plan.targets[0].tab).map(|()| CloseProgress::ClosedTab)
        };
        if result.is_err() {
            self.release_close_plan(plan);
        }
        result
    }

    pub(crate) fn answer_close(&mut self, window: WindowId, question: CloseQuestion, accepted: bool) -> Result<(), String> {
        if self.close_question_current(window, question) {
            self.with_tab(question.tab, |app| app.confirm_beforeunload(question.check, accepted))?;
        }
        Ok(())
    }

    pub(crate) fn close_question_current(&self, window: WindowId, question: CloseQuestion) -> bool {
        self.window_index(window).is_ok_and(|index| {
            let owner = &self.windows[index];
            owner.close.as_ref().is_some_and(|plan|
                (!plan.window_close || owner.tabs.len() == plan.targets.len())
                    && plan.targets.iter().any(|target| target.tab == question.tab && target.check == question.check))
        }) && self.observe_tab(question.tab, |app| app.close_preflight_prompt_current(question.check)).unwrap_or(false)
    }

    fn release_close_plan(&mut self, plan: ClosePlan) {
        self.release_close_plan_except(plan, None);
    }

    fn release_close_plan_except(&mut self, plan: ClosePlan, retained: Option<&ClosePlan>) {
        for target in plan.targets {
            if retained.is_some_and(|plan| plan.targets.iter().any(|other| {
                other.tab == target.tab && other.check == target.check
            })) {
                continue;
            }
            let _ = self.with_tab(target.tab, |app| app.release_close_preflight(target.check));
        }
    }
}
