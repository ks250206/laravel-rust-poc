"use strict";

const waitLabels = {
  waiting: "順番待ち",
  offered: "優先予約を受付中",
  booked: "予約確定",
  withdrawn: "辞退",
  expired: "期限終了",
};
const reviewLabels = { pending: "審査中", approved: "承認", denied: "却下" };
const deviceName = (id) => esc(instrument(id)?.name || "装置");
function canBook(d, day, data = state) {
  return (
    !d.restricted ||
    data.ops.requests.some(
      (r) =>
        r.user_id === identity.user.id &&
        r.instrument === d.id &&
        r.status === "approved" &&
        (r.kind === "training" || r.day === day),
    )
  );
}
function box(label, content) {
  return (
    '<section class="panel"><div class="panelhead"><h2>' +
    label +
    "</h2></div>" +
    content +
    "</section>"
  );
}
const empty = (text) => '<p class="empty">' + text + "</p>";
function accessScreen() {
  const requests = state.ops.requests;
  function row(r) {
    const decision =
      r.status === "pending" && r.decision !== null
        ? "処理中"
        : reviewLabels[r.status];
    let actions =
      '<span class="tag ' +
      (r.status === "approved" ? "aqua" : "blue") +
      '">' +
      decision +
      "</span>";
    if (
      r.user_id === identity.user.id &&
      r.status === "approved" &&
      (r.kind === "training" || r.day >= state.today)
    ) {
      const filters = { ...finderDefaults(), device: r.instrument };
      if (r.kind === "exception") filters.date = r.day;
      actions +=
        '<a class="secondary" href="' +
        finderLink(filters) +
        '">この装置の空きを見る</a>';
    }
    if (r.can_review && r.status === "pending" && r.decision === null) {
      actions =
        '<button class="secondary" data-deny="' +
        r.id +
        '">却下</button><button class="primary" data-approve="' +
        r.id +
        '">承認</button>';
    }
    return (
      '<div class="bookrow"><div><span class="detailcode">' +
      (r.kind === "training" ? "講習修了の認定" : esc(r.day) + " の例外利用") +
      "</span><strong>" +
      deviceName(r.instrument) +
      "</strong><p>" +
      esc(r.name) +
      " ・ " +
      esc(r.reason) +
      "</p>" +
      (r.reviewer ? "<small>審査者　" + esc(r.reviewer) + "</small>" : "") +
      '</div><div class="inline">' +
      actions +
      "</div></div>"
    );
  }
  const mine = requests.filter((r) => r.user_id === identity.user.id);
  const reviews = requests.filter((r) => r.can_review);
  const manager =
    identity.user.role === "admin" ||
    state.instruments.some((d) => d.manager_id === identity.user.id);
  main.innerHTML =
    '<div class="pagetitle"><div><span class="eyebrow">ACCESS REQUESTS</span><h1>利用申請・承認</h1></div><button class="primary" data-apply>利用資格を申請</button></div>' +
    (manager
      ? box(
          "担当装置の審査",
          reviews.map(row).join("") || empty("審査する申請はありません。"),
        )
      : "") +
    box(
      "自分の申請",
      mine.map(row).join("") ||
        empty(
          "顕微鏡を予約するには講習修了の認定、または利用日を指定した例外承認が必要です。",
        ),
    );
}
function waitScreen() {
  const rows = state.ops.waits
    .map((w) => {
      const active = ["waiting", "offered"].includes(w.status);
      return (
        '<div class="bookrow"><div><span class="detailcode">' +
        esc(w.day) +
        "　" +
        time(w.start) +
        "–" +
        time(w.finish) +
        "</span><strong>" +
        deviceName(w.instrument) +
        "</strong><p>" +
        waitLabels[w.status] +
        (w.status === "waiting" ? " ・ " + w.position + " 番目" : "") +
        (w.status === "offered"
          ? " ・ " +
            new Intl.DateTimeFormat("ja-JP", {
              timeZone: "Asia/Tokyo",
              hour: "2-digit",
              minute: "2-digit",
              second: "2-digit",
              hourCycle: "h23",
            }).format(new Date(w.deadline * 1000)) +
            " JST まで"
          : "") +
        '</p></div><div class="inline">' +
        (active
          ? '<button class="secondary" data-withdraw="' +
            w.id +
            '">辞退</button>'
          : "") +
        (w.status === "offered"
          ? '<button class="primary" data-accept="' +
            w.id +
            '">予約を確定</button>'
          : "") +
        "</div></div>"
      );
    })
    .join("");
  const notices = state.ops.notices
    .map(
      (n) =>
        '<div class="bookrow"><div><small>' +
        new Intl.DateTimeFormat("ja-JP", {
          timeZone: "Asia/Tokyo",
          dateStyle: "short",
          timeStyle: "short",
        }).format(new Date(n.created_at * 1000)) +
        "</small><p>" +
        esc(n.message) +
        "</p></div></div>",
    )
    .join("");
  main.innerHTML =
    '<div class="pagetitle"><div><span class="eyebrow">WAITLIST</span><h1>キャンセル待ち</h1></div></div>' +
    box(
      "待機中の枠と履歴",
      rows ||
        empty(
          "予約タイムラインで他の人の予約枠を選ぶと、キャンセル待ちに登録できます。",
        ),
    ) +
    box("自分への通知", notices || empty("通知はまだありません。"));
}
let reportMonth = "",
  reportRequest = 0;
