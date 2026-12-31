// Lines of what a seat set going, and what you may do about it: reminders and commands. What they say is a model's text, and is only
// ever shown as text.
"use strict";

(() => {
  const named = (shown) => {
    const who = make("span", "", shown.name);
    if (shown.colour) who.style.color = rgb(shown.colour);
    if (shown.seat) opens(who, shown.seat);
    return who;
  };

  /// A button on a line: its place is looked up as it is pressed, with the edition it was drawn in.
  const act = (shown, className, face, text, title, command) => {
    const button = make("button", className, symbol(face), text);
    button.title = title;
    button.onclick = () => invoke(command, { index: view.lines.indexOf(shown), edition: view.edition }).catch(toast);
    return button;
  };

  /// A command a seat asks to run: exactly as it runs, how far it got, and what you may do about it.
  window.commandCard = (line, shown) => {
    const shelf = shelfOf(shown.project);
    const state = make("span", `job ${shown.job}`, shown.queued ? "Next in line" : JOBS[shown.job]);
    const where = make("div", "weak where", symbol("folder-code"), shelf?.path ?? `${shown.project} is not in this conversation any more`);
    line.append(make("div", "name", named(shown), ` asks to run in ${shown.project}`, state), make("pre", "typed", shown.text));
    if (shown.job === "asked") {
      line.classList.toggle("waits", !shown.queued);
      const go = [
        act(shown, "accent run", "play", "Run", "Run it in that folder, with your rights on this computer", "run_command"),
        act(shown, "refuse", "x", "Don't run", "", "drop_task"),
        act(shown, "always", "lucide/fast-forward", "Always allow this", `Run this, and from now on exactly this command in ${shown.project}, without asking you. Projects in the conversation's settings takes it back`, "always_command"),
      ];
      const may = pluginOn("commands") && shelf;
      line.append(where, make("div", "pick", ...(may ? go : [go[1]])));
    } else if (shown.job === "running") {
      line.append(make("div", "pick", act(shown, "danger", "square", "Stop", "", "drop_task")));
    }
    return line;
  };

  /// What a command printed, folded away under how it ended.
  window.outputLine = (line, shown) => {
    const [how, ...rest] = shown.text.split("\n");
    const head = [symbol("lucide/terminal"), `The command in ${shown.project}: ${how}`];
    if (rest.length) line.append(make("details", "", make("summary", "", ...head), make("pre", "typed", rest.join("\n"))));
    else line.append(...head);
    return line;
  };

  /// When it is: the time alone today, else with the day.
  const moment = (due) => {
    const at = new Date(due);
    const today = at.toDateString() === new Date().toDateString();
    return at.toLocaleString([], today ? { hour: "2-digit", minute: "2-digit" } : { day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" });
  };

  /// A reminder that was set (`remind`), or one that went off (`due`).
  window.reminderLine = (line, shown) => {
    const [due, secret, fate] = shown.reminder;
    const pill = secret ? [make("span", "weak", " · private")] : [];
    if (shown.kind === "due") {
      line.append(symbol("lucide/alarm-clock"), "Reminder: ", make("strong", "", shown.text), ...pill);
      return line;
    }
    const you = !shown.seat;
    line.classList.toggle("dropped", fate === "dropped");
    line.append(symbol("lucide/alarm-clock"), named(shown), ` ${you || fate !== "waiting" ? "set a reminder" : "will remind you"} · ${moment(due)}: `, make("span", "what", shown.text), ...pill);
    if (fate === "dropped") line.append(" · cancelled");
    if (fate === "waiting") line.append(" ", act(shown, "plain cancel", "x", "Cancel", "Take this reminder back", "drop_reminder"));
    return line;
  };
})();
