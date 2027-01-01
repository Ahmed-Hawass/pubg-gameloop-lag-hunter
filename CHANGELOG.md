# Changelog

All notable changes to this project are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/)
and the project adheres to [Semantic Versioning](https://semver.org/).

## [2.1.2] - 2027-01-01

### Changed
- Page File drive selection now uses a soft accent fill, and its size fields keep a subtler border.

### Fixed
- When GameLoop closes during a scan, the dialog explaining that it closed now appears instead of the session ending without a message.
- A failed settings save now shows a translated explanation with a retry hint instead of a raw technical message.

### Security
- Startup program entries now send only the icon image to the interface, never the program's file path.

## [2.1.1] - 2027-01-01

### Fixed
- Cards and inset lists now use soft fills instead of visible outer outlines and card shadows.
- Interface rows keep clear hover and keyboard focus without decorative borders.

## [2.1.0] - 2026-12-31

### Changed
- The app now uses a Windows 11 Fluent design: one seamless surface, rounded controls, neutral light and dark palettes, and one accent color for primary actions, selection, and active controls. The app's primary green is the default accent, and the Accent color setting can switch to the Windows system accent. The built-in Arabic font stays embedded and loads offline. Muted text is tuned to stay readable on every surface in both themes.
- The sidebar stays open: the collapse control is gone and every tab keeps its label.
- The sidebar update dot now blends into the window material instead of showing a dark ring.
- The window backdrop now uses Windows 11 Mica, or Acrylic on Windows 10, across the whole surface including the title bar, with no extra tint covering the material. It falls back to a solid surface when transparency is off or High Contrast is enabled, and the window buttons use the standard Windows 11 caption glyphs.
- A change to the Windows accent color, transparency, or High Contrast now refreshes the window when it regains focus, without restarting the app.
- The illustration on each Tools card and on the cleanup screen now follows the selected accent color and the light or dark theme, and holds still when Windows asks for reduced motion.
- Disk cleanup now walks through scan, review, clean, and done as distinct stages, with an accent-tinted summary, category share bars in readable per-theme colors, live per-place steps, a per-place freed breakdown, and motion that stops when Windows asks for reduced motion.
- The startup splash now uses the app's green accent and holds still when Windows asks for reduced motion.
- The End task action now has a soft red fill, Startup Enable a soft warning tint, and Startup Disable stays neutral, so the row actions show their weight before they are clicked.
- On the cleanup screen, Scan is the primary button before a scan, Deep scan in deep mode, and Clean takes the primary role after results arrive.
- Healthy card icons on Checks and Tools now follow the selected accent color instead of a fixed green. Normal disk usage meters use the accent, while nearly full disks stay red. The tabs in Settings and on the scan screen sit directly on the surface without a surrounding box.
- Alert cards, status badges, and the idle tip marker are borderless: status colors fill them softly, and the tip marker follows the selected accent instead of a fixed green.
- Health and Tools lists now show each row once: anything needing attention sits in a section above the remaining settings, tweaks, or storage options, and the remaining section disappears when empty.
- The report reader now keeps the report title, date, duration, sample count, outcome badge, and the All sessions back button in one header, and a saved report with no issues shows its message inside a card.
- Settings now opens with a standing title and hint above its card, and System Health shows the same header while loading or after a check fails.
- The sidebar and welcome screen scroll on shorter windows, and the three scan result tiles stay inside their row at narrow widths.
- The headless CLI's final line now reports sustained lag in seconds (`done: 600 samples, 3s of lag`) instead of a spike count.
- The headless CLI now exits with code 2 when stopping the scan or saving the report fails, matching its documented exit codes.
- `report latest` in the CLI now picks the newest session from the visible sessions list, skipping a fresh in-progress folder.

### Fixed
- Checking for updates now clears the you're on the latest version message after a few seconds instead of leaving it on the page.
- Session lists and report headers now follow the Windows 12-hour clock setting like key moments already do.
- Danger and warning text is readable in both themes: filled danger buttons, the dialog confirmation, the End task and Delete all actions, and the running key-moments pill now use their theme's readable state ink and stay legible on hover and with light Windows accent colors.
- Report and session rows now count samples correctly in Arabic, following singular, dual, and plural numbers.
- The report reader toggle now says Show key moments and Hide key moments instead of event log.
- A partial scan now shows its Partial badge even when it captured lag spikes, and interrupted rows use a different icon from rows that found issues.
- Mouse acceleration stays off after applying the tweak now that the mouse keys are written as the text values Windows expects.
- A GPU warning disappears when play pauses or GPU data stops arriving, instead of staying on the live screen.
- Tray tooltip text now tracks scan progress percent by percent and updates when the language changes.
- Final verdict cards and saved report findings sort by the severity shown on the card, and a critical event raises that issue to high.
- A GPU wake or paging churn card now needs a stutter inside the latest active window, so an earlier stutter no longer confirms a fresh warning.
- A saved report missing its summary or events file now reads as partial instead of clean.
- A tooltip no longer removes existing screen-reader descriptions from the control it explains.
- A failed action in Reports now shows its message in the language selected after the failure.
- Ending a group process that includes a protected member now reports refused instead of a generic kill failure.
- Processes with uppercase `.EXE` names, such as MSEDGEWEBVIEW2.EXE, are now recognized by GameLoop detection, process lists, and the shared WebView2 guard.
- Multi-GPU machines now read the maximum clock from the first GPU line instead of treating all lines as one number.
- Writing a diagnostic log line no longer holds the log lock across a time-zone lookup, so a slow clock read cannot stall other log writers.

### Security
- A saved session with an oversized malformed line is skipped during finalize instead of exhausting memory.
- Startup scanning now caps how much of a shortcut file it reads, so an oversized shortcut cannot exhaust memory.
- Scanner child processes now reliably stay attached to the kill-on-close job object, so a suspended helper cannot outlive the app.

## [2.0.4] - 2026-12-24

### Changed
- The app now checks registered custom GameLoop locations and expected emulator files before showing the missing-install notice.
- Each radio group is one tab stop now: the duration pills, the language, theme, zoom, and unsupported-apps choices, the page file drive and mode, and the sweep mode move with the arrow keys, Home, and End, and horizontal arrows follow the reading direction.
- The System page shows device details while storage is still being checked, and the health page no longer starts a duplicate check while hidden.
- A failed storage read now shows a translated retry message without hiding the rest of the device details.

### Fixed
- Start Scan now bases its message and diagnostic log on one detection snapshot, excludes Lag Hunter itself from GameLoop detection, and avoids claiming GameLoop is absent when installation evidence is inconclusive.
- The window now opens at the saved interface size instead of briefly showing the default size.
- Closing the update window, or leaving it for another dialog, no longer leaves the exit confirm claiming a download is still running.
- Back in Tools and Reports returns keyboard focus to the card or session row that opened the page.
- Changing a welcome slide focuses its heading instead of dropping focus to the page, and the slide counter is translated for screen readers instead of reading a hardcoded "1 / 2".
- Locked startup rows name the action in their screen-reader label, for example "Disable X (Change as administrator)", instead of only the approval, and the startup list no longer scans the registry on window focus while its tab is hidden.
- The Arabic name for the Print Spooler now reads as the Windows service, not a description of print caching.
- The CLI banner and the engine probe result use a colon before the detail, matching the documented output.
- The app no longer stops unexpectedly when it finds a saved session with an unexpected folder name.
- Keyboard focus can no longer leave an open dialog and wander into the page behind it, and a dialog taller than the window now scrolls so its buttons stay reachable.
- The restart-now confirm is marked as destructive, like every other action that cannot be undone.
- An unrelated protected or odd Uninstall registry entry no longer turns a clear GameLoop installation verdict into Unknown, while GameLoop's own entries still mark the check incomplete.
- A program under a folder whose name merely starts with the Windows folder (such as C:\Windows.old or C:\WindowsApps) is no longer treated as a protected system process, while real Windows processes stay protected.
- A power plan whose name contains parentheses (such as My Plan (Gaming)) now shows its full name instead of being cut off at the first parenthesis.
- A hanging PowerShell profile or child process no longer stalls app startup or system checks for more than a few seconds, and a temporary failure to start the performance counter tool no longer locks the app onto its slow fallback for the rest of the run.
- Opening Startup programs now loads program icons in the background so the rest of the window stays responsive.
- A Tools details page whose first read of the switches fails now shows a translated error with Retry instead of loading forever, a failed background refresh keeps the rows already on screen, and registry failures in Tools explain themselves with translated messages.
- A failed background refresh of Virtual Memory settings now keeps the user's unsaved edits instead of replacing the editor with an error.
- A failed reports list now shows a translated error with Retry, and an older list refresh can no longer overwrite a newer list or bring back a deleted session.
- A failed action inside an open report (such as opening the report file) now shows its notice dialog on top of the report instead of leaving it hidden behind the report.
- Rapid repeat presses send one request: Start, a duration choice, End task, a Startup switch, Apply on Virtual Memory, and Download update ignore duplicate presses, and the End task confirm stays open until Windows answers.
- Progress and completion that arrive after the update window closed are ignored, and a save dialog that resolves after closing no longer starts a download.
- Changes to the sidebar, theme, duration, or the unsupported-apps preference now ignore an older failed save, so a late rollback cannot undo a newer choice.
- A startup state snapshot that arrives after a live scan update can no longer paint over the newer progress.
- The update prompt is shown and announced once per version, a late answer from an older update check can no longer reopen or announce that version, and a manual re-check while a check is in flight no longer asks twice.
- Update notes with repeated lines now render every line cleanly.
- The cleanup sweep Back button now stays locked while a scan or clean is running, so leaving cannot drop the live progress or start an overlapping operation.

### Security
- Update downloads trust the current certificate roots, including the removal of distrusted intermediates.
- The update engine now refuses to resolve or download a release older than or equal to the running app, except the exact release it already resolved from GitHub's latest release.
- Cleanup now refuses symbolic links and junctions right before deleting a file, so a link planted in a temp folder cannot redirect deletion outside it.
- Deleting a saved session or report now refuses session folders that are symbolic links or junctions, and re-checks right before removal, so a link cannot point the delete at another folder.

## [2.0.3] - 2026-10-20

### Changed
- The update download now asks the engine for the release it is fetching, so the file it verifies and saves is the one the project published, and the folder it can open is only the file it just wrote.

### Fixed
- A background service is never offered as something to close.
- The temporary and thumbnail cleanup always works on the folders Windows itself reports, so a redirected environment variable cannot point it somewhere else.
- The interface no longer freezes for a few seconds every ten minutes of scanning, when the clock was read while the session was busy.
- The clock keeps the last known time zone when it cannot read a new one, instead of falling back to UTC for the next ten minutes, and the log says so.
- The measured counters keep their own column, so a counter this machine names differently can no longer shift the numbers next to it.
- Opening two reports in a row no longer shows the older one.
- An error code that is only part of a longer word no longer picks the wrong advice.
- A stopped scan no longer risks ending an unrelated program.
- A link that would not open, and a Windows settings shortcut that would not open, now say so instead of looking like a button that does nothing.
- The app no longer shows a blank window after an unexpected error: it says what happened and offers a reload.
- Closing a window hands the keyboard focus back to the control that opened it, a tooltip is now announced by screen readers, and an informational notice no longer interrupts like an alert.
- Closing the update window no longer cancels a download that had already finished.
- The Arabic copy is consistent now: the introduction cards are no longer called identity cards, the graphics card reads the same everywhere, the counts past ten take the singular form with a matching verb, and a few words lost their tanween and their dual agreement.

## [2.0.2] - 2026-10-19

### Changed
- The update window now shows a few short highlights in your language with a link to the full release notes, instead of the full English release text.

### Fixed
- The window now opens inside the screen space left free by the taskbar, on every monitor size and display scaling, instead of starting behind the taskbar or past the edge of the screen.
- A window left partly off-screen or behind the taskbar now comes back fully visible the next time the app opens, and stays there on later launches.
- Double-clicking the title bar now always maximizes or restores the window, instead of sometimes doing nothing at all.
- The window no longer opens shrunk into the top-left corner when it was left minimized before closing.
- Text in dialogs, release notes, reports, and hints can now be selected and copied instead of being blocked everywhere outside input fields, and clicking empty space clears the highlight.

## [2.0.1] - 2026-10-18

### Fixed
- A scan that ended by auto-stop or by GameLoop closing could finish without its report. A finished scan now always saves its report, and repeated stop requests receive the same result.
- The update check skips junk lines in SHA256SUMS.txt instead of refusing a download that is otherwise listed correctly.

## [2.0.0] - 2026-10-15

### Added
- A Tools tab with gaming performance switches: Game Mode, high-performance GPU per GameLoop app, fullscreen-optimizations opt-out, pointer precision, and windowed-games optimizations.
- Every switch mirrors the live Windows state, verifies after each flip, and rolls back silently if the system prompt is dismissed.
- Rows your machine cannot run show disabled with the reason instead of hiding, with an optional preference in Settings to hide them.
- A High Performance power row switches to the built-in plan and restores your previous plan when switched back.
- A Memory Integrity off-switch in Game performance with a matching System health card and deep link: disabling protection trades kernel hardening for frames, needs one administrator approval and a restart, and locked machines show it disabled with the reason.
- A storage cleanup sweep for temporary files, Recycle Bin, update leftovers, old logs, and dumps that measures before and after and deletes only what you select.
- A Virtual Memory editor mirroring the Windows dialog with automatic, system-managed, custom, or off settings per drive, confirm-before-risk, and a restart offer.
- Top Processes shows one row per program with its live memory use, an End button with confirmation, real icons, and translated names for Windows processes.
- A Startup apps tab lists every program that launches at sign-in with its real icon, friendly name, and one state button that reads Enabled or Disabled.
- Turning an entry off only stops its automatic launch and uninstalls or deletes nothing; turning one on asks first by name because it adds to startup time.
- Locked startup entries show their reason and offer a shield button that asks Windows for administrator approval.
- Reports in plain language: an honest outcome per session, key moments, and findings with fixes, in English and Arabic.
- The Monitor shows a session plan while idle, live progress with a count of problems the report will keep while scanning, and one verdict card that stays until dismissed.
- The System tab is a spec sheet (CPU, RAM, display, GPU driver, model, OS) with a copy-all button, and System health cards show plain-language notes and direct links to the right Windows pages.
- A headless companion, laghunter-cli.exe, scans, lists sessions, and opens reports from a terminal and shares sessions with the app.
- Interface size buttons (Small, Default, Large) with Ctrl+=, Ctrl+-, and Ctrl+0 shortcuts, one-shot intro cards per page, and a two-slide welcome.
- GameLoop v7 support alongside v6, including a one-time notice when the client updates (saved preferences may need one re-flip).
- Named page headers across System, health, Tools, gaming, and storage sections, with standing titles and optional one-shot intros in loading, error, and empty states; Reports shows its sessions hint as a standing line and Tools keeps Back beside the section title.
- The Virtual Memory editor intro now carries the single-drive and restart warnings, with no separate status strip or help note.
- Apply on Virtual Memory sits below the manual-controls block so switching to automatic management does not leave Apply dimmed while it is the live control.
- The window can shrink to 500 by 400, down from 960 by 620, so it fits snapped side by side with the game on ordinary screens.
- Hovering the maximize button opens the Windows snap-layouts picker while the caption buttons remain custom-drawn.
- The window now hides to the notification area instead of quitting: the close button and taskbar button hide it, and Alt+F4 exits.
- The tray icon offers Open, a scan item, and Exit; Exit quits immediately when idle and asks first when a scan, download, or cleanup is running.
- The tray scan item starts a scan directly while the app is hidden, even over an unread verdict, and becomes Stop scan with the live percent while a scan runs.
- The tray icon stays gray while idle and turns green while measuring, with a tooltip that shows live scan percent while running and names a finished verdict until opened.
- Visual refresh: cleanup idle art, flat empty and loading panels with shared medallions and a calmer spinner, and a wider update download progress bar.

### Changed
- Sweep rows Windows could only partly read show an approximate ~ number with one shared explanation line and stay cleanable instead of showing --.
- Top Processes is a plain list of 15 apps ordered by memory, with each app's memory use and End action and a standing one-liner describing the list.
- The System tab headlines one number per card (processor max boost clock, VRAM, refresh) with model names below, and storage rows show free space with a usage meter that turns red past 90%.
- The processor number now shows the real max boost clock instead of the base clock it was mislabeled as.
- Tools and health pages share one layout: a summary banner, featured warnings, and the full list below.
- System spec cards, storage rows, and About cost rows use the same icon tile as health and Tools rows, kept neutral grey on inventory-only pages.
- The app uses one typeface everywhere, shared severity colors, and wall-clock times that follow the Windows 12/24-hour setting.
- Buttons are flat with tighter corners and no hover border, and tool cards use slightly smaller text.
- Every screen's English and Arabic copy was rewritten with shorter sentences, plain words, and the same numbers, names, and units.

### Fixed
- A finished scan with CPU or disk findings no longer reads "Nothing unusual / 0 seconds" on its verdict card while its report carries findings; the headline now follows the finalized report.
- Stopping a scan during startup now finishes quietly instead of showing an unexpected error dialog with an internal code when the stop already won.
- Windows 11 upgraded from Windows 10 now reports as Windows 11 with its edition, following the build number.
- Starting a scan with no install evidence says GameLoop is not installed instead of telling you to start the game; an unrecognized build with install evidence says to start the game instead of asking for an update.
- Tool section intro cards now span the full width below the header row instead of squeezing beside the Back button.
- The Virtual Memory editor now follows the Windows default when the automatic-management flag is missing instead of refusing, and logs the failing registry step when it truly cannot read.
- The Storage cleanup sweep now measures the Recycle Bin again instead of reading it as empty.
- Starting a session no longer freezes the Stop button while the app prepares.
- Sidebar tooltips no longer stick on screen or appear as empty bubbles after expanding.
- A failed update download explains itself in the app language instead of showing raw English.
- Stopping twice now succeeds quietly; only a real save failure reports an error.
- The Processes End button names its app to screen readers, and help (?) buttons announce their topic.
- The terminal sessions list is newest-first, matching Reports.
- Memory readings now work on Arabic Windows, where Arabic-Indic digits are recognized instead of reading as missing.
- An elevated action that hangs now fails after 60 seconds instead of freezing the app.
- Report rows are keyboard accessible, durations use your language units, and Arabic counts and units read naturally.
- Failed actions now explain themselves in a dialog, and failed page loads show a Retry state.
- Keyboard focus rings now sit inside their controls so pages and window edges no longer clip them, including About footer links, the System copy button, titlebar controls, and tool cards.
- Tool cards no longer keep a faint stuck highlight after a touch tap, and hover treatments apply only on hover-capable pointers.
- Tool details re-read within a minute while open, so an outside change such as a GameLoop update surfaces without leaving and re-entering.
- Processes pauses its live poll while the window is hidden instead of waking every 2 seconds unseen.
- The health banner and loading state no longer show a manual refresh button; the silent poll and focus re-reads own freshness, and only the error state keeps Retry.
- The System copy button sizes to its label again instead of using a fixed width that guessed wrong for Arabic.
- Keyboard focus uses one explicit red ring inside controls so green resting states no longer hide it.
- Collapsed sidebar tabs announce their names to screen readers instead of being icon-only with a visual tooltip.
- Long report lists always scroll instead of overflowing.
- Help notes behind (?) buttons end on their substance with no repeated one-tap tails, in both languages.
- System health cards share the Tools row shape, with one icon tile, name over muted state line, and the same row height.
- The System health page-file card now reads the same state the Virtual Memory editor writes and shows a pending reboot instead of the old state.
- The page icon keeps its size when the one-time intro card is dismissed.
- Buttons and window controls draw every icon at one size across the caption and window controls.
- Play triangles point forward in Arabic, following the reading direction.
- A new version is highlighted with a larger dot and a slow halo pulse on the sidebar About entry and Updates heading, still under reduced motion, while the title bar stays quiet so one release is not announced twice.
- The window remembers its size, position, and maximized state across launches instead of reopening at the default size every time.
- In-app updates download the real file again instead of failing with a checksum error, and an empty checksum response reports that plainly instead of blaming the file.

### Removed
- The Processes manual Refresh button, because the silent 2-second poll covers it.
- The System health disk-space card, which only measured and offered no in-app fix.
- The old Monitor instrument panel, replaced by the three calm states.

## [1.6.0] - 2026-09-11

### Added
- System health checks for CPU virtualization, background recording, and system-drive free space, with ok, low, and critical levels.
- Background recording warns only when the real Windows background-recording toggle is on, and each health card shows a description, a live reading, and a link to the relevant Windows page.
- The tab is renamed from System checks to System health.
- A manual refresh button on System health and an automatic refresh when the window regains focus, alongside the silent 30-second poll.

### Changed
- The window is resizable with a 1024x680 minimum, opens at the familiar size, and has a working maximize and restore control in the custom title bar.
- Content pages use centered containers, and the health list switches to two columns on wide screens.
- Health cards use filled status chips and badges with one function icon per card and no outlines.

## [1.5.0] - 2026-09-10

### Changed
- The default theme is now Automatic (follow Windows) instead of Dark: fresh installs follow the OS from the first frame, and unknown stored values fall back to Automatic.
- Explicit Dark and Light choices remain untouched.

### Fixed
- Update downloads validate the destination before writing anything: the path must be absolute, its parent folder must exist, and the destination must not be a directory.
- A cancelled or failed download removes only its own partial file, never a file you already had at that path.
- Opening the download folder refuses paths containing characters Explorer cannot select safely.
- A fast double-click on Start can no longer slip two sessions past the start gate and spawn duplicate samplers.
- A fast stop followed by start no longer leaks the previous session's performance readers or doubles the sample rate.
- A single invalid numeric reading can no longer crash the report builder and the app; sorting now handles it safely.
- A manual Check for updates now shows the result of a background check that failed at startup instead of doing nothing.
- Timeline spike tooltips and labels now use translated text instead of raw internal keys for Arabic users, including the timeline headers and Fix label.
- The sidebar update dot ring and the update modal's inset panel backgrounds are restored in both dark and light themes.
- Process bars in Top Processes now fill from the reading side in Arabic.
- The sidebar no longer flashes expanded or collapsed on launch; it renders after the saved preference arrives.
- The stay-in-game and pre-scan advice dialogs are now recorded once at show time instead of again when closed.
- Closing the update window now runs its close logic once, even when Escape is pressed during a download or the promise rejects after unmount.
- System health no longer stacks overlapping queries when a slow check runs longer than the 30-second poll.
- The pre-scan advice Arabic copy now uses Modern Standard Arabic consistently with the rest of the interface.
- The Page file Open setting button works again and opens the Windows Advanced System Properties tab without requiring elevation.
- Sidebar and other tooltips now hide on window blur, scrolling, pointer press, and when any dialog opens instead of staying on screen.
- The app no longer shows a dark empty window on launch: it stays hidden until the interface paints, with a branded splash in the meantime and an 8-second safety net that reveals it if the frontend fails.
- The app icon now appears immediately with the interface instead of popping in a second later, by preloading a pre-scaled 128px icon before first paint.
- Saved reports and live diagnosis now share one wording dictionary, and unknown engine kinds map to an empty label instead of being mislabeled as GPU strain.
- A GPU collapse under RAM pressure can no longer be recorded as loaded yet shown as a harmless scene hitch; the detector and diagnoser now share one gate for disk, CPU, and RAM pressure.
- Mid-tone report header badges and session-list icons now render in warning color like the list badge.
- Loading lines no longer borrow the Top Processes copy: System and health show a generic loading line, and About shows Checking for updates while a check runs.
- A link to a deleted session now says the session is gone instead of silently opening the first session.
- A failed update download whose message contains the word cancelled is no longer treated as a user cancellation; only the exact cancellation reason closes the modal.
- Timeline spike markers and metric bars are clamped to their tracks.
- A stored scan duration outside the four presets now shows a localized duration instead of a bare English Nm.
- Starting a session without an explicit duration now uses the user's saved auto-stop default instead of a hardcoded 30 minutes.
- Deleting all sessions now never removes the running session from the engine side, even if the UI passes no id or the wrong id.

## [1.4.0] - 2026-09-08

### Added
- A Light theme and a softer Dark theme, with a Theme picker in Settings offering Automatic, Dark, and Light; Automatic follows the OS live and explicit choices win.
- Existing installs keep their dark look by default, unknown theme values fall back to Dark, and the dark surfaces were softened off pure black.
- A Background file shuffling diagnosis for sustained pagefile reads with a flat disk queue and free RAM, caused by Windows trimming game working sets and the game faulting them back in.
- The diagnosis requires three or more consecutive ticks, stays silent under real memory pressure or a loaded disk, and shows on the report only when a measured GPU activity collapse falls inside the churn window.
- Delete all reports on the Reports tab with a confirmation showing the live count, disabled while a scan runs, and a backend that touches only saved session folders and never the live session.
- The Monitor now dismisses summaries for deleted sessions.
- One-time advice modals for new players: a close-background-apps tip on the first session start and a stay-inside-the-game tip on the first measured background window mid-session, each shown once, recorded at show time, and never blocking Start.
- A language switcher on the welcome screen: a quiet globe icon in the corner toggles English and Arabic with an instant direction flip, while the full picker stays in Settings.
- A new app icon regenerated across the platform icon set.

### Changed
- GPU stutter detection now learns each machine's quiet rendering baseline and flags an activity cliff only on a deep drop on two measures at once (below 40% of the quiet level and under 10% absolute).
- Readings stay valid only for each source's own update interval (GPU 2 seconds, emulator 12 seconds, visibility 30 seconds), and are cleared at session start.
- Idle graphics memory checks now compare against the highest clock seen this session instead of the theoretical maximum, silencing false wake cards while keeping the rule active for a genuine idle-clock drop during rendering.
- Diagnosis correlation is time-aware: a GPU collapse only confirms a wake card when it happens at or after the wake started.
- The session baseline warms up in about 10 visible ticks instead of 20, so early match play is judged sooner.
- The activity gate accepts 60% of the learned baseline instead of exact equality, so a sagging average mid-stutter no longer mutes cliff detection.
- Built-in fonts (Google Sans for Latin, Cairo for Arabic, IBM Plex Mono for numerals) are embedded with no network fetch and no first-paint text shift.
- About links, the sessions-folder button, and row delete actions now use the standard ghost button, and metric card hint dots use the shared info glyph.
- The Processes refresh button now forces a fresh reading instead of returning the 10-second cached numbers, while the silent poll stays cheap.
- The background-window note is gone from the Monitor; its job moved to the stay-in-game advice.
- The session timeline always runs left to right because it plots clock time, with numerals left to right even in Arabic; report bullets use logical insets and the Reports back chevron mirrors in Arabic.

### Fixed
- Negative performance readings are rejected instead of producing phantom CPU throttle events, on both the native counter and PowerShell fallback sampling paths.
- First-sample timing is now tracked per session instead of once per app process.
- The pre-scan advice now appears on the first real session start instead of a launch late, and detects an open dialog from live state instead of a sticky flag.
- Samples with no visibility result yet are handled conservatively with GPU rules muted instead of joining history as visible.

## [1.3.0] - 2026-09-06

### Added
- An in-app update flow: when a newer release exists, a modal appears once on the Monitor and opens from About's manual check; update checks now run in the app engine for allowlisted GitHub hosts instead of the webview.
- The flow stays honest for a portable tool: no self-replace and no automatic restart.
- The update download opens a native save dialog prefilled with the official versioned filename, shows live progress with Cancel, and verifies the file against the published SHA256SUMS.txt before saving.
- A cancelled download leaves no partial file behind, GitHub rate limits report the API's reason, and update checks honor the Windows system proxy.
- Update completion offers Open folder with the file selected and a one-line instruction to close the app and run the new file; release notes are shown as plain text.
- Closing the update modal records the announced version: a warning dot appears on the About entries for that release, the next version announces fresh, manual checks from About open the modal, and the first-run welcome takes priority.
- A 7-day rotating technical log recording startup timing, unexpected errors, slow background commands over 2 seconds, and session lifecycle details (stop reason, sampler start results, first-sample timing, GPU max clocks, and window visibility at start).
- The log also records a one-line machine profile at boot and sampler debug lines on release builds.
- Limited mode when PowerShell is unavailable (missing, blocked by execution policy, or hanging): sessions keep working on native tools, the interface says what is degraded, adaptive thresholds fall back to defaults, GPU window checks stay muted, and timestamps may read UTC.
- Slow engine work such as system queries, session start and stop, report loading, and deletion runs in the background so the interface and runtime never stall.

### Changed
- Session start reads RAM and disk facts from the rig cache instead of its own PowerShell queries, falling back to documented defaults on a cache miss.

### Fixed
- Fixed a startup freeze of up to a minute on hard-drive machines: the hardware inventory no longer runs on the thread that answers the interface, and is cached on disk so later launches read it instantly.
- Slow background commands now run off the interface thread.
- Update checks now compare versions numerically using the same comparison in the startup check and About, so an older tag is never offered as new and 1.10.0 correctly beats 1.2.0.
- About's manual update check now reports a failed check when no release tag or local version is known, instead of claiming the app is up to date.
- The Checks tab's Open setting buttons now open the correct Windows page for the power plan and page file.

## [1.2.0] - 2026-09-04

### Added
- The release binary now carries its version in its filename, pubg-gameloop-lag-hunter-<version>.exe, directly from the build with no manual renaming.

### Changed
- The Page file Open setting button now opens the Advanced System Properties page where virtual memory lives instead of the General tab, and the Checks tab copy matches.

### Fixed
- Session names, reports, and technical logs now show your real local time including daylight saving instead of UTC, and re-check the time zone about every 10 minutes.
- The power-plan check now works on Arabic Windows: it matches the power scheme by its language-independent identifier first, with localized English and Arabic names as fallback.
- Monitoring now works on localized Windows builds that reject English performance counter paths, switching at session start to a locale-independent sampling path.
- Arabic-Indic thousands separators in process memory readings now parse correctly.
- The Reports list now reloads every time you open the Reports tab after a scan finishes.
- Fresh installs no longer flash the main interface before the welcome screen; the welcome decision resolves before anything renders.
- The GameLoop-closed notice now follows your current language even if you switch language mid-session.
- Starting a new session quickly no longer leaves the previous session's background monitors running and doubling the probe rate.
- Monitoring tools now stop when the app closes even after a hard crash, through a Windows job object that closes child processes with the app.

### Security
- The app's link opener now enforces its own allowlist in the engine (https and only the fixed app hosts github.com, api.github.com, and paypal.me) instead of relying on webview permissions, so only approved links can open.

## [1.1.0] - 2026-09-02

### Added
- GPU rules now run only while the game window is visible and rendering is actually happening.
- A dialog explains when GameLoop closes mid-session and stops the scan, once per session; manual stops stay silent.
- A first-run advice dialog after the welcome tells you to start the game first and stay in it while scanning.
- A background note in the Monitor explains when the game window is minimized.
- Reports flag sessions spent mostly outside the game with the background percentage.
- GPU wake advice is honest: when Prefer maximum performance is already set, it explains what else to try instead of repeating the same tip.
- Each session records and reports its stop reason: manual, auto-stop, or GameLoop closed.
- Each metric card (CPU, RAM, GPU, Disk) has a '?' tooltip explaining what it measures in English and Arabic, replacing the single generic hint.
- Top Processes refreshes every 5 seconds and System checks every 30 seconds while their tab is active, without disabling manual refresh.
- System info, checks, and top processes are prefetched at launch, so the first open is as instant as later ones.
- Cached top-process (10 seconds) and system-check (30 seconds) results make tab revisits instant without spawning PowerShell again.

### Changed
- Default scan duration for new users drops from 30 minutes to 5 minutes.
- The 2-hour scan option is removed, and the hard cap is now 1 hour.
- The Stop button is filled red instead of outlined.
- The sidebar and title bar have visible borders again.
- The sidebar collapse control moved to the bottom of the sidebar.
- The product description is unified everywhere as: Analyze your PUBG Mobile performance on GameLoop, detect stutters, and uncover exactly what's causing them.
- The app version now comes from one source (tauri.conf.json), and the title bar, About tab, and update check read it from the backend instead of hardcoding.
- Arabic copy across the new strings uses formal Modern Standard Arabic.

### Fixed
- GPU warnings no longer fire while the game window is minimized or on a static screen such as the lobby, where desktop activity was being reported as in-game GPU trouble.
- A GPU wake card now requires a measured frame freeze in the same window; a wake without a recorded hitch stays in the activity feed only.
- Returning to the game after minimizing no longer registers as a render stall.
- Cancel and Delete dialog buttons no longer render empty in Arabic.
- About's external links now open instead of doing nothing.
- GPU utilization and memory readings from NVIDIA tools now show correctly instead of -- on all NVIDIA machines.
- The WebView2 footprint is described honestly, about 2 MB for the downloader and a few hundred MB for the runtime, in the README and the missing-runtime dialog.
- The Start button is described accurately: it is always pressable and explains when the game is not running.
- The versioned release filename no longer makes Lag Hunter appear in its own Top Processes list.
- GPU VRAM above 4 GB is now reported correctly instead of being capped by the old 32-bit query.
- Opening sessions and reports now validates session IDs the same way deletion does.
- The Start and Stop controls no longer jitter when toggled.
- Switching tabs no longer rebuilds every view; tabs stay mounted and switching is instant.

## [1.0.0] - 2026-09-02

First public release.

### Added
- Real-time monitoring of CPU, RAM, GPU, and disk while PUBG Mobile runs on GameLoop, one sample per second.
- Root-cause diagnosis of stutters in plain language (disk paging storms, CPU saturation, thermal throttling, GPU power-state hitches, first-load freezes), each with a recommended fix.
- Detection thresholds adapt to the machine's RAM size and physical disk count, so the same rules serve a laptop and a tower.
- Live activity feed showing everything the engine notices, newest first.
- Session reports with honest outcomes (Clean, Findings, Lag captured, Partial), key moments, and plain-language numbers.
- Report cards group symptoms by cause, so one disk storm shows one card, not three.
- Auto-stop sessions run 5 minutes to 2 hours (default 5 minutes), so nothing runs forgotten.
- A GameLoop start gate starts scanning only while the game is running and auto-stops about 15 seconds after GameLoop closes.
- System tab showing your rig and what the app can see.
- Top Processes showing who is using the machine, with GameLoop excluded.
- System checks: read-only checks of lag-inducing Windows settings (power plan, page file, charger) with one-click links to the exact Windows page; the app never modifies your system.
- Full English and Arabic interface with automatic OS-language detection and a language toggle.
- A 7-day rotating technical log under %LOCALAPPDATA%\LagHunter\logs for support and self-diagnosis.
- Portable single-file distribution with no installer, a fixed 940x600 window with a custom title bar, and a second launch that focuses the first window.
- Settings are written atomically and migrate across schema versions, preserving v1 to v3 settings across upgrades.
