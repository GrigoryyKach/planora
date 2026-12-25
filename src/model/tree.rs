//! Subtasks: a task can have subtasks, one level deep. A subtask is a full task (same fields, same editor);
//! it only adds `parent_id` and shares the parent's profile and project. The order of the subtasks of one
//! parent is their order in `Data::tasks`.

use super::calendar::set_status;
use super::types::{Data, Id, Profile, Status, Task};
use chrono::NaiveDateTime;
use std::collections::HashSet;

/// Why a task cannot become a subtask of another one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SubtaskError {
    NoSuchTask,
    NoSuchParent,
    /// A task cannot be its own subtask.
    SameTask,
    /// Depth is one level: a subtask cannot have subtasks.
    ParentIsSubtask,
    /// A task that has subtasks of its own cannot become a subtask.
    HasSubtasks,
    /// Repeating subtasks are not supported (the series would have no clear meaning inside a parent).
    Recurring,
}

/// Result of `Data::count_items`.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct ItemCounts {
    /// Done tasks and subtasks.
    pub done: usize,
    /// Everything except cancelled.
    pub total: usize,
    /// Neither done nor cancelled.
    pub open: usize,
    /// Nearest deadline among the open ones.
    pub next_deadline: Option<chrono::NaiveDate>,
}

impl Data {
    /// Subtasks of `parent`, in their order.
    pub fn subtasks_of(&self, parent: &str) -> Vec<&Task> {
        self.tasks.iter().filter(|t| t.parent_id.as_deref() == Some(parent)).collect()
    }

    pub fn has_subtasks(&self, id: &str) -> bool {
        self.tasks.iter().any(|t| t.parent_id.as_deref() == Some(id))
    }

    /// The parent of a subtask.
    pub fn parent_of(&self, task: &Task) -> Option<&Task> {
        task.parent_id.as_deref().and_then(|p| self.task(p))
    }

    /// `(done, total)` of the subtasks. Cancelled subtasks are left out of both numbers.
    pub fn subtask_progress(&self, parent: &str) -> (usize, usize) {
        let subs = self.subtasks_of(parent);
        let total = subs.iter().filter(|s| !s.is_cancelled()).count();
        let done = subs.iter().filter(|s| s.status == Status::Done).count();
        (done, total)
    }

    /// Subtasks that are neither done nor cancelled.
    pub fn open_subtask_count(&self, parent: &str) -> usize {
        self.subtasks_of(parent).iter().filter(|s| !s.is_closed()).count()
    }

    /// Every subtask is done (there is at least one). The parent is *not* completed automatically; the UI only
    /// suggests it.
    pub fn all_subtasks_done(&self, parent: &str) -> bool {
        let (done, total) = self.subtask_progress(parent);
        total > 0 && done == total
    }

    /// Work counted the way people see it: every task and every subtask is one item. `scope` picks the items
    /// (subtasks share their parent's profile and project, so one test on the task is enough).
    pub fn count_items(&self, scope: impl Fn(&Task) -> bool) -> ItemCounts {
        let mut c = ItemCounts::default();
        for t in self.tasks.iter().filter(|t| !t.idea && scope(t)) {
            if t.status != Status::Cancelled {
                c.total += 1;
            }
            if t.status == Status::Done {
                c.done += 1;
            }
            if !t.is_closed() {
                c.open += 1;
                c.next_deadline = match (c.next_deadline, t.deadline) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
            }
        }
        c
    }

    /// Can `id` become a subtask of `parent`? (The depth guard.)
    pub fn can_make_subtask(&self, id: &str, parent: &str) -> Result<(), SubtaskError> {
        let task = self.task(id).ok_or(SubtaskError::NoSuchTask)?;
        let p = self.task(parent).ok_or(SubtaskError::NoSuchParent)?;
        if id == parent {
            return Err(SubtaskError::SameTask);
        }
        if p.parent_id.is_some() {
            return Err(SubtaskError::ParentIsSubtask);
        }
        if self.has_subtasks(id) {
            return Err(SubtaskError::HasSubtasks);
        }
        if task.recurrence.is_some() {
            return Err(SubtaskError::Recurring);
        }
        Ok(())
    }

