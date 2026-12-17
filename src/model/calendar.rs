//! Month grid, which tasks appear on which day, overdue logic and quick task operations.

use super::recurrence::{next_occurrence, occurrences};
use super::types::{Id, Profile, ProfileFilter, Status, Task};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Weekday};
use std::collections::BTreeMap;

/// The 42 dates (6 weeks) shown for a month, starting on `week_start`.
pub fn month_grid(year: i32, month: u32, week_start: Weekday) -> Vec<NaiveDate> {
    let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap());
    let off = (7 + first.weekday().num_days_from_monday() as i64 - week_start.num_days_from_monday() as i64) % 7;
    let start = first - Duration::days(off);
    (0..42).map(|i| start + Duration::days(i)).collect()
}

/// The month `delta` months away from `(year, month)`.
pub fn shift_month(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let idx = year * 12 + (month as i32 - 1) + delta;
    (idx.div_euclid(12), (idx.rem_euclid(12) + 1) as u32)
}

/// Weekday column headers for a week starting on `week_start`.
pub fn weekday_order(week_start: Weekday) -> [Weekday; 7] {
    let mut w = week_start;
    let mut out = [week_start; 7];
    for slot in out.iter_mut() {
        *slot = w;
        w = w.succ();
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ItemKind {
    Scheduled,
    Deadline,
}

/// One chip in the calendar or a row in the Today view.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Item {
    pub task_id: Id,
    pub kind: ItemKind,
    /// The day the chip is shown on.
    pub date: NaiveDate,
    /// The occurrence date of the series (equals `date` for scheduled chips and plain tasks).
    pub occ: NaiveDate,
    pub time: Option<NaiveTime>,
    pub done: bool,
    pub overdue: bool,
    /// A plan date in the past on an open task: shown muted, never red.
    pub past: bool,
    pub profile: Profile,
}

/// Is the (occurrence of the) task finished?
pub fn is_done_on(task: &Task, occ: NaiveDate) -> bool {
    task.is_closed() || (task.recurrence.is_some() && task.done_dates.contains(&occ))
}

/// Has a deadline passed? A date-only deadline is over once the day is over; with a time, once that moment is past.
pub fn deadline_passed(date: NaiveDate, time: Option<NaiveTime>, now: NaiveDateTime) -> bool {
    date < now.date() || (date == now.date() && time.is_some_and(|t| t < now.time()))
}

/// An open, non-recurring task whose **deadline** has passed. A plan date in the past never makes a task overdue.
pub fn is_overdue(task: &Task, now: NaiveDateTime) -> bool {
    task.recurrence.is_none() && !task.is_closed() && task.deadline.is_some_and(|d| deadline_passed(d, task.deadline_time, now))
}

/// Items of all tasks that fall within `from..=to`.
pub fn items_in_range(
    tasks: &[Task],
    from: NaiveDate,
    to: NaiveDate,
    filter: ProfileFilter,
    hide_done: bool,
    now: NaiveDateTime,
) -> BTreeMap<NaiveDate, Vec<Item>> {
    let mut map: BTreeMap<NaiveDate, Vec<Item>> = BTreeMap::new();
    for t in tasks.iter().filter(|t| filter.allows(t.profile)) {
        let mut push = |kind: ItemKind, date: NaiveDate, occ: NaiveDate| {
            let done = is_done_on(t, occ);
            if hide_done && done {
                return;
            }
            let time = if kind == ItemKind::Scheduled { t.time } else { t.deadline_time };
            let overdue = kind == ItemKind::Deadline && t.recurrence.is_none() && !done && deadline_passed(date, time, now);
            let past = kind == ItemKind::Scheduled && t.recurrence.is_none() && !done && date < now.date();
            map.entry(date).or_default().push(Item {
                task_id: t.id.clone(),
                kind,
                date,
                occ,
                time,
                done,
                overdue,
                past,
                profile: t.profile,
            });
        };
        match (&t.recurrence, t.anchor()) {
            (Some(rec), Some(anchor)) => {
                if let Some(s) = t.scheduled {
                    for o in occurrences(s, rec, from, to) {
                        push(ItemKind::Scheduled, o, o);
                    }
                }
                if let Some(dl) = t.deadline {
                    let off = dl - anchor;
                    for o in occurrences(anchor, rec, from - off, to - off) {
                        push(ItemKind::Deadline, o + off, o);
                    }
                }
            }
            _ => {
                if let Some(s) = t.scheduled.filter(|s| (from..=to).contains(s)) {
                    push(ItemKind::Scheduled, s, s);
                }
                if let Some(dl) = t.deadline.filter(|d| (from..=to).contains(d)) {
                    push(ItemKind::Deadline, dl, dl);
                }
            }
        }
    }
    for items in map.values_mut() {
        items.sort_by_key(|i| (i.time.is_none(), i.time, i.kind == ItemKind::Deadline));
    }
    map
}

/// Open non-recurring tasks whose deadline has passed. Plan dates are not considered.
pub fn overdue_items(tasks: &[Task], now: NaiveDateTime, filter: ProfileFilter) -> Vec<Item> {
    let mut out = Vec::new();
    for t in tasks.iter().filter(|t| filter.allows(t.profile) && t.recurrence.is_none() && !t.is_closed()) {
        let Some(d) = t.deadline else { continue };
        if deadline_passed(d, t.deadline_time, now) {
            out.push(Item {
                task_id: t.id.clone(),
                kind: ItemKind::Deadline,
                date: d,
                occ: d,
                time: t.deadline_time,
                done: false,
                overdue: true,
                past: false,
                profile: t.profile,
            });
        }
    }
    out.sort_by_key(|i| (i.date, i.time));
    out
}

/// For a recurring task: the occurrence a list row acts on (the next one not done, from today).
pub fn current_occurrence(task: &Task, today: NaiveDate) -> Option<NaiveDate> {
    let rec = task.recurrence.as_ref()?;
    let anchor = task.anchor()?;
    let mut from = today;
    for _ in 0..400 {
        let d = next_occurrence(anchor, rec, from)?;
        if !task.done_dates.contains(&d) {
            return Some(d);
        }
        from = d + Duration::days(1);
    }
    None
}

/// Toggles "done". For a recurring task only the given occurrence is toggled; the series stays open.
pub fn toggle_done(task: &mut Task, occ: Option<NaiveDate>, now: NaiveDateTime) {
    if let (Some(_), Some(o)) = (&task.recurrence, occ) {
        if let Some(pos) = task.done_dates.iter().position(|d| *d == o) {
            task.done_dates.remove(pos);
        } else {
            task.done_dates.push(o);
            task.log_occurrence(o, now);
        }
        task.updated = now;
    } else if task.status == Status::Done {
        task.set_status(Status::Todo, now);
    } else {
        task.set_status(Status::Done, now);
    }
}

/// Sets the status keeping `completed_at` consistent.
pub fn set_status(task: &mut Task, status: Status, now: NaiveDateTime) {
    task.set_status(status, now);
}

/// Drag and drop in the calendar: moves the scheduled day or the deadline by the distance between days.
pub fn move_item(task: &mut Task, kind: ItemKind, from_day: NaiveDate, to_day: NaiveDate, now: NaiveDateTime) {
    let delta = to_day - from_day;
    match kind {
        ItemKind::Scheduled => task.scheduled = task.scheduled.map(|d| d + delta),
        ItemKind::Deadline => task.deadline = task.deadline.map(|d| d + delta),
    }
    task.updated = now;
}

/// Monday-based week start for a language/setting.
pub fn week_start_from(sunday: bool) -> Weekday {
    if sunday {
        Weekday::Sun
    } else {
        Weekday::Mon
    }
}

/// Days from `today` to the end of this week (Sunday for a Monday start, Saturday for a Sunday start).
pub fn end_of_week(today: NaiveDate, week_start: Weekday) -> NaiveDate {
    let off = (7 + today.weekday().num_days_from_monday() as i64 - week_start.num_days_from_monday() as i64) % 7;
    today + Duration::days(6 - off)
}

/// The whole calendar week that contains `today`.
pub fn week_range(today: NaiveDate, week_start: Weekday) -> (NaiveDate, NaiveDate) {
    let end = end_of_week(today, week_start);
    (end - Duration::days(6), end)
}

/// The 1st to the last day of the month that contains `today`.
pub fn month_range(today: NaiveDate) -> (NaiveDate, NaiveDate) {
    let (y, m) = shift_month(today.year(), today.month(), 1);
    (today.with_day(1).unwrap_or(today), NaiveDate::from_ymd_opt(y, m, 1).unwrap_or(today) - Duration::days(1))
}

/// Sets one end of a range; the other end follows when the range would turn inside out.
pub fn set_range_end(from: NaiveDate, to: NaiveDate, new: NaiveDate, is_from: bool) -> (NaiveDate, NaiveDate) {
    if is_from { (new, to.max(new)) } else { (from.min(new), new) }
}

/// Items of the tasks `keep` accepts that fall within `from..=to` (plan date or deadline; one per occurrence).
pub fn period_items(
    tasks: &[Task],
    from: NaiveDate,
    to: NaiveDate,
    filter: ProfileFilter,
    hide_done: bool,
    now: NaiveDateTime,
    keep: impl Fn(&Task) -> bool,
) -> BTreeMap<NaiveDate, Vec<Item>> {
    let ids: std::collections::HashSet<&str> = tasks.iter().filter(|t| keep(t)).map(|t| t.id.as_str()).collect();
    let mut map = items_in_range(tasks, from, to, filter, hide_done, now);
    for v in map.values_mut() {
        v.retain(|i| ids.contains(i.task_id.as_str()));
    }
    map.retain(|_, v| !v.is_empty());
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::types::{RecKind, Recurrence};

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }
    #[test]
    fn period_bounds() {
        // Monday start: Mon 2026-12-14 .. Sun 2026-12-20, today on either end or in the middle.
        for day in [14, 17, 20] {
            assert_eq!(week_range(d(2026, 12, day), Weekday::Mon), (d(2026, 12, 14), d(2026, 12, 20)));
        }
        // Sunday start: Sun 12-13 .. Sat 12-19; Sunday itself opens the week, Saturday closes it.
        for day in [13, 17, 19] {
            assert_eq!(week_range(d(2026, 12, day), Weekday::Sun), (d(2026, 12, 13), d(2026, 12, 19)));
        }
        assert_eq!(week_range(d(2026, 12, 31), Weekday::Mon), (d(2026, 12, 28), d(2027, 1, 3)));
        assert_eq!(month_range(d(2026, 12, 17)), (d(2026, 12, 1), d(2026, 12, 31)));
        assert_eq!(month_range(d(2028, 2, 10)), (d(2028, 2, 1), d(2028, 2, 29)));
        assert_eq!(month_range(d(2027, 2, 28)), (d(2027, 2, 1), d(2027, 2, 28)));
    }

    #[test]
    fn range_never_inverts() {
        let (f, t) = (d(2026, 12, 1), d(2026, 12, 31));
        assert_eq!(set_range_end(f, t, d(2027, 1, 5), true), (d(2027, 1, 5), d(2027, 1, 5)));
        assert_eq!(set_range_end(f, t, d(2026, 11, 5), false), (d(2026, 11, 5), d(2026, 11, 5)));
        assert_eq!(set_range_end(f, t, d(2016, 1, 1), true), (d(2016, 1, 1), t));
        assert_eq!(set_range_end(f, t, d(2026, 12, 31), false), (f, t));
    }

    #[test]
    fn period_items_follow_the_rules() {
        let mut plan = Task::new(Profile::Work, "plan", now());
        plan.scheduled = Some(d(2026, 12, 14));
        let mut dl = Task::new(Profile::Work, "deadline", now());
        dl.deadline = Some(d(2026, 12, 20));
        let mut both = Task::new(Profile::Personal, "both", now());
        both.scheduled = Some(d(2026, 12, 15));
        both.deadline = Some(d(2026, 12, 18));
        let mut out = Task::new(Profile::Work, "out", now());
        out.scheduled = Some(d(2026, 12, 13));
        out.deadline = Some(d(2026, 12, 21));
        let none = Task::new(Profile::Work, "none", now());
        let mut old = Task::new(Profile::Work, "old", now());
        old.scheduled = Some(d(2016, 6, 1));
        let tasks = vec![plan, dl, both, out, none, old];
        let count = |from, to, keep: &dyn Fn(&Task) -> bool| period_items(&tasks, from, to, ProfileFilter::All, false, now(), keep).values().map(Vec::len).sum::<usize>();
        let all = |_: &Task| true;
        // Inclusive ends: plan on the first day, deadline on the last; one day outside each end is out.
        assert_eq!(count(d(2026, 12, 14), d(2026, 12, 20), &all), 4);
        assert_eq!(count(d(2026, 12, 15), d(2026, 12, 19), &all), 2);
        assert_eq!(count(d(2026, 12, 13), d(2026, 12, 21), &all), 6);
        // A task with no dates never shows; a range starting ten years back finds the old one.
        assert_eq!(count(d(2016, 1, 1), d(2026, 12, 20), &all), 6);
        // The context filter.
        assert_eq!(count(d(2026, 12, 14), d(2026, 12, 20), &|t: &Task| t.title == "both"), 2);
        let by_profile = period_items(&tasks, d(2026, 12, 14), d(2026, 12, 20), ProfileFilter::Personal, false, now(), all);
        assert_eq!(by_profile.values().map(Vec::len).sum::<usize>(), 2);
    }

    #[test]
    fn period_items_give_one_entry_per_occurrence() {
        let mut t = Task::new(Profile::Work, "daily", now());
        t.scheduled = Some(d(2026, 12, 1));
        t.recurrence = Some(Recurrence { kind: RecKind::Daily, interval: 1, until: None });
        let m = period_items(&[t], d(2026, 12, 14), d(2026, 12, 20), ProfileFilter::All, false, now(), |_| true);
        assert_eq!(m.len(), 7);
        assert!(m.values().all(|v| v.len() == 1));
    }

    fn now() -> NaiveDateTime {
        d(2026, 11, 17).and_hms_opt(9, 0, 0).unwrap()
    }
    fn at(day: u32) -> NaiveDateTime {
        d(2026, 11, day).and_hms_opt(9, 0, 0).unwrap()
    }
    fn task(profile: Profile, title: &str) -> Task {
        Task::new(profile, title, now())
    }

    #[test]
    fn grid_monday_start_november_2026() {
        let g = month_grid(2026, 11, Weekday::Mon);
        assert_eq!(g.len(), 42);
        assert_eq!(g[0], d(2026, 10, 26)); // 1 Nov 2026 is a Sunday
        assert_eq!(g[6], d(2026, 11, 1));
        assert_eq!(g[41], d(2026, 12, 6));
    }

    #[test]
    fn grid_sunday_start() {
        let g = month_grid(2026, 11, Weekday::Sun);
        assert_eq!(g[0], d(2026, 11, 1));
        assert_eq!(g[0].weekday(), Weekday::Sun);
    }

    #[test]
    fn grid_across_year_boundary() {
        let g = month_grid(2027, 1, Weekday::Mon); // 1 Jan 2027 is a Friday
        assert_eq!(g[0], d(2026, 12, 28));
        assert_eq!(g[4], d(2027, 1, 1));
        assert_eq!(shift_month(2026, 12, 1), (2027, 1));
        assert_eq!(shift_month(2027, 1, -1), (2026, 12));
        assert_eq!(shift_month(2026, 1, -13), (2024, 12));
    }

    #[test]
    fn grid_leap_february() {
        let g = month_grid(2028, 2, Weekday::Mon);
        assert!(g.contains(&d(2028, 2, 29)));
        assert!(g.contains(&d(2028, 3, 1)));
        assert_eq!(g[0], d(2028, 1, 31)); // 1 Feb 2028 is a Tuesday
        let g = month_grid(2026, 2, Weekday::Mon);
        assert!(!g.iter().any(|x| x.month() == 2 && x.day() == 29));
    }

    #[test]
    fn items_scheduled_and_deadline() {
        let mut a = task(Profile::Personal, "a");
        a.scheduled = Some(d(2026, 11, 20));
        a.time = NaiveTime::from_hms_opt(14, 0, 0);
        a.deadline = Some(d(2026, 11, 25));
        let m = items_in_range(&[a.clone()], d(2026, 11, 1), d(2026, 11, 30), ProfileFilter::All, false, at(17));
        assert_eq!(m[&d(2026, 11, 20)][0].kind, ItemKind::Scheduled);
        assert_eq!(m[&d(2026, 11, 25)][0].kind, ItemKind::Deadline);
        assert_eq!(m.len(), 2);
        let m = items_in_range(&[a], d(2026, 12, 1), d(2026, 12, 31), ProfileFilter::All, false, at(17));
        assert!(m.is_empty());
    }

    #[test]
    fn items_profile_filter_and_hide_done() {
        let mut a = task(Profile::Personal, "a");
        a.scheduled = Some(d(2026, 11, 20));
        let mut b = task(Profile::Work, "b");
        b.scheduled = Some(d(2026, 11, 20));
        b.status = Status::Done;
        let all = [a, b];
        let q = |f, hide| items_in_range(&all, d(2026, 11, 1), d(2026, 11, 30), f, hide, at(17));
        assert_eq!(q(ProfileFilter::All, false)[&d(2026, 11, 20)].len(), 2);
        assert_eq!(q(ProfileFilter::Personal, false)[&d(2026, 11, 20)].len(), 1);
        assert_eq!(q(ProfileFilter::Work, false)[&d(2026, 11, 20)].len(), 1);
        assert_eq!(q(ProfileFilter::All, true)[&d(2026, 11, 20)].len(), 1);
        assert!(q(ProfileFilter::Work, true).is_empty());
    }

    #[test]
    fn items_sorted_timed_first_deadlines_last() {
        let mut a = task(Profile::Work, "deadline");
        a.deadline = Some(d(2026, 11, 20));
        let mut b = task(Profile::Work, "untimed");
        b.scheduled = Some(d(2026, 11, 20));
        let mut c = task(Profile::Work, "timed");
        c.scheduled = Some(d(2026, 11, 20));
        c.time = NaiveTime::from_hms_opt(8, 0, 0);
        let m = items_in_range(&[a.clone(), b.clone(), c.clone()], d(2026, 11, 20), d(2026, 11, 20), ProfileFilter::All, false, at(1));
        let ids: Vec<_> = m[&d(2026, 11, 20)].iter().map(|i| i.task_id.clone()).collect();
        assert_eq!(ids, vec![c.id, b.id, a.id]);
    }

    #[test]
    fn recurring_items_and_per_occurrence_done() {
        let mut t = task(Profile::Personal, "gym");
        t.scheduled = Some(d(2026, 11, 2));
        t.recurrence = Some(Recurrence { kind: RecKind::Weekly, interval: 1, until: None });
        t.done_dates.push(d(2026, 11, 9));
        let m = items_in_range(&[t.clone()], d(2026, 11, 1), d(2026, 11, 30), ProfileFilter::All, false, at(17));
        assert_eq!(m.len(), 5);
        assert!(m[&d(2026, 11, 9)][0].done);
        assert!(!m[&d(2026, 11, 16)][0].done);
        // past occurrences of a series are never "overdue"
        assert!(m.values().flatten().all(|i| !i.overdue));
        // toggling one occurrence does not close the series
        let mut t2 = t.clone();
        toggle_done(&mut t2, Some(d(2026, 11, 16)), now());
        assert_eq!(t2.status, Status::Todo);
        assert!(t2.done_dates.contains(&d(2026, 11, 16)));
        assert_eq!(current_occurrence(&t2, d(2026, 11, 16)), Some(d(2026, 11, 23)));
    }

    #[test]
    fn recurring_deadline_keeps_offset() {
        let mut t = task(Profile::Work, "report");
        t.scheduled = Some(d(2026, 11, 2));
        t.deadline = Some(d(2026, 11, 4));
        t.recurrence = Some(Recurrence { kind: RecKind::Weekly, interval: 1, until: None });
        let m = items_in_range(&[t], d(2026, 11, 8), d(2026, 11, 14), ProfileFilter::All, false, at(1));
        assert_eq!(m[&d(2026, 11, 9)][0].kind, ItemKind::Scheduled);
        assert_eq!(m[&d(2026, 11, 11)][0].kind, ItemKind::Deadline);
    }

    #[test]
    fn overdue_means_a_past_deadline_only() {
        let now = at(17);
        // A past deadline (date only) is overdue; today's is not.
        let mut a = task(Profile::Personal, "late");
        a.deadline = Some(d(2026, 11, 16));
        assert!(is_overdue(&a, now));
        a.deadline = Some(d(2026, 11, 17));
        assert!(!is_overdue(&a, now));
        // With a time: overdue once the time has passed today.
        a.deadline_time = NaiveTime::from_hms_opt(8, 0, 0);
        assert!(is_overdue(&a, now)); // 08:00 < 09:00
        a.deadline_time = NaiveTime::from_hms_opt(18, 0, 0);
        assert!(!is_overdue(&a, now));
        // Closed tasks are never overdue.
        a.deadline = Some(d(2026, 11, 16));
        a.status = Status::Done;
        assert!(!is_overdue(&a, now));

        // A past plan date is not overdue, in the pure check, in the lists of items and in overdue_items.
        let mut b = task(Profile::Work, "planned yesterday");
        b.scheduled = Some(d(2026, 11, 16));
        assert!(!is_overdue(&b, now));
        let m = items_in_range(&[b.clone()], d(2026, 11, 1), d(2026, 11, 30), ProfileFilter::All, false, now);
        let item = &m[&d(2026, 11, 16)][0];
        assert!(!item.overdue && item.past);
        let mut c = task(Profile::Work, "future");
        c.deadline = Some(d(2026, 11, 20));
        let mut late = task(Profile::Personal, "late again");
        late.deadline = Some(d(2026, 11, 10));
        let list = [late.clone(), b, c];
        let od = overdue_items(&list, now, ProfileFilter::All);
        assert_eq!(od.len(), 1);
        assert_eq!(od[0].task_id, late.id);
        assert!(overdue_items(&list, now, ProfileFilter::Work).is_empty());
    }

    #[test]
    fn deadline_time_is_shown_and_decides_overdue() {
        let mut t = task(Profile::Work, "call at five");
        t.deadline = Some(d(2026, 11, 17));
        t.deadline_time = NaiveTime::from_hms_opt(8, 30, 0);
        let m = items_in_range(&[t.clone()], d(2026, 11, 17), d(2026, 11, 17), ProfileFilter::All, false, at(17));
        let item = &m[&d(2026, 11, 17)][0];
        assert_eq!(item.kind, ItemKind::Deadline);
        assert_eq!(item.time, NaiveTime::from_hms_opt(8, 30, 0));
        assert!(item.overdue); // 08:30 is before the 09:00 "now"
        t.deadline_time = NaiveTime::from_hms_opt(23, 0, 0);
        let m = items_in_range(&[t], d(2026, 11, 17), d(2026, 11, 17), ProfileFilter::All, false, at(17));
        assert!(!m[&d(2026, 11, 17)][0].overdue);
    }

    #[test]
    fn drag_moves_scheduled_or_deadline() {
        let mut t = task(Profile::Work, "x");
        t.scheduled = Some(d(2026, 11, 10));
        t.deadline = Some(d(2026, 11, 12));
        move_item(&mut t, ItemKind::Deadline, d(2026, 11, 12), d(2026, 11, 15), now());
        assert_eq!(t.deadline, Some(d(2026, 11, 15)));
        assert_eq!(t.scheduled, Some(d(2026, 11, 10)));
        move_item(&mut t, ItemKind::Scheduled, d(2026, 11, 10), d(2026, 11, 8), now());
        assert_eq!(t.scheduled, Some(d(2026, 11, 8)));
    }

    #[test]
    fn week_end() {
        assert_eq!(end_of_week(d(2026, 11, 17), Weekday::Mon), d(2026, 11, 22));
        assert_eq!(end_of_week(d(2026, 11, 22), Weekday::Mon), d(2026, 11, 22));
        assert_eq!(end_of_week(d(2026, 11, 17), Weekday::Sun), d(2026, 11, 21));
    }
}
