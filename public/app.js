"use strict";
const paths = {
  search: '<circle cx="10" cy="10" r="6.5"/><path d="m15 15 5 5"/>',
  check: '<path d="m5 12 4 4L19 6"/>',
  grid: '<rect x="3" y="3" width="7" height="7" rx="1.4"/><rect x="14" y="3" width="7" height="7" rx="1.4"/><rect x="3" y="14" width="7" height="7" rx="1.4"/><rect x="14" y="14" width="7" height="7" rx="1.4"/>',
  calendar:
    '<rect x="3" y="5" width="18" height="16" rx="2"/><path d="M7 3v4m10-4v4M3 11h18m-13 4h2m3 0h2"/>',
  box: '<path d="m12 2 9 5v10l-9 5-9-5V7zm0 10v10M3 7l9 5 9-5"/>',
  bookmark: '<path d="M6 4h12v17l-6-4-6 4z"/>',
  layers: '<path d="m12 3 9 5-9 5-9-5zM3 12l9 5 9-5M3 16l9 5 9-5"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v6l4 2"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  pulse: '<path d="M2 12h5l3-8 4 16 3-8h5"/>',
  wrench:
    '<path d="M14 5a6 6 0 0 0-7 8l-4 4a2.5 2.5 0 0 0 4 4l5-5a6 6 0 0 0 7-8l-4 4-3-3z"/>',
  scope:
    '<path d="m11 3 5 3-5 8-5-3zM8 13l-2 3m7-5a5 5 0 0 1 0 10M4 21h15M3 17h8"/>',
  spin: '<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="2"/><path d="m12 6 2 3m4 6h-4m-8-1 2-3"/>',
  analysis: '<path d="M3 19h18M3 4v15m2-4h3l2-6 2 6h2l2-10 2 10h3"/>',
  flask: '<path d="M9 3h6m-5 0v6L4 19q-1 2 2 2h12q3 0 2-2l-6-10V3M7 15h10"/>',
  chip: '<rect x="5" y="5" width="14" height="14" rx="2"/><rect x="9" y="9" width="6" height="6"/><path d="M9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3m14-6h3m-3 6h3"/>',
  chevl: '<path d="m14 5-7 7 7 7"/>',
  chevr: '<path d="m10 5 7 7-7 7"/>',
  x: '<path d="m6 6 12 12M6 18 18 6"/>',
  pin: '<path d="M19 10c0 5-7 11-7 11S5 15 5 10a7 7 0 0 1 14 0z"/><circle cx="12" cy="10" r="2.5"/>',
};
const icon = (name) =>
  '<svg class="ico" aria-hidden="true" viewBox="0 0 24 24">' +
  (paths[name] || paths.box) +
  "</svg>";
document
  .querySelectorAll("[data-icon]")
  .forEach((el) => (el.innerHTML = icon(el.dataset.icon)));
const $ = (sel) => document.querySelector(sel);
const main = $("#main"),
  modal = $("#modal"),
  body = $("#dialogbody");
const pages = {
  dashboard: "ダッシュボード",
  schedule: "予約スケジュール",
  availability: "空き枠を探す",
  devices: "装置カタログ",
  mine: "自分の予約",
  account: "アカウント",
  waitlist: "キャンセル待ち",
  access: "利用申請・承認",
  reports: "月次レポート",
};
const typeIcons = ["scope", "spin", "analysis", "pulse", "chip", "scope"];
const esc = (val) =>
  String(val).replace(
    /[&<>"']/g,
    (ch) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        ch
      ],
  );
const time = (min) =>
  String(Math.floor(min / 60)).padStart(2, "0") +
  ":" +
  String(min % 60).padStart(2, "0");
const jstDate = () =>
  new Date(Date.now() + 9 * 3600000).toISOString().slice(0, 10);
const shift = (day, amount) =>
  new Date(Date.parse(day + "T12:00:00Z") + amount * 86400000)
    .toISOString()
    .slice(0, 10);
const pretty = (day) =>
  new Intl.DateTimeFormat("ja-JP", {
    year: "numeric",
    month: "long",
    day: "numeric",
    weekday: "short",
    timeZone: "UTC",
  }).format(new Date(day + "T12:00:00Z"));
