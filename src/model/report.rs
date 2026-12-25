//! The work report: which tasks were completed in a period, grouped by project (pure; the PDF layout is `pdf.rs`).

use super::types::{Data, Project, Status, Task};
use super::ProfileFilter;
use chrono::NaiveDate;

/// A task (or subtask) that was completed; `date` is the last completion in the period, `times` how many
/// occurrences of a repeating task were completed.
pub struct Done<'a> {
    pub task: &'a Task,
    pub date: Option<NaiveDate>,
    pub times: usize,
}

pub struct Entry<'a> {
    pub top: Done<'a>,
    /// The parent was not completed in the period: it is only there to show where the subtasks belong.
    pub context: bool,
    pub subs: Vec<Done<'a>>,
}

pub struct Group<'a> {
    /// `None` is the Inbox.
    pub project: Option<&'a Project>,
    pub entries: Vec<Entry<'a>>,
}

impl Group<'_> {
    /// Completed tasks and subtasks (context parents do not count).
    pub fn counts(&self) -> (usize, usize) {
        let subs: usize = self.entries.iter().map(|e| e.subs.len()).sum();
        (self.entries.iter().filter(|e| !e.context).count() + subs, subs)
    }
}

/// Completions of `t` inside `range` (`None` = ever): how many, and the last date.
fn completions(t: &Task, range: Option<(NaiveDate, NaiveDate)>) -> Option<(usize, Option<NaiveDate>)> {
    if t.status == Status::Cancelled {
        return None;
    }
    let inside = |d: NaiveDate| range.map_or(true, |(f, e)| d >= f && d <= e);
    // Old data has no occurrence entries in the log: fall back to the occurrence dates.
    let mut occ: Vec<NaiveDate> = t.status_log.iter().filter(|c| c.occurrence.is_some()).map(|c| c.at.date()).collect();
    if occ.is_empty() {
        occ = t.done_dates.clone();
    }
    occ.retain(|d| inside(*d));
    if let Some(last) = occ.iter().max() {
        return Some((occ.len(), Some(*last)));
    }
    if t.status != Status::Done {
        return None;
    }
    match t.completed_at.map(|a| a.date()) {
        Some(d) => inside(d).then_some((1, Some(d))),
        // Done long ago, without a date: only the whole-list report knows it.
        None => range.is_none().then_some((1, None)),
    }
}

fn key(d: &Done) -> (bool, Option<NaiveDate>) {
    (d.date.is_none(), d.date)
}

