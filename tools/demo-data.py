#!/usr/bin/env python3
"""Writes a demo data.json (English, relative to today) for screenshots and manual testing.

Usage:  python tools/demo-data.py <folder>
Then:   set PLANORA_DATA_DIR=<folder> and start Planora.exe. Never point this at your real %APPDATA%\Planora.
"""
import json, sys, os, struct, zlib, datetime as dt

folder = sys.argv[1] if len(sys.argv) > 1 else "demo-data"
os.makedirs(folder, exist_ok=True)
today = dt.date.today()
now = dt.datetime.now().replace(microsecond=0).isoformat()
n = 0


def uid():
    global n
    n += 1
    return f"{n:016x}"


def day(offset):
    return (today + dt.timedelta(days=offset)).isoformat()


projects = []


def project(profile, name, color, description=""):
    p = {"id": uid(), "profile": profile, "name": name, "description": description, "color": color, "archived": False, "created": now}
    projects.append(p)
    return p["id"]


tasks = []


def make(profile, title, project_id=None, **kw):
    t = {"id": uid(), "profile": profile, "parent_id": None, "project_id": project_id, "title": title, "description": "", "links": [],
         "status": "todo", "priority": None, "deadline": None, "deadline_time": None, "scheduled": None, "time": None, "remind": "default",
         "recurrence": None, "done_dates": [], "checklist": [], "created": now, "updated": now, "completed_at": None}
    t.update(kw)
    return t


def task(profile, title, project_id=None, **kw):
    t = make(profile, title, project_id, **kw)
    tasks.append(t)
    return t


def sub(parent, title, **kw):
    """A subtask: shares the parent's profile and project, sits right after the parent."""
    t = make(parent["profile"], title, parent["project_id"], parent_id=parent["id"], **kw)
    tasks.append(t)
    return t


reno = project("personal", "Home renovation", 0x10b981, "Kitchen and hallway refresh")
spanish = project("personal", "Learn Spanish", 0xec4899, "Twenty minutes a day")
web = project("work", "Website launch", 0x4f6bff, "New marketing site, go live in December")
plan = project("work", "Q4 planning", 0xf59e0b, "Roadmap and budget")

chk = lambda *items: [{"text": t, "done": d} for t, d in items]

task("personal", "Buy paint samples", reno, status="done", priority="low", scheduled=day(-3))
task("personal", "Book the electrician", reno, status="in_progress", priority="high", deadline=day(2),
     checklist=chk(("Compare three quotes", True), ("Check reviews", True), ("Call and confirm", False)),
     links=[{"url": "https://example.com/electricians", "title": "Shortlist"}])
task("personal", "Choose kitchen tiles", reno, status="todo", priority="medium", deadline=day(9), scheduled=day(5))
task("personal", "Measure the hallway", reno, deadline=day(-2), priority="medium", status="todo")
task("personal", "Spanish lesson", spanish, scheduled=day(0), time="18:30:00", remind={"min": 10}, priority="medium",
     recurrence={"kind": "weekly", "interval": 1, "until": None}, done_dates=[day(-7)])
task("personal", "Review 50 new words", spanish, status="todo", scheduled=day(1))
task("personal", "Call mom", None, scheduled=day(0), time="20:00:00", remind={"min": 5}, description="Ask about the weekend.")
task("personal", "Renew gym membership", None, deadline=day(6), priority="low", status="backlog")
task("personal", "Dentist appointment", None, scheduled=day(4), time="09:30:00", remind={"min": 30}, priority="high")
task("personal", "Plan weekend trip", None, scheduled=day(11), status="todo")
task("personal", "Water the plants", None, scheduled=day(-1), recurrence={"kind": "days", "interval": 3, "until": None})

task("work", "Design review", web, scheduled=day(0), time="11:00:00", remind={"min": 15}, priority="high",
     description="Walk through the homepage mockups with the team.", checklist=chk(("Prepare slides", True), ("Share the Figma link", False)))
copy = task("work", "Write landing page copy", web, status="in_progress", priority="urgent", deadline=day(1))


def swatch_png(width=1200, height=420):
    """A small colour-swatch picture for the rich description (a pure-Python PNG writer)."""
    colours = [(0x4f, 0x6b, 0xff), (0x2e, 0xc4, 0xb6), (0xf5, 0x9e, 0x0b), (0xec, 0x48, 0x99), (0x8a, 0x5b, 0xff)]
    rows = bytearray()
    for y in range(height):
        rows.append(0)
        for x in range(width):
            base = colours[x * len(colours) // width]
            shade = 1.0 - 0.45 * (y / height)
            rows.extend(int(c * shade) for c in base)
    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(bytes(rows), 9)) + chunk(b"IEND", b"")


os.makedirs(os.path.join(folder, "attachments", copy["id"]), exist_ok=True)
with open(os.path.join(folder, "attachments", copy["id"], "palette.png"), "wb") as f:
    f.write(swatch_png())
def ago(days, hour, minute):
    return (dt.datetime.combine(today - dt.timedelta(days=days), dt.time(hour, minute))).isoformat()