async function api(path, options = {}) {
  const response = await fetch(path, {
    ...options,
    headers: {
      "x-csrf-token": identity.csrf,
      "content-type": "application/json",
      accept: "application/json",
    },
  });
  const result = await response.json().catch(() => ({}));
  if (!response.ok) {
    const message =
      result.error ||
      Object.values(result.errors || {})
        .flat()
        .join(" ") ||
      result.message ||
      "通信できませんでした。";
    throw Object.assign(new Error(message), { status: response.status });
  }
  return result;
}
let day = jstDate(),
  state,
  version = 0,
  timer;
const page = () => {
  const route = location.hash.slice(1).split("?")[0];
  return Object.hasOwn(pages, route) ? route : "dashboard";
};
const instrument = (id) => state.instruments.find((d) => d.id === Number(id));
const newButton =
  '<button class="primary" data-new>' + icon("plus") + "新規予約</button>";
function toast(message) {
  $("#toast").textContent = message;
  $("#toast").classList.add("on");
  clearTimeout(timer);
  timer = setTimeout(() => $("#toast").classList.remove("on"), 3500);
}
function updateClock() {
  $("#clock").textContent = new Intl.DateTimeFormat("ja-JP", {
    timeZone: "Asia/Tokyo",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  }).format(new Date());
}
updateClock();
setInterval(updateClock, 10000);
// Refresh the date boundary, active reservations and expired offers in an otherwise idle tab.
setInterval(() => {
  if (
    identity.user &&
    !document.hidden &&
    !modal.open &&
    page() !== "account" &&
    !document.activeElement?.matches("input,textarea,select")
  )
    load();
}, 60000);
function status(d) {
  if (d.servicing) return ["メンテナンス", "amber"];
  const used = state.bookings.some(
    (b) =>
      b.instrument === d.id &&
      b.day === state.today &&
      b.start <= state.minute &&
      b.finish > state.minute,
  );
  return used ? ["使用中", "blue"] : ["待機中", "aqua"];
}
function tag(label, color) {
  return (
    '<span class="tag ' + color + '"><i class="dot"></i>' + label + "</span>"
  );
}
function metrics() {
  const ds = state.instruments;
  const items = [
    ["登録装置", ds.length, "台", "box", "blue"],
    [
      "待機中の装置",
      ds.filter((d) => status(d)[1] === "aqua").length,
      "台",
      "pulse",
      "aqua",
    ],
    [
      "本日の予約",
      state.bookings.filter((b) => b.day === state.today).length,
      "件",
      "calendar",
      "violet",
    ],
    [
      "メンテナンス",
      ds.filter((d) => d.servicing).length,
      "台",
      "wrench",
      "amber",
    ],
  ];
  return (
    '<div class="metrics">' +
    items
      .map(
        ([label, n, unit, img, color]) =>
          '<div class="metric"><div><span class="label">' +
          label +
          '</span><div class="number"><strong>' +
          n +
          "</strong><small>" +
          unit +
          '</small></div></div><span class="bubble ' +
          color +
          '">' +
          icon(img) +
          "</span></div>",
      )
      .join("") +
    "</div>"
  );
}
function title(en, label) {
  return (
    '<div class="pagetitle"><div><span class="eyebrow">' +
    en +
    "</span><h1>" +
    label +
    "</h1></div>" +
    newButton +
    "</div>"
  );
}
function timeline() {
  const colors = ["blue", "aqua", "violet", "amber", "blue"];
  const rows = state.instruments
    .map((d) => {
      const slots = state.bookings
        .filter((b) => b.day === day && b.instrument === d.id)
        .map((b) => {
          const text = time(b.start) + "–" + time(b.finish);
          return (
            '<button data-book="' +
            b.id +
            '" class="slot ' +
            (b.mine ? "aqua mine" : colors[(d.id - 1) % 5]) +
            '" style="left:' +
            (b.start - 480) / 7.2 +
            "%;width:calc(" +
            (b.finish - b.start) / 7.2 +
            '% - 2px)" title="' +
            esc(text + " " + b.researcher) +
            '"><small>' +
            text +
            "</small>" +
            esc(b.researcher) +
            "</button>"
          );
        })
        .join("");
      const holds = state.ops.holds
        .filter((h) => h.instrument === d.id)
        .map(
          (h) =>
            '<span class="slot violet" style="left:' +
            (h.start - 480) / 7.2 +
            "%;width:calc(" +
            (h.finish - h.start) / 7.2 +
            '% - 2px)">優先予約枠</span>',
        )
        .join("");
      const marker =
        day === state.today && state.minute >= 480 && state.minute < 1200
          ? '<i class="nowline" style="left:' +
            (state.minute - 480) / 7.2 +
            '%"></i>'
          : "";
      return (
        '<div class="trow"><button class="devicecell" data-device="' +
        d.id +
        '">' +
        icon(typeIcons[d.id - 1]) +
        "<span><small>" +
        d.code +
        "</small><strong>" +
        d.name +
        "</strong></span></button>" +
        (d.servicing
          ? '<div class="track maintenance">' +
            (slots || icon("wrench") + "メンテナンス中") +
            "</div>"
          : '<div class="track" data-track="' +
            d.id +
            '">' +
            slots +
            holds +
            marker +
            "</div>") +
        "</div>"
      );
    })
    .join("");
  return (
    '<section class="panel"><div class="panelhead"><h2><span class="heading-icon">' +
    icon("calendar") +
    '</span>予約タイムライン</h2></div><div class="datebar"><div class="daycontrols"><button data-step="-1" class="arrowbtn" aria-label="前日">' +
    icon("chevl") +
    '</button><input aria-label="表示日" type="date" id="day" value="' +
    day +
    '"><button data-step="1" class="arrowbtn" aria-label="翌日">' +
    icon("chevr") +
    '</button><button class="today" data-today>今日</button></div><div class="legend"><span class="blue"><i class="dot"></i>予約枠</span><span class="amber"><i class="dot"></i>メンテナンス</span></div></div><div class="timelinewrap"><div class="timeline"><div class="trow"><div class="hourlabel">装置 / 時間</div><div class="hours">' +
    Array.from(
      { length: 12 },
      (_, i) => "<span>" + time(480 + i * 60) + "</span>",
    ).join("") +
    "</div></div>" +
    rows +
    "</div></div></section>"
  );
}
function cards(list) {
  if (!list.length)
    return '<div class="panel empty">該当する装置がありません。</div>';
  return (
    '<div class="cards">' +
    list
      .map(
        (d) =>
          '<button class="card" data-device="' +
          d.id +
          '"><div class="cardtop"><span class="bubble blue">' +
          icon(typeIcons[d.id - 1]) +
          "</span>" +
          tag(...status(d)) +
          '</div><span class="cardcode">' +
          d.code +
          "</span><h3>" +
          d.name +
          "</h3><p>" +
          icon("pin") +
          " " +
          d.room +
          " ・ " +
          d.category +
          "</p></button>",
      )
      .join("") +
    "</div>"
  );
}
function bookingsList(list) {
  return list
    .map(
      (b) =>
        '<div class="bookrow"><div><span class="detailcode">' +
        esc(b.day) +
        " &nbsp; " +
        time(b.start) +
        "–" +
        time(b.finish) +
        "</span><strong>" +
        instrument(b.instrument).name +
        "</strong><p>" +
        esc(b.researcher) +
        " ・ " +
        esc(b.purpose) +
        '</p></div><button class="secondary" data-book="' +
        b.id +
        '">予約詳細</button></div>',
    )
    .join("");
}
function render() {
  const current = page();
  $("#crumb").textContent = pages[current];
  document.title = pages[current] + " | LabDeck";
  document.querySelectorAll("[data-page]").forEach((a) => {
    a.classList.toggle("active", a.dataset.page === current);
    if (a.dataset.page === current) a.setAttribute("aria-current", "page");
    else a.removeAttribute("aria-current");
  });
  const discovering = current === "availability" || current === "devices";
  syncDiscoveryLinks();
  if (discovering) return availabilityScreen();
  if (current === "access") return accessScreen();
  if (current === "waitlist") return waitScreen();
  if (current === "reports") return reportScreen();
  if (current === "account") return accountScreen();
  if (current === "dashboard") {
    main.innerHTML =
      dashboardIntro() +
      metrics() +
      timeline() +
      '<div class="cataloghead"><h2>装置カタログ</h2><a class="plain" href="#devices">すべての装置を見る</a></div>' +
      cards(state.instruments.slice(0, 3));
  } else if (current === "schedule") {
    const list = state.bookings.filter((b) => b.day === day);
    main.innerHTML =
      title("SCHEDULE", pages[current]) +
      timeline() +
      '<section class="panel"><div class="panelhead"><h2>当日の予約一覧</h2><span>' +
      list.length +
      " 件</span></div>" +
      (bookingsList(list) ||
        '<p class="empty">この日の予約はありません。</p>') +
      "</section>";
  } else {
    main.innerHTML = myBookings();
  }
}
async function load() {
  const current = ++version;
  if (state && main.dataset.route !== location.hash) main.inert = true;
  try {
    const session = await api("/api/session");
    if (current !== version) return;
    identity = session;
    if (location.pathname.startsWith("/reset-password/"))
      return authScreen("reset");
    if (!identity.user) {
      state = null;
      return authScreen();
    }
    const search = ["availability", "devices"].includes(page())
      ? finderParams()
      : null;
    if (search) day = search.date;
    const fresh = await api("/api/state/" + day);
    if (current !== version) return;
    document.body.classList.remove("signed-out");
    $("#account-link").textContent =
      identity.user.name +
      " · " +
      (identity.user.role === "admin" ? "管理者" : "メンバー");
    const samePage = main.dataset.route === location.hash;
    const finder = samePage && main.querySelector("[data-finder]");
    const draft = finder ? new FormData(finder) : null;
    const selected = samePage
      ? [...main.querySelectorAll("[data-pick]")].map((button) => [
          button.dataset.pick,
          button.parentElement.querySelector("select").value,
        ])
      : [];
    const searchFocus = samePage && document.activeElement?.dataset.discovery;
    const conditionsOpen =
      samePage && main.querySelector(".booking-conditions")?.open;
    const refineOpen = samePage && main.querySelector(".catalog-refine")?.open;
    const searchCursor =
      samePage && document.activeElement?.id === "search"
        ? [
            document.activeElement.selectionStart,
            document.activeElement.selectionEnd,
          ]
        : null;
    const focus =
      samePage && document.activeElement?.closest("[data-finder]")
        ? document.activeElement.name
        : "";
    state = fresh;
    activeSearch = search
      ? {
          ...search,
          ...searchParams(new URLSearchParams(location.hash.split("?")[1])),
        }
      : null;
    startLive();
    render();
    main.dataset.route = location.hash;
    const refreshed = main.querySelector("[data-finder]");
    if (draft && refreshed) {
      for (const [key, value] of draft) refreshed.elements[key].value = value;
      if (focus) refreshed.elements[focus]?.focus({ preventScroll: true });
    }
    const conditions = main.querySelector(".booking-conditions");
    if (samePage && conditions) conditions.open = !!conditionsOpen;
    const refine = main.querySelector(".catalog-refine");
    if (samePage && refine) refine.open = !!refineOpen;
    if (searchCursor) {
      const field = $("#search");
      field.focus({ preventScroll: true });
      field.setSelectionRange(...searchCursor);
    } else if (searchFocus)
      main
        .querySelector('[data-discovery="' + searchFocus + '"]')
        ?.focus({ preventScroll: true });
    syncFinderDraft();
    for (const [device, value] of selected) {
      const select = main
        .querySelector('[data-pick="' + device + '"]')
        ?.parentElement.querySelector("select");
      if (select && [...select.options].some((o) => o.value === value))
        select.value = value;
    }
  } catch (err) {
    if (current === version)
      main.innerHTML =
        '<section class="panel empty"><p>' +
        esc(err.message) +
        '</p><button data-retry class="secondary">再読み込み</button></section>';
  } finally {
    if (current === version) main.inert = false;
  }
}
function show(html) {
  body.innerHTML = html;
  const heading = body.querySelector("h2");
  if (heading) {
    heading.id = "dialog-title";
    heading.tabIndex = -1;
  }
  if (!modal.open) modal.showModal();
  heading?.focus({ preventScroll: true });
}
function deviceDetail(d) {
  const slot = activeSearch && catalogSlot(d, activeSearch);
  let reserve = "";
  if (slot?.starts.length) {
    const picker = main.querySelector('[data-pick="' + d.id + '"]');
    const selected = Number(
      picker?.parentElement.querySelector("select").value,
    );
    const start = slot.starts.includes(selected) ? selected : slot.starts[0];
    reserve = slotBookingButton(
      d.id,
      start,
      time(start) + "–" + time(start + activeSearch.duration) + " を予約",
    );
  } else if (!d.servicing && canBook(d, day)) {
    reserve = slot
      ? '<a class="secondary" href="' +
        finderLink({ ...activeSearch, device: d.id, date: shift(day, 1) }) +
        '">翌日の空き枠を見る</a>'
      : '<button class="primary" data-reserve="' +
        d.id +
        '">この装置を予約</button>';
  }
  show(
    '<span class="eyebrow">INSTRUMENT / ' +
      esc(d.code) +
      "</span><h2>" +
      esc(d.name) +
      "</h2>" +
      (slot ? tag(slot.status, slot.color) : tag(...status(d))) +
      '<dl class="details"><dt>設置場所</dt><dd>' +
      esc(d.room) +
      "</dd><dt>カテゴリ</dt><dd>" +
      esc(d.category) +
      "</dd>" +
      (d.uses.length
        ? "<dt>用途</dt><dd>" + esc(d.uses.join("・")) + "</dd>"
        : "") +
      (d.specification
        ? "<dt>主な仕様</dt><dd>" + esc(d.specification) + "</dd>"
        : "") +
      "<dt>装置情報</dt><dd>" +
      esc(d.description) +
      "</dd>" +
      (slot
        ? "<dt>予約条件</dt><dd>" +
          pretty(activeSearch.date) +
          " · " +
          time(activeSearch.from) +
          "以降 · " +
          activeSearch.duration +
          "分</dd>"
        : "") +
      "</dl>" +
      deviceAccess(d) +
      (identity.user.role === "admin"
        ? '<p>点検中は新規予約を停止します。登録済みの予約は保持されます。</p><button class="secondary" data-maintain="' +
          d.id +
          '">' +
          (d.servicing ? "点検を終了" : "点検を開始") +
          "</button>"
        : "") +
      (reserve ? '<div class="actions">' + reserve + "</div>" : ""),
  );
}
function bookingDetail(b) {
  const canCancel =
    b.mine &&
    (b.day > state.today || (b.day === state.today && b.start >= state.minute));
  show(
    '<span class="eyebrow">BOOKING DETAILS</span><h2>' +
      instrument(b.instrument).name +
      '</h2><dl class="details"><dt>日付</dt><dd>' +
      pretty(b.day) +
      "</dd><dt>時間</dt><dd>" +
      time(b.start) +
      " – " +
      time(b.finish) +
      " JST</dd><dt>設置場所</dt><dd>" +
      esc(instrument(b.instrument).room) +
      "</dd><dt>予約者</dt><dd>" +
      esc(b.researcher) +
      "</dd><dt>利用目的</dt><dd>" +
      esc(b.purpose) +
      "</dd></dl>" +
      (b.mine
        ? '<button type="button" class="plain" data-calendar="' +
          b.id +
          '">カレンダーに保存（.ics）</button>'
        : "") +
      waitButton(b) +
      (canCancel
        ? '<div class="actions"><button class="secondary danger" data-confirm="' +
          b.id +
          '">予約を取り消す</button><button class="primary" data-edit="' +
          b.id +
          '">予約を変更</button></div>'
        : ""),
  );
}
let formGeneration = 0;
function form(deviceId, start, editing, requested) {
  const first =
    state.instruments.find(
      (d) => !d.servicing && canBook(d, editing?.day || day),
    ) || state.instruments.find((d) => !d.servicing);
  if (!first) return toast("すべての装置が点検中です。");
  const initialDay =
    requested?.date ||
    editing?.day ||
    (day <= state.today && state.minute > 1170
      ? shift(state.today, 1)
      : day < state.today
        ? state.today
        : day);
  show(
    '<span class="eyebrow">' +
      (editing ? "EDIT BOOKING" : "NEW BOOKING") +
      "</span><h2>" +
      (editing ? "予約の変更" : "装置の新規予約") +
      '</h2><form id="bookingform"><label class="field">装置<select aria-label="装置" name="instrument">' +
      state.instruments
        .filter((d) => !d.servicing)
        .map(
          (d) =>
            '<option value="' +
            d.id +
            '" ' +
            (d.id === (deviceId || first.id) ? "selected" : "") +
            ">" +
            d.code +
            "　" +
            d.name +
            "</option>",
        )
        .join("") +
      '</select></label><label class="field">利用日<input type="date" name="day" required min="' +
      state.today +
      '" value="' +
      initialDay +
      '"></label><div class="twocol"><label class="field">開始<select aria-label="開始" name="start" required></select></label><label class="field">終了<select aria-label="終了" name="finish" required></select></label></div><label class="field">予約者名<input readonly value="' +
      esc(identity.user.name) +
      '"></label><label class="field">利用目的<textarea name="purpose" required maxlength="160" rows="2" placeholder="観察する試料や測定内容など">' +
      esc(editing?.purpose || "") +
      '</textarea></label><p class="error" role="alert"></p><div class="actions"><button type="button" class="secondary" data-close>閉じる</button><button class="primary" type="submit" disabled>' +
      (editing ? "変更を保存" : "予約を確定") +
      "</button></div></form>",
  );
  const f = $("#bookingform"),
    fields = f.elements;
  let available = new Set();
  let duration =
    requested?.duration ?? (editing ? editing.finish - editing.start : 30);
  function finishOptions() {
    const from = Number(fields.start.value),
      options = [];
    for (let n = from; available.has(n); n += 30) options.push(n + 30);
    fields.finish.innerHTML = options
      .map((n) => '<option value="' + n + '">' + time(n) + "</option>")
      .join("");
    if (options.includes(from + duration))
      fields.finish.value = from + duration;
    else if (options.length) {
      fields.finish.insertAdjacentHTML(
        "afterbegin",
        '<option value="" disabled>終了時刻を選ぶ</option>',
      );
      fields.finish.value = "";
    }
  }
  async function slots(preferred, end) {
    const sequence = ++formGeneration;
    available = new Set();
    fields.start.replaceChildren();
    fields.finish.replaceChildren();
    f.querySelector('[type="submit"]').disabled = true;
    f.querySelector(".error").textContent = "";
    if (!fields.day.value || !fields.day.validity.valid) return;
    try {
      const data = await api("/api/state/" + fields.day.value);
      if (sequence !== formGeneration || !f.isConnected) return;
      const device = data.instruments.find(
        (d) => d.id === Number(fields.instrument.value),
      );
      if (!device || device.servicing) {
        f.querySelector(".error").textContent =
          "この装置は現在予約できません。別の装置を選んでください。";
        return;
      }
      if (!canBook(device, fields.day.value, data)) {
        f.querySelector(".error").innerHTML =
          '講習修了または利用日の例外承認が必要です。 <button type="button" class="plain" data-apply="' +
          device.id +
          '" data-for-date="' +
          fields.day.value +
          '">申請する</button>';
        return;
      }
      available = freeMinutes(data, fields.day.value, device.id, editing?.id);
      fields.start.innerHTML = [...available]
        .map(
          (n) =>
            '<option value="' +
            n +
            '" ' +
            (n === preferred ? "selected" : "") +
            ">" +
            time(n) +
            "</option>",
        )
        .join("");
      finishOptions();
      const changed =
        preferred !== undefined &&
        (!available.has(preferred) ||
          (end !== undefined && !fits(available, preferred, end - preferred)));
      const submit = f.querySelector('[type="submit"]');
      if (changed && available.size) {
        fields.start.insertAdjacentHTML(
          "afterbegin",
          '<option value="" disabled>開始時刻を選び直す</option>',
        );
        fields.start.value = "";
        fields.finish.replaceChildren();
        f.querySelector(".error").textContent =
          "選んだ時間帯は予約できません。空いている開始時刻を選び直してください。";
      } else if (end !== undefined && !changed) {
        fields.finish.value = end;
      }
      submit.disabled = changed || !fields.finish.value;
      if (!available.size)
        f.querySelector(".error").textContent =
          "この日の空き枠はありません。別の日付または装置を選んでください。";
    } catch (err) {
      if (sequence === formGeneration)
        f.querySelector(".error").textContent = err.message;
    }
  }
  const recheck = () =>
    slots(
      fields.start.value ? Number(fields.start.value) : undefined,
      fields.finish.value ? Number(fields.finish.value) : undefined,
    );
  fields.day.onchange = recheck;
  fields.instrument.onchange = recheck;
  fields.finish.onchange = () => {
    duration = Number(fields.finish.value) - Number(fields.start.value);
    f.querySelector('[type="submit"]').disabled = !fields.finish.value;
    f.querySelector(".error").textContent = "";
  };
  fields.start.onchange = () => {
    finishOptions();
    f.querySelector('[type="submit"]').disabled = !fields.finish.value;
    f.querySelector(".error").textContent = fields.finish.value
      ? ""
      : "この開始時刻で利用できる終了時刻を選んでください。";
  };
  slots(
    start,
    editing?.finish ?? (requested ? start + requested.duration : undefined),
  );
  f.onsubmit = async (e) => {
    e.preventDefault();
    const submit = f.querySelector('[type="submit"]');
    submit.disabled = true;
    const values = Object.fromEntries(new FormData(f));
    for (const k of ["instrument", "start", "finish"])
      values[k] = Number(values[k]);
    try {
      const result = await api(
        editing ? "/api/bookings/" + editing.id : "/api/bookings",
        {
          method: editing ? "PUT" : "POST",
          body: JSON.stringify(values),
        },
      );
      day = values.day;
      await booked(
        result.id,
        editing ? "予約を変更しました" : "予約が確定しました",
      );
    } catch (err) {
      await slots(values.start, values.finish);
      const message = f.querySelector(".error");
      message.prepend(document.createTextNode(err.message + " "));
    }
  };
}
main.addEventListener("click", (e) => {
  const target = e.target.closest("button,[data-track]");
  if (!target) return;
  const v = target.dataset;
  if (v.save) return saveInstrument(target, Number(v.save));
  if (v.purpose) {
    updateDiscovery({ q: activeSearch.q === v.purpose ? "" : v.purpose });
    $("#search").value = activeSearch.q;
    return;
  }
  if ("clearSearch" in v) {
    updateDiscovery({ ...filterDefaults, device: 0 }, true);
    $("#search").focus();
    return;
  }
  if ("openCompare" in v) return openComparison();
  if ("clearCompare" in v) {
    comparison.clear();
    drawDiscovery();
    main.querySelector("[data-compare]")?.focus();
    return;
  }
  if (v.pick) {
    const filters = activeSearch;
    return form(
      Number(v.pick),
      Number(target.parentElement.querySelector("select").value),
      null,
      filters,
    );
  }
  if (v.waitOptions) return chooseWait(Number(v.waitOptions));
  if (v.bookingsTab) {
    bookingTab = v.bookingsTab;
    receipt = null;
    render();
    main.querySelector('[data-bookings-tab="' + bookingTab + '"]').focus();
    return;
  }
  if ("retry" in v) return load();
  if ("new" in v) return form();
  if (v.book)
    return bookingDetail(state.bookings.find((b) => b.id === Number(v.book)));
  if (v.device) return deviceDetail(instrument(v.device));
  if (v.track) {
    if (e.target.closest(".slot")) return;
    if (day < state.today) return toast("過去の日には予約できません。");
    const rect = target.getBoundingClientRect();
    return form(
      Number(v.track),
      480 +
        30 *
          Math.min(23, Math.floor(((e.clientX - rect.left) * 24) / rect.width)),
    );
  }
  if ("step" in v || "today" in v) {
    day = v.step ? shift(day, Number(v.step)) : state.today;
    load();
  }
});
main.addEventListener("change", (e) => {
  if (e.target.id === "day" && e.target.value) {
    day = e.target.value;
    load();
  }
  const t = e.target;
  if (t.dataset.discovery) {
    const key = t.dataset.discovery;
    updateDiscovery({
      [key]: t.type === "checkbox" ? (t.checked ? "1" : "") : t.value,
    });
    if (key === "sort")
      main
        .querySelector('[data-discovery="sort"]')
        .focus({ preventScroll: true });
  }
  if (t.dataset.compare) {
    const id = Number(t.dataset.compare);
    if (t.checked && comparison.size >= 3) {
      t.checked = false;
      toast("比較する装置は3台まで選べます。");
      return;
    }
    if (t.checked) comparison.add(id);
    else comparison.delete(id);
    $("#compare-bar").innerHTML = comparisonBar();
  }
});
function searchTyped(e) {
  if (e.target.id === "search" && !e.isComposing)
    updateDiscovery({ q: e.target.value });
}
main.addEventListener("input", (e) => {
  if (e.target.closest("[data-finder]")) syncFinderDraft();
  searchTyped(e);
});
main.addEventListener("compositionend", searchTyped);
modal.addEventListener("click", async (e) => {
  const t = e.target.closest("button");
  if (e.target === modal || t?.matches(".close,[data-close]"))
    return modal.close();
  if (!t) return;
  if (t.dataset.compareDetail)
    return deviceDetail(instrument(t.dataset.compareDetail));
  if (t.dataset.bookSlot) {
    const id = Number(t.dataset.bookSlot);
    const start = Number(t.dataset.start);
    return form(id, start, null, activeSearch);
  }
  if (t.dataset.calendar)
    return downloadCalendar(
      state.bookings.find((b) => b.id === Number(t.dataset.calendar)),
    );
  if (t.dataset.viewBook)
    return bookingDetail(
      state.bookings.find((b) => b.id === Number(t.dataset.viewBook)),
    );
  if (t.dataset.maintain) {
    const d = instrument(t.dataset.maintain);
    t.disabled = true;
    try {
      await api("/api/instruments/" + d.id + "/maintenance", {
        method: "PUT",
        body: JSON.stringify({ servicing: !d.servicing }),
      });
      await load();
      deviceDetail(instrument(d.id));
      toast("装置の点検状態を更新しました。");
    } catch (err) {
      toast(accountError(err));
      t.disabled = false;
    }
    return;
  }
  if (t.dataset.edit) {
    const b = state.bookings.find((b) => b.id === Number(t.dataset.edit));
    return form(b.instrument, b.start, b);
  }
  if (t.dataset.reserve) return form(Number(t.dataset.reserve));
  if (t.dataset.confirm) {
    const id = Number(t.dataset.confirm);
    const booking = state.bookings.find((b) => b.id === id);
    return show(
      "<h2>予約を取り消しますか？</h2><p><strong>" +
        esc(instrument(booking.instrument).name) +
        "</strong><br>" +
        pretty(booking.day) +
        "　" +
        time(booking.start) +
        "–" +
        time(booking.finish) +
        ' JST</p><p>取り消すと、この時間帯を他の方が予約できます。</p><p class="error" role="alert"></p><div class="actions"><button class="secondary" data-view-book="' +
        id +
        '">予約詳細に戻る</button><button class="primary destructive" data-cancel="' +
        id +
        '">取り消しを確定</button></div>',
    );
  }
  if (t.dataset.cancel) {
    t.disabled = true;
    try {
      await api("/api/bookings/" + t.dataset.cancel, { method: "DELETE" });
      modal.close();
      await load();
      toast("予約を取り消しました。");
    } catch (err) {
      body.querySelector(".error").textContent = err.message;
      t.disabled = false;
    }
  }
});
function closeMenu() {
  $(".sidebar").classList.remove("menu-open");
  $(".menu-toggle").setAttribute("aria-expanded", "false");
}
$(".menu-toggle").onclick = () => {
  const open = $(".sidebar").classList.toggle("menu-open");
  $(".menu-toggle").setAttribute("aria-expanded", String(open));
};
$(".sidebar nav").addEventListener("click", closeMenu);
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && $(".sidebar").classList.contains("menu-open")) {
    closeMenu();
    $(".menu-toggle").focus();
  }
});
$(".skip-link").onclick = (e) => {
  e.preventDefault();
  main.focus();
};
main.addEventListener("submit", (e) => {
  if (!e.target.matches("[data-finder]")) return;
  e.preventDefault();
  const params = {
    ...(activeSearch || finderDefaults()),
    ...Object.fromEntries(new FormData(e.target)),
  };
  const link = discoveryLink(
    page() === "devices" ? "devices" : "availability",
    params,
  );
  if (location.hash === link) load();
  else location.hash = link;
});
window.addEventListener("hashchange", async () => {
  closeMenu();
  const route = location.hash;
  if (page() !== "mine") receipt = null;
  if (page() === "dashboard") day = jstDate();
  modal.close();
  window.scrollTo(0, 0);
  await load();
  if (location.hash === route && !modal.open)
    main.focus({ preventScroll: true });
});
document.addEventListener("visibilitychange", () => {
  if (!document.hidden && identity.user && !modal.open && page() !== "account")
    load();
});
load();

modal.addEventListener("close", () => {
  if (dirty) liveChanged();
});