    /// Where a new or moved subtask of `parent` goes: right after its last sibling, else right after the parent.
    fn subtask_slot(&self, parent: &str) -> usize {
        let last_sibling = self.tasks.iter().rposition(|t| t.parent_id.as_deref() == Some(parent));
        last_sibling.or_else(|| self.tasks.iter().position(|t| t.id == parent)).map_or(self.tasks.len(), |i| i + 1)
    }

    /// Turns a task into the last subtask of `parent`. The task takes the parent's profile and project.
    pub fn make_subtask(&mut self, id: &str, parent: &str, now: NaiveDateTime) -> Result<(), SubtaskError> {
        self.can_make_subtask(id, parent)?;
        let pos = self.tasks.iter().position(|t| t.id == id).ok_or(SubtaskError::NoSuchTask)?;
        let mut task = self.tasks.remove(pos);
        let (profile, project, idea) = {
            let p = self.task(parent).ok_or(SubtaskError::NoSuchParent)?;
            (p.profile, p.project_id.clone(), p.idea)
        };
        task.idea = idea;
        task.parent_id = Some(parent.to_string());
        task.profile = profile;
        task.project_id = project;
        task.updated = now;
        let slot = self.subtask_slot(parent);
        self.tasks.insert(slot.min(self.tasks.len()), task);
        Ok(())
    }

    /// Turns a subtask back into a normal task (it keeps its profile and project). `false` if it is not a subtask.
    pub fn convert_to_task(&mut self, id: &str, now: NaiveDateTime) -> bool {
        match self.task_mut(id) {
            Some(t) if t.parent_id.is_some() => {
                t.parent_id = None;
                t.updated = now;
                true
            }
            _ => false,
        }
    }

    /// Adds a subtask at the end of the parent's subtasks. `None` if the parent is missing or is a subtask itself.
    pub fn add_subtask(&mut self, parent: &str, title: &str, now: NaiveDateTime) -> Option<Id> {
        let p = self.task(parent).filter(|p| p.parent_id.is_none())?;
        let mut t = Task::new(p.profile, title, now);
        t.project_id = p.project_id.clone();
        t.idea = p.idea;
        t.parent_id = Some(parent.to_string());
        let id = t.id.clone();
        let slot = self.subtask_slot(parent);
        self.tasks.insert(slot.min(self.tasks.len()), t);
        Some(id)
    }

    /// Moves the subtask `id` to position `to` among the subtasks of `parent` (0 = first). Other tasks do not move.
    pub fn move_subtask(&mut self, parent: &str, id: &str, to: usize) -> bool {
        let slots: Vec<usize> = self.tasks.iter().enumerate().filter(|(_, t)| t.parent_id.as_deref() == Some(parent)).map(|(i, _)| i).collect();
        let Some(from) = slots.iter().position(|&i| self.tasks[i].id == id) else { return false };
        let to = to.min(slots.len() - 1);
        if from == to {
            return true;
        }
        let mut items: Vec<Task> = slots.iter().map(|&i| self.tasks[i].clone()).collect();
        let item = items.remove(from);
        items.insert(to, item);
        for (slot, item) in slots.into_iter().zip(items) {
            self.tasks[slot] = item;
        }
        true
    }