/// Tasks `keep` accepts (and the profile filter allows) that were completed in `range`, grouped by project:
/// projects A-Z, the Inbox last; in a group by completion date; subtasks under their parent.
pub fn completed<'a>(data: &'a Data, range: Option<(NaiveDate, NaiveDate)>, filter: ProfileFilter, keep: impl Fn(&Task) -> bool) -> Vec<Group<'a>> {
    let mut groups: Vec<Group<'a>> = Vec::new();
    let done = |t: &'a Task| completions(t, range).filter(|_| !t.idea && keep(t) && filter.allows(t.profile)).map(|(times, date)| Done { task: t, date, times });
    let group_of = |groups: &mut Vec<Group<'a>>, t: &Task| -> usize {
        let p = t.project_id.as_deref().and_then(|id| data.project(id));
        let id = p.map(|p| p.id.as_str());
        groups.iter().position(|g| g.project.map(|p| p.id.as_str()) == id).unwrap_or_else(|| {
            groups.push(Group { project: p, entries: Vec::new() });
            groups.len() - 1
        })
    };
    let parent_of = |t: &Task| t.parent_id.as_deref().and_then(|id| data.task(id));
    for t in data.tasks.iter().filter(|t| parent_of(t).is_none()) {
        if let Some(d) = done(t) {
            let gi = group_of(&mut groups, t);
            groups[gi].entries.push(Entry { top: d, context: false, subs: Vec::new() });
        }
    }
    for t in data.tasks.iter() {
        let (Some(p), Some(d)) = (parent_of(t), done(t)) else { continue };
        let gi = group_of(&mut groups, p);
        let at = groups[gi].entries.iter().position(|e| e.top.task.id == p.id);
        match at {
            Some(i) => groups[gi].entries[i].subs.push(d),
            // The parent was not completed in the period: it is only context.
            None => groups[gi].entries.push(Entry { top: Done { task: p, date: None, times: 0 }, context: true, subs: vec![d] }),
        }
    }
    for g in &mut groups {
        for e in &mut g.entries {
            e.subs.sort_by_key(key);
        }
        g.entries.sort_by_key(|e| e.subs.first().filter(|_| e.context).map_or(key(&e.top), key));
    }
    groups.sort_by_key(|g| (g.project.is_none(), g.project.map(|p| p.name.to_lowercase())));
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Profile, RecKind, Recurrence};

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
    }
    fn at(day: u32) -> chrono::NaiveDateTime {
        d(day).and_hms_opt(10, 0, 0).unwrap()
    }
    fn proj(id: &str, name: &str, profile: Profile, archived: bool) -> Project {
        Project { id: id.into(), profile, name: name.into(), description: String::new(), color: 0x336699, archived, created: at(1) }
    }
    fn done(title: &str, project: Option<&str>, day: u32) -> Task {
        let mut t = Task::new(Profile::Work, title, at(1));
        t.project_id = project.map(Into::into);
        t.set_status(Status::Done, at(day));
        t
    }
    fn sub(mut t: Task, parent: &Task) -> Task {
        t.parent_id = Some(parent.id.clone());
        t.project_id = parent.project_id.clone();
        t
    }
    fn data(tasks: Vec<Task>) -> Data {
        let mut x = Data::default();
        x.projects = vec![proj("b", "beta", Profile::Work, false), proj("a", "Alpha", Profile::Work, true), proj("p", "Home", Profile::Personal, false)];
        x.tasks = tasks;
        x
    }
    fn titles(g: &[Group]) -> Vec<String> {
        g.iter().flat_map(|g| g.entries.iter().map(|e| e.top.task.title.clone())).collect()
    }
    fn run(x: &Data, from: u32, to: u32) -> Vec<Group<'_>> {
        completed(x, Some((d(from), d(to))), ProfileFilter::All, |_| true)
    }

    #[test]
    fn period_ends_are_inclusive_and_only_done_counts() {
        let mut open = done("open", Some("a"), 15);
        open.set_status(Status::Todo, at(15));
        let mut cancelled = done("cancelled", Some("a"), 15);
        cancelled.set_status(Status::Cancelled, at(15));
        let mut nodate = done("nodate", Some("a"), 15);
        nodate.completed_at = None;
        let x = data(vec![done("first", Some("a"), 14), done("last", Some("a"), 20), done("before", Some("a"), 13), done("after", Some("a"), 21), open, cancelled, nodate]);
        assert_eq!(titles(&run(&x, 14, 20)), ["first", "last"]);
        // Whole list: every Done task, the undated one last, no date.
        let all = completed(&x, None, ProfileFilter::All, |_| true);
        assert_eq!(titles(&all), ["before", "first", "last", "after", "nodate"]);
        assert_eq!(all[0].entries[4].top.date, None);
    }

    #[test]
    fn trashed_tasks_are_not_in_the_data() {
        let mut x = data(vec![done("gone", Some("a"), 15), done("kept", Some("a"), 15)]);
        x.trash_task(&x.tasks[0].id.clone(), at(16));
        assert_eq!(titles(&run(&x, 14, 20)), ["kept"]);
    }

    #[test]
    fn repeating_task_is_one_entry_with_a_count() {
        let mut t = Task::new(Profile::Work, "standup", at(1));
        t.project_id = Some("a".into());
        t.scheduled = Some(d(1));
        t.recurrence = Some(Recurrence { kind: RecKind::Daily, interval: 1, until: None });
        for day in [14, 15, 16, 22] {
            t.done_dates.push(d(day));
            t.log_occurrence(d(day), at(day));
        }
        let mut old = t.clone();
        old.id = "old".into();
        old.status_log.clear(); // data from before the log
        old.done_dates = vec![d(14), d(15), d(16), d(22)];
        let x = data(vec![t, old]);
        let g = run(&x, 14, 20);
        assert_eq!(g[0].entries.len(), 2);
        for e in &g[0].entries {
            assert_eq!((e.top.times, e.top.date), (3, Some(d(16))));
        }
        assert_eq!(g[0].counts(), (2, 0));
    }

    #[test]
    fn subtasks_sit_under_their_parent_or_a_shared_context_row() {
        let parent = done("parent", Some("b"), 15);
        let s1 = sub(done("in", None, 16), &parent);
        let s2 = sub(done("out", None, 25), &parent);
        let mut open = Task::new(Profile::Work, "open parent", at(1));
        open.project_id = Some("b".into());
        let c1 = sub(done("c1", None, 18), &open);
        let c2 = sub(done("c2", None, 17), &open);
        // Subtasks listed before their parents must still end up under them.
        let x = data(vec![s2, s1, c1, c2, parent, open]);
        let g = run(&x, 14, 20);
        assert_eq!(g.len(), 1);
        let e = &g[0].entries;
        assert_eq!(e.len(), 2);
        assert!(!e[0].context && e[0].top.task.title == "parent" && e[0].subs.len() == 1 && e[0].subs[0].task.title == "in");
        assert!(e[1].context && e[1].top.task.title == "open parent" && e[1].top.date.is_none());
        assert_eq!(e[1].subs.iter().map(|s| s.task.title.as_str()).collect::<Vec<_>>(), ["c2", "c1"]);
        // parent + 1 subtask + 2 context subtasks; the context row itself is not counted.
        assert_eq!(g[0].counts(), (4, 3));
    }

    #[test]
    fn context_parent_is_placed_at_its_earliest_subtask() {
        let mut open = Task::new(Profile::Work, "ctx", at(1));
        open.project_id = Some("b".into());
        let s = sub(done("s", None, 15), &open);
        let x = data(vec![done("late", Some("b"), 18), done("early", Some("b"), 14), s, open]);
        assert_eq!(titles(&run(&x, 14, 20)), ["early", "ctx", "late"]);
    }

    #[test]
    fn projects_are_sorted_with_the_inbox_last_and_filters_apply() {
        let mut personal = done("p", Some("p"), 15);
        personal.profile = Profile::Personal;
        let x = data(vec![done("inbox", None, 15), done("b", Some("b"), 16), done("a", Some("a"), 17), personal]);
        let g = run(&x, 14, 20);
        assert_eq!(g.iter().map(|g| g.project.map_or("Inbox", |p| p.name.as_str())).collect::<Vec<_>>(), ["Alpha", "beta", "Home", "Inbox"]);
        // Archived "Alpha" is included; the profile filter and the scope drop the rest.
        let work = completed(&x, Some((d(14), d(20))), ProfileFilter::Work, |_| true);
        assert_eq!(titles(&work), ["a", "b", "inbox"]);
        let one = completed(&x, Some((d(14), d(20))), ProfileFilter::All, |t| t.project_id.as_deref() == Some("b"));
        assert_eq!(titles(&one), ["b"]);
    }
}
