/* Яндекс Музыка by:Maryf — Lightweight Mini-Player Shim (~4 KB vs 91 KB main shim) */
(function () {
  "use strict";
  const isAppOrigin =
    location.hostname === "tauri.localhost" || location.protocol === "tauri:";
  if (!isAppOrigin || window.__YM_MARYF_MP_SHIM__) return;
  window.__YM_MARYF_MP_SHIM__ = true;

  // Block ALL right-click context menus inside miniplayer
  const blockCtx = (e) => {
    e.preventDefault();
    e.stopPropagation();
  };
  window.addEventListener("contextmenu", blockCtx, true);
  document.addEventListener("contextmenu", blockCtx, true);

  const tauri = () => window.__TAURI__;
  const invoke = (cmd, args) => {
    const fn = tauri()?.core?.invoke;
    return fn ? fn(cmd, args) : Promise.resolve(null);
  };
  const listen = (ev, cb) => {
    const fn = tauri()?.event?.listen;
    if (fn) return fn(ev, (e) => cb(e?.payload));
    const timer = setInterval(() => {
      if (tauri()?.event?.listen) {
        clearInterval(timer);
        tauri().event.listen(ev, (e) => cb(e?.payload));
      }
    }, 50);
  };

  // Orange accent consistency
  const injectStyle = () => {
    if (document.getElementById("maryf-mp-accent")) return;
    const s = document.createElement("style");
    s.id = "maryf-mp-accent";
    s.textContent = ":root,html,body{--controls-yellow-play-color:#ff7600!important;--ym-logo-color-primary-variant:#ff7600!important;}";
    (document.head || document.documentElement).appendChild(s);
  };

  // Tiny in-memory + Cache API cover prefetcher so reopening miniplayer is instant
  const coverCache = new Map();
  const MAX_COVERS = 40;
  function warmCover(track) {
    try {
      const raw = track?.coverUri || track?.imageUrl;
      if (!raw || typeof raw !== "string") return;
      const url = (raw.startsWith("http") ? raw : "https://" + raw).replace(/%%/g, "400x400");
      if (coverCache.has(url)) return;
      if (coverCache.size >= MAX_COVERS) {
        coverCache.delete(coverCache.keys().next().value);
      }
      coverCache.set(url, true);
      if ("caches" in window) {
        caches.open("ym-maryf-img-v1").then((c) => {
          c.match(url).then((hit) => {
            if (!hit) c.add(url).catch(() => {});
          });
        }).catch(() => {});
      } else {
        const img = new Image();
        img.decoding = "async";
        img.src = url;
      }
    } catch {}
  }

  // Minimal event bus for the 6 channels miniplayer-ui actually uses
  const listeners = new Map();
  let lastState = null;
  let lastSettings = null;

  function onLocal(ch, fn) {
    if (!listeners.has(ch)) listeners.set(ch, new Set());
    listeners.get(ch).add(fn);
    if (ch === "MINIPLAYER_PLAYER_STATE" && lastState) {
      queueMicrotask(() => { try { fn({ sender: null }, lastState); } catch {} });
    }
    if (ch === "MINIPLAYER_SETTINGS_STATE" && lastSettings) {
      queueMicrotask(() => { try { fn({ sender: null }, lastSettings); } catch {} });
    }
    return () => listeners.get(ch)?.delete(fn);
  }
  function offLocal(ch, fn) {
    listeners.get(ch)?.delete(fn);
  }
  function emitLocal(ch, ...args) {
    const set = listeners.get(ch);
    if (!set) return;
    set.forEach((fn) => {
      try { fn({ sender: null }, ...args); } catch {}
    });
  }

  listen("miniplayer-state", (info) => {
    if (info && typeof info === "object") {
      lastState = info;
      warmCover(info.track);
    }
    emitLocal("MINIPLAYER_PLAYER_STATE", info);
  });
  listen("miniplayer-settings", (settings) => {
    if (settings && typeof settings === "object") lastSettings = settings;
    emitLocal("MINIPLAYER_SETTINGS_STATE", settings);
  });

  window.desktopEvents = {
    send(ch, ...args) {
      switch (ch) {
        case "WINDOW_CLOSE":
        case "WINDOW_MINIMIZE":
          return invoke("close_miniplayer");
        case "MINIPLAYER_PLAYER_ACTION":
          return invoke("miniplayer_action", {
            action: args[0],
            value: args.length > 1 ? args[1] : null,
          });
        case "MINIPLAYER_TOGGLE_PIN":
          return invoke("toggle_miniplayer_pin");
        case "MINIPLAYER_READY": {
          const hydrate = () =>
            invoke("miniplayer_ready").then((res) => {
              if (!res) return;
              if (res.state) {
                lastState = res.state;
                warmCover(res.state.track);
                emitLocal("MINIPLAYER_PLAYER_STATE", res.state);
              }
              if (res.settings) {
                lastSettings = res.settings;
                emitLocal("MINIPLAYER_SETTINGS_STATE", res.settings);
              }
            });
          hydrate();
          setTimeout(() => {
            const root = document.getElementById("root");
            if (!root || !root.firstElementChild) hydrate();
          }, 300);
          return;
        }
        default:
          return;
      }
    },
    on: onLocal,
    off: offLocal,
    emit: emitLocal,
  };

  function installTitlebarDrag() {
    document.addEventListener("mousedown", (e) => {
      if (e.button !== 0) return;
      const bar = e.target.closest?.('[class*="TitleBar_root"], [class*="TitleBar_dragArea"], header.TitleBar, .titlebar-drag');
      if (!bar || e.target.closest?.("button, a, input, select, [role='button']")) return;
      tauri()?.window?.getCurrentWindow?.()?.startDragging?.().catch(() => {});
    });
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", () => {
      injectStyle();
      installTitlebarDrag();
    });
  } else {
    injectStyle();
    installTitlebarDrag();
  }
})();