    /// Moves the task `id` (a top-level task together with its subtasks, or a single subtask) inside the list a
    /// view shows. `visible` holds the ids of the siblings that are displayed, in display order (the dragged task
    /// included); `to` is the number of the *other* displayed tasks that end up before it.
    ///
    /// The task is placed right before the displayed task that follows it, or right after the last displayed one
    /// (with that task's subtasks). Tasks that are not displayed (filtered out, hidden, other projects) keep their
    /// order among themselves. Returns `false` and changes nothing when the task stays where it is.
    pub fn reorder(&mut self, id: &str, visible: &[Id], to: usize) -> bool {
        let Some(cur) = visible.iter().position(|v| v == id) else { return false };
        let others: Vec<&Id> = visible.iter().filter(|v| v.as_str() != id).collect();
        let to = to.min(others.len());
        if to == cur || others.is_empty() || self.task(id).is_none() {
            return false;
        }
        let in_block = |t: &Task, root: &str| t.id == root || t.parent_id.as_deref() == Some(root);
        let anchor = others.get(to).map_or_else(|| others[others.len() - 1].clone(), |a| (*a).clone());
        let after = to >= others.len();
        if !self.tasks.iter().any(|t| t.id == anchor) {
            return false;
        }
        let mut block = Vec::new();
        let mut rest = Vec::with_capacity(self.tasks.len());
        for t in std::mem::take(&mut self.tasks) {
            if in_block(&t, id) {
                block.push(t);
            } else {
                rest.push(t);
            }
        }
        let at = if after {
            rest.iter().rposition(|t| in_block(t, &anchor)).map_or(rest.len(), |i| i + 1)
        } else {
            rest.iter().position(|t| t.id == anchor).unwrap_or(rest.len())
        };
        rest.splice(at..at, block);
        self.tasks = rest;
        true
    }

    /// Turns a top-level task into an idea or back, together with its subtasks. `false` if nothing changed.
    pub fn set_idea(&mut self, id: &str, idea: bool, now: NaiveDateTime) -> bool {
        match self.task_mut(id) {
            Some(t) if t.parent_id.is_none() && t.idea != idea => {
                t.idea = idea;
                t.updated = now;
            }
            _ => return false,
        }
        self.sync_children(id);
        true
    }

    /// Copies the parent's profile, project and kind to its subtasks (call after the parent changed).
    pub fn sync_children(&mut self, parent: &str) {
        let Some((profile, project, idea)) = self.task(parent).map(|p| (p.profile, p.project_id.clone(), p.idea)) else { return };
        for t in self.tasks.iter_mut().filter(|t| t.parent_id.as_deref() == Some(parent)) {
            t.profile = profile;
            t.project_id = project.clone();
            t.idea = idea;
        }
    }

    /// Moves a top-level task, and with it its subtasks, to another profile or project. A subtask cannot be moved
    /// on its own (it lives where its parent lives): returns `false` then.
    pub fn set_location(&mut self, id: &str, profile: Profile, project: Option<String>, now: NaiveDateTime) -> bool {
        match self.task_mut(id) {
            Some(t) if t.parent_id.is_none() => {
                t.profile = profile;
                t.project_id = project;
                t.updated = now;
            }
            _ => return false,
        }
        self.sync_children(id);
        true
    }

    /// Marks the task done together with all its open subtasks.
    pub fn complete_with_subtasks(&mut self, id: &str, now: NaiveDateTime) {
        for t in self.tasks.iter_mut().filter(|t| t.parent_id.as_deref() == Some(id) && !t.is_closed()) {
            set_status(t, Status::Done, now);
        }
        if let Some(t) = self.task_mut(id) {
            set_status(t, Status::Done, now);
        }
    }

    /// Marks only the task done and leaves its subtasks as they are.
    pub fn complete_only(&mut self, id: &str, now: NaiveDateTime) {
        if let Some(t) = self.task_mut(id) {
            set_status(t, Status::Done, now);
        }
    }

