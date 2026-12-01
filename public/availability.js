"use strict";

const durations = [30, 60, 90, 120, 180, 240];
let activeSearch = null;
let receipt = null;
let bookingTab = "upcoming";

function finderDefaults() {
  const today = state?.today || jstDate();
  const clock = new Date(Date.now() + 9 * 3600000);
  const minute =
    state?.minute ?? clock.getUTCHours() * 60 + clock.getUTCMinutes();
  const afterClosing = minute + 60 > 1200;
  return {
    date: afterClosing ? shift(today, 1) : today,
    duration: 60,
    from: 480,
    device: 0,
  };
}

function finderParams() {
  const p = new URLSearchParams(location.hash.split("?")[1] || "");
  const defaults = finderDefaults();
  const date = p.get("date") || "";
  const stamp = Date.parse(date + "T12:00:00Z");
  const from = Number(p.get("from"));
  return {
    date:
      /^\d{4}-\d{2}-\d{2}$/.test(date) &&
      Number.isFinite(stamp) &&
      new Date(stamp).toISOString().slice(0, 10) === date &&
      date >= jstDate()
        ? date
        : defaults.date,
    duration: durations.includes(Number(p.get("duration")))
      ? Number(p.get("duration"))
      : defaults.duration,
    from: from >= 480 && from <= 1170 && from % 30 === 0 ? from : defaults.from,
    device:
      Number.isSafeInteger(Number(p.get("device"))) &&
      (!state ||
        state.instruments.some((d) => d.id === Number(p.get("device"))))
        ? Number(p.get("device"))
        : 0,
  };
}
function finderLink(filters) {
  return "#availability?" + new URLSearchParams(filters);
}
function option(value, label, selected) {
  return (
    '<option value="' +
    esc(value) +
    '"' +
    (selected ? " selected" : "") +
    ">" +
    esc(label) +
    "</option>"
  );
}
function finderControls(filters, compact) {
  const times = Array.from({ length: 24 }, (_, i) => 480 + i * 30);
  return (
    '<form class="finder-controls" data-finder>' +
    '<label>利用日<input type="date" name="date" required min="' +
    state.today +
    '" value="' +
    filters.date +
    '"></label>' +
    '<label>利用時間<select aria-label="利用時間" name="duration">' +
    durations.map((n) => option(n, n + "分", n === filters.duration)).join("") +
    "</select></label>" +
    (compact
      ? ""
      : '<label>開始時刻<select aria-label="開始時刻" name="from">' +
        times
          .map((n) => option(n, time(n) + " 以降", n === filters.from))
          .join("") +
        "</select></label>") +
    '<label>装置<select aria-label="装置" name="device">' +
    option(0, "すべての装置", !filters.device) +
    state.instruments
      .map((d) => option(d.id, d.name, d.id === filters.device))
      .join("") +
    "</select></label>" +
    '<button class="primary" type="submit">' +
    icon("search") +
    (compact ? "空き枠を探す" : "条件を更新") +
    "</button></form>"
  );
}

