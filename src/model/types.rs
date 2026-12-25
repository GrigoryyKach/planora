//! Plain data types of the planner. No UI code lives here.

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

/// Current on-disk schema version of `data.json`.
pub const SCHEMA_VERSION: u32 = 5;

pub type Id = String;

/// Generates a unique, URL-safe id (16 hex digits). Random per process, unique per call.
pub fn new_id() -> Id {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut h = RandomState::new().build_hasher();
    h.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    format!("{:016x}", h.finish())
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    Personal,
    Work,
}

impl Profile {
    pub const ALL: [Profile; 2] = [Profile::Personal, Profile::Work];
}

/// Which profiles the calendar and Today show.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum ProfileFilter {
    #[default]
    All,
    Personal,
    Work,
}

impl ProfileFilter {
    pub fn allows(self, p: Profile) -> bool {
        match self {
            ProfileFilter::All => true,
            ProfileFilter::Personal => p == Profile::Personal,
            ProfileFilter::Work => p == Profile::Work,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Parked: not planned yet (schema 4; this replaces "no status").
    Backlog,
    Todo,
    InProgress,
    Done,
    Cancelled,
}

impl Status {
    pub const ALL: [Status; 5] = [Status::Backlog, Status::Todo, Status::InProgress, Status::Done, Status::Cancelled];

    /// Position in `ALL` (menus, filters).
    pub fn index(self) -> usize {
        Status::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    /// Click-to-cycle order: backlog -> todo -> in progress -> done -> todo. Cancelled -> todo.
    pub fn cycle(s: Status) -> Status {
        match s {
            Status::Backlog | Status::Cancelled | Status::Done => Status::Todo,
            Status::Todo => Status::InProgress,
            Status::InProgress => Status::Done,
        }
    }
}

/// `null` (or a missing value, via `default`) is read leniently; only schema-3 files can contain it and the
/// migration has already turned it into `backlog` there.
fn status_or_backlog<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Status, D::Error> {
    Ok(Option::<Status>::deserialize(d)?.unwrap_or(Status::Backlog))
}

fn default_status() -> Status {
    Status::Todo
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Low,
    Medium,
    High,
    Urgent,
}

impl Priority {
    pub const ALL: [Priority; 4] = [Priority::Low, Priority::Medium, Priority::High, Priority::Urgent];
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum RecKind {
    Daily,
    Weekdays,
    Weekly,
    Monthly,
    /// Every `interval` days.
    Days,
}

impl RecKind {
    pub const ALL: [RecKind; 5] = [RecKind::Daily, RecKind::Weekdays, RecKind::Weekly, RecKind::Monthly, RecKind::Days];
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Recurrence {
    pub kind: RecKind,
    /// Used by `RecKind::Days` only (at least 1).
    #[serde(default = "one")]
    pub interval: u32,
    #[serde(default)]
    pub until: Option<NaiveDate>,
}

fn one() -> u32 {
    1
}

/// Per-task reminder choice.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum Remind {
    /// Use the default from the settings.
    #[default]
    Default,
    Off,
    /// This many minutes before the task time (0 = at the time).
    Min(u32),
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub struct Link {
    pub url: String,
    #[serde(default)]
    pub title: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
pub struct CheckItem {
    pub text: String,
    #[serde(default)]
    pub done: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Project {
    pub id: Id,
    pub profile: Profile,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// `0xRRGGBB`.
    pub color: u32,
    #[serde(default)]
    pub archived: bool,
    pub created: NaiveDateTime,
}

/// One step of a task's status history. `occurrence` is set for a completed occurrence of a repeating task
/// (the status itself did not change, so `from == to`).
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct StatusChange {
    pub at: NaiveDateTime,
    pub from: Status,
    pub to: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrence: Option<NaiveDate>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Task {
    pub id: Id,
    pub profile: Profile,
    /// A subtask belongs to a top-level task (schema 3). It always shares the parent's profile and project.
    /// Nesting is one level deep: the parent of a subtask is never a subtask itself.
    #[serde(default)]
    pub parent_id: Option<Id>,
    /// An idea (schema 5): kept out of Today, the calendar, reminders, counters and the PDF. A subtask has the
    /// kind of its parent. The number grew so that an older version does not turn ideas into tasks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub idea: bool,
    #[serde(default)]
    pub project_id: Option<Id>,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default = "default_status", deserialize_with = "status_or_backlog")]
    pub status: Status,
    #[serde(default)]
    pub priority: Option<Priority>,
    #[serde(default)]
    pub deadline: Option<NaiveDate>,
    /// Optional exact time of the deadline (schema 2); only meaningful together with `deadline`.
    #[serde(default)]
    pub deadline_time: Option<NaiveTime>,
    /// Day the task is planned on.
    #[serde(default)]
    pub scheduled: Option<NaiveDate>,
    /// Exact time on the scheduled day; only meaningful together with `scheduled`.
    #[serde(default)]
    pub time: Option<NaiveTime>,
    #[serde(default)]
    pub remind: Remind,
    #[serde(default)]
    pub recurrence: Option<Recurrence>,
    /// Completed occurrences of a recurring task (by occurrence date).
    #[serde(default)]
    pub done_dates: Vec<NaiveDate>,
    #[serde(default)]
    pub checklist: Vec<CheckItem>,
    pub created: NaiveDateTime,
    pub updated: NaiveDateTime,
    #[serde(default)]
    pub completed_at: Option<NaiveDateTime>,
    /// Status history, oldest first. Only real status changes and completed occurrences are recorded.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub status_log: Vec<StatusChange>,
}

impl Task {
    pub fn new(profile: Profile, title: &str, now: NaiveDateTime) -> Self {
        Task {
            id: new_id(),
            profile,
            parent_id: None,
            idea: false,
            project_id: None,
            title: title.trim().to_string(),
            description: String::new(),
            links: Vec::new(),
            status: Status::Todo,
            priority: None,
            deadline: None,
            deadline_time: None,
            scheduled: None,
            time: None,
            remind: Remind::Default,
            recurrence: None,
            done_dates: Vec::new(),
            checklist: Vec::new(),
            created: now,
            updated: now,
            completed_at: None,
            status_log: Vec::new(),
        }
    }

    /// The one place that changes `status`: records the change (only when the status really differs) and keeps
    /// `completed_at` and `updated` consistent.
    pub fn set_status(&mut self, to: Status, now: NaiveDateTime) {
        if self.status != to {
            self.status_log.push(StatusChange { at: now, from: self.status, to, occurrence: None });
        }
        self.status = to;
        self.completed_at = if to == Status::Done { Some(now) } else { None };
        self.updated = now;
    }

    /// Records that one occurrence of a repeating task was completed.
    pub fn log_occurrence(&mut self, occ: NaiveDate, now: NaiveDateTime) {
        self.status_log.push(StatusChange { at: now, from: self.status, to: self.status, occurrence: Some(occ) });
    }

    pub fn is_cancelled(&self) -> bool {
        self.status == Status::Cancelled
    }

    /// Done or cancelled (a non-recurring task counts as closed).
    pub fn is_closed(&self) -> bool {
        matches!(self.status, Status::Done | Status::Cancelled)
    }

    /// Anchor of the recurrence: the scheduled day, else the deadline.
    pub fn anchor(&self) -> Option<NaiveDate> {
        self.scheduled.or(self.deadline)
    }

    /// `(done, total)` of the checklist.
    pub fn progress(&self) -> (usize, usize) {
        (self.checklist.iter().filter(|c| c.done).count(), self.checklist.len())
    }
}

/// A deleted task (with its subtasks, when it was a parent) waiting in the Trash. Trashed tasks live outside
/// `Data::tasks`, so no list, calendar, search, count, export or reminder can ever see them.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct TrashEntry {
    /// The id of the task that was deleted (the first of `tasks`).
    pub id: Id,
    pub deleted_at: NaiveDateTime,
    /// The deleted task first, then its subtasks in their order.
    pub tasks: Vec<Task>,
    /// Where the task sat in `Data::tasks`, so a restore puts it back in the same place.
    #[serde(default)]
    pub index: usize,
    /// Name of its project when it was deleted (shown in the Trash even if the project is gone later).
    #[serde(default)]
    pub project_name: Option<String>,
    /// Title of the parent when the deleted task was a subtask.
    #[serde(default)]
    pub parent_title: Option<String>,
}

impl TrashEntry {
    pub fn root(&self) -> &Task {
        &self.tasks[0]
    }
    pub fn subtask_count(&self) -> usize {
        self.tasks.len().saturating_sub(1)
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Data {
    pub version: u32,
    #[serde(default)]
    pub projects: Vec<Project>,
    /// The vector order is the "manual" sort order. Subtasks sit in the same vector; their order among
    /// the subtasks of one parent is their order in it.
    #[serde(default)]
    pub tasks: Vec<Task>,
    /// Deleted tasks (schema 3).
    #[serde(default)]
    pub trash: Vec<TrashEntry>,
}

impl Default for Data {
    fn default() -> Self {
        Data { version: SCHEMA_VERSION, projects: Vec::new(), tasks: Vec::new(), trash: Vec::new() }
    }
}

impl Data {
    pub fn task(&self, id: &str) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }
    pub fn task_mut(&mut self, id: &str) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|t| t.id == id)
    }
    pub fn project(&self, id: &str) -> Option<&Project> {
        self.projects.iter().find(|p| p.id == id)
    }
}

#[cfg(test)]
mod status_log_tests {
    use super::*;
    use crate::model::calendar::toggle_done;
    use crate::model::Data;

    fn at(d: u32, h: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, d).unwrap().and_hms_opt(h, 0, 0).unwrap()
    }

    #[test]
    fn a_status_change_is_recorded_with_both_ends() {
        let mut t = Task::new(Profile::Work, "x", at(1, 9));
        assert!(t.status_log.is_empty());
        t.set_status(Status::InProgress, at(2, 9));
        t.set_status(Status::Done, at(3, 9));
        t.set_status(Status::InProgress, at(4, 9));
        let log: Vec<_> = t.status_log.iter().map(|c| (c.from, c.to)).collect();
        assert_eq!(log, [(Status::Todo, Status::InProgress), (Status::InProgress, Status::Done), (Status::Done, Status::InProgress)]);
        assert_eq!(t.completed_at, None);
        assert_eq!(t.updated, at(4, 9));
    }

    #[test]
    fn the_same_status_records_nothing() {
        let mut t = Task::new(Profile::Work, "x", at(1, 9));
        t.set_status(Status::Todo, at(2, 9));
        assert!(t.status_log.is_empty());
        t.set_status(Status::Done, at(3, 9));
        t.set_status(Status::Done, at(4, 9));
        assert_eq!(t.status_log.len(), 1);
        assert_eq!(t.completed_at, Some(at(4, 9)));
    }

    #[test]
    fn toggling_done_records_and_a_repeat_records_the_occurrence() {
        let mut t = Task::new(Profile::Work, "x", at(1, 9));
        toggle_done(&mut t, None, at(2, 9));
        toggle_done(&mut t, None, at(3, 9));
        assert_eq!(t.status_log.len(), 2);
        let mut r = Task::new(Profile::Work, "r", at(1, 9));
        r.scheduled = NaiveDate::from_ymd_opt(2026, 11, 9);
        r.recurrence = Some(Recurrence { kind: RecKind::Weekly, interval: 1, until: None });
        let occ = NaiveDate::from_ymd_opt(2026, 11, 9);
        toggle_done(&mut r, occ, at(9, 10));
        assert_eq!(r.status, Status::Todo);
        assert_eq!(r.status_log.len(), 1);
        assert_eq!(r.status_log[0].occurrence, occ);
        toggle_done(&mut r, occ, at(9, 11)); // un-marking adds nothing
        assert_eq!(r.status_log.len(), 1);
    }

    #[test]
    fn old_json_reads_and_an_empty_log_is_not_written() {
        let mut t = Task::new(Profile::Work, "x", at(1, 9));
        let json = serde_json::to_string(&t).unwrap();
        assert!(!json.contains("status_log"));
        let back: Task = serde_json::from_str(&json).unwrap();
        assert!(back.status_log.is_empty());
        t.set_status(Status::Done, at(2, 9));
        let json = serde_json::to_string(&t).unwrap();
        assert!(json.contains("status_log") && !json.contains("occurrence"));
        assert_eq!(serde_json::from_str::<Task>(&json).unwrap().status_log, t.status_log);
    }

    #[test]
    fn the_history_survives_the_trash() {
        let mut d = Data::default();
        let mut t = Task::new(Profile::Work, "x", at(1, 9));
        t.set_status(Status::Done, at(2, 9));
        let id = t.id.clone();
        d.tasks.push(t);
        d.trash_task(&id, at(3, 9));
        let entry = d.trash[0].id.clone();
        d.restore_from_trash(&entry).unwrap();
        assert_eq!(d.task(&id).unwrap().status_log.len(), 1);
    }
}