    /// All tasks that match a search text (title or description), subtasks included.
    pub fn search(&self, query: &str) -> Vec<&Task> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        self.tasks.iter().filter(|x| x.title.to_lowercase().contains(&q) || crate::app::plain_description(&x.description).to_lowercase().contains(&q)).collect()
    }

    /// Repairs the parent links after loading or importing: a subtask whose parent is missing, is itself a
    /// subtask, or is the task itself becomes a normal task, and every subtask takes its parent's location.
    pub fn normalize(&mut self) {
        let top: HashSet<Id> = self.tasks.iter().filter(|t| t.parent_id.is_none()).map(|t| t.id.clone()).collect();
        for t in &mut self.tasks {
            if t.parent_id.as_ref().is_some_and(|p| *p == t.id || !top.contains(p)) {
                t.parent_id = None;
            }
        }
        let parents: Vec<Id> = self.tasks.iter().filter(|t| t.parent_id.is_some()).filter_map(|t| t.parent_id.clone()).collect::<HashSet<_>>().into_iter().collect();
        for p in parents {
            self.sync_children(&p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::types::{RecKind, Recurrence};
    use chrono::NaiveDate;

    fn now() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, 24).unwrap().and_hms_opt(9, 0, 0).unwrap()
    }
    fn task(data: &mut Data, title: &str) -> Id {
        let t = Task::new(Profile::Personal, title, now());
        let id = t.id.clone();
        data.tasks.push(t);
        id
    }
    fn titles(data: &Data, parent: &str) -> Vec<String> {
        data.subtasks_of(parent).iter().map(|t| t.title.clone()).collect()
    }

    #[test]
    fn depth_is_one_level() {
        let mut d = Data::default();
        let a = task(&mut d, "A");
        let b = task(&mut d, "B");
        let c = task(&mut d, "C");
        assert_eq!(d.make_subtask(&b, &a, now()), Ok(()));
        // A subtask cannot become a parent, and a parent cannot become a subtask.
        assert_eq!(d.can_make_subtask(&c, &b), Err(SubtaskError::ParentIsSubtask));
        assert_eq!(d.make_subtask(&c, &b, now()), Err(SubtaskError::ParentIsSubtask));
        assert_eq!(d.can_make_subtask(&a, &c), Err(SubtaskError::HasSubtasks));
        assert_eq!(d.can_make_subtask(&a, &a), Err(SubtaskError::SameTask));
        assert_eq!(d.can_make_subtask("nope", &a), Err(SubtaskError::NoSuchTask));
        assert_eq!(d.can_make_subtask(&c, "nope"), Err(SubtaskError::NoSuchParent));
        // add_subtask refuses a subtask as the parent too.
        assert!(d.add_subtask(&b, "deeper", now()).is_none());
        assert!(d.add_subtask(&a, "fine", now()).is_some());
        assert!(d.tasks.iter().all(|t| t.parent_id.as_ref().is_none_or(|p| d.task(p).unwrap().parent_id.is_none())));
    }

    #[test]
    fn recurring_tasks_cannot_become_subtasks() {
        let mut d = Data::default();
        let a = task(&mut d, "A");
        let r = task(&mut d, "Repeating");
        d.task_mut(&r).unwrap().recurrence = Some(Recurrence { kind: RecKind::Daily, interval: 1, until: None });
        assert_eq!(d.make_subtask(&r, &a, now()), Err(SubtaskError::Recurring));
        assert!(d.task(&r).unwrap().parent_id.is_none());
    }

    #[test]
    fn convert_to_subtask_and_back_keeps_everything() {
        let mut d = Data::default();
        d.projects.push(super::super::types::Project {
            id: "p1".into(),
            profile: Profile::Work,
            name: "Video".into(),
            description: String::new(),
            color: 0,
            archived: false,
            created: now(),
        });
        let parent = task(&mut d, "Make video");
        {
            let p = d.task_mut(&parent).unwrap();
            p.profile = Profile::Work;
            p.project_id = Some("p1".into());
        }
        let other = task(&mut d, "Write script");
        {
            let t = d.task_mut(&other).unwrap();
            t.description = "notes".into();
            t.scheduled = NaiveDate::from_ymd_opt(2026, 11, 25);
            t.checklist.push(crate::model::types::CheckItem { text: "x".into(), done: true });
            t.priority = Some(crate::model::types::Priority::High);
        }
        let before = d.task(&other).unwrap().clone();
        d.make_subtask(&other, &parent, now()).unwrap();
        let sub = d.task(&other).unwrap();
        assert_eq!(sub.parent_id.as_deref(), Some(parent.as_str()));
        assert_eq!((sub.profile, sub.project_id.as_deref()), (Profile::Work, Some("p1")));
        assert_eq!(sub.description, "notes");
        assert_eq!(sub.scheduled, before.scheduled);
        assert_eq!(sub.checklist, before.checklist);
        assert!(d.convert_to_task(&other, now()));
        let back = d.task(&other).unwrap();
        assert!(back.parent_id.is_none());
        // Everything but the location, the parent link and the timestamp is unchanged.
        assert_eq!((back.title.as_str(), back.description.as_str(), back.scheduled, back.priority), (before.title.as_str(), "notes", before.scheduled, before.priority));
        assert_eq!(back.project_id.as_deref(), Some("p1"));
        // Converting a normal task does nothing.
        assert!(!d.convert_to_task(&parent, now()));
    }

    #[test]
    fn moving_the_parent_moves_its_subtasks() {
        let mut d = Data::default();
        let a = task(&mut d, "A");
        let s1 = d.add_subtask(&a, "s1", now()).unwrap();
        let s2 = d.add_subtask(&a, "s2", now()).unwrap();
        assert!(d.set_location(&a, Profile::Work, Some("proj".into()), now()));
        for id in [&a, &s1, &s2] {
            let t = d.task(id).unwrap();
            assert_eq!((t.profile, t.project_id.as_deref()), (Profile::Work, Some("proj")));
        }
        // A subtask cannot be moved away from its parent.
        assert!(!d.set_location(&s1, Profile::Personal, None, now()));
        assert_eq!(d.task(&s1).unwrap().project_id.as_deref(), Some("proj"));
    }

    #[test]
    fn subtask_order_is_kept_per_parent() {
        let mut d = Data::default();
        let a = task(&mut d, "A");
        let b = task(&mut d, "B");
        for t in ["a1", "a2", "a3"] {
            d.add_subtask(&a, t, now());
        }
        for t in ["b1", "b2"] {
            d.add_subtask(&b, t, now());
        }
        assert_eq!(titles(&d, &a), ["a1", "a2", "a3"]);
        let a3 = d.subtasks_of(&a)[2].id.clone();
        assert!(d.move_subtask(&a, &a3, 0));
        assert_eq!(titles(&d, &a), ["a3", "a1", "a2"]);
        // The other parent and the top-level order did not change.
        assert_eq!(titles(&d, &b), ["b1", "b2"]);
        let top: Vec<_> = d.tasks.iter().filter(|t| t.parent_id.is_none()).map(|t| t.title.as_str()).collect();
        assert_eq!(top, ["A", "B"]);
        // Moving past the end clamps; an unknown id is refused.
        let a3 = d.subtasks_of(&a)[0].id.clone();
        assert!(d.move_subtask(&a, &a3, 99));
        assert_eq!(titles(&d, &a), ["a1", "a2", "a3"]);
        assert!(!d.move_subtask(&a, &b, 0));
    }

    #[test]
    fn progress_and_completion_rules() {
        let mut d = Data::default();
        let a = task(&mut d, "A");
        let ids: Vec<Id> = (0..4).map(|i| d.add_subtask(&a, &format!("s{i}"), now()).unwrap()).collect();
        assert_eq!(d.subtask_progress(&a), (0, 4));
        assert!(!d.all_subtasks_done(&a));
        set_status(d.task_mut(&ids[0]).unwrap(), Status::Done, now());
        set_status(d.task_mut(&ids[1]).unwrap(), Status::Cancelled, now());
        // Cancelled subtasks are not counted at all.
        assert_eq!(d.subtask_progress(&a), (1, 3));
        assert_eq!(d.open_subtask_count(&a), 2);
        // Finishing the last open subtask does not complete the parent.
        for id in &ids[2..] {
            set_status(d.task_mut(id).unwrap(), Status::Done, now());
        }
        assert!(d.all_subtasks_done(&a));
        assert_eq!(d.task(&a).unwrap().status, Status::Todo);
        // No subtasks, no "all done".
        let lone = task(&mut d, "lone");
        assert!(!d.all_subtasks_done(&lone));
    }

    #[test]
    fn completing_the_parent_asks_and_applies_either_choice() {
        let mut d = Data::default();
        let a = task(&mut d, "A");
        let s1 = d.add_subtask(&a, "s1", now()).unwrap();
        let s2 = d.add_subtask(&a, "s2", now()).unwrap();
        set_status(d.task_mut(&s2).unwrap(), Status::Cancelled, now());
        let mut only = d.clone();
        only.complete_only(&a, now());
        assert_eq!(only.task(&a).unwrap().status, Status::Done);
        assert_eq!(only.task(&s1).unwrap().status, Status::Todo);
        assert_eq!(only.open_subtask_count(&a), 1);
        d.complete_with_subtasks(&a, now());
        assert_eq!(d.task(&a).unwrap().status, Status::Done);
        assert_eq!(d.task(&s1).unwrap().status, Status::Done);
        assert!(d.task(&s1).unwrap().completed_at.is_some());
        // A cancelled subtask stays cancelled.
        assert_eq!(d.task(&s2).unwrap().status, Status::Cancelled);
    }

    #[test]
    fn normalize_repairs_broken_links() {
        let mut d = Data::default();
        let a = task(&mut d, "A");
        let b = task(&mut d, "B");
        d.task_mut(&a).unwrap().project_id = Some("p".into());
        d.task_mut(&b).unwrap().parent_id = Some(a.clone());
        let orphan = task(&mut d, "orphan");
        d.task_mut(&orphan).unwrap().parent_id = Some("gone".into());
        let deep = task(&mut d, "deep");
        d.task_mut(&deep).unwrap().parent_id = Some(b.clone());
        let selfref = task(&mut d, "self");
        d.task_mut(&selfref).unwrap().parent_id = Some(selfref.clone());
        d.normalize();
        assert_eq!(d.task(&b).unwrap().parent_id.as_deref(), Some(a.as_str()));
        assert_eq!(d.task(&b).unwrap().project_id.as_deref(), Some("p"));
        for id in [&orphan, &deep, &selfref] {
            assert!(d.task(id).unwrap().parent_id.is_none());
        }
    }

    fn order(d: &Data) -> Vec<String> {
        d.tasks.iter().map(|t| t.title.clone()).collect()
    }
    fn tops(d: &Data) -> Vec<Id> {
        d.tasks.iter().filter(|t| t.parent_id.is_none()).map(|t| t.id.clone()).collect()
    }

    #[test]
    fn reorder_moves_a_task_with_its_subtasks() {
        let mut d = Data::default();
        let a = task(&mut d, "A");
        d.add_subtask(&a, "a1", now());
        d.add_subtask(&a, "a2", now());
        let b = task(&mut d, "B");
        let c = task(&mut d, "C");
        d.add_subtask(&c, "c1", now());
        let vis = tops(&d);
        // Down: A goes after C.
        assert!(d.reorder(&a, &vis, 2));
        assert_eq!(order(&d), ["B", "C", "c1", "A", "a1", "a2"]);
        // Up to the start: C goes first.
        let vis = tops(&d);
        assert!(d.reorder(&c, &vis, 0));
        assert_eq!(order(&d), ["C", "c1", "B", "A", "a1", "a2"]);
        // Same place: nothing changes.
        let vis = tops(&d);
        assert!(!d.reorder(&b, &vis, 1));
        assert!(!d.reorder("nope", &vis, 0));
        // One step down (past the next block).
        assert!(d.reorder(&c, &vis, 1));
        assert_eq!(order(&d), ["B", "C", "c1", "A", "a1", "a2"]);
        // To the end.
        let vis = tops(&d);
        assert!(d.reorder(&b, &vis, 99));
        assert_eq!(order(&d), ["C", "c1", "A", "a1", "a2", "B"]);
        // Subtasks keep their parents.
        assert_eq!(titles(&d, &a), ["a1", "a2"]);
        assert_eq!(titles(&d, &c), ["c1"]);
    }

    #[test]
    fn reorder_with_a_filter_and_other_projects_mixed_in() {
        let mut d = Data::default();
        let a = task(&mut d, "A");
        let x = task(&mut d, "X (other project)");
        let b = task(&mut d, "B");
        let h = task(&mut d, "H (hidden)");
        let c = task(&mut d, "C");
        // The view shows A, B, C only. Moving A after C lands right behind C; X and H keep their order.
        let vis = vec![a.clone(), b.clone(), c.clone()];
        assert!(d.reorder(&a, &vis, 2));
        assert_eq!(order(&d), ["X (other project)", "B", "H (hidden)", "C", "A"]);
        // Moving C before B lands right before B.
        let vis = vec![b.clone(), c.clone(), a.clone()];
        assert!(d.reorder(&c, &vis, 0));
        assert_eq!(order(&d), ["X (other project)", "C", "B", "H (hidden)", "A"]);
        let _ = (x, h);
    }

    #[test]
    fn reorder_a_subtask_stays_inside_its_parent() {
        let mut d = Data::default();
        let a = task(&mut d, "A");
        let s: Vec<Id> = ["s1", "s2", "s3"].iter().map(|t| d.add_subtask(&a, t, now()).unwrap()).collect();
        let b = task(&mut d, "B");
        d.add_subtask(&b, "b1", now());
        assert!(d.reorder(&s[0], &s, 2));
        assert_eq!(order(&d), ["A", "s2", "s3", "s1", "B", "b1"]);
        assert!(d.reorder(&s[0], &[s[1].clone(), s[2].clone(), s[0].clone()], 0));
        assert_eq!(order(&d), ["A", "s1", "s2", "s3", "B", "b1"]);
    }

    #[test]
    fn counts_include_subtasks() {
        // 5 tasks and 6 subtasks, one subtask done: "1 of 11".
        let mut d = Data::default();
        let mut parents = Vec::new();
        for i in 0..5 {
            parents.push(task(&mut d, &format!("t{i}")));
        }
        let mut subs = Vec::new();
        for (i, p) in parents.iter().take(2).enumerate() {
            for j in 0..3 {
                subs.push(d.add_subtask(p, &format!("s{i}{j}"), now()).unwrap());
            }
        }
        set_status(d.task_mut(&subs[0]).unwrap(), Status::Done, now());
        d.task_mut(&subs[1]).unwrap().deadline = NaiveDate::from_ymd_opt(2026, 12, 1);
        let c = d.count_items(|_| true);
        assert_eq!((c.done, c.total, c.open), (1, 11, 10));
        assert_eq!(c.next_deadline, NaiveDate::from_ymd_opt(2026, 12, 1));
        // Cancelled leave "total"; done and cancelled leave "open".
        set_status(d.task_mut(&subs[2]).unwrap(), Status::Cancelled, now());
        let c = d.count_items(|_| true);
        assert_eq!((c.done, c.total, c.open), (1, 10, 9));
        // A done subtask's deadline does not count as "next".
        set_status(d.task_mut(&subs[1]).unwrap(), Status::Done, now());
        assert_eq!(d.count_items(|_| true).next_deadline, None);
        // Scope: a different project is left out.
        d.task_mut(&parents[4]).unwrap().project_id = Some("p".into());
        assert_eq!(d.count_items(|t| t.project_id.as_deref() == Some("p")).total, 1);
    }

    #[test]
    fn search_finds_subtasks() {
        let mut d = Data::default();
        let a = task(&mut d, "Make video");
        d.add_subtask(&a, "Write script", now());
        let hits: Vec<_> = d.search("script").iter().map(|t| t.title.clone()).collect();
        assert_eq!(hits, ["Write script"]);
        assert!(d.search("  ").is_empty());
    }
}