// Use the same half-hour inventory for search, new bookings and edits.
function freeMinutes(data, date, deviceId, editingId) {
  const free = new Set();
  const device = data.instruments.find((d) => d.id === deviceId);
  if (
    !device ||
    device.servicing ||
    date < data.today ||
    !canBook(device, date, data)
  )
    return free;
  const occupied = [
    ...data.bookings.filter((b) => b.id !== editingId),
    ...data.ops.holds,
  ].filter((b) => b.day === date && b.instrument === deviceId);
  for (let start = 480; start < 1200; start += 30) {
    if (date === data.today && start < data.minute) continue;
    if (!occupied.some((b) => start < b.finish && start + 30 > b.start))
      free.add(start);
  }
  return free;
}
function fits(free, start, duration) {
  for (let minute = start; minute < start + duration; minute += 30) {
    if (!free.has(minute)) return false;
  }
  return true;
}
function pendingAccess(id, date) {
  return state.ops.requests.some(
    (r) =>
      r.user_id === identity.user.id &&
      r.instrument === id &&
      r.status === "pending" &&
      (r.kind === "training" || r.day === date),
  );
}
function waitChoices(device, filters) {
  const choices = [];
  for (const booking of state.bookings) {
    if (
      booking.instrument !== device ||
      booking.day !== filters.date ||
      booking.mine ||
      (booking.day === state.today && booking.start <= state.minute)
    )
      continue;
    for (
      let start = Math.max(booking.start, filters.from);
      start + filters.duration <= booking.finish;
      start += 30
    ) {
      const finish = start + filters.duration;
      const joined = state.ops.waits.some(
        (w) =>
          w.instrument === device &&
          w.day === filters.date &&
          w.start === start &&
          w.finish === finish &&
          ["waiting", "offered"].includes(w.status),
      );
      choices.push({ booking: booking.id, start, finish, joined });
    }
  }
  return choices;
}
function chooseWait(device) {
  const filters = activeSearch;
  const choices = waitChoices(device, filters).filter(
    (choice) => !choice.joined,
  );
  if (!choices.length) return load();
  operationsForm(
    "キャンセル待ちに登録",
    "<p><strong>" +
      deviceName(device) +
      "</strong><br>" +
      pretty(filters.date) +
      " · " +
      filters.duration +
      "分</p>" +
      '<label class="field">希望する利用枠<select name="choice" aria-label="希望する利用枠">' +
      choices
        .map((c, i) =>
          option(i, time(c.start) + " – " + time(c.finish), i === 0),
        )
        .join("") +
      "</select></label>" +
      '<p class="hint">空き次第、登録順にご案内します。優先枠の確定期限は最長15分です。</p>' +
      '<label class="field">利用目的<textarea name="purpose" maxlength="160" required></textarea></label>',
    "登録する",
    "/api/waitlist",
    "POST",
    (values) => {
      const { booking, start, finish } = choices[Number(values.choice)];
      return {
        booking,
        start,
        finish,
        instrument: device,
        day: filters.date,
        purpose: values.purpose,
      };
    },
    "キャンセル待ちに登録しました。",
    "waitlist",
  );
}
function availabilityScreen() {
  const filters = activeSearch;
  const devices = state.instruments.filter(
    (d) => !filters.device || filters.device === d.id,
  );
  let availableCount = 0;
  const results = devices.map((d) => {
    const free = freeMinutes(state, filters.date, d.id);
    const starts = [...free].filter(
      (start) => start >= filters.from && fits(free, start, filters.duration),
    );
    let controls, status, color;
    if (starts.length) {
      availableCount++;
      status = "予約可能";
      color = "aqua";
      controls =
        '<div class="slot-picker"><label>利用枠<select aria-label="' +
        esc(d.name) +
        'の利用枠">' +
        starts
          .map((n) =>
            option(n, time(n) + " – " + time(n + filters.duration), false),
          )
          .join("") +
        "</select></label>" +
        '<button class="primary" data-pick="' +
        d.id +
        '">この枠を予約</button></div>';
    } else if (d.servicing) {
      status = "点検中";
      color = "amber";
      controls =
        '<button class="secondary" data-device="' +
        d.id +
        '">装置詳細</button>';
    } else if (!canBook(d, filters.date)) {
      status = pendingAccess(d.id, filters.date)
        ? "申請を審査中"
        : "利用承認が必要";
      color = "amber";
      controls = pendingAccess(d.id, filters.date)
        ? '<a class="secondary" href="#access">申請状況を見る</a>'
        : '<button class="secondary" data-apply="' +
          d.id +
          '" data-for-date="' +
          filters.date +
          '">利用資格を申請</button>';
    } else {
      status = "条件に合う空きなし";
      color = "neutral";
      const choices = waitChoices(d.id, filters);
      controls =
        choices.length && choices.every((c) => c.joined)
          ? '<a class="secondary" href="#waitlist">登録済みの待ち枠を見る</a>'
          : choices.length
            ? '<button class="secondary" data-wait-options="' +
              d.id +
              '">キャンセル待ちの枠を見る</button>'
            : '<a class="secondary" href="' +
              finderLink({
                ...filters,
                device: d.id,
                date: shift(filters.date, 1),
              }) +
              '">翌日の空き枠を見る</a>';
    }
    return {
      available: !!starts.length,
      html:
        '<article class="result-card"><div class="result-device"><span class="device-symbol">' +
        icon(typeIcons[d.id - 1]) +
        '</span><div><div class="result-meta">' +
        esc(d.code) +
        " · " +
        esc(d.room) +
        "</div><h3>" +
        esc(d.name) +
        '</h3></div></div><span class="tag ' +
        color +
        '">' +
        status +
        "</span>" +
        controls +
        "</article>",
    };
  });
  main.innerHTML =
    '<div class="pagetitle"><h1>空き枠を探す</h1></div><section class="panel search-panel">' +
    finderControls(filters, false) +
    '<p id="finder-pending" role="status" hidden>「条件を更新」で新しい条件の空き枠を表示します。</p></section><div id="finder-results"><div class="results-heading"><div><h2>' +
    pretty(filters.date) +
    "</h2><p>" +
    time(filters.from) +
    "以降 · " +
    filters.duration +
    "分 · 日本時間</p></div><strong>予約可能 " +
    availableCount +
    " 台</strong></div>" +
    (availableCount
      ? ""
      : '<div class="no-slots"><strong>この条件で予約できる装置はありません。</strong><a class="plain" href="' +
        finderLink({ ...filters, date: shift(filters.date, 1) }) +
        '">翌日を調べる</a></div>') +
    '<div class="result-list">' +
    results
      .sort((a, b) => Number(b.available) - Number(a.available))
      .map((r) => r.html)
      .join("") +
    "</div></div>";
}
function syncFinderDraft() {
  const results = $("#finder-results");
  if (!results) return;
  const applied = activeSearch;
  const draft = new FormData(main.querySelector("[data-finder]"));
  const changed = [...draft].some(
    ([key, value]) => String(applied[key]) !== value,
  );
  results.hidden = changed;
  $("#finder-pending").hidden = !changed;
}
function dashboardIntro() {
  const offers = state.ops.waits.filter(
    (w) => w.status === "offered" && w.deadline * 1000 > Date.now(),
  );
  const reviews = state.ops.requests.filter(
    (r) => r.can_review && r.status === "pending" && r.decision === null,
  );
  const next = state.bookings.find((b) => b.mine && !finished(b));
  const actions = [];
  if (offers.length)
    actions.push(
      '<a class="action-alert" href="#waitlist">' +
        icon("clock") +
        "<strong>優先予約を確定できます</strong><span>" +
        offers.length +
        " 件を確認</span></a>",
    );
  if (reviews.length)
    actions.push(
      '<a class="action-alert" href="#access">' +
        icon("flask") +
        "<strong>担当装置に承認待ちの申請があります</strong><span>" +
        reviews.length +
        " 件を審査</span></a>",
    );
  return (
    '<section class="booking-hero"><div class="hero"><div><p>' +
    pretty(state.today) +
    "　／　共有機器室</p><h1>装置予約ダッシュボード</h1></div></div>" +
    '<div class="hero-search"><div class="section-title"><h2>空き枠を探す</h2><button type="button" class="plain" data-new>新規予約</button></div>' +
    finderControls(finderDefaults(), true) +
    "</div></section>" +
    actions.join("") +
    (next
      ? '<button class="next-booking" data-book="' +
        next.id +
        '"><span class="device-symbol">' +
        icon("bookmark") +
        "</span><span><small>" +
        (next.day === state.today && next.start <= state.minute
          ? "利用中の予約"
          : "次の予約") +
        "</small><strong>" +
        esc(instrument(next.instrument).name) +
        '</strong></span><span class="next-time">' +
        pretty(next.day) +
        "　" +
        time(next.start) +
        "–" +
        time(next.finish) +
        "</span></button>"
      : "")
  );
}
function finished(b) {
  return (
    b.day < state.today || (b.day === state.today && b.finish <= state.minute)
  );
}
function myBookings() {
  const mine = state.bookings.filter((b) => b.mine);
  const upcoming = mine.filter((b) => !finished(b));
  const history = mine.filter(finished).reverse();
  const active = bookingTab === "history" ? history : upcoming;
  const booking =
    receipt?.user === identity.user.id && mine.find((b) => b.id === receipt.id);
  const device = booking && instrument(booking.instrument);
  return (
    title("MY BOOKINGS", pages.mine) +
    (booking
      ? '<section class="receipt" role="status"><span class="device-symbol">' +
        icon("check") +
        "</span><div><h2>" +
        esc(receipt.message) +
        "</h2><p>" +
        esc(device.name) +
        " · " +
        esc(device.room) +
        "</p><p>" +
        pretty(booking.day) +
        "　" +
        time(booking.start) +
        "–" +
        time(booking.finish) +
        ' JST</p></div><button class="secondary" data-book="' +
        booking.id +
        '">この予約を確認</button></section>'
      : "") +
    '<section class="panel"><div class="booking-tabs" role="group" aria-label="表示する予約">' +
    [
      ["upcoming", "利用予定", upcoming],
      ["history", "利用履歴", history],
    ]
      .map(
        ([key, label, rows]) =>
          '<button data-bookings-tab="' +
          key +
          '" aria-pressed="' +
          (key === bookingTab) +
          '">' +
          label +
          " <span>" +
          rows.length +
          "</span></button>",
      )
      .join("") +
    "</div>" +
    (bookingsList(active) ||
      '<div class="empty"><p>' +
        (bookingTab === "history"
          ? "利用履歴はまだありません。"
          : "利用予定の予約はありません。") +
        "</p>" +
        (bookingTab === "upcoming"
          ? '<a href="#availability" class="primary">空き枠を探す</a>'
          : "") +
        "</div>") +
    "</section>"
  );
}
async function booked(id, message) {
  receipt = { id, message, user: identity.user.id };
  bookingTab = "upcoming";
  modal.close();
  if (page() === "mine") await load();
  else location.hash = "mine";
}

