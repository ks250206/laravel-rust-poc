"use strict";
let identity = { user: null, csrf: "", providers: [], mail: false };
const socialNames = {
  google: "Google",
  github: "GitHub",
  microsoft: "Microsoft",
};
const authTitles = {
  login: "ログイン",
  register: "利用者登録",
  forgot: "パスワードの再設定",
  reset: "新しいパスワードの設定",
};

function accountError(err) {
  return err.status === 419
    ? "セッションが切れました。ページを再読み込みしてください。"
    : err.message;
}
function authScreen(mode = "login") {
  stopLive();
  modal.close();
  document.body.classList.add("signed-out");
  const registering = mode === "register",
    reset = mode === "reset",
    forgot = mode === "forgot",
    login = mode === "login";
  const email = reset
    ? new URLSearchParams(location.search).get("email") || ""
    : "";
  const title = authTitles[mode];
  document.title = title + " | LabDeck";
  main.innerHTML =
    '<div class="auth-shell"><section class="auth-brand"><span class="brand"><span class="brandmark">⬡<i></i></span>LabDeck</span><div><div class="eyebrow">RESEARCH LABORATORY</div><h1>研究室装置予約</h1><p>共有機器室</p></div></section><section class="auth-panel"><h2>' +
    title +
    '</h2><form id="identity-form">' +
    (registering
      ? '<label class="field">氏名<input required maxlength="40" name="name" autocomplete="name"></label>'
      : "") +
    '<label class="field">メールアドレス<input type="email" required maxlength="254" name="email" autocomplete="email" value="' +
    esc(email) +
    '"></label>' +
    (forgot
      ? ""
      : '<label class="field">' +
        (login ? "パスワード" : "パスワード（10文字以上）") +
        '<input required name="password" type="password" autocomplete="' +
        (login ? "current-password" : "new-password") +
        '" minlength="' +
        (login ? 1 : 10) +
        '"></label>') +
    (login
      ? '<label class="remember"><input type="checkbox" name="remember">ログイン状態を保持</label>'
      : "") +
    '<p class="error" role="alert"></p><button class="primary auth-submit">' +
    (forgot
      ? "再設定リンクを送る"
      : reset
        ? "パスワードを設定"
        : registering
          ? "登録して始める"
          : "ログイン") +
    "</button></form>" +
    (login
      ? '<div class="auth-links"><button class="plain" data-auth-mode="register">はじめての方は利用者登録</button>' +
        (identity.mail
          ? '<button class="plain" data-auth-mode="forgot">パスワードを忘れた方</button>'
          : "") +
        "</div>" +
        identity.providers
          .map(
            (p) =>
              '<a class="secondary auth-submit" href="/auth/' +
              p +
              '/redirect">' +
              socialNames[p] +
              " でログイン</a>",
          )
          .join("")
      : '<button class="plain" data-auth-mode="login">ログインへ戻る</button>') +
    "</section></div>";
  document.querySelectorAll("[data-auth-mode]").forEach(
    (el) =>
      (el.onclick = () => {
        if (reset) history.replaceState(null, "", "/");
        authScreen(el.dataset.authMode);
      }),
  );
  const form = $("#identity-form");
  form.onsubmit = async (e) => {
    e.preventDefault();
    const submit = form.querySelector(".auth-submit");
    submit.disabled = true;
    const values = Object.fromEntries(new FormData(form));
    if (login) values.remember = form.elements.remember.checked;
    if (reset) values.token = location.pathname.split("/").pop();
    try {
      const endpoint = {
        forgot: "forgot-password",
        reset: "reset-password",
        register: "register",
        login: "login",
      }[mode];
      const result = await api("/api/" + endpoint, {
        method: "POST",
        body: JSON.stringify(values),
      });
      if (forgot || reset) {
        history.replaceState(null, "", "/");
        authScreen();
        toast(
          forgot
            ? "登録済みの場合は再設定リンクが送信されます。"
            : "パスワードを設定しました。",
        );
        return;
      }
      identity = result;
      if (location.pathname === "/login") {
        location.assign("/after-login");
        return;
      }
      history.replaceState(null, "", "/" + location.hash);
      await load();
    } catch (err) {
      form.querySelector(".error").textContent =
        login && err.status === 422
          ? "メールアドレスまたはパスワードを確認してください。"
          : accountError(err);
    } finally {
      submit.disabled = false;
    }
  };
}
function accountScreen() {
  const u = identity.user;
  main.innerHTML =
    '<div class="pagetitle"><div><span class="eyebrow">ACCOUNT</span><h1>アカウント</h1></div><button class="secondary" id="logout">ログアウト</button></div>' +
    '<section class="panel account-panel"><dl class="details"><dt>氏名</dt><dd>' +
    esc(u.name) +
    "</dd><dt>メール</dt><dd>" +
    esc(u.email) +
    "</dd><dt>権限</dt><dd>" +
    (u.role === "admin" ? "管理者" : "メンバー") +
    "</dd>" +
    (identity.mail || u.verified
      ? "<dt>メール確認</dt><dd>" +
        (u.verified
          ? "確認済み"
          : '<button class="secondary" id="verify">確認メールを送信</button>') +
        "</dd>"
      : "") +
    "</dl></section>" +
    (u.has_password
      ? '<section class="panel account-panel"><h2>パスワード変更</h2><form id="password-form"><label class="field">現在のパスワード<input type="password" name="current_password" autocomplete="current-password" required></label><label class="field">新しいパスワード（10文字以上）<input type="password" name="password" autocomplete="new-password" minlength="10" required></label><p class="error" role="alert"></p><button class="primary">パスワードを変更</button></form></section>'
      : "") +
    (localStorage.getItem("labdeck.key")
      ? '<section class="panel account-panel"><h2>旧予約の引き継ぎ</h2><p>このブラウザで以前作成した予約を、このアカウントに紐づけます。共用端末の場合は、予約がご自身のものか確認してください。</p><button class="secondary" id="claim">旧予約を引き継ぐ</button></section>'
      : "");
  $("#logout").onclick = async (e) => {
    e.target.disabled = true;
    try {
      identity = await api("/api/logout", { method: "POST" });
      state = null;
      history.replaceState(null, "", "/");
      authScreen();
    } catch (err) {
      toast(accountError(err));
      e.target.disabled = false;
    }
  };
  const verify = $("#verify");
  if (verify)
    verify.onclick = async () => {
      verify.disabled = true;
      try {
        await api("/api/verify-email", { method: "POST" });
        toast("確認メールを送信しました。");
      } catch (err) {
        toast(accountError(err));
      } finally {
        verify.disabled = false;
      }
    };
  const claim = $("#claim");
  if (claim)
    claim.onclick = async () => {
      claim.disabled = true;
      try {
        const result = await api("/api/bookings/claim", {
          method: "POST",
          body: JSON.stringify({ key: localStorage.getItem("labdeck.key") }),
        });
        localStorage.removeItem("labdeck.key");
        await load();
        toast(result.count + " 件の旧予約を引き継ぎました。");
      } catch (err) {
        toast(accountError(err));
        claim.disabled = false;
      }
    };
  const form = $("#password-form");
  if (form)
    form.onsubmit = async (e) => {
      e.preventDefault();
      const submit = form.querySelector("button");
      submit.disabled = true;
      try {
        identity = await api("/api/password", {
          method: "PUT",
          body: JSON.stringify(Object.fromEntries(new FormData(form))),
        });
        form.reset();
        form.querySelector(".error").textContent = "";
        toast("パスワードを変更しました。");
      } catch (err) {
        form.querySelector(".error").textContent = accountError(err);
      } finally {
        submit.disabled = false;
      }
    };
}
