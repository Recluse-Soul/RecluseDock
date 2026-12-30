/* RecluseDock — HarmonyOS-inspired dock for Windows 11.
   Frontend is plain JS + CSS; every OS operation goes through Rust commands. */

(() => {
  "use strict";

  const T = window.__TAURI__;
  const invoke = T.core.invoke;
  const listen = T.event.listen;

  const BAR_H = 64;
  const CAPSULE_GAP = 8;
  const PANEL_GAP = 10;
  const PANEL_HEIGHT = {
    search: 430,
    drawer: 560,
    calendar: 470,
    settings: 650,
    control: 430,
    tray: 360,
  };
  const PANEL_WIDTH = {
    search: 700,
    drawer: 940,
    calendar: 372,
    settings: 680,
    control: 640,
    tray: 420,
  };

  const S = {
    config: { settings: {}, pinned: [], drawer: [] },
    windows: [],
    metrics: null,
    battery: null,
    autostart: false,
    version: "",
    panel: null,
    calView: null,
    search: {
      query: "",
      apps: [],
      files: [],
      selected: -1,
      seq: 0,
      busy: false,
      composing: false,
      timer: null,
    },
    dialogOpen: false,
    suppressClickUntil: 0,
    lastFit: "",
    previewTimer: null,
    previewHideTimer: null,
    previewId: null,
    tray: {
      icons: [],
      hidden: [],
      hasOverflow: false,
      loading: false,
      seq: 0,
      error: "",
    },
  };

  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));

  function esc(value) {
    return String(value ?? "").replace(/[&<>"']/g, (c) => ({
      "&": "&amp;",
      "<": "&lt;",
      ">": "&gt;",
      '"': "&quot;",
      "'": "&#39;",
    }[c]));
  }

  function pad2(n) {
    return n < 10 ? "0" + n : String(n);
  }

  /* ------------------------------------------------------------------ icons */

  const ICONS = {
    start:
      '<circle cx="12" cy="12" r="3.1"/><path d="M12 2.7v3.1M12 18.2v3.1M2.7 12h3.1M18.2 12h3.1M5.5 5.5l2.2 2.2M16.3 16.3l2.2 2.2M18.5 5.5l-2.2 2.2M7.7 16.3l-2.2 2.2"/>',
    search: '<circle cx="11" cy="11" r="6.3"/><path d="M15.7 15.7l4.6 4.6"/>',
    grid:
      '<circle cx="6.2" cy="6.2" r="1.8" fill="currentColor" stroke="none"/><circle cx="12" cy="6.2" r="1.8" fill="currentColor" stroke="none"/><circle cx="17.8" cy="6.2" r="1.8" fill="currentColor" stroke="none"/><circle cx="6.2" cy="12" r="1.8" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.8" fill="currentColor" stroke="none"/><circle cx="17.8" cy="12" r="1.8" fill="currentColor" stroke="none"/><circle cx="6.2" cy="17.8" r="1.8" fill="currentColor" stroke="none"/><circle cx="12" cy="17.8" r="1.8" fill="currentColor" stroke="none"/><circle cx="17.8" cy="17.8" r="1.8" fill="currentColor" stroke="none"/>',
    sliders:
      '<path d="M4 8h8M17 8h3M4 16h3M12 16h8"/><circle cx="14.5" cy="8" r="2.3"/><circle cx="9.5" cy="16" r="2.3"/>',
    close: '<path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/>',
    plus: '<path d="M12 5v14M5 12h14"/>',
    chevLeft: '<path d="M14.5 6l-6 6 6 6"/>',
    chevRight: '<path d="M9.5 6l6 6-6 6"/>',
    pin: '<path d="M9 4h6l-1 5 3 3v2H7v-2l3-3-1-5z"/><path d="M12 14v6"/>',
    trash: '<path d="M5 7h14M10 7V5h4v2M8 7l.7 12h6.6L16 7"/>',
    folder:
      '<path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2H18a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H5.5a2 2 0 0 1-2-2z"/>',
    file: '<path d="M7 3.5h7l3.5 3.5V20H7z"/><path d="M14 3.5V7h3.5"/>',
    app: '<rect x="4" y="4" width="16" height="16" rx="4"/><path d="M9 12h6M12 9v6"/>',
    battery:
      '<rect x="2.5" y="7.5" width="16.5" height="9" rx="2.4"/><path d="M21 10.5v3"/><rect x="5" y="10" width="8" height="4" rx="1" fill="currentColor" stroke="none"/>',
    wifi:
      '<path d="M3.5 9.2a13 13 0 0 1 17 0M6.4 12.4a8.6 8.6 0 0 1 11.2 0M9.2 15.5a4.2 4.2 0 0 1 5.6 0"/><circle cx="12" cy="18.4" r="1.1" fill="currentColor" stroke="none"/>',
    bluetooth: '<path d="M8 7l8 6-4 4V4l4 4-4 4z"/>',
    sound:
      '<path d="M4 9.5h3l4-3.5v12l-4-3.5H4z"/><path d="M14.5 9a4.5 4.5 0 0 1 0 6M17 6.5a8 8 0 0 1 0 11"/>',
    searchBig: '<circle cx="11" cy="11" r="6.6"/><path d="M16 16l4.6 4.6"/>',
    gridBig:
      '<circle cx="6.5" cy="6.5" r="2" fill="currentColor" stroke="none"/><circle cx="12" cy="6.5" r="2" fill="currentColor" stroke="none"/><circle cx="17.5" cy="6.5" r="2" fill="currentColor" stroke="none"/><circle cx="6.5" cy="12" r="2" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="2" fill="currentColor" stroke="none"/><circle cx="17.5" cy="12" r="2" fill="currentColor" stroke="none"/><circle cx="6.5" cy="17.5" r="2" fill="currentColor" stroke="none"/><circle cx="12" cy="17.5" r="2" fill="currentColor" stroke="none"/><circle cx="17.5" cy="17.5" r="2" fill="currentColor" stroke="none"/>',
    info: '<circle cx="12" cy="12" r="8.5"/><path d="M12 11v5"/><circle cx="12" cy="7.6" r="1" fill="currentColor" stroke="none"/>',
  };

  function ic(name, size = 20, stroke = 1.9) {
    return (
      '<svg class="ico" width="' +
      size +
      '" height="' +
      size +
      '" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="' +
      stroke +
      '" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' +
      (ICONS[name] || "") +
      "</svg>"
    );
  }

  function paintStaticIcons() {
    // The start ring and search magnifier are HarmonyOS PNG glyphs applied as
    // CSS masks (.orb-glyph / .search-glyph) so they follow the active theme.
    const cb = $("#control-btn");
    if (cb) cb.innerHTML = ic("sliders", 21, 1.8);
    const sc = $("#search-clear");
    if (sc) sc.innerHTML = ic("close", 12, 2);
  }

  /* ------------------------------------------------------------------ icons for entries */

  const iconCache = new Map(); // path -> dataURL | null
  const iconToken = new Map(); // path -> token
  let iconSeq = 0;

  function tintFor(str) {
    const palette = [
      "linear-gradient(150deg,#5b9cff,#0a59f7)",
      "linear-gradient(150deg,#8b79ff,#5a4fe0)",
      "linear-gradient(150deg,#3fc0a6,#168f82)",
      "linear-gradient(150deg,#ff9c56,#e8632d)",
      "linear-gradient(150deg,#ff7ba9,#d94482)",
      "linear-gradient(150deg,#62b6f5,#2e7fd6)",
      "linear-gradient(150deg,#f2b84b,#d48a1b)",
      "linear-gradient(150deg,#7d8da8,#4c5b74)",
    ];
    let h = 0;
    for (let i = 0; i < str.length; i++) h = (h * 31 + str.charCodeAt(i)) >>> 0;
    return palette[h % palette.length];
  }

  function initialOf(path, name) {
    const base = name || path.split(/[\\/]/).filter(Boolean).pop() || "?";
    const clean = base.replace(/\.[^.]+$/, "");
    const first = Array.from(clean.trim())[0] || "?";
    return first.toUpperCase();
  }

  function requestIcon(path) {
    if (iconCache.has(path)) return;
    const token = ++iconSeq;
    iconToken.set(path, token);
    iconCache.set(path, null);
    invoke("get_icon", { path })
      .then((url) => {
        iconCache.set(path, url || null);
        if (!url) return;
        $$('[data-icon-token="' + token + '"]').forEach((el) => {
          const img = document.createElement("img");
          img.className = el.dataset.iconClass || "";
          img.src = url;
          img.alt = "";
          img.draggable = false;
          el.replaceWith(img);
        });
      })
      .catch(() => {});
  }

  function iconTag(entry, cls) {
    const path = entry.path;
    if (!iconCache.has(path)) requestIcon(path);
    const url = iconCache.get(path);
    if (url) {
      return '<img class="' + cls + '" src="' + url + '" alt="" draggable="false" />';
    }
    const token = iconToken.get(path) || 0;
    return (
      '<span class="' +
      cls +
      ' icon-fallback" style="--tint:' +
      tintFor(path) +
      '" data-icon-token="' +
      token +
      '" data-icon-class="' +
      cls +
      '">' +
      esc(initialOf(path, entry.name)) +
      "</span>"
    );
  }

  /* ------------------------------------------------------------------ surface fitting */

  function monitorLogical() {
    const m = S.metrics || {
      left: 0,
      top: 0,
      right: 1920,
      bottom: 1080,
      scale: 1,
    };
    // WebView2's devicePixelRatio is what CSS pixels actually map with, and it
    // can differ from Tauri's reported scale on custom Windows display scaling.
    const scale = window.devicePixelRatio || m.scale || 1;
    return {
      w: (m.right - m.left) / scale,
      h: (m.bottom - m.top) / scale,
      scale,
    };
  }

  function currentBarTotalHeight() {
    const capsule = S.config.settings.bar_form === "capsule";
    return BAR_H + (capsule ? CAPSULE_GAP : 0);
  }

  function panelHeight(name) {
    const mon = monitorLogical();
    const max = Math.max(240, mon.h - currentBarTotalHeight() - 90);
    return Math.round(Math.min(PANEL_HEIGHT[name] || 430, max));
  }

  let fitTimer = null;

  function scheduleFit(force = false) {
    clearTimeout(fitTimer);
    fitTimer = setTimeout(() => applyFit(force), 24);
  }

  async function applyFit(force = false) {
    if (!S.metrics) return;
    const mon = monitorLogical();
    const capsule = S.config.settings.bar_form === "capsule";
    document.body.classList.toggle("capsule", capsule);
    const bar = $("#bar");
    let barW = mon.w;
    if (capsule) {
      const natural = Math.ceil(bar.getBoundingClientRect().width) + 16;
      const panelW = S.panel ? (PANEL_WIDTH[S.panel] || 700) + 28 : 0;
      barW = Math.min(mon.w, Math.max(natural, panelW));
    }
    const h = Math.round(
      currentBarTotalHeight() + (S.panel ? PANEL_GAP + panelHeight(S.panel) : 0)
    );
    const w = Math.max(200, Math.round(barW));
    const anchor = S.config.settings.mode === "b" ? "top" : "bottom";
    const sig = w + "x" + h + "@" + anchor;
    if (!force && sig === S.lastFit) return;
    S.lastFit = sig;
    try {
      await invoke("set_surface", { width: w, height: h, anchor, scale: window.devicePixelRatio || 1 });
    } catch (err) {
      S.lastFit = "";
    }
  }

  /* ------------------------------------------------------------------ toast */

  let toastTimer = null;
  function toast(message) {
    const el = $("#toast");
    if (!el) return;
    el.textContent = message;
    el.classList.add("show");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.remove("show"), 2600);
  }

  function errText(err) {
    if (err == null) return "操作失败";
    if (typeof err === "string") return err;
    if (err.message) return err.message;
    try {
      return JSON.stringify(err);
    } catch {
      return String(err);
    }
  }

  /* ------------------------------------------------------------------ clock & calendar */

  const WEEKDAYS = ["星期日", "星期一", "星期二", "星期三", "星期四", "星期五", "星期六"];

  function clockTick() {
    const now = new Date();
    const s = S.config.settings || {};
    let time = pad2(now.getHours()) + ":" + pad2(now.getMinutes());
    if (s.clock_seconds) time += ":" + pad2(now.getSeconds());
    const dateShort = now.getMonth() + 1 + "月" + now.getDate() + "日";
    const dateLong =
      now.getFullYear() + "年" + (now.getMonth() + 1) + "月" + now.getDate() + "日 · " + WEEKDAYS[now.getDay()];
    $$(".clock-time").forEach((n) => (n.textContent = time));
    $$(".clock-date").forEach((n) => (n.textContent = dateShort));
    $$(".cal-time").forEach((n) => (n.textContent = time));
    $$(".cal-date").forEach((n) => (n.textContent = dateLong));
  }

  function monthStart(date) {
    return new Date(date.getFullYear(), date.getMonth(), 1);
  }

  function renderCalendarMarkup() {
    const view = S.calView || monthStart(new Date());
    const y = view.getFullYear();
    const m = view.getMonth();
    const first = new Date(y, m, 1);
    const offset = (first.getDay() + 6) % 7; // Monday first
    const days = new Date(y, m + 1, 0).getDate();
    const today = new Date();
    const isThisMonth = today.getFullYear() === y && today.getMonth() === m;
    const cells = [];
    for (let i = 0; i < offset; i++) cells.push('<div class="cal-day blank"></div>');
    for (let d = 1; d <= days; d++) {
      const dow = new Date(y, m, d).getDay();
      const cls = ["cal-day"];
      if (dow === 0 || dow === 6) cls.push("weekend");
      if (isThisMonth && d === today.getDate()) cls.push("today");
      cells.push('<div class="' + cls.join(" ") + '">' + d + "</div>");
    }
    return (
      '<div class="panel-head"><div class="panel-title">时间与日历</div><div class="panel-head-actions"><button class="icon-btn" data-act="close-panel" title="关闭">' +
      ic("close", 15, 2) +
      "</button></div></div>" +
      '<div class="panel-body cal-body">' +
      '<div class="cal-top"><div class="cal-time">--:--</div><div class="cal-date"></div></div>' +
      '<div class="cal-nav"><button class="icon-btn" data-act="cal-prev" title="上个月">' +
      ic("chevLeft", 16, 2) +
      '</button><div class="cal-month">' +
      y +
      "年" +
      (m + 1) +
      "月</div><button class=\"icon-btn\" data-act=\"cal-next\" title=\"下个月\">" +
      ic("chevRight", 16, 2) +
      "</button></div>" +
      '<div class="cal-week"><div>一</div><div>二</div><div>三</div><div>四</div><div>五</div><div>六</div><div>日</div></div>' +
      '<div class="cal-days">' +
      cells.join("") +
      "</div>" +
      '<div class="cal-foot"><button class="btn" data-act="cal-today">回到今天</button></div>' +
      "</div>"
    );
  }

  /* ------------------------------------------------------------------ search */

  const searchInput = () => $("#search-input");

  function flatResults() {
    return [...S.search.apps, ...S.search.files];
  }

  function scheduleSearch() {
    clearTimeout(S.search.timer);
    const q = S.search.query.trim();
    if (!q) {
      S.search.seq++;
      S.search.apps = [];
      S.search.files = [];
      S.search.busy = false;
      S.search.selected = -1;
      invoke("cancel_search").catch(() => {});
      if (S.panel === "search") renderPanel();
      return;
    }
    S.search.busy = true;
    if (S.panel === "search") renderPanel();
    const seqAtSchedule = S.search.seq;
    S.search.timer = setTimeout(() => runSearch(q, seqAtSchedule), 120);
  }

  async function runSearch(q, scheduledAt) {
    const seq = S.search.seq + 1;
    if (seq <= scheduledAt) return;
    S.search.seq = seq;
    S.search.apps = [];
    S.search.files = [];
    S.search.selected = -1;
    S.search.busy = true;
    renderPanel();
    invoke("search_apps", { query: q })
      .then((apps) => {
        if (seq !== S.search.seq || S.panel !== "search") return;
        S.search.apps = Array.isArray(apps) ? apps : [];
        renderPanel();
      })
      .catch(() => {});
    invoke("start_file_search", { query: q, requestId: seq }).catch(() => {});
  }

  function searchResultRow(hit, index) {
    const selected = S.search.selected === index ? " selected" : "";
    const kindLabel = hit.matched === "content" ? "内容" : hit.kind === "app" ? "应用" : hit.kind === "folder" ? "文件夹" : "文件";
    let second = hit.detail || "";
    if (hit.matched === "content" && hit.snippet) second = hit.snippet;
    return (
      '<button class="res-row' +
      selected +
      '" data-act="open-hit" data-index="' +
      index +
      '" title="' +
      esc(hit.path) +
      '">' +
      iconTag(hit, "res-icon") +
      '<span class="res-main"><span class="res-name">' +
      esc(hit.name) +
      '</span><span class="res-detail' +
      (hit.matched === "content" ? " res-snippet" : "") +
      '">' +
      esc(second) +
      "</span></span>" +
      '<span class="res-side">' +
      kindLabel +
      "</span></button>"
    );
  }

  function renderSearchMarkup() {
    const q = S.search.query.trim();
    const head =
      '<div class="panel-head"><div class="panel-title">搜索<small>' +
      (q ? "“" + esc(q) + "”" : "") +
      '</small></div><div class="panel-head-actions"><button class="icon-btn" data-act="close-panel" title="关闭">' +
      ic("close", 15, 2) +
      "</button></div></div>";

    if (!q) {
      return (
        head +
        '<div class="panel-body search-body"><div class="search-empty">' +
        '<div class="hero">' +
        ic("searchBig", 30, 2) +
        "</div>" +
        "<h3>搜索应用、文件与文件内容</h3>" +
        "<p>输入应用名称，或输入关键词搜索文件名与文本内容。<br/>多个关键词用空格分隔，例如 <b>项目 报告</b>。</p>" +
        '<div class="search-chips">' +
        '<button class="chip" data-act="search-chip" data-q="设置">设置</button>' +
        '<button class="chip" data-act="search-chip" data-q="txt">txt</button>' +
        '<button class="chip" data-act="search-chip" data-q="pdf">pdf</button>' +
        "</div></div></div>"
      );
    }

    const apps = S.search.apps;
    const files = S.search.files;
    const parts = [];

    if (apps.length) {
      parts.push('<div class="search-sec-title">应用 <span class="count">' + apps.length + "</span></div>");
      apps.forEach((hit, i) => parts.push(searchResultRow(hit, i)));
    }

    const searching = S.search.busy;
    if (files.length || searching) {
      parts.push(
        '<div class="search-sec-title">文件与内容 ' +
          (searching ? '<span class="spinner"></span>' : "") +
          (files.length ? ' <span class="count">' + files.length + "</span>" : "") +
          "</div>"
      );
      files.forEach((hit, i) => parts.push(searchResultRow(hit, apps.length + i)));
      if (!files.length && searching) {
        parts.push('<div class="search-empty-state">正在搜索文件与文件内容…</div>');
      }
    }

    if (!apps.length && !files.length && !searching) {
      parts.push(
        '<div class="search-empty-state">没有找到与 “' +
          esc(q) +
          "” 匹配的应用或文件<br/>可以换一个关键词，或减少关键词数量</div>"
      );
    }

    return head + '<div class="panel-body search-body">' + parts.join("") + "</div>";
  }

  function scrollSelectedIntoView() {
    const el = $(".res-row.selected", $("#panel"));
    if (el) el.scrollIntoView({ block: "nearest" });
  }

  async function onSearchProgress(payload) {
    if (!payload || payload.request_id !== S.search.seq) return;
    if (S.panel !== "search") return;
    const hits = Array.isArray(payload.hits) ? payload.hits : [];
    const seen = new Set(S.search.files.map((f) => String(f.path).toLowerCase()));
    for (const hit of hits) {
      if (!hit || !hit.path) continue;
      const key = String(hit.path).toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      S.search.files.push(hit);
    }
    if (payload.done) S.search.busy = false;
    renderPanel();
  }

  async function openSearchHit(index) {
    const hit = flatResults()[index];
    if (!hit) return;
    await closePanel();
    try {
      await invoke("open_result", { path: hit.path, reveal: false });
    } catch (err) {
      toast(errText(err));
    }
  }

  /* ------------------------------------------------------------------ drawer */

  function renderDrawerMarkup() {
    const items = S.config.drawer || [];
    const head =
      '<div class="panel-head"><div class="panel-title">应用抽屉<small>' +
      (items.length ? items.length + " 项" : "仅映射路径") +
      "</small></div>" +
      '<div class="panel-head-actions drawer-actions">' +
      '<button class="btn primary" data-act="add-app">' +
      ic("plus", 14, 2.1) +
      "添加应用</button>" +
      '<button class="btn" data-act="add-folder">' +
      ic("folder", 14, 1.9) +
      "添加文件夹</button>" +
      '<button class="icon-btn" data-act="close-panel" title="关闭">' +
      ic("close", 15, 2) +
      "</button></div></div>";

    if (!items.length) {
      return (
        head +
        '<div class="panel-body drawer-body"><div class="drawer-empty">' +
        '<div class="hero">' +
        '<img src="assets/harmony/app-center.png" alt="" draggable="false" />' +
        "</div>" +
        "<h3>抽屉还是空的</h3>" +
        "<p>这里只保存路径映射，不会移动、复制或修改原文件。<br/>把应用、文件或文件夹拖进来，或从下方添加。</p>" +
        '<div class="drawer-empty-actions">' +
        '<button class="btn primary" data-act="add-app">' +
        ic("plus", 14, 2.1) +
        "添加应用</button>" +
        '<button class="btn" data-act="add-folder">' +
        ic("folder", 14, 1.9) +
        "添加文件夹</button>" +
        "</div></div></div>"
      );
    }

    const tiles = items
      .map(
        (e) =>
          '<div class="tile" tabindex="0" data-act="entry" data-target="drawer" data-id="' +
          esc(e.id) +
          '" title="' +
          esc(e.path) +
          '">' +
          '<span class="tile-acts">' +
          '<button class="tile-act" data-act="pin-drawer" data-id="' +
          esc(e.id) +
          '" title="固定到 Dock">' +
          ic("pin", 12, 1.8) +
          "</button>" +
          '<button class="tile-act" data-act="remove-drawer" data-id="' +
          esc(e.id) +
          '" title="从抽屉移除">' +
          ic("close", 12, 1.9) +
          "</button></span>" +
          iconTag(e, "tile-icon") +
          '<span class="tile-name">' +
          esc(e.name) +
          "</span></div>"
      )
      .join("");
    return (
      head +
      '<div class="panel-body drawer-body"><div class="drawer-grid">' +
      tiles +
      "</div>" +
      '<div class="cc-note" style="padding-top:14px">拖动图标可排序；拖到下方 Dock 区域可直接固定。数据仅保存路径。</div>' +
      "</div>"
    );
  }

  /* ------------------------------------------------------------------ control center */

  function renderControlMarkup() {
    const b = S.battery || { present: false };
    const head =
      '<div class="panel-head"><div class="panel-title">控制中心</div><div class="panel-head-actions"><button class="icon-btn" data-act="close-panel" title="关闭">' +
      ic("close", 15, 2) +
      "</button></div></div>";
    return (
      head +
      '<div class="panel-body cc-body">' +
      '<div class="cc-section-title">电源</div>' +
      '<div class="cc-grid">' +
      '<div class="cc-card"><div class="cc-icon">' +
      '<img class="cc-img mono" src="assets/harmony/battery.png" alt="" draggable="false" />' +
      "</div><div class=\"cc-text\"><div class=\"cc-title\">" +
      (b.present ? "电池 " + b.percent + "%" : "台式机") +
      '</div><div class="cc-sub">' +
      (b.present
        ? (b.charging ? "正在充电" : b.on_ac ? "已接通电源" : "使用电池供电")
        : "未检测到电池，电量入口已隐藏") +
      "</div></div></div>" +
      "</div>" +
      '<div class="cc-section-title">系统设置</div>' +
      '<div class="cc-grid">' +
      '<button class="cc-card" data-act="open-uri" data-uri="ms-settings:network-wifi"><div class="cc-icon">' +
      '<img class="cc-img mono" src="assets/harmony/wifi.png" alt="" draggable="false" />' +
      '</div><div class="cc-text"><div class="cc-title">Wi-Fi</div><div class="cc-sub">打开 Windows 网络设置</div></div></button>' +
      '<button class="cc-card" data-act="open-uri" data-uri="ms-settings:bluetooth"><div class="cc-icon">' +
      ic("bluetooth", 22, 1.8) +
      '</div><div class="cc-text"><div class="cc-title">蓝牙</div><div class="cc-sub">打开 Windows 蓝牙设置</div></div></button>' +
      '<button class="cc-card" data-act="open-uri" data-uri="ms-settings:sound"><div class="cc-icon">' +
      '<img class="cc-img mono" src="assets/harmony/sound.png" alt="" draggable="false" />' +
      '</div><div class="cc-text"><div class="cc-title">声音</div><div class="cc-sub">打开 Windows 声音设置</div></div></button>' +
      "</div>" +
      '<div class="cc-note">Wi‑Fi 列表与连接、蓝牙设备、音量、麦克风与音频输入输出控制正在接入；当前先通过系统设置调整。</div>' +
      "</div>"
    );
  }

  /* ------------------------------------------------------------------ settings */

  function toggleRow(key, label, desc) {
    const s = S.config.settings || {};
    return (
      '<div class="set-row"><div class="set-text"><div class="set-label">' +
      label +
      '</div><div class="set-desc">' +
      desc +
      '</div></div><div class="set-tail"><label class="switch"><input type="checkbox" data-setting="' +
      key +
      '"' +
      (s[key] ? " checked" : "") +
      ' /><span class="track"></span></label></div></div>'
    );
  }

  function renderSettingsMarkup() {
    const s = S.config.settings || {};
    const searchRoots = Array.isArray(s.search_roots) ? s.search_roots : [];
    const head =
      '<div class="panel-head"><div class="panel-title">设置<small>RecluseDock ' +
      esc(S.version || "") +
      '</small></div><div class="panel-head-actions"><button class="icon-btn" data-act="close-panel" title="关闭">' +
      ic("close", 15, 2) +
      "</button></div></div>";

    const body =
      '<div class="panel-body settings-body">' +
      '<div class="set-group"><div class="set-group-title">外观 · 形态</div>' +
      '<div class="set-row"><div class="set-text"><div class="set-label">栏形态</div><div class="set-desc">全宽贴边；或居中胶囊，宽度随固定图标数量伸缩</div></div><div class="set-tail"><div class="segmented">' +
      '<button class="' +
      (s.bar_form === "full" ? "on" : "") +
      '" data-act="set-setting" data-key="bar_form" data-value="full">全宽</button>' +
      '<button class="' +
      (s.bar_form === "capsule" ? "on" : "") +
      '" data-act="set-setting" data-key="bar_form" data-value="capsule">胶囊</button>' +
      "</div></div></div>" +
      '<div class="set-row"><div class="set-text"><div class="set-label">主题</div><div class="set-desc">浅色或深色玻璃</div></div><div class="set-tail"><div class="segmented">' +
      '<button class="' +
      (s.theme === "light" ? "on" : "") +
      '" data-act="set-setting" data-key="theme" data-value="light">浅色</button>' +
      '<button class="' +
      (s.theme === "dark" ? "on" : "") +
      '" data-act="set-setting" data-key="theme" data-value="dark">深色</button>' +
      "</div></div></div>" +
      '<div class="set-row"><div class="set-text"><div class="set-label">图标大小</div><div class="set-desc">Dock 与抽屉中的应用图标尺寸</div></div><div class="set-tail"><input type="range" min="28" max="72" step="2" value="' +
      Number(s.icon_size || 44) +
      '" data-range="icon_size" /><span class="range-val">' +
      Number(s.icon_size || 44) +
      "px</span></div></div>" +
      toggleRow("hover_zoom", "悬停放大", "鼠标移入图标时轻微放大") +
      toggleRow("hover_preview", "悬停实时预览", "鼠标悬停在已运行的固定应用上约 0.3 秒，显示 DWM 实时窗口缩略图") +
      toggleRow("tray_mirror", "系统托盘镜像", "在 Dock 右侧镜像显示 Windows 通知区域图标；点击转发到真实图标") +
      toggleRow("show_running_dot", "运行指示", "在已运行应用图标下方显示小圆点") +
      toggleRow("clock_seconds", "时钟显示秒", "时钟额外显示秒数") +
      "</div>" +

      '<div class="set-group"><div class="set-group-title">搜索</div>' +
      toggleRow("search_files", "文件搜索", "除应用外，同时搜索磁盘上的文件与文件夹名称") +
      toggleRow("search_content", "文件内容搜索", "匹配文本文件前 512KB 中的关键词（可能较慢）") +
      '<div class="set-row root-row"><div class="set-text"><div class="set-label">搜索范围</div><div class="set-desc">默认仅搜索桌面、文档与下载；可添加项目或资料目录（只读扫描，不修改文件）</div></div>' +
      '<div class="search-roots">' +
      (searchRoots.length
        ? searchRoots
            .map(
              (r) =>
                '<span class="root-chip" title="' +
                esc(r) +
                '">' +
                esc(r) +
                '<button class="root-x" data-act="remove-search-root" data-path="' +
                esc(r) +
                '" title="移除">' +
                ic("close", 10, 2.2) +
                "</button></span>"
            )
            .join("")
        : '<span class="root-empty">未添加额外目录</span>') +
      '<button class="btn" data-act="add-search-root">' +
      ic("plus", 13, 2.1) +
      "添加目录</button></div></div>" +
      "</div>" +

      '<div class="set-group"><div class="set-group-title">形态 B（开发中）</div>' +
      '<div class="set-row"><div class="set-text"><div class="set-label">顶部状态栏形态</div><div class="set-desc">顶部左侧通知中心、顶部右侧时间与状态区；底部保留开始/搜索与 Dock。该形态将在下一阶段启用。</div></div><div class="set-tail"><div class="segmented">' +
      '<button class="' +
      (s.mode !== "b" ? "on" : "") +
      '" disabled>形态 A</button>' +
      '<button disabled>形态 B</button>' +
      "</div></div></div>" +
      "</div>" +

      '<div class="set-group"><div class="set-group-title">系统</div>' +
      toggleRow("take_over_taskbar", "接管 Windows 任务栏", "隐藏原生任务栏并释放其工作区；退出或恢复时自动还原。可能影响开始菜单动画，遇到异常可在托盘右键“恢复 Windows 任务栏”") +
      '<div class="set-row"><div class="set-text"><div class="set-label">登录后自动启动</div><div class="set-desc">通过当前用户启动项注册；程序移动后需要重新开启</div></div><div class="set-tail"><label class="switch"><input type="checkbox" data-setting="autostart"' +
      (S.autostart ? " checked" : "") +
      ' /><span class="track"></span></label></div></div>' +
      '<div class="set-row"><div class="set-text"><div class="set-label">恢复 Windows 任务栏</div><div class="set-desc">立即显示原生任务栏并关闭接管</div></div><div class="set-tail"><button class="btn" data-act="restore-taskbar">立即恢复</button></div></div>' +
      "</div>" +

      '<div class="set-group"><div class="set-group-title">关于</div>' +
      '<div class="set-row"><div class="set-text"><div class="set-label">RecluseDock ' +
      esc(S.version || "") +
      '</div><div class="set-desc">Rust · Tauri 2 · WebView2 · Windows 11<br/>配色与图标为仿 HarmonyOS 风格的自绘实现。</div></div><div class="set-tail"><button class="btn danger" data-act="quit-app">退出程序</button></div></div>' +
      "</div>" +
      "</div>";

    return head + body;
  }

  /* ------------------------------------------------------------------ panel render */

  function renderPanel() {
    const panel = $("#panel");
    const stage = $("#stage");
    if (!panel || !stage) return;
    if (!S.panel) {
      document.body.classList.remove("panel-open");
      panel.hidden = true;
      panel.innerHTML = "";
      renderTrayMirror();
      return;
    }
    document.body.classList.add("panel-open");
    stage.style.setProperty("--panel-h", panelHeight(S.panel) + "px");
    stage.style.setProperty("--panel-w", (PANEL_WIDTH[S.panel] || 700) + "px");
    panel.hidden = false;
    let html = "";
    switch (S.panel) {
      case "search":
        html = renderSearchMarkup();
        break;
      case "drawer":
        html = renderDrawerMarkup();
        break;
      case "calendar":
        html = renderCalendarMarkup();
        break;
      case "control":
        html = renderControlMarkup();
        break;
      case "settings":
        html = renderSettingsMarkup();
        break;
      case "tray":
        html = renderTrayMarkup();
        break;
      default:
        html = "";
    }
    panel.innerHTML = html;
    renderTrayMirror();
    clockTick();
    if (S.panel === "search") scrollSelectedIntoView();
    if (S.panel === "drawer") wireSortable($(".drawer-grid", panel), ".tile[data-id]", "drawer", { pinOnBar: true });
  }

  /* ------------------------------------------------------------------ dock */

  function renderDock() {
    const dock = $("#dock");
    if (!dock) return;
    const items = S.config.pinned || [];
    const grid =
      '<button class="dock-item grid-btn" data-act="drawer-toggle" title="应用抽屉">' +
      '<img class="dock-icon grid-icon" src="assets/harmony/app-center.png" alt="" draggable="false" /></button>';
    const sep = items.length ? '<span class="dock-sep"></span>' : "";
    const pins = items
      .map(
        (e) =>
          '<button class="dock-item" data-act="entry" data-target="pinned" data-id="' +
          esc(e.id) +
          '" title="' +
          esc(e.name) +
          '">' +
          '<span class="dock-icon-wrap">' +
          iconTag(e, "dock-icon") +
          '</span><span class="dock-dot"></span></button>'
      )
      .join("");
    dock.innerHTML = grid + sep + pins;
    wireSortable(dock, ".dock-item[data-id]", "pinned");
    updateRunningDots();
  }

  /* ------------------------------------------------------------------ hover live preview */

  function cancelPreviewHideTimer() {
    if (S.previewHideTimer) {
      clearTimeout(S.previewHideTimer);
      S.previewHideTimer = null;
    }
  }

  function hidePreviewNow() {
    clearTimeout(S.previewTimer);
    S.previewTimer = null;
    cancelPreviewHideTimer();
    S.previewId = null;
    invoke("hide_preview").catch(() => {});
  }

  function schedulePreview(item) {
    clearTimeout(S.previewTimer);
    cancelPreviewHideTimer();
    const id = item.dataset.id;
    if (!id || S.panel || !S.config.settings.hover_preview) return;
    const entry = (S.config.pinned || []).find((e) => e.id === id);
    if (!entry || !entry.exe) return;
    const rect = item.getBoundingClientRect();
    const anchorX = rect.left + rect.width / 2;
    const itemRect = {
      itemLeft: rect.left,
      itemTop: rect.top,
      itemRight: rect.right,
      itemBottom: rect.bottom,
    };
    S.previewTimer = setTimeout(async () => {
      S.previewTimer = null;
      if (S.panel || !S.config.settings.hover_preview) return;
      // The item may have been re-rendered while the timer was pending.
      if (!document.querySelector('.dock-item[data-id="' + CSS.escape(id) + '"]')) return;
      try {
        await invoke("show_preview", {
          id,
          anchorX,
          scale: window.devicePixelRatio || 1,
          ...itemRect,
        });
        S.previewId = id;
      } catch {
        /* No live window / DWM rejected it: keep the hover silent. */
      }
    }, 300);
  }

  function releasePreview() {
    clearTimeout(S.previewTimer);
    S.previewTimer = null;
    cancelPreviewHideTimer();
    S.previewId = null;
    // Give the pointer time to travel from the dock icon onto the preview
    // window. The backend ignores this hide if the cursor is already inside
    // the preview and otherwise runs its own 420 ms leave timer.
    S.previewHideTimer = setTimeout(() => {
      S.previewHideTimer = null;
      invoke("hide_preview").catch(() => {});
    }, 260);
  }

  function bindDockHover() {
    const dock = $("#dock");
    if (!dock) return;
    dock.addEventListener("pointerover", (ev) => {
      const item = ev.target.closest ? ev.target.closest(".dock-item[data-id]") : null;
      if (!item) return;
      if (ev.relatedTarget && item.contains(ev.relatedTarget)) return;
      schedulePreview(item);
    });
    dock.addEventListener("pointerout", (ev) => {
      const item = ev.target.closest ? ev.target.closest(".dock-item[data-id]") : null;
      if (!item) return;
      if (ev.relatedTarget && item.contains(ev.relatedTarget)) return;
      releasePreview();
    });
    dock.addEventListener("pointerleave", () => releasePreview());
    dock.addEventListener("pointerdown", () => hidePreviewNow());
  }

  /* ------------------------------------------------------------------ system tray mirror */

  function trayIconMarkup(t, withLabel) {
    const icon = t.icon
      ? '<img src="' + t.icon + '" alt="" draggable="false" />'
      : '<span class="tray-fallback">' + esc((String(t.name || "?").trim().slice(0, 1) || "?").toUpperCase()) + "</span>";
    const label = withLabel ? '<span class="tray-label">' + esc(t.name || "托盘图标") + "</span>" : "";
    return (
      '<button class="tray-item" data-act="tray-click" data-id="' +
      esc(t.id) +
      '" title="' +
      esc((t.hidden ? "隐藏图标 · " : "") + (t.name || "托盘图标")) +
      '">' +
      icon +
      label +
      "</button>"
    );
  }

  function renderTrayMirror() {
    const mirror = $("#tray-mirror");
    if (!mirror) return;
    const enabled = S.config.settings && S.config.settings.tray_mirror !== false;
    if (!enabled || (!S.tray.icons.length && !S.tray.hasOverflow)) {
      mirror.hidden = true;
      mirror.innerHTML = "";
      return;
    }
    let html = S.tray.icons.map((t) => trayIconMarkup(t, false)).join("");
    if (S.tray.hasOverflow) {
      html +=
        '<button class="tray-item tray-more' +
        (S.panel === "tray" ? " active" : "") +
        '" data-act="tray-overflow-toggle" title="显示隐藏的图标"><span class="tray-more-glyph"></span></button>';
    }
    mirror.hidden = false;
    mirror.innerHTML = html;
  }

  async function refreshTray(probeHidden = false) {
    if (!S.config.settings || S.config.settings.tray_mirror === false) {
      renderTrayMirror();
      return;
    }
    const seq = ++S.tray.seq;
    S.tray.loading = true;
    try {
      const snap = await invoke("get_tray_icons", { probeHidden: !!probeHidden });
      if (seq !== S.tray.seq) return;
      S.tray.icons = snap.icons || [];
      S.tray.hidden = snap.hidden || [];
      S.tray.hasOverflow = !!snap.has_overflow;
      S.tray.error = "";
    } catch (err) {
      if (seq === S.tray.seq) S.tray.error = errText(err);
    } finally {
      if (seq === S.tray.seq) {
        S.tray.loading = false;
        renderTrayMirror();
        if (S.panel === "tray") renderPanel();
      }
    }
  }

  function renderTrayMarkup() {
    const t = S.tray;
    const head =
      '<div class="panel-head"><div class="panel-title">托盘图标<small>' +
      (t.hidden.length ? t.hidden.length + " 个隐藏图标" : "隐藏的图标") +
      '</small></div><div class="panel-head-actions"><button class="btn" data-act="tray-refresh">刷新</button><button class="icon-btn" data-act="close-panel" title="关闭">' +
      ic("close", 15, 2) +
      "</button></div></div>";
    let body = "";
    if (t.loading && !t.hidden.length) {
      body = '<div class="tray-empty">正在读取 Windows 通知区域中的隐藏图标…</div>';
    } else if (t.hidden.length) {
      body =
        '<div class="tray-grid">' +
        t.hidden.map((x) => trayIconMarkup(x, true)).join("") +
        "</div>" +
        '<div class="cc-note">这些是当前折叠在 Windows 通知区域溢出区的真实图标。点击会转发到系统；右键菜单视 Windows 托盘实现而定。</div>';
    } else {
      body =
        '<div class="tray-empty">' +
        (t.error ? esc(t.error) : "没有隐藏的托盘图标") +
        "</div>";
    }
    return head + '<div class="panel-body tray-body">' + body + "</div>";
  }

  async function forwardTrayClick(id, button) {
    if (!id) return;
    try {
      await invoke("click_tray_icon", { id, button });
    } catch (err) {
      toast(errText(err));
    }
    setTimeout(() => refreshTray(false), 420);
    setTimeout(() => refreshTray(false), 1100);
  }

  function bindTrayContextMenu() {
    document.addEventListener("contextmenu", (ev) => {
      const item = ev.target.closest
        ? ev.target.closest('.tray-item[data-act="tray-click"]')
        : null;
      if (!item) return;
      ev.preventDefault();
      forwardTrayClick(item.dataset.id, "right");
    });
  }

  function updateRunningDots() {
    const wins = S.windows || [];
    $$(".dock-item[data-id]").forEach((el) => {
      const entry = (S.config.pinned || []).find((e) => e.id === el.dataset.id);
      let running = false;
      let foreground = false;
      if (entry && entry.exe) {
        const exe = entry.exe.toLowerCase();
        for (const w of wins) {
          if (String(w.exe || "").toLowerCase() === exe) {
            running = true;
            if (w.foreground) foreground = true;
          }
        }
      }
      el.classList.toggle("running", running && !!S.config.settings.show_running_dot);
      el.classList.toggle("foreground", running && foreground && !!S.config.settings.show_running_dot);
    });
  }

  async function refreshWindows() {
    try {
      const wins = await invoke("list_windows");
      if (Array.isArray(wins)) {
        S.windows = wins;
        updateRunningDots();
      }
    } catch {
      /* ignore */
    }
  }

  /* ------------------------------------------------------------------ sortable (pointer based) */

  function wireSortable(container, selector, target, opts = {}) {
    if (!container) return;
    $$(selector, container).forEach((el) => {
      el.addEventListener("pointerdown", (ev) => {
        if (ev.button !== 0) return;
        if (ev.target.closest(".tile-acts")) return;
        const id = el.dataset.id;
        if (!id) return;
        const startX = ev.clientX;
        const startY = ev.clientY;
        let dragging = false;

        const finish = () => {
          window.removeEventListener("pointermove", onMove);
          window.removeEventListener("pointerup", onUp);
          window.removeEventListener("pointercancel", onUp);
        };

        const onMove = (e2) => {
          if (!dragging) {
            if (Math.hypot(e2.clientX - startX, e2.clientY - startY) < 6) return;
            dragging = true;
            el.classList.add("dragging");
            document.body.classList.add("dragging-item");
            try {
              el.setPointerCapture(e2.pointerId);
            } catch {
              /* ignore */
            }
          }
          const under = document.elementFromPoint(e2.clientX, e2.clientY);
          const over = under && under.closest(selector);
          if (over && over !== el && over.parentElement === container) {
            const r = over.getBoundingClientRect();
            const horizontal = target === "pinned";
            const before = horizontal
              ? e2.clientX < r.left + r.width / 2
              : e2.clientY < r.top + r.height / 2;
            if (before) container.insertBefore(el, over);
            else container.insertBefore(el, over.nextSibling);
          }
        };

        const onUp = async (e2) => {
          finish();
          if (!dragging) return;
          el.classList.remove("dragging");
          document.body.classList.remove("dragging-item");
          S.suppressClickUntil = performance.now() + 350;
          if (opts.pinOnBar) {
            const bar = $("#bar");
            if (bar) {
              const r = bar.getBoundingClientRect();
              if (e2.clientX >= r.left && e2.clientX <= r.right && e2.clientY >= r.top) {
                try {
                  const cfg = await invoke("pin_from_drawer", { id });
                  applyConfig(cfg);
                  toast("已固定到 Dock");
                } catch (err) {
                  toast(errText(err));
                }
                return;
              }
            }
          }
          const ids = $$(selector, container)
            .map((n) => n.dataset.id)
            .filter(Boolean);
          try {
            const cfg = await invoke("reorder_entries", { target, ids });
            applyConfig(cfg);
          } catch (err) {
            toast(errText(err));
          }
        };

        window.addEventListener("pointermove", onMove);
        window.addEventListener("pointerup", onUp);
        window.addEventListener("pointercancel", onUp);
      });
    });
  }

  /* ------------------------------------------------------------------ config */

  function updateSearchBar() {
    const pill = $("#search-pill");
    const input = searchInput();
    const clear = $("#search-clear");
    if (!pill || !input) return;
    const searching = S.panel === "search";
    pill.classList.toggle("searching", searching);
    if (clear) clear.hidden = !(searching && input.value.length > 0);
    if (!searching && input.value) input.value = "";
  }

  function applyConfig(cfg) {
    if (!cfg || !cfg.settings) return;
    S.config = cfg;
    const s = cfg.settings;
    if (!s.hover_preview) hidePreviewNow();
    document.body.dataset.theme = s.theme === "dark" ? "dark" : "light";
    document.body.classList.toggle("capsule", s.bar_form === "capsule");
    document.documentElement.style.setProperty("--icon-size", Number(s.icon_size || 44) + "px");
    document.documentElement.style.setProperty("--hover-scale", s.hover_zoom === false ? "1" : "1.1");
    renderDock();
    updateSearchBar();
    if (s.tray_mirror === false) {
      S.tray.icons = [];
      S.tray.hidden = [];
      S.tray.hasOverflow = false;
      renderTrayMirror();
      if (S.panel === "tray") closePanel();
    } else {
      renderTrayMirror();
      if (!S.tray.icons.length && !S.tray.loading) refreshTray(false);
    }
    if (S.panel) renderPanel();
    clockTick();
    scheduleFit(true);
  }

  async function updateSettings(patch) {
    try {
      const cfg = await invoke("update_settings", { patch });
      applyConfig(cfg);
    } catch (err) {
      toast(errText(err));
    }
  }

  /* ------------------------------------------------------------------ panel lifecycle */

  async function leaveSearch() {
    S.search.seq++;
    S.search.busy = false;
    clearTimeout(S.search.timer);
    try {
      await invoke("cancel_search");
    } catch {
      /* ignore */
    }
    const input = searchInput();
    if (input) input.blur();
    try {
      await invoke("end_interaction");
    } catch {
      /* ignore */
    }
    S.search.query = "";
    S.search.apps = [];
    S.search.files = [];
    S.search.selected = -1;
    if (input) input.value = "";
  }

  async function openPanel(name) {
    if (S.panel === name) return;
    hidePreviewNow();
    if (S.panel === "search" && name !== "search") await leaveSearch();
    S.panel = name;
    if (name === "calendar") S.calView = monthStart(new Date());
    renderPanel();
    updateSearchBar();
    scheduleFit(true);
    if (name === "search") {
      try {
        await invoke("begin_interaction");
      } catch {
        /* ignore */
      }
      setTimeout(() => {
        const input = searchInput();
        if (input) input.focus();
      }, 50);
    }
    if (name === "tray") {
      refreshTray(true);
    }
  }

  async function closePanel() {
    const prev = S.panel;
    if (!prev) return;
    if (prev === "search") await leaveSearch();
    S.panel = null;
    renderPanel();
    updateSearchBar();
    scheduleFit(true);
  }

  /* ------------------------------------------------------------------ clicks */

  async function openSearchHitIndex(index) {
    await openSearchHit(index);
  }

  async function handleAction(el) {
    const act = el.dataset.act;
    switch (act) {
      case "start":
        if (S.panel) await closePanel();
        await invoke("open_start").catch((e) => toast(errText(e)));
        break;
      case "search-open":
        if (S.panel !== "search") await openPanel("search");
        setTimeout(() => searchInput()?.focus(), 30);
        break;
      case "search-clear": {
        const input = searchInput();
        if (input) {
          input.value = "";
          input.focus();
        }
        S.search.query = "";
        scheduleSearch();
        break;
      }
      case "search-chip": {
        const input = searchInput();
        if (input) {
          input.value = el.dataset.q || "";
          input.focus();
        }
        S.search.query = input ? input.value : "";
        const clear = $("#search-clear");
        if (clear) clear.hidden = !(input && input.value);
        scheduleSearch();
        break;
      }
      case "drawer-toggle":
        if (S.panel === "drawer") await closePanel();
        else await openPanel("drawer");
        break;
      case "calendar-toggle":
        if (S.panel === "calendar") await closePanel();
        else await openPanel("calendar");
        break;
      case "control-toggle":
        if (S.panel === "control") await closePanel();
        else await openPanel("control");
        break;
      case "close-panel":
        await closePanel();
        break;
      case "tray-overflow-toggle":
        if (S.panel === "tray") await closePanel();
        else await openPanel("tray");
        break;
      case "tray-refresh":
        await refreshTray(true);
        break;
      case "tray-click":
        await forwardTrayClick(el.dataset.id, "left");
        break;
      case "cal-prev":
        S.calView = new Date(S.calView.getFullYear(), S.calView.getMonth() - 1, 1);
        renderPanel();
        break;
      case "cal-next":
        S.calView = new Date(S.calView.getFullYear(), S.calView.getMonth() + 1, 1);
        renderPanel();
        break;
      case "cal-today":
        S.calView = monthStart(new Date());
        renderPanel();
        break;
      case "entry": {
        const target = el.dataset.target || "pinned";
        const id = el.dataset.id;
        if (!id) break;
        const res = await invoke("click_entry", { target, id }).catch((e) => ({ action: "failed", message: errText(e) }));
        if (!res || res.action === "missing" || res.action === "failed") {
          toast((res && res.message) || "无法打开该入口");
        } else if (target === "drawer") {
          await closePanel();
        }
        setTimeout(refreshWindows, 260);
        setTimeout(refreshWindows, 900);
        break;
      }
      case "pin-drawer": {
        try {
          const cfg = await invoke("pin_from_drawer", { id: el.dataset.id });
          applyConfig(cfg);
          toast("已固定到 Dock");
        } catch (err) {
          toast(errText(err));
        }
        break;
      }
      case "remove-drawer": {
        try {
          const cfg = await invoke("remove_entry", { target: "drawer", id: el.dataset.id });
          applyConfig(cfg);
        } catch (err) {
          toast(errText(err));
        }
        break;
      }
      case "open-hit": {
        const idx = Number(el.dataset.index);
        if (Number.isFinite(idx)) await openSearchHitIndex(idx);
        break;
      }
      case "add-app":
      case "add-folder": {
        S.dialogOpen = true;
        try {
          const target = S.panel === "drawer" ? "drawer" : "pinned";
          const cfg = await invoke("pick_paths", {
            target,
            kind: act === "add-folder" ? "folder" : "app",
          });
          if (cfg) {
            applyConfig(cfg);
            if (S.panel === "drawer") renderPanel();
          }
        } catch (err) {
          toast(errText(err));
        } finally {
          setTimeout(() => {
            S.dialogOpen = false;
          }, 250);
        }
        break;
      }
      case "add-search-root": {
        try {
          const dir = await invoke("pick_folder");
          if (dir) {
            const roots = Array.from(new Set([...(S.config.settings.search_roots || []), dir]));
            await updateSettings({ search_roots: roots });
          }
        } catch (err) {
          toast(errText(err));
        }
        break;
      }
      case "remove-search-root": {
        const target = el.dataset.path || "";
        const roots = (S.config.settings.search_roots || []).filter((p) => p !== target);
        await updateSettings({ search_roots: roots });
        break;
      }
      case "set-setting": {
        const key = el.dataset.key;
        const value = el.dataset.value;
        if (!key) break;
        await updateSettings({ [key]: value });
        break;
      }
      case "open-uri": {
        try {
          await invoke("open_uri", { uri: el.dataset.uri });
        } catch (err) {
          toast(errText(err));
        }
        break;
      }
      case "restore-taskbar": {
        try {
          const cfg = await invoke("restore_native_taskbar");
          applyConfig(cfg);
          if (S.panel === "settings") renderPanel();
          toast("已恢复 Windows 任务栏");
        } catch (err) {
          toast(errText(err));
        }
        break;
      }
      case "quit-app":
        await invoke("quit_app").catch(() => {});
        break;
      default:
        break;
    }
  }

  document.addEventListener("click", (ev) => {
    if (performance.now() < S.suppressClickUntil) {
      ev.preventDefault();
      ev.stopPropagation();
      return;
    }
    const el = ev.target.closest("[data-act]");
    if (!el) return;
    handleAction(el);
  });

  function bindSearchInput() {
    const input = searchInput();
    if (!input) return;
    input.addEventListener("compositionstart", () => {
      S.search.composing = true;
    });
    input.addEventListener("compositionend", () => {
      S.search.composing = false;
      S.search.query = input.value;
      $("#search-clear").hidden = !input.value;
      scheduleSearch();
    });
    input.addEventListener("input", () => {
      const clear = $("#search-clear");
      if (clear) clear.hidden = !input.value;
      if (S.search.composing) return;
      S.search.query = input.value;
      scheduleSearch();
    });
  }

  document.addEventListener("change", async (ev) => {
    const range = ev.target.closest("[data-range]");
    if (range) {
      const key = range.dataset.range;
      const value = Number(range.value);
      if (key === "icon_size") {
        document.documentElement.style.setProperty("--icon-size", value + "px");
        const val = range.parentElement.querySelector(".range-val");
        if (val) val.textContent = value + "px";
        await updateSettings({ icon_size: value });
      }
      return;
    }
    const setting = ev.target.closest("[data-setting]");
    if (!setting) return;
    const key = setting.dataset.setting;
    if (key === "autostart") {
      try {
        const enabled = await invoke("set_autostart", { enabled: setting.checked });
        S.autostart = !!enabled;
        setting.checked = !!enabled;
        toast(enabled ? "已开启开机自启" : "已关闭开机自启");
      } catch (err) {
        setting.checked = !setting.checked;
        toast(errText(err));
      }
      return;
    }
    await updateSettings({ [key]: setting.checked });
  });

  document.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape") {
      if (S.panel) {
        ev.preventDefault();
        closePanel();
      }
      return;
    }
    if (S.panel !== "search") return;
    if (ev.isComposing || S.search.composing) return;
    const flat = flatResults();
    if (ev.key === "ArrowDown") {
      ev.preventDefault();
      if (flat.length) {
        S.search.selected = Math.min(flat.length - 1, S.search.selected + 1);
        renderPanel();
      }
    } else if (ev.key === "ArrowUp") {
      ev.preventDefault();
      if (flat.length) {
        S.search.selected = Math.max(0, S.search.selected - 1);
        renderPanel();
      }
    } else if (ev.key === "Enter") {
      const target = ev.target;
      if (target && target.closest && target.closest("button[data-act]")) return;
      ev.preventDefault();
      if (flat.length) {
        const idx = S.search.selected >= 0 ? S.search.selected : 0;
        openSearchHitIndex(idx);
      }
    }
  });

  /* ------------------------------------------------------------------ outside clicks, blur, drag-drop */

  function bindStage() {
    const stage = $("#stage");
    const pill = $("#search-pill");
    if (stage) {
      stage.addEventListener("pointerdown", (ev) => {
        if (ev.target.closest("#bar") || ev.target.closest(".panel")) return;
        if (S.panel) closePanel();
      });
    }
    if (pill) {
      pill.addEventListener("pointerdown", (ev) => {
        if (ev.target.closest("#search-clear")) return;
        if (S.panel !== "search") {
          // prevent the input from taking focus before begin_interaction
          ev.preventDefault();
          openPanel("search");
        }
      });
    }
    window.addEventListener("blur", () => {
      setTimeout(() => {
        if (S.dialogOpen) return;
        // The tray panel deliberately borrows focus for a moment while it
        // opens the native overflow flyout / forwards a context menu.
        if (S.panel && S.panel !== "tray") closePanel();
      }, 110);
    });
  }

  function bindTauriEvents() {
    listen("search-progress", (ev) => onSearchProgress(ev.payload));
    listen("config-changed", (ev) => applyConfig(ev.payload));
    listen("tray-action", (ev) => {
      const action = ev.payload;
      if (action === "search") openPanel("search");
      else if (action === "drawer") openPanel("drawer");
      else if (action === "settings") openPanel("settings");
      else if (action === "restore-taskbar") refreshState();
    });
    listen("tauri://drag-drop", async (ev) => {
      const p = ev.payload || {};
      const paths = Array.isArray(p.paths) ? p.paths : [];
      if (!paths.length) return;
      let target = "pinned";
      if (S.panel === "drawer") target = "drawer";
      try {
        const cfg = await invoke("add_paths", { target, paths });
        applyConfig(cfg);
        if (S.panel === "drawer") renderPanel();
        toast("已添加 " + paths.length + " 项（仅保存路径）");
      } catch (err) {
        toast(errText(err));
      }
    });
  }

  async function refreshState() {
    try {
      const st = await invoke("get_shell_state");
      S.metrics = st.metrics;
      S.windows = st.windows || [];
      S.battery = st.battery || null;
      S.autostart = !!st.autostart;
      S.version = st.version || "";
      applyConfig(st.config);
      updateRunningDots();
    } catch (err) {
      toast(errText(err));
    }
  }

  /* ------------------------------------------------------------------ boot */

  async function boot() {
    paintStaticIcons();
    bindStage();
    bindDockHover();
    bindTrayContextMenu();
    bindSearchInput();
    bindTauriEvents();
    await refreshState();
    refreshTray(false);
    clockTick();
    setInterval(clockTick, 1000);
    setInterval(refreshWindows, 1600);
    setInterval(() => {
      if (!S.tray.loading && S.config.settings && S.config.settings.tray_mirror !== false) {
        refreshTray(false);
      }
    }, 7000);
    setTimeout(() => applyFit(true), 120);
    document.body.classList.add("ready");
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", boot);
  } else {
    boot();
  }

  // Small automation hook used by scripts/cdp-eval.mjs during development.
  window.__recluseDock = {
    openPanel,
    closePanel,
    refreshState,
    refreshTray,
    state: () => S,
  };
})();