async function reportScreen() {
  const seq = ++reportRequest;
  reportMonth ||= state.today.slice(0, 7);
  main.innerHTML =
    '<div class="pagetitle"><div><span class="eyebrow">MONTHLY REPORT</span><h1>月次レポート</h1></div><a class="secondary" download href="/api/reports/' +
    reportMonth +
    '/csv">CSV ダウンロード</a></div>' +
    '<div class="tools"><label>集計月　<input type="month" id="report-month" value="' +
    reportMonth +
    '"></label></div><div id="report-data">集計中…</div>';
  $("#report-month").onchange = (e) => {
    if (/^\d{4}-\d{2}$/.test(e.target.value)) {
      reportMonth = e.target.value;
      reportScreen();
    }
  };
  try {
    const data = await api("/api/reports/" + reportMonth);
    if (seq !== reportRequest || !$("#report-data")) return;
    const total = data.rows.reduce((s, r) => s + r.minutes, 0),
      count = data.rows.reduce((s, r) => s + r.count, 0);
    $("#report-data").innerHTML =
      '<div class="metrics"><div class="metric"><div><span class="label">予約時間</span><div class="number"><strong>' +
      total / 60 +
      '</strong><small>時間</small></div></div></div><div class="metric"><div><span class="label">予約件数</span><div class="number"><strong>' +
      count +
      "</strong><small>件</small></div></div></div></div>" +
      box(
        "装置別の予約時間",
        data.rows
          .map(
            (r) =>
              '<div class="bookrow"><div><span class="detailcode">' +
              esc(r.code) +
              "</span><strong>" +
              esc(r.name) +
              "</strong></div><span>" +
              r.minutes / 60 +
              " 時間　／　" +
              r.count +
              " 件</span></div>",
          )
          .join(""),
      );
  } catch (err) {
    if (seq === reportRequest && $("#report-data"))
      $("#report-data").textContent = err.message;
  }
}
function operationsForm(
  title,
  fields,
  button,
  url,
  method,
  values,
  success,
  destination,
) {
  show(
    "<h2>" +
      title +
      '</h2><form id="ops-form">' +
      fields +
      '<p class="error" role="alert"></p><div class="actions"><button type="button" class="secondary" data-close>戻る</button><button class="primary">' +
      button +
      "</button></div></form>",
  );
  const f = $("#ops-form");
  f.onsubmit = async (e) => {
    e.preventDefault();
    const btn = f.querySelector("button.primary");
    btn.disabled = true;
    try {
      await api(url, {
        method,
        body: JSON.stringify(values(Object.fromEntries(new FormData(f)))),
      });
      modal.close();
      if (destination && page() !== destination) location.hash = destination;
      else await load();
      toast(success);
    } catch (err) {
      f.querySelector(".error").textContent = err.message;
      btn.disabled = false;
    }
  };
  return f;
}
function requestAccess(id, selectedDay = day) {
  const devices = state.instruments.filter((d) => d.restricted);
  const f = operationsForm(
    "利用資格を申請",
    '<label class="field">対象装置<select name="instrument">' +
      devices
        .map(
          (d) =>
            '<option value="' +
            d.id +
            '" ' +
            (id === d.id ? "selected" : "") +
            ">" +
            esc(d.name) +
            "</option>",
        )
        .join("") +
      "</select></label>" +
      '<label class="field">申請種別<select name="kind"><option value="training">講習修了の認定</option><option value="exception">日付限定の例外利用</option></select></label><label class="field" id="exception-date">利用日<input type="date" name="day" value="' +
      (selectedDay < state.today ? state.today : selectedDay) +
      '" min="' +
      state.today +
      '"></label><label class="field">講習の受講日・申請理由<textarea name="reason" maxlength="200" required></textarea></label>',
    "申請する",
    "/api/access",
    "POST",
    (v) => ({
      ...v,
      day: v.kind === "training" ? "" : v.day,
      instrument: Number(v.instrument),
    }),
    "担当者に申請しました。",
    "access",
  );
  const change = () => {
    const limited = f.elements.kind.value === "exception";
    $("#exception-date").hidden = !limited;
    f.elements.day.disabled = !limited;
    f.elements.day.required = limited;
  };
  f.elements.kind.onchange = change;
  change();
}
function deviceAccess(d) {
  const allowed = canBook(d, day);
  const pending = pendingAccess(d.id, day);
  const status = allowed
    ? "利用資格あり"
    : pending
      ? "申請を審査中"
      : "承認が必要";
  return (
    (d.restricted
      ? '<div class="access-block"><span class="tag ' +
        (allowed ? "aqua" : "amber") +
        '">' +
        status +
        "</span>" +
        (allowed
          ? ""
          : pending
            ? ' <a href="#access" class="plain">申請状況を見る</a>'
            : ' <button class="plain" data-apply="' +
              d.id +
              '">利用資格を申請</button>') +
        "<p>審査担当　" +
        esc(d.manager_name || "管理者") +
        "</p></div>"
      : "") +
    (identity.user.role === "admin" && d.restricted
      ? '<button class="secondary" data-manager="' +
        d.id +
        '">装置責任者を設定</button> '
      : "")
  );
}
function waitButton(b) {
  if (
    b.mine ||
    b.day < state.today ||
    (b.day === state.today && b.start <= state.minute)
  )
    return "";
  if (
    state.ops.waits.some(
      (w) =>
        w.instrument === b.instrument &&
        w.day === b.day &&
        w.start === b.start &&
        w.finish === b.finish &&
        ["waiting", "offered"].includes(w.status),
    )
  )
    return '<p class="hint">キャンセル待ち登録済み</p>';
  if (!canBook(instrument(b.instrument), b.day))
    return (
      '<button class="secondary" data-apply="' +
      b.instrument +
      '">先に利用資格を申請</button>'
    );
  return (
    '<div class="actions"><button class="primary" data-wait="' +
    b.id +
    '">キャンセル待ちに登録</button></div>'
  );
}
document.addEventListener("click", async (e) => {
  const el = e.target.closest("button");
  if (!el) return;
  const v = el.dataset;
  if ("apply" in v) return requestAccess(Number(v.apply), v.forDate || day);
  if (v.manager)
    return operationsForm(
      "装置責任者を設定",
      "<p>" +
        deviceName(Number(v.manager)) +
        ' の申請を審査する利用者を指定します。空欄で担当を解除できます。</p><label class="field">登録メールアドレス<input type="email" name="email"></label>',
      "設定を保存",
      "/api/instruments/" + v.manager + "/manager",
      "PUT",
      (x) => x,
      "装置責任者を更新しました。",
    );
  if (v.wait) {
    const booking = state.bookings.find((b) => b.id === Number(v.wait));
    return operationsForm(
      "キャンセル待ちに登録",
      "<p><strong>" +
        deviceName(booking.instrument) +
        "</strong><br>" +
        pretty(booking.day) +
        "　" +
        time(booking.start) +
        "–" +
        time(booking.finish) +
        ' JST</p><p class="hint">枠が空いたら最長15分間、優先して予約できます。</p>' +
        '<label class="field">利用目的<textarea name="purpose" maxlength="160" required></textarea></label>',
      "登録する",
      "/api/waitlist",
      "POST",
      (x) => ({
        ...x,
        booking: booking.id,
        instrument: booking.instrument,
        day: booking.day,
        start: booking.start,
        finish: booking.finish,
      }),
      "キャンセル待ちに登録しました。",
      "waitlist",
    );
  }
  let url,
    method = "POST",
    data;
  if (v.approve || v.deny) {
    url = "/api/access/" + (v.approve || v.deny) + "/decision";
    data = { approved: !!v.approve };
  } else if (v.accept) url = "/api/waitlist/" + v.accept + "/accept";
  else if (v.withdraw) {
    url = "/api/waitlist/" + v.withdraw;
    method = "DELETE";
  } else return;
  el.disabled = true;
  try {
    const result = await api(url, {
      method,
      body: data ? JSON.stringify(data) : undefined,
    });
    if (v.accept) return booked(result.id, "優先枠の予約が確定しました");
    await load();
    toast("更新しました。");
  } catch (err) {
    toast(err.message);
    el.disabled = false;
  }
});
let stream,
  liveUser,
  refreshTimer,
  dirty = false;
