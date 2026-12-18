/// "Today", "Yesterday", or "Mon 8 Dec".
export function dayLabel(date: Date) {
  const day = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const diff = Math.round((day(new Date()) - day(date)) / 86400000);
  if (diff === 0) return "Today";
  if (diff === 1) return "Yesterday";
  return date.toLocaleDateString(undefined, {
    weekday: "short",
    day: "numeric",
    month: "short",
    year: date.getFullYear() === new Date().getFullYear() ? undefined : "numeric",
  });
}

/// A day heading in the meeting list: "Thursday, 18 December", with the year if it isn't this one.
export function longDayLabel(date: Date) {
  const day = date.toLocaleDateString(undefined, { weekday: "long" });
  const rest = date.toLocaleDateString(undefined, {
    day: "numeric",
    month: "long",
    year: date.getFullYear() === new Date().getFullYear() ? undefined : "numeric",
  });
  return `${day}, ${rest}`;
}

/// A meeting's date line: "THU 18 DEC · 10:00 · 42:16" (the length while it's known).
export function dateLine(start: Date, stop: Date | null) {
  const day = start
    .toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" })
    .replace(/,/g, "")
    .toUpperCase();
  const at = start.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  const parts = [day, at];
  if (stop) {
    const s = Math.max(0, Math.round((stop.getTime() - start.getTime()) / 1000));
    const h = Math.floor(s / 3600);
    const mm = String(Math.floor((s % 3600) / 60)).padStart(h ? 2 : 1, "0");
    const ss = String(s % 60).padStart(2, "0");
    parts.push(h ? `${h}:${mm}:${ss}` : `${mm}:${ss}`);
  }
  return parts.join(" · ").toUpperCase();
}
