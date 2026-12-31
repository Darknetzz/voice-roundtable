// Lines of what a seat set going, and what you may do about it: reminders. What they say is a model's text, and is only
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
    line.append(symbol("lucide/alarm-clock"), named(shown), ` ${you ? "set a reminder" : "will remind you"} · ${moment(due)}: `, make("span", "what", shown.text), ...pill);
    if (fate === "dropped") line.append(" · cancelled");
    if (fate === "waiting") line.append(" ", act(shown, "plain cancel", "x", "Cancel", "Take this reminder back", "drop_reminder"));
    return line;
  };
})();
