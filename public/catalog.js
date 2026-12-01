"use strict";

let comparison = new Set();
let comparisonUser;
const filterDefaults = {
  q: "",
  category: "",
  room: "",
  available: "",
  favorites: "",
  sort: "recommended",
};

function searchParams(params) {
  return {
    q: (params.get("q") || "").slice(0, 120),
    category: params.get("category") || "",
    room: params.get("room") || "",
    available: params.get("available") === "1" ? "1" : "",
    favorites: params.get("favorites") === "1" ? "1" : "",
    sort: ["earliest", "name"].includes(params.get("sort"))
      ? params.get("sort")
      : "recommended",
  };
}

function normalizeTerm(value) {
  return value
    .normalize("NFKC")
    .toLowerCase()
    .replace(/[ァ-ヶ]/g, (c) => String.fromCharCode(c.charCodeAt(0) - 96))
    .replace(/[\s\-‐‑–－/・]/g, "")
    .replace(/[×✕]/g, "x");
}
function relevance(device, query) {
  const tokens = query
    .normalize("NFKC")
    .trim()
    .replace(/(室|棟|館)\s+([a-z]|\d+)(?=\s|[のをで]|$)/gi, "$1$2")
    .split(/[\s　]+/)
    .filter(Boolean);
  const groups = [
    [device.code, device.name],
    device.aliases,
    device.uses,
    [device.room, device.category, device.specification],
    [device.description],
  ].map((group) => group.map(normalizeTerm));
  function score(term) {
    const key = normalizeTerm(term);
    if (!key) return 0;
    let best = 0;
    groups.forEach((fields, index) =>
      fields.forEach((field) => {
        if (field.includes(key))
          best = Math.max(best, (5 - index) * 2 + Number(field === key) * 3);
      }),
    );
    return best;
  }
  let total = 0;
  for (const token of tokens) {
    const term = token.replace(/(?:したい(?:です)?|を使いたい(?:です)?)$/u, "");
    let points = score(term);
    if (!points) {
      const pieces = term.split(/[のをで]/u).filter(Boolean);
      if (pieces.length > 1 && pieces.every(score))
        points = Math.min(...pieces.map(score));
    }
    if (!points) return -1;
    total += points;
  }
  return total;
}