#[cfg(test)]
mod idea_tests {
    use super::*;
    use crate::model::calendar::{items_in_range, overdue_items};
    use crate::model::reminders::{next_reminder, timed_for_reminders};
    use crate::model::report;
    use crate::model::ProfileFilter;
    use chrono::{NaiveDate, NaiveTime};

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }
    fn now() -> NaiveDateTime {
        day(20).and_hms_opt(9, 0, 0).unwrap()
    }
    fn add(d: &mut Data, title: &str, idea: bool) -> Id {
        let mut t = Task::new(Profile::Work, title, now());
        t.idea = idea;
        let id = t.id.clone();
        d.tasks.push(t);
        id
    }

    #[test]
    fn ideas_are_left_out_of_dates_reminders_counters_and_the_report() {
        let mut d = Data::default();
        // Overdue with time, planned today with time, and done.
        let late = add(&mut d, "late", true);
        let planned = add(&mut d, "planned", true);
        let done = add(&mut d, "done", true);
        for (id, date) in [(&late, day(1)), (&planned, day(20))] {
            let t = d.task_mut(id).unwrap();
            t.deadline = Some(date);
            t.deadline_time = NaiveTime::from_hms_opt(12, 0, 0);
            t.scheduled = Some(date);
            t.time = NaiveTime::from_hms_opt(11, 0, 0);
        }
        d.task_mut(&done).unwrap().set_status(Status::Done, now());
        assert!(items_in_range(&d.tasks, day(1), day(31), ProfileFilter::All, false, now()).is_empty());
        assert!(overdue_items(&d.tasks, now(), ProfileFilter::All).is_empty());
        let reminders = timed_for_reminders(&d.tasks);
        assert!(reminders.is_empty());
        assert!(next_reminder(&reminders, 10, now()).is_none());
        assert_eq!(d.count_items(|_| true), ItemCounts::default());
        assert!(report::completed(&d, None, ProfileFilter::All, |_| true).is_empty());
        // Not even as the parent context of a finished subtask.
        let sub = d.add_subtask(&planned, "s", now()).unwrap();
        d.task_mut(&sub).unwrap().set_status(Status::Done, now());
        assert!(report::completed(&d, None, ProfileFilter::All, |_| true).is_empty());
    }

    #[test]
    fn subtasks_share_the_kind_of_their_parent() {
        let mut d = Data::default();
        let idea = add(&mut d, "idea", true);
        let task = add(&mut d, "task", false);
        let a = d.add_subtask(&idea, "a", now()).unwrap();
        assert!(d.task(&a).unwrap().idea);
        let other = add(&mut d, "other", false);
        d.make_subtask(&other, &idea, now()).unwrap();
        assert!(d.task(&other).unwrap().idea);
        // A wrong flag (hand-edited file) is repaired on load.
        d.task_mut(&a).unwrap().idea = false;
        d.normalize();
        assert!(d.task(&a).unwrap().idea);
        // Converting takes the subtasks along and keeps the order; a subtask cannot be converted on its own.
        let order: Vec<Id> = d.tasks.iter().map(|t| t.id.clone()).collect();
        assert!(!d.set_idea(&a, false, now()));
        assert!(d.set_idea(&idea, false, now()));
        assert!(!d.task(&idea).unwrap().idea && !d.task(&a).unwrap().idea);
        assert!(d.set_idea(&idea, true, now()));
        assert!(d.task(&a).unwrap().idea);
        assert_eq!(d.tasks.iter().map(|t| t.id.clone()).collect::<Vec<_>>(), order);
        // "Make a separate idea" keeps the kind.
        assert!(d.convert_to_task(&a, now()));
        assert!(d.task(&a).unwrap().idea);
        // Trash and restore, also a subtask whose parent changed kind meanwhile.
        d.trash_task(&idea, now());
        d.restore_from_trash(&idea).unwrap();
        assert!(d.task(&idea).unwrap().idea && d.task(&other).unwrap().idea);
        d.trash_task(&other, now());
        d.set_idea(&idea, false, now());
        d.restore_from_trash(&other).unwrap();
        assert!(!d.task(&other).unwrap().idea);
        assert!(!d.task(&task).unwrap().idea);
    }
}