// Export a snapshot of the confirmed booking with explicit UTC timestamps.
function downloadCalendar(booking) {
  if (!booking?.mine) return;
  const device = instrument(booking.instrument);
  const midnight = Date.parse(booking.day + "T00:00:00+09:00");
  const stamp = (date) =>
    date
      .toISOString()
      .replace(/[-:]/g, "")
      .replace(/\.\d{3}/, "");
  const escapeText = (value) =>
    value
      .replace(/\\/g, "\\\\")
      .replace(/\r\n|\r|\n/g, "\\n")
      .replace(/([,;])/g, "\\$1");
  const encoder = new TextEncoder();
  function fold(line) {
    let length = 0,
      result = "";
    for (const character of line) {
      const bytes = encoder.encode(character).length;
      if (length + bytes > 75) {
        result += "\r\n ";
        length = 1;
      }
      result += character;
      length += bytes;
    }
    return result;
  }
  const lines = [
    "BEGIN:VCALENDAR",
    "VERSION:2.0",
    "PRODID:-//LabDeck//Bookings//JA",
    "CALSCALE:GREGORIAN",
    "BEGIN:VEVENT",
    "UID:booking-" + booking.id + "@" + location.hostname,
    "DTSTAMP:" + stamp(new Date()),
    "DTSTART:" + stamp(new Date(midnight + booking.start * 60000)),
    "DTEND:" + stamp(new Date(midnight + booking.finish * 60000)),
    "SUMMARY:" + escapeText(device.name + "の予約"),
    "LOCATION:" + escapeText(device.room),
    "DESCRIPTION:" + escapeText(booking.purpose),
    "END:VEVENT",
    "END:VCALENDAR",
  ];
  const url = URL.createObjectURL(
    new Blob([lines.map(fold).join("\r\n") + "\r\n"], {
      type: "text/calendar;charset=utf-8",
    }),
  );
  const file = document.createElement("a");
  file.href = url;
  file.download = "LabDeck-" + booking.day + "-" + booking.id + ".ics";
  file.click();
  setTimeout(() => URL.revokeObjectURL(url), 30000);
}