copy["created"] = ago(9, 10, 5)
copy["status_log"] = [
    {"at": ago(8, 9, 12), "from": "todo", "to": "in_progress"},
    {"at": ago(5, 17, 40), "from": "in_progress", "to": "done"},
    {"at": ago(1, 14, 32), "from": "done", "to": "in_progress"},
    {"at": ago(0, 8, 15), "from": "in_progress", "to": "backlog"},
    {"at": ago(0, 9, 2), "from": "backlog", "to": "in_progress"},
]
copy["description"] = f"""## Goal
Hero, features and pricing. Keep it **short** and *concrete*, in `plain words`. Brand notes live in the [style guide](https://example.com/style).

![](attachments/{copy["id"]}/palette.png)

### Sections
- [x] Headline
- [ ] Feature grid
  - Three columns on desktop
  - One column on mobile
- [ ] Pricing table

1. Draft the copy
2. Review with the team
3. Publish

> Say what the product does in one sentence.

---

Final pass: ~~lorem ipsum~~ real text only."""
sub(copy, "Draft the headline", status="done", priority="medium", scheduled=day(-1))
sub(copy, "Write the features section", status="in_progress", priority="high", scheduled=day(0), time="15:00:00", remind={"min": 10})
sub(copy, "Review with the team", status="todo", deadline=day(1), deadline_time="12:00:00")
sub(copy, "Add customer quotes", status="todo", priority="low", checklist=chk(("Ask Anna", True), ("Ask the beta group", False)))
task("work", "Set up analytics", web, status="todo", priority="medium", deadline=day(7), scheduled=day(3))
task("work", "Cross-browser testing", web, priority="high", deadline=day(12), status="backlog")
task("work", "Launch announcement", web, deadline=day(18), priority="urgent", scheduled=day(18), status="backlog")
roadmap = task("work", "Draft Q4 roadmap", plan, status="in_progress", priority="high", deadline=day(4),
     checklist=chk(("Collect team input", True), ("Prioritise", True), ("Estimate", False), ("Send for review", False)))
sub(roadmap, "Collect team input", status="done")
sub(roadmap, "Estimate the big items", status="todo", scheduled=day(2))
task("work", "Budget meeting", plan, scheduled=day(2), time="14:00:00", remind={"min": 10}, priority="medium")
task("work", "Hiring plan", plan, status="todo", deadline=day(-1), priority="medium")
task("work", "Team stand-up", None, scheduled=day(-2), time="10:00:00", remind="off",
     recurrence={"kind": "weekdays", "interval": 1, "until": None})
task("work", "Send weekly report", None, scheduled=day(3), time="16:30:00", priority="low",
     recurrence={"kind": "weekly", "interval": 1, "until": None})
task("work", "Invoice the client", None, deadline=day(0), priority="high", status="todo")
task("work", "Update the wiki", None, scheduled=day(5), status="cancelled")
task("work", "Quarterly review", None, scheduled=day(14), time="15:00:00", status="backlog")

# Ideas: in a project (one with subtasks) and in the Inbox. They stay out of Today, the calendar and reminders.
dark = task("work", "Dark mode for the site", web, idea=True, priority="medium", description="Follow the system theme.")
sub(dark, "Pick the colours", idea=True)
sub(dark, "Check the screenshots on dark", idea=True)
task("work", "Short product video", web, idea=True)
task("work", "Referral programme", web, idea=True, priority="low", deadline=day(30))
task("work", "Customer newsletter", web, idea=True)
task("work", "Try a four day week", None, idea=True)
task("personal", "Cycle along the coast", None, idea=True, priority="medium")
task("personal", "Learn to bake bread", None, idea=True)

# Mentions, one of them of a task that is in the Trash.
gone = make("work", "Old moodboard", web)
copy["description"] = copy["description"].replace(
    "## Goal\n", f"Waits for [@Design review]({'task:'}{tasks[11]['id']}) and builds on [@{dark['title']}](task:{dark['id']}); [@Old moodboard](task:{gone['id']}) is dropped.\n\n## Goal\n")

for t in tasks:
    if t["status"] == "done":
        t["completed_at"] = now

# The Trash: tasks deleted a few days ago (a plain task, a parent with its subtasks, a lone subtask).
trash = []


def trashed(days_ago, root, subs=(), project_name=None, parent_title=None):
    when = (dt.datetime.now() - dt.timedelta(days=days_ago, hours=1)).replace(microsecond=0).isoformat()
    trash.append({"id": root["id"], "deleted_at": when, "tasks": [root, *subs], "index": 0,
                  "project_name": project_name, "parent_title": parent_title})


old_board = make("work", "Redo the old moodboard", web, status="todo", priority="low")
trashed(1, old_board, project_name="Website launch")
trashed(1, gone, project_name="Website launch")
permit = make("personal", "Renew the parking permit", None, deadline=day(3), priority="medium")
trashed(2, permit)
venue = make("work", "Book the team offsite venue", plan, status="todo", priority="medium", deadline=day(20))
trashed(4, venue, [make("work", "Compare three venues", plan, parent_id=venue["id"], status="done"),
                   make("work", "Ask about catering", plan, parent_id=venue["id"], status="todo")], project_name="Q4 planning")
trashed(5, make("work", "Podcast about the launch", web, idea=True), project_name="Website launch")
trashed(6, make("personal", "Check reviews", reno, parent_id="gone", status="todo"), project_name="Home renovation", parent_title="Book the electrician")

with open(os.path.join(folder, "data.json"), "w", encoding="utf-8") as f:
    json.dump({"version": 5, "projects": projects, "tasks": tasks, "trash": trash}, f, indent=2)
print("wrote", os.path.join(folder, "data.json"))