function catalogSlot(device, filters) {
  const free = freeMinutes(state, filters.date, device.id);
  const starts = [...free].filter(
    (start) => start >= filters.from && fits(free, start, filters.duration),
  );
  let status = "予約可能",
    color = "aqua";
  if (device.servicing) {
    status = "点検中";
    color = "amber";
  } else if (!canBook(device, filters.date)) {
    status = pendingAccess(device.id, filters.date)
      ? "申請を審査中"
      : "利用承認が必要";
    color = "amber";
  } else if (!starts.length) {
    status = "条件に合う空きなし";
    color = "neutral";
  }
  return { device, starts, status, color };
}
function accessLabel(device, date) {
  if (!device.restricted) return "講習不要";
  return canBook(device, date)
    ? "利用資格あり"
    : pendingAccess(device.id, date)
      ? "審査中"
      : "要承認";
}
function matchesSaved(id) {
  return state.ops.favorites.includes(id);
}
function facetCount(filters) {
  return [
    filters.category,
    filters.room,
    filters.available,
    filters.favorites,
  ].filter(Boolean).length;
}
function catalogControls(filters) {
  const select = (key, label, values) =>
    "<label>" +
    label +
    '<select data-discovery="' +
    key +
    '" aria-label="' +
    label +
    '">' +
    option("", "すべて", !filters[key]) +
    values.map((v) => option(v, v, v === filters[key])).join("") +
    "</select></label>";
  const categories = [...new Set(state.instruments.map((d) => d.category))];
  const rooms = [...new Set(state.instruments.map((d) => d.room))];
  const purposes = [
    ...new Set(state.instruments.flatMap((d) => d.uses.slice(0, 1))),
  ];
  return (
    '<section class="catalog-search panel"><label class="catalog-query"><span>装置名・用途・キーワード</span><span class="search-box">' +
    icon("search") +
    '<input id="search" type="search" maxlength="120" autocomplete="off" aria-label="装置を検索" aria-controls="finder-results" placeholder="例：液クロ、吸光度、けんびきょう" value="' +
    esc(filters.q) +
    '"></span></label><div class="purpose-links" role="group" aria-label="用途から探す">' +
    purposes
      .map(
        (term) =>
          '<button type="button" data-purpose="' +
          esc(term) +
          '" aria-pressed="' +
          (filters.q === term) +
          '">' +
          esc(term) +
          "</button>",
      )
      .join("") +
    '</div><details class="catalog-refine" ' +
    (matchMedia("(min-width: 651px)").matches || facetCount(filters)
      ? "open"
      : "") +
    '><summary>絞り込み<span class="facet-count"></span></summary><div class="catalog-facets">' +
    select("category", "カテゴリ", categories) +
    select("room", "設置場所", rooms) +
    '<label class="catalog-check"><input data-discovery="available" type="checkbox" ' +
    (filters.available ? "checked" : "") +
    ">予約可能のみ</label>" +
    '<label class="catalog-check"><input data-discovery="favorites" type="checkbox" ' +
    (filters.favorites ? "checked" : "") +
    ">お気に入りのみ</label>" +
    '</div></details><span class="visually-hidden" role="status" id="search-status"></span></section>'
  );
}
function catalogResultCard(item) {
  const { device: d, status, color, starts } = item;
  const saved = matchesSaved(d.id),
    checked = comparison.has(d.id);
  let action;
  if (starts.length) {
    action =
      '<div class="slot-picker"><label>利用枠<select aria-label="' +
      esc(d.name) +
      'の利用枠">' +
      starts
        .map((n) =>
          option(n, time(n) + " – " + time(n + activeSearch.duration), false),
        )
        .join("") +
      '</select></label><button class="primary" data-pick="' +
      d.id +
      '">この枠を予約</button></div>';
  } else if (d.servicing) {
    action =
      '<button class="secondary" data-device="' +
      d.id +
      '">点検中の装置詳細</button>';
  } else if (!canBook(d, activeSearch.date)) {
    action = pendingAccess(d.id, activeSearch.date)
      ? '<a class="secondary" href="#access">申請状況を見る</a>'
      : '<button class="secondary" data-apply="' +
        d.id +
        '" data-for-date="' +
        activeSearch.date +
        '">利用資格を申請</button>';
  } else {
    const choices = waitChoices(d.id, activeSearch);
    action =
      choices.length && choices.every((c) => c.joined)
        ? '<a class="secondary" href="#waitlist">登録済みの待ち枠を見る</a>'
        : choices.length
          ? '<button class="secondary" data-wait-options="' +
            d.id +
            '">キャンセル待ちの枠を見る</button>'
          : '<a class="secondary" href="' +
            finderLink({
              ...activeSearch,
              device: d.id,
              date: shift(activeSearch.date, 1),
            }) +
            '">翌日の空き枠を見る</a>';
  }
  return (
    '<article class="catalog-item" data-item="' +
    d.id +
    '"><div class="item-main"><div class="item-top"><span class="result-meta">' +
    esc(d.code) +
    " · " +
    esc(d.category) +
    '</span><button class="save-device" data-save="' +
    d.id +
    '" aria-label="' +
    esc(d.name) +
    'のお気に入り" aria-pressed="' +
    saved +
    '" title="お気に入り">' +
    icon("bookmark") +
    '</button></div><h3><button data-device="' +
    d.id +
    '">' +
    esc(d.name) +
    '</button></h3><p class="catalog-purpose">' +
    esc(d.uses.join("・") || d.description) +
    "</p>" +
    '<p class="catalog-spec">' +
    esc(d.specification || "") +
    '</p><div class="catalog-location">' +
    icon("pin") +
    esc(d.room) +
    "<span>・ " +
    accessLabel(d, activeSearch.date) +
    "</span></div></div>" +
    '<div class="item-booking"><span class="tag ' +
    color +
    '">' +
    status +
    "</span>" +
    action +
    '<label class="compare-check"><input type="checkbox" data-compare="' +
    d.id +
    '" ' +
    (checked ? "checked" : "") +
    ' aria-label="' +
    esc(d.name) +
    'を比較">比較する</label></div></article>'
  );
}
function catalogResults() {
  const f = activeSearch;
  const items = state.instruments
    .filter(
      (d) =>
        (!f.device || d.id === f.device) &&
        (!f.category || f.category === d.category) &&
        (!f.room || f.room === d.room) &&
        (!f.favorites || matchesSaved(d.id)),
    )
    .map((d) => ({ device: d, rank: relevance(d, f.q) }))
    .filter((m) => m.rank >= 0)
    .map((m) => ({ ...catalogSlot(m.device, f), rank: m.rank }))
    .filter((m) => !f.available || m.starts.length);
  const earliest = (item) => item.starts[0] ?? Infinity;
  items.sort((a, b) => {
    if (f.sort === "name")
      return (
        a.device.name.localeCompare(b.device.name, "ja") ||
        a.device.id - b.device.id
      );
    if (f.sort === "recommended" && a.rank !== b.rank) return b.rank - a.rank;
    return earliest(a) - earliest(b) || a.device.id - b.device.id;
  });
  const choices = items.filter((i) => i.starts.length).length;
  const summary =
    '<div class="results-heading"><div><h2>検索結果 <span>' +
    items.length +
    "台</span></h2><p>" +
    pretty(f.date) +
    " · " +
    time(f.from) +
    "以降 · " +
    f.duration +
    "分 · 日本時間</p></div><strong>予約可能 " +
    choices +
    " 台</strong></div>";
  const order =
    '<label class="order-label">並べ替え <select data-discovery="sort" aria-label="並べ替え">' +
    [
      ["recommended", "関連度順"],
      ["earliest", "空きが早い順"],
      ["name", "装置名順"],
    ]
      .map(([key, label]) => option(key, label, f.sort === key))
      .join("") +
    "</select></label>";
  const empty = items.length
    ? ""
    : '<div class="no-slots"><strong>' +
      (f.favorites && !state.ops.favorites.length
        ? "お気に入りはまだありません。装置のブックマークから保存できます。"
        : "条件に合う装置がありません。") +
      '</strong><button type="button" class="secondary" data-clear-search>絞り込みを解除</button></div>';
  const next =
    choices || (!items.length && !f.available)
      ? ""
      : '<a class="plain" href="' +
        finderLink({ ...f, date: shift(f.date, 1) }) +
        '">同じ条件で翌日を調べる</a>';
  return (
    summary +
    '<div class="catalog-order">' +
    order +
    next +
    "</div>" +
    empty +
    '<div class="catalog-list">' +
    items.map(catalogResultCard).join("") +
    "</div>"
  );
}
function comparisonBar() {
  if (!comparison.size) return "";
  return (
    '<div class="comparison-bar"><span>比較する装置 <strong>' +
    comparison.size +
    " / 3</strong></span>" +
    '<button class="secondary" data-clear-compare>選択を解除</button><button class="primary" data-open-compare ' +
    (comparison.size < 2 ? "disabled" : "") +
    ">比較を見る</button></div>"
  );
}
function drawDiscovery() {
  const node = $("#finder-results");
  if (!node) return;
  node.innerHTML = catalogResults();
  const status = $("#search-status");
  const count =
    node.querySelector("h2").textContent +
    "、" +
    node.querySelector(".results-heading > strong").textContent;
  if (status.textContent !== count) status.textContent = count;
  updateFacetCount();
  $("#compare-bar").innerHTML = comparisonBar();
  main
    .querySelectorAll("[data-purpose]")
    .forEach((b) =>
      b.setAttribute(
        "aria-pressed",
        String(b.dataset.purpose === activeSearch.q),
      ),
    );
}
function updateFacetCount() {
  const count = facetCount(activeSearch);
  main.querySelector(".facet-count").textContent = count
    ? "（" + count + "件）"
    : "";
}
function discoveryLink(route, filters) {
  const p = new URLSearchParams();
  for (const [k, v] of Object.entries(filters))
    if (v !== "" && v !== undefined && v !== 0 && v !== filterDefaults[k])
      p.set(k, v);
  return "#" + route + "?" + p;
}
function syncDiscoveryLinks() {
  document
    .querySelectorAll('a[data-page="availability"],a[data-page="devices"]')
    .forEach((link) => {
      link.href = activeSearch
        ? discoveryLink(link.dataset.page, activeSearch)
        : "#" + link.dataset.page;
    });
}
function updateDiscovery(patch, reset = false) {
  Object.assign(activeSearch, patch);
  history.replaceState(null, "", discoveryLink(page(), activeSearch));
  main.dataset.route = location.hash;
  syncDiscoveryLinks();
  if (reset) {
    const searchForm = main.querySelector("[data-finder]");
    if (searchForm?.elements.device)
      searchForm.elements.device.value = activeSearch.device;
    main.querySelector(".catalog-search").outerHTML =
      catalogControls(activeSearch);
  }
  drawDiscovery();
  syncFinderDraft();
}
function slotBookingButton(id, start, label) {
  return (
    '<button class="primary" data-book-slot="' +
    id +
    '" data-start="' +
    start +
    '">' +
    esc(label) +
    "</button>"
  );
}
function openComparison() {
  const items = state.instruments
    .filter((d) => comparison.has(d.id))
    .map((d) => catalogSlot(d, activeSearch));
  if (items.length < 2) return;
  const row = (label, fn) =>
    '<tr><th scope="row">' +
    label +
    "</th>" +
    items.map((i) => "<td>" + fn(i) + "</td>").join("") +
    "</tr>";
  const date = activeSearch.date;
  show(
    "<h2>装置を比較</h2><p>" +
      pretty(date) +
      " · " +
      time(activeSearch.from) +
      "以降 · " +
      activeSearch.duration +
      "分</p>" +
      '<div class="compare-scroll" tabindex="0" aria-label="装置の比較表"><table><thead><tr><th scope="col">比較項目</th>' +
      items
        .map((i) => '<th scope="col">' + esc(i.device.name) + "</th>")
        .join("") +
      "</tr></thead><tbody>" +
      row("用途", (i) =>
        esc(i.device.uses.join("・") || i.device.description),
      ) +
      row("主な仕様", (i) => esc(i.device.specification || "未登録")) +
      row("設置場所", (i) => esc(i.device.room)) +
      row("利用条件", (i) => accessLabel(i.device, date)) +
      row("最初の空き枠", (i) =>
        i.starts.length
          ? time(i.starts[0]) + "–" + time(i.starts[0] + activeSearch.duration)
          : esc(i.status),
      ) +
      row("予約", (i) =>
        i.starts.length
          ? slotBookingButton(i.device.id, i.starts[0], "この枠を予約")
          : '<button class="secondary" data-compare-detail="' +
            i.device.id +
            '">装置詳細</button>',
      ) +
      "</tbody></table></div>",
  );
}

const savingFavorites = new Set();
async function saveInstrument(button, id) {
  if (savingFavorites.has(id)) return;
  const saved = !matchesSaved(id);
  const user = identity.user.id;
  savingFavorites.add(id);
  button.disabled = true;
  try {
    await api("/api/instruments/" + id + "/favorite", {
      method: "PUT",
      body: JSON.stringify({ saved }),
    });
    if (identity.user?.id !== user) return;
    await load();
    main
      .querySelector('[data-save="' + id + '"]')
      ?.focus({ preventScroll: true });
    toast(saved ? "お気に入りに保存しました。" : "お気に入りから外しました。");
  } catch (err) {
    toast(err.message);
  } finally {
    savingFavorites.delete(id);
    button.disabled = false;
  }
}
