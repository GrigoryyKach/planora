# Planora

A calm, local planner for tasks, projects and your calendar, for Windows, Linux and macOS (Apple Silicon). It works fully offline, with no account and no cloud. Part of the [NIMVORO](https://github.com/GrigoryyKach/nimvoro) suite.

![Calendar](assets/screenshots/1.png)

## Features

- **Two profiles, one calendar.** *Personal* and *Work* each have an Inbox (tasks without a project) and projects. The calendar shows both, and a filter switches between All, Personal and Work.
- **Month calendar.** Square day cells with chips for planned tasks and deadlines. Only a deadline in the past makes a task overdue (red); a past plan date is just shown muted. Done and cancelled tasks are struck through (done has a green check, cancelled a red cross), today is highlighted. Click a day for its list, click a chip to edit, drag a chip to another day to reschedule it.
- **Today view.** Today's items, overdue items and what is coming in the next week.
- **Tasks.** Only the title is required. Optional: a rich description (Markdown), links (with Open and Copy), status, priority, a deadline and a planned day, each with an optional exact time, a checklist (`2/5` progress), subtasks, repeat and a reminder.
- **Ideas.** The Inbox and every project have two tabs, *Tasks* and *Ideas*. An idea is a full task (subtasks, description, checklist, dates) that is not on the to-do list yet: it does not show in Today, the calendar or counters, never reminds and is not part of the PDF report. Search, mentions, the Trash, backups and JSON export include it. The row menu and the page menu turn a task into an idea and back, subtasks included.
- **Projects.** Progress card (done and total count tasks and subtasks together), colour, archive. Lists have filters (status, priority and deadline as multi-select dropdowns, plus a search box), sorting (manual, deadline, priority, newest) and quick actions on every row: click the status to cycle it (Backlog, To do, In progress, Done, then back to To do; new tasks start as To do, Backlog is set from the menu or the editor), drag a row by its six-dot handle to reorder it (a task moves together with its subtasks; with a sort other than Manual the handle is dimmed), right-click to set status, priority, deadline or plan, to move, duplicate, add a subtask or delete. Deleting always asks first and moves the task to the Trash.
- **Task page.** A task opens as a full page, like in Linear, instead of a side panel: a top bar with a back button, breadcrumbs (project, parent task, title) and a menu, the title and description on the left, and the properties (status, priority, profile, project, dates with times, reminder, repeat, links, subtasks) in a column on the right. Below 860 px of width the properties move under the text. Back works with the arrow button, `Alt+←`, the mouse back button and `Esc` (the first `Esc` leaves the text field, the second closes the page); nothing closes the page by a click outside.
- **Rich description.** A block editor that stores plain Markdown: headings, bullet, numbered and check lists (nested with `Tab`), quotes, code, bold, italic, strikethrough, links, dividers. Select text for the toolbar or use `Ctrl+B`, `Ctrl+I`, `Ctrl+Shift+X`, `Ctrl+E`, `Ctrl+K`; typing `# `, `- `, `1. `, `[] `, `> ` starts a block. Images can be pasted, dropped or added with the toolbar button; they live in `attachments/<task>/` next to `data.json` (sides above 2560 px are scaled down, files above 20 MB are refused), and pictures no longer referenced are deleted when the page closes. Click an image to select it; hover for copy, open and delete buttons (copy puts the full-size picture on the clipboard).
- **Mentions.** Type `@` in a description to link another task or idea: pick it from the list with the arrows and `Enter` or `Tab`, or with the mouse; `Esc` closes the list. The mention shows as `@Title`, opens that task on click, follows a rename and is struck through once the task is deleted. On disk it is a plain Markdown link, `[@Title](task:id)`.
- **Activity.** The bottom of the task page lists when the task was created and every status change (from, to, time), oldest first; older entries stay even if the status changes again, and a completed occurrence of a repeating task is recorded too.
- **Subtasks.** Any task can have subtasks, one level deep. A subtask is a full task: status, priority, plan and deadline with optional times, reminders, notes, links and a checklist. In a list a parent shows a chevron (collapsed by default, the choice is saved) and a progress pill such as `2/5`; open, it shows its subtasks indented under it. The task page has a Subtasks section: add with Enter (the field keeps focus for the next one), drag to reorder, open a subtask on the same page, with a breadcrumb back to its parent. "Make subtask of…" and "Convert to task" are in the row menu. A subtask takes its parent's profile and project and moves with it. Finishing the last subtask does not complete the parent (the editor only suggests it); completing a parent with open subtasks asks whether to complete them too. Subtasks with their own date appear in Today and the calendar next to the parent's title ("Write script · Make video"), remind like any task, and are found by search. Subtasks do not repeat.
- **Delete confirmation and Trash.** Deleting a task or subtask (the trash icon, the row menu, `Delete`) asks first: the modal names the task, says how many subtasks go with it and for how many days it can be restored. Cancel is the default (`Enter`, `Esc`, a click outside); Delete is the red button. Deleted tasks move to the **Trash** in the sidebar, with their subtasks as one group, and stay for 7, 14 or 30 days (Settings, Data). The Trash lists them newest first with where they came from, when they were deleted and how long is left. Restore puts a task back in the same place with everything it had; if its project is gone it goes to the Inbox. A subtask whose parent is gone or still in the Trash comes back as a regular task. Delete permanently and Empty trash ask first. Trashed tasks are invisible everywhere else: lists, Today, the calendar, search, counts, PDF export and reminders. Deleting a project asks what to do with its tasks; "delete" moves them to the Trash.
- **Repeats.** Daily, weekdays, weekly, monthly (the 31st becomes the last day of shorter months) or every N days, with an optional end date. Completing one occurrence does not complete the series.
- **Reminders.** A system notification at the plan time and at the deadline time (when they have a time), or 5, 10, 15 or 30 minutes before. One per-task choice applies to both; the default is in Settings. Planora stays in the tray when you close the window, and starts minimised to the tray with the system. Reminders missed while it was off appear once in a "Missed reminders" list. Clicking a notification opens the task.
- **Export to PDF.** A project, the Inbox, the Today view or a single day (from the day panel) becomes an A4 work report of the **completed** tasks of the chosen period (this week, this month, a date range or the whole list): a header with the period, a summary, then one section per project (A-Z, the Inbox last) with its tasks by completion date. Subtasks hang under their parent with a tree line; a parent that was not completed in the period appears greyed as "(parent task)" for context. A repeating task shows once with "×N". No checkboxes, no strike-through. Latin and Cyrillic render correctly.
- **Search.** `Ctrl+F` searches all tasks by title and description.
- **Backup.** Autosave, one automatic backup per day (the last 14 are kept), JSON export and import, and restore from the backup list in Settings.

![Project view with Tasks and Ideas tabs and an expanded parent task](assets/screenshots/2.png)
![Task page with a rich description, mentions of other tasks and subtasks](assets/screenshots/3.png)
![Ideas tab of a project with an expanded idea](assets/screenshots/7.png)
![List of tasks and ideas opened by typing @ in a description](assets/screenshots/8.png)
![Trash](assets/screenshots/5.png)
![Delete confirmation](assets/screenshots/6.png)

## Keyboard shortcuts

| Keys | Action |
|---|---|
| `Ctrl+N` | Quick add a task (an idea on the *Ideas* tab) |
| `Ctrl+F` | Search |
| `Ctrl+1` / `Ctrl+2` | Today / Calendar |
| `PageUp` / `PageDown` | Previous / next month (in the calendar) |
| `Delete` | Delete the selected task (asks first, goes to the Trash) |
| `Esc` | Leave the text field, then close the task page, dialog or picker |
| `Alt+←` / mouse back | Back (to the parent task or the list) |
| `Ctrl+Enter` | Close the task page |

## Navigation

The sidebar is the main navigation: Today, Calendar, each profile's Inbox and projects, and the Trash and Settings at the bottom (the Trash shows how many items wait in it). Counts show open tasks and subtasks, with overdue tasks in red. Drag a project to reorder it within its profile. The collapse button turns the sidebar into an icon rail; Planora remembers the choice.

## Data and backups

Everything is stored in `%APPDATA%\Planora\` on Windows, `~/.config/Planora/` on Linux and `~/Library/Application Support/Planora/` on macOS:

| File | Content |
|---|---|
| `data.json` | Projects, tasks, ideas, subtasks and the Trash (versioned schema, now 5, migrated on load; an exact copy of an older file is kept in `backups/` first) |
| `attachments\<task-id>\` | Pictures pasted into task descriptions |
| `config.json` | Settings, window position, last view and filter |
| `state.json` | The last moment reminders were checked |
| `backups\data-YYYY-MM-DD.json` | One automatic backup per day, the last 14 are kept |
| `backups\before-*.json` | A safety copy made before an import or restore, or before the first start with a newer data schema (`before-schema-5-from-v4.json`). An older Planora does not open a schema 5 file |

Writes are atomic (temp file, then rename). If `data.json` cannot be read, it is renamed to `data.corrupt-<timestamp>.json` and never overwritten; Planora starts empty and tells you where the backups are.

To test without touching your real data, set `PLANORA_DATA_DIR` to a folder. `tools/demo-data.py <folder>` writes a demo data set into it:

```powershell
python tools/demo-data.py $env:TEMP\planora-demo
$env:PLANORA_DATA_DIR = "$env:TEMP\planora-demo"
.\Planora.exe
```

With `PLANORA_DATA_DIR` set, the notification shortcut is named `Planora (test).lnk` so a real Start-menu shortcut is never touched.

## Platforms

- **Windows** 10/11 x64: `Planora-win-x64.zip` from the release, or via the NIMVORO launcher.
- **Linux** x86_64, X11 and Wayland (built on Ubuntu 22.04, glibc 2.35 or newer): `Planora-linux-x64.tar.gz` from the release, or via the NIMVORO launcher.

### Linux

Unpack the archive and run `./planora`. Runtime needs: GTK 3 and `libayatana-appindicator3` (tray icon), `xdg-desktop-portal` (file dialogs), a notification service (every desktop has one) and `xdg-utils`.
To build from source:

```bash
sudo apt install build-essential pkg-config libgtk-3-dev libayatana-appindicator3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcb1-dev libxdo-dev
cargo build --release
```

- **Tray.** The icon is a StatusNotifier / AppIndicator icon (menu: Open, New task, Today, Support, Exit). KDE, XFCE and most panels show it;
  **GNOME needs the "AppIndicator and KStatusNotifierItem Support" extension**. The protocol has no click event, so the icon only opens its menu.
  Without a tray host, closing the window quits Planora (reminders only work while it runs) and `--minimized` shows the window anyway.
- **Notifications** use the freedesktop notification service (`notify-rust`); clicking one opens the task where the desktop supports notification actions.
- **Autostart** (Settings) writes `~/.config/autostart/planora.desktop` with `--minimized`.
- **Single instance.** A unix socket in `$XDG_RUNTIME_DIR`; starting Planora again brings the running window forward.
- **Wayland.** The window position cannot be restored (the compositor decides), and hiding/showing the window goes through the compositor. Not verified on a live Wayland session.
- **PDF export** is the same as on Windows; the save dialog goes through `xdg-desktop-portal`.

### macOS

Apple Silicon (M1 or newer) only; there is no Intel build.

**Install.** The recommended way is the NIMVORO launcher. If you download `Planora-macos-arm64.tar.gz` from the release in a browser instead, unpack it, move `Planora.app` to Applications and open it. The app is signed ad hoc and not notarised, so macOS blocks the first start: open **System Settings → Privacy & Security** and press **Open Anyway**.

**What differs on a Mac:**

- The tray icon is in the menu bar: a click opens the window, the menu is on the right click.
- Shortcuts use `⌘` where the table above says `Ctrl`, and `Option` where it says `Alt`.
- Reminders are macOS notifications (allow them for Planora); clicking one opens the task.
- **Autostart** (Settings) writes `~/Library/LaunchAgents/local.planora.plist` with `--minimized`.
- There is no one-click self-update: update through the NIMVORO launcher, or download the new archive from the release page that the Update button opens.

## Notifications (Windows)

Windows shows toasts only for an app identity that belongs to a Start-menu shortcut. Planora adds the identity `Planora.App` to `Start Menu\Programs\Planora.lnk` (it creates the shortcut if the launcher has not, and leaves an existing one untouched apart from the identity). If that fails, notifications go out under the Windows PowerShell identity instead. Notifications use WinRT toasts, not tray balloons.

## Languages

English (default), Russian and Ukrainian. The starting language follows the NIMVORO rule: `language` from the app's own config, otherwise the launcher marker `.nimvoro.json` next to the exe, otherwise English. Change it any time in Settings. Month and weekday names come from the app's own tables. The week starts on Monday (Sunday is an option for English).

## Settings

Language, theme (system, light, dark), first day of the week and time format (English), start with the system (reflects the real registry value / autostart file), close to tray, notifications, default reminder, profile colours, how long deleted tasks are kept (7, 14 or 30 days; a shorter period removes older items at the next cleanup, which runs at startup and once a day), data tools (open folder, export, import, restore), update check.

## Build

Rust 2021, eframe/egui 0.37.

```powershell
cargo build --release   # target\release\Planora.exe (target/release/Planora on Linux)
cargo test
```

Locally the GNU toolchain is used; CI (`.github/workflows/release.yml`) builds with MSVC (Windows job) and on Ubuntu 22.04 (Linux job) and on macOS (arm64 job, `package-macos.sh`) when a `vX.Y.Z` tag is pushed and publishes `Planora-win-x64.zip`, `Planora-linux-x64.tar.gz` and `Planora-macos-arm64.tar.gz` in one release.

Other tools: `tools/subset_fonts.py` re-subsets the bundled font.

## Licence notes

The PDF export embeds a Latin and Cyrillic subset of Noto Sans, licensed under the SIL Open Font License 1.1 (`assets/fonts/OFL.txt`).

## Support

If you find this app useful, you can support its development: <https://donatello.to/MicsGame>

## Updates

On Windows and Linux, without the launcher, the **Update** button updates the app by itself: it downloads the release archive from GitHub, checks its SHA-256 against the digest GitHub publishes for the asset, swaps the files (the old ones become `*.old`, are removed on the next start, and any failure rolls back) and restarts. If the app folder is not writable, the release page opens instead. Settings and the launcher language marker are never replaced.

Interface icons are from [Lucide](https://lucide.dev) (ISC licence, `assets/fonts/LICENSE-lucide.txt`): `assets/fonts/lucide.ttf` is the official `lucide-static` 1.88.0 font cut down to the glyphs of the NIMVORO suite (`src/lucide.rs` lists them, `tools/subset_lucide.py` builds the font).
