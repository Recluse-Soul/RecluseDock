// M1 smoke test for the running RecluseDock WebView (remote debugging port 9222).
// Run: node scripts/smoke-m1.mjs
const PORT = process.env.CDP_PORT || "9222";
const WORKSPACE = "D:/A-Zhao/Recluse/RecluseDock";

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const targets = await fetch(`http://127.0.0.1:${PORT}/json`).then((r) => r.json());
const pages = targets.filter((t) => t.type === "page");
const page =
  pages.find((t) => t.title === "RecluseDock") ||
  pages.find((t) => !/topbar/i.test(t.title || ""));
if (!page) {
  console.error("no page target:", JSON.stringify(targets));
  process.exit(2);
}

const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((resolve, reject) => {
  ws.addEventListener("open", resolve);
  ws.addEventListener("error", reject);
});

let nextId = 0;
const pending = new Map();
ws.addEventListener("message", (ev) => {
  let msg;
  try {
    msg = JSON.parse(ev.data);
  } catch {
    return;
  }
  if (msg.id == null || !pending.has(msg.id)) return;
  const { resolve, reject } = pending.get(msg.id);
  pending.delete(msg.id);
  if (msg.error) reject(new Error(JSON.stringify(msg.error)));
  else if (msg.result && msg.result.exceptionDetails) {
    reject(new Error(msg.result.exceptionDetails.exception?.description || JSON.stringify(msg.result.exceptionDetails)));
  } else resolve(msg.result && msg.result.result ? msg.result.result.value : undefined);
});

function evaluate(expression) {
  const id = ++nextId;
  return new Promise((resolve, reject) => {
    pending.set(id, { resolve, reject });
    ws.send(
      JSON.stringify({
        id,
        method: "Runtime.evaluate",
        params: { expression, returnByValue: true, awaitPromise: true, userGesture: true },
      })
    );
  });
}