function stopLive() {
  liveUser = null;
  if (stream) {
    stream.onclose = null;
    stream.close();
    stream = null;
  }
  clearTimeout(refreshTimer);
  dirty = false;
}
function liveChanged() {
  dirty = true;
  clearTimeout(refreshTimer);
  refreshTimer = setTimeout(() => {
    if (
      !dirty ||
      !identity.user ||
      document.hidden ||
      modal.open ||
      page() === "account" ||
      document.activeElement?.matches("input,select,textarea")
    )
      return;
    dirty = false;
    load();
  }, 120);
}
document.addEventListener("focusout", () => {
  if (dirty) liveChanged();
});
function startLive() {
  if (liveUser === identity.user.id) return;
  stopLive();
  liveUser = identity.user.id;
  function events() {
    const s = new EventSource("/api/live");
    stream = s;
    s.addEventListener("schedule.changed", liveChanged);
  }
  if (!state.reverb) {
    events();
    return;
  }
  try {
    const socket = new WebSocket(
      state.reverb.url.replace(/\/$/, "") +
        "/app/" +
        encodeURIComponent(state.reverb.key) +
        "?protocol=7&client=labdeck&version=1",
    );
    stream = socket;
    socket.onmessage = (e) => {
      const packet = JSON.parse(e.data);
      if (packet.event === "pusher:connection_established")
        socket.send(
          JSON.stringify({
            event: "pusher:subscribe",
            data: { channel: "lab.schedule" },
          }),
        );
      if (packet.event === "pusher:ping")
        socket.send(JSON.stringify({ event: "pusher:pong", data: {} }));
      if (
        ["pusher_internal:subscription_succeeded", "schedule.changed"].includes(
          packet.event,
        )
      )
        liveChanged();
    };
    socket.onclose = () => {
      if (liveUser) events();
    };
  } catch {
    events();
  }
}