const results = [];
function check(name, ok, detail) {
  results.push({ name, ok, detail });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail !== undefined ? "  " + JSON.stringify(detail) : ""}`);
}

async function waitFor(expr, timeoutMs = 6000, stepMs = 150) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    const v = await evaluate(expr);
    if (v) return v;
    await sleep(stepMs);
  }
  return null;
}

try {
  // ---- baseline geometry
  const geo = JSON.parse(
    await evaluate(`JSON.stringify({
      innerW: innerWidth, innerH: innerHeight, dpr: devicePixelRatio,
      bar: (()=>{const r=document.querySelector('#bar').getBoundingClientRect();
        return {w: Math.round(r.width), h: Math.round(r.height), bottom: Math.round(r.bottom)}})()
    })`)
  );
  check("bar geometry matches viewport", Math.abs(geo.bar.bottom - geo.innerH) <= 1 && geo.bar.h >= 62, geo);

  // ---- reset runtime data and use the smoke fixture as an extra search root
  await evaluate(`(async()=>{
    const inv = window.__TAURI__.core.invoke;
    await window.__recluseDock.closePanel().catch(()=>{});
    const st = window.__recluseDock.state();
    for (const target of ['pinned','drawer']) {
      for (const e of [...st.config[target]]) await inv('remove_entry',{target,id:e.id});
    }
    await inv('update_settings',{patch:{search_roots:['${WORKSPACE}/_smoke'], take_over_taskbar:false, bar_form:'full', theme:'light'}});
    await new Promise(r=>setTimeout(r,400));
  })()`);

  // ---- pin two apps, verify icons
  await evaluate(`(async()=>{
    const b = String.fromCharCode(92);
    const p1 = ['C:','Windows','System32','notepad.exe'].join(b);
    const p2 = ['C:','Windows','explorer.exe'].join(b);
    await window.__TAURI__.core.invoke('add_paths',{target:'pinned',paths:[p1,p2]});
    await new Promise(r=>setTimeout(r,800));
  })()`);
  await waitFor(`document.querySelectorAll('.dock-item img.dock-icon').length === 2`);
  const pinned = JSON.parse(
    await evaluate(`JSON.stringify({
      docks: document.querySelectorAll('.dock-item').length,
      imgs: document.querySelectorAll('.dock-item[data-id] img.dock-icon').length,
      grid: document.querySelectorAll('.dock-item.grid-btn img.grid-icon').length,
      fallbacks: document.querySelectorAll('.dock-item .icon-fallback').length
    })`)
  );
  check("pinned entries + icons render", pinned.docks === 3 && pinned.imgs === 2, pinned);

  // ---- drawer
  await evaluate(`(async()=>{
    await window.__TAURI__.core.invoke('add_paths',{target:'drawer',paths:['${WORKSPACE}/ui','${WORKSPACE}/_smoke/content-probe.txt']});
    await new Promise(r=>setTimeout(r,500));
    document.querySelector('[data-act="drawer-toggle"]').click();
    await new Promise(r=>setTimeout(r,700));
  })()`);
  const drawerBefore = JSON.parse(
    await evaluate(`JSON.stringify({
      panel: window.__recluseDock.state().panel,
      tiles: document.querySelectorAll('.tile[data-id]').length,
      empty: document.querySelectorAll('.drawer-empty').length,
      innerH: innerHeight
    })`)
  );
  check("drawer opens with tiles", drawerBefore.panel === "drawer" && drawerBefore.tiles === 2, drawerBefore);

  await evaluate(`document.querySelector('.tile .tile-act[data-act="pin-drawer"]').click()`);
  await sleep(700);
  const drawerAfter = JSON.parse(
    await evaluate(`JSON.stringify({
      pinned: window.__recluseDock.state().config.pinned.map(e=>e.name),
      dockIds: [...document.querySelectorAll('.dock-item[data-id]')].map(x=>x.dataset.id),
      drawerIds: window.__recluseDock.state().config.drawer.map(e=>e.id)
    })`)
  );
  check(
    "pin from drawer adds entry to dock",
    drawerAfter.pinned.length === 3 && drawerAfter.dockIds.includes(drawerAfter.drawerIds[0]),
    drawerAfter
  );
  await evaluate(`window.__recluseDock.closePanel()`);
  await sleep(400);

  // ---- calendar
  await evaluate(`document.querySelector('#clock-btn').click()`);
  await sleep(500);
  const cal = JSON.parse(
    await evaluate(`JSON.stringify({
      panel: window.__recluseDock.state().panel,
      days: document.querySelectorAll('.cal-day:not(.blank)').length,
      today: document.querySelectorAll('.cal-day.today').length,
      month: document.querySelector('.cal-month')?.textContent
    })`)
  );
  check("calendar panel with current day", cal.panel === "calendar" && cal.days >= 28 && cal.today === 1, cal);
  await evaluate(`document.querySelector('[data-act="cal-next"]').click()`);
  await sleep(200);
  const monthNext = await evaluate(`document.querySelector('.cal-month')?.textContent`);
  check("calendar month navigation", !!monthNext && monthNext !== cal.month, { before: cal.month, after: monthNext });
  await evaluate(`document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))`);
  await sleep(400);
  check("Escape closes calendar", (await evaluate(`window.__recluseDock.state().panel`)) === null);

  // ---- settings: theme + capsule + full
  await evaluate(`window.__recluseDock.openPanel('settings')`);
  await sleep(600);
  await evaluate(`document.querySelector('[data-act="set-setting"][data-key="theme"][data-value="dark"]').click()`);
  await sleep(500);
  const themeState = JSON.parse(await evaluate(`JSON.stringify({theme: document.body.dataset.theme, configured: window.__recluseDock.state().config.settings.theme})`));
  check("dark theme applies", themeState.theme === "dark" && themeState.configured === "dark", themeState);

  await evaluate(`document.querySelector('[data-act="set-setting"][data-key="bar_form"][data-value="capsule"]').click()`);
  await sleep(700);
  const capsule = JSON.parse(await evaluate(`JSON.stringify({form: window.__recluseDock.state().config.settings.bar_form, innerW: innerWidth, barW: Math.round(document.querySelector('#bar').getBoundingClientRect().width)})`));
  check("capsule form persists and fits content", capsule.form === "capsule" && capsule.barW < capsule.innerW, capsule);

  await evaluate(`document.querySelector('[data-act="set-setting"][data-key="bar_form"][data-value="full"]').click()`);
  await evaluate(`document.querySelector('[data-act="set-setting"][data-key="theme"][data-value="light"]').click()`);
  await sleep(600);
  await evaluate(`window.__recluseDock.closePanel()`);
  await sleep(400);

  // ---- search: apps
  await evaluate(`document.querySelector('#search-pill').dispatchEvent(new PointerEvent('pointerdown',{bubbles:true,cancelable:true}))`);
  await waitFor(`window.__recluseDock.state().panel === 'search' && document.activeElement && document.activeElement.id === 'search-input'`);
  const searchOpen = JSON.parse(await evaluate(`JSON.stringify({panel: window.__recluseDock.state().panel, active: document.activeElement?.id, searching: document.querySelector('#search-pill').classList.contains('searching')})`));
  check("search opens with focused input", searchOpen.panel === "search" && searchOpen.active === "search-input" && searchOpen.searching, searchOpen);

  await evaluate(`(()=>{ const i=document.querySelector('#search-input'); i.value='记事本'; i.dispatchEvent(new Event('input',{bubbles:true})); })()`);
  await sleep(1200);
  const appSearch = JSON.parse(await evaluate(`JSON.stringify([...document.querySelectorAll('.res-row .res-name')].map(n=>n.textContent))`));
  check("app search finds Notepad", appSearch.includes("记事本"), appSearch);

  await evaluate(`(()=>{ const i=document.querySelector('#search-input'); i.value='name-probe-7b1c'; i.dispatchEvent(new Event('input',{bubbles:true})); })()`);
  const nameHit = await waitFor(`(()=>{ const f=window.__recluseDock.state().search.files.find(f=>f.name==='name-probe-7b1c.txt'); return f ? JSON.stringify({matched:f.matched}) : '' })()`, 5000);
  check("filename search finds probe", !!nameHit && JSON.parse(nameHit).matched === "name", nameHit);

  await evaluate(`(()=>{ const i=document.querySelector('#search-input'); i.value='harmony-content-probe-9f3a'; i.dispatchEvent(new Event('input',{bubbles:true})); })()`);
  const contentHit = await waitFor(`(()=>{ const f=window.__recluseDock.state().search.files.find(f=>f.name==='content-probe.txt'); return f ? JSON.stringify({matched:f.matched, snippet:f.snippet}) : '' })()`, 6000);
  check("content search finds probe", !!contentHit && JSON.parse(contentHit).matched === "content", contentHit);

  await evaluate(`document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))`);
  await sleep(500);
  const searchClosed = JSON.parse(await evaluate(`JSON.stringify({panel: window.__recluseDock.state().panel, innerH: innerHeight})`));
  check("Escape closes search and restores height", searchClosed.panel === null && searchClosed.innerH <= 70, searchClosed);

  // ---- running indicator / click semantics on the pinned explorer entry
  const explorerId = JSON.parse(await evaluate(`JSON.stringify(window.__recluseDock.state().config.pinned.find(e=>e.name==='explorer').id)`));
  const clickResult = JSON.parse(
    await evaluate(`(async()=>JSON.stringify(await window.__TAURI__.core.invoke('click_entry',{target:'pinned',id:'${explorerId}'})))()`)
  );
  await sleep(900);
  const runningDots = JSON.parse(await evaluate(`JSON.stringify({running: document.querySelectorAll('.dock-item.running').length, foreground: document.querySelectorAll('.dock-item.foreground').length})`));
  check("entry click activates/minimizes and running indicator shows", ["activated", "minimized", "launched"].includes(clickResult.action) && runningDots.running >= 1, { clickResult, runningDots });

  // ---- cleanup runtime data to a fresh first-run state
  await evaluate(`(async()=>{
    const inv = window.__TAURI__.core.invoke;
    const st = window.__recluseDock.state();
    for (const target of ['pinned','drawer']) {
      for (const e of [...st.config[target]]) await inv('remove_entry',{target,id:e.id});
    }
    await inv('update_settings',{patch:{search_roots:[], take_over_taskbar:false, bar_form:'full', theme:'light'}});
    await new Promise(r=>setTimeout(r,300));
  })()`);
} catch (err) {
  console.error("SMOKE ERROR:", err && err.stack ? err.stack : err);
  results.push({ name: "unexpected error", ok: false, detail: String(err) });
} finally {
  try { ws.close(); } catch {}
}

const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
