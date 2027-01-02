/* Яндекс Музыка by:Maryf — Electron-to-Tauri v2 Shim + Telemetry Blocker + Native Update Toast */
(function () {
  "use strict";
  // Run ONLY on our app's origin (http://tauri.localhost).
  // NEVER inject Ya.Rum stubs or Tauri IPC overrides into passport.yandex.ru / oauth.yandex.ru!
  const isAppOrigin =
    location.hostname === "tauri.localhost" ||
    location.protocol === "tauri:";
  if (!isAppOrigin) return;

  if (window.__YM_MARYF_SHIM_READY__) return;
  window.__YM_MARYF_SHIM_READY__ = true;

  // Prevent stuck 0x0 cross-origin `https://yandex.ru/user-id` iframes from spawning an entire
  // extra ~52 MB site-isolated Chromium renderer process! (Our `installProfileMenuFallback()` provides
  // the working profile menu natively, and top-level passport/oauth login stays 100% untouched.)
  const isBlockedIframeUrl = (u) => {
    const s = String(u || "");
    return s.includes("yandex.ru/user-id") || s.includes("yandex.by/user-id") || s.includes("yandex.kz/user-id");
  };
  try {
    const iframeSrcDesc = Object.getOwnPropertyDescriptor(HTMLIFrameElement.prototype, "src");
    if (iframeSrcDesc?.set) {
      Object.defineProperty(HTMLIFrameElement.prototype, "src", {
        configurable: true,
        enumerable: true,
        get: iframeSrcDesc.get,
        set(val) {
          if (isBlockedIframeUrl(val)) return iframeSrcDesc.set.call(this, "about:blank");
          return iframeSrcDesc.set.call(this, val);
        },
      });
    }
    const origSetAttr = Element.prototype.setAttribute;
    Element.prototype.setAttribute = function (name, val) {
      if (this.tagName === "IFRAME" && String(name).toLowerCase() === "src" && isBlockedIframeUrl(val)) {
        return origSetAttr.call(this, name, "about:blank");
      }
      return origSetAttr.call(this, name, val);
    };
  } catch {}

  // Disable WebView2 & DOM right-click context menu EVERYWHERE (main window & miniplayer)
  window.addEventListener(
    "contextmenu",
    (e) => {
      e.preventDefault();
      e.stopPropagation();
    },
    true
  );
  document.addEventListener(
    "contextmenu",
    (e) => {
      e.preventDefault();
      e.stopPropagation();
    },
    true
  );

  // Instant ZERO-sound media guard for silent wave auto-preload.
  // Hooks HTMLMediaElement.play / muted / volume BEFORE Yandex Music creates any <audio> element,
  // guaranteeing NOT EVEN A SINGLE SAMPLE escapes speakers during startup preload!
  const mediaOrigState = new WeakMap();
  const trackedMedia = new Set();
  const origMutedDesc = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, "muted");
  const origVolumeDesc = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, "volume");
  const origMediaPlay = HTMLMediaElement.prototype.play;

  const snapshotMedia = (el) => {
    trackedMedia.add(el);
    if (!mediaOrigState.has(el)) {
      mediaOrigState.set(el, {
        muted: origMutedDesc?.get ? Boolean(origMutedDesc.get.call(el)) : Boolean(el.muted),
        volume: origVolumeDesc?.get ? Number(origVolumeDesc.get.call(el)) : Number(el.volume ?? 1),
      });
    }
  };
  const silenceMedia = (el) => {
    snapshotMedia(el);
    try { origMutedDesc?.set?.call(el, true); } catch {}
    try { origVolumeDesc?.set?.call(el, 0); } catch {}
  };
  const restoreAllMedia = () => {
    trackedMedia.forEach((el) => {
      const saved = mediaOrigState.get(el);
      if (saved) {
        try { origVolumeDesc?.set?.call(el, saved.volume); } catch {}
        try { origMutedDesc?.set?.call(el, saved.muted); } catch {}
      } else {
        try { origMutedDesc?.set?.call(el, false); } catch {}
      }
      mediaOrigState.delete(el);
    });
    document.querySelectorAll("audio").forEach((el) => {
      const saved = mediaOrigState.get(el);
      if (saved) {
        try { origVolumeDesc?.set?.call(el, saved.volume); } catch {}
        try { origMutedDesc?.set?.call(el, saved.muted); } catch {}
      }
    });
  };
  window.__MARYF_SILENCE_ALL_MEDIA__ = () => {
    document.querySelectorAll("audio").forEach(silenceMedia);
    trackedMedia.forEach(silenceMedia);
  };
  window.__MARYF_RESTORE_ALL_MEDIA__ = restoreAllMedia;

  if (origMutedDesc?.set) {
    Object.defineProperty(HTMLMediaElement.prototype, "muted", {
      configurable: true,
      enumerable: origMutedDesc.enumerable,
      get() {
        return origMutedDesc.get.call(this);
      },
      set(v) {
        if (window.__MARYF_PRELOADING__ && this.tagName === "AUDIO") {
          snapshotMedia(this);
          const s = mediaOrigState.get(this);
          if (s) s.muted = Boolean(v);
          return origMutedDesc.set.call(this, true);
        }
        return origMutedDesc.set.call(this, v);
      },
    });
  }
  if (origVolumeDesc?.set) {
    Object.defineProperty(HTMLMediaElement.prototype, "volume", {
      configurable: true,
      enumerable: origVolumeDesc.enumerable,
      get() {
        return origVolumeDesc.get.call(this);
      },
      set(v) {
        if (window.__MARYF_PRELOADING__ && this.tagName === "AUDIO") {
          snapshotMedia(this);
          const s = mediaOrigState.get(this);
          if (s && Number.isFinite(Number(v))) s.volume = Number(v);
          return origVolumeDesc.set.call(this, 0);
        }
        return origVolumeDesc.set.call(this, v);
      },
    });
  }
  if (typeof origMediaPlay === "function") {
    HTMLMediaElement.prototype.play = function () {
      if (window.__MARYF_PRELOADING__ && this.tagName === "AUDIO") {
        silenceMedia(this);
      }
      return origMediaPlay.apply(this, arguments);
    };
  }

  // Normalize /oauth.html -> /oauth so YM's `pathname.endsWith("/oauth")` check matches
  if (location.pathname === "/oauth.html") {
    try {
      history.replaceState(null, "", "/oauth" + location.search + location.hash);
    } catch {}
  }

  // ------------------------------------------------------------------
  // 0. Block all telemetry / Metrika / ErrorBooster at runtime (zero traffic)
  //    AND stub window.Ya.* so removed telemetry scripts never crash React!
  // ------------------------------------------------------------------
  const BLOCKED_HOSTS = [
    "mc.yandex.",
    "yandex.ru/clck",
    "yandex.ru/ads",
    "an.yandex.",
    "log.strm.yandex.",
    "log-test.strm.yandex.",
    "error-booster",
    "browser-intake-datadoghq",
    "sentry.io",
  ];
  const DEAD_MOD_URLS = [
    "raw.githubusercontent.com/Vzlomhik2005/Yandex-Music-Mod",
    "ru-node-1.pulsesync.dev/api/v1/mod/latest",
  ];
  const isBlockedTelemetry = (url) => {
    if (!url || typeof url !== "string") return false;
    return BLOCKED_HOSTS.some((h) => url.includes(h));
  };
  const isDeadModUrl = (url) => {
    if (!url || typeof url !== "string") return false;
    return DEAD_MOD_URLS.some((h) => url.includes(h));
  };

  window.initRum = () => {};
  window.initErrorBooster = () => {};
  window.ym = () => {};

  const noop = () => {};
  const noopSpa = {
    makeSpaSubPage: noop,
    startDataLoading: noop,
    getLastSpaSubPage: () => null,
    finishDataLoading: noop,
    startDataRendering: noop,
    finishDataRendering: noop,
  };
  window.Ya = window.Ya || {};
  window.Ya.Rum = window.Ya.Rum || {
    init: noop,
    initErrors: noop,
    logError: noop,
    logEventString: noop,
    logEventFloat: noop,
    logEventInteger: noop,
    logAjaxError: noop,
    sendTimeMark: noop,
    sendDelta: noop,
    sendResTiming: noop,
    sendHeroElement: noop,
    sendRaf: noop,
    getTime: () => performance.now(),
    getSetting: () => undefined,
    enabled: false,
    _errorSettings: { additional: {}, experiments: [], yandexuid: "", loggedin: false },
    _vars: {},
    _buildAdditional: () => ({}),
    _buildExperiments: () => [],
    _getReferrer: () => "",
    _createVarsString: () => "",
    _send: noop,
    spa: noopSpa,
    ERROR_LEVEL: {
      INFO: "info",
      DEBUG: "debug",
      WARN: "warn",
      ERROR: "error",
      FATAL: "fatal",
    },
  };
  window.Ya.Metrika2 = window.Ya.Metrika2 || function () {};
  window.Ya.yanalytics = window.Ya.yanalytics || noop;
  window.Ya.ulitochka = window.Ya.ulitochka || { init: noop };
  window.Ya.adfoxCode = window.Ya.adfoxCode || { create: noop, createScroll: noop, hbCallbacks: [] };
  window.Ya.Context = window.Ya.Context || { AdvManager: { render: noop } };

  // JS error logger (buffered until window.__TAURI__ is ready, writes to %LOCALAPPDATA%\MarLanLan\YMbyMar\js-errors.log)
  const pendingLogs = [];
  const flushLogs = () => {
    const t = window.__TAURI__;
    if (!t?.core?.invoke) return;
    while (pendingLogs.length > 0) {
      const m = pendingLogs.shift();
      t.core.invoke("log_js_error", { message: m }).catch(() => {});
    }
  };
  const reportJsError = (tag, err) => {
    try {
      const text = String(err?.stack || err?.message || err || "");
      if (text.includes("ResizeObserver loop") || text.includes("AbortError")) return;
      const msg = `[${new Date().toISOString()}] ${tag}: ${text}`;
      pendingLogs.push(msg);
      flushLogs();
    } catch {}
  };
  // Remove noisy debug timer flush after first check; keep lightweight error hook
  // (No telemetry is ever sent externally.)
  window.addEventListener("error", (e) => {
    // Ignore harmless React hydration notice #418 from removed telemetry scripts
    if (String(e.message || "").includes("Minified React error #418")) return;
    reportJsError("window.error", `${e.message} @ ${e.filename}:${e.lineno}:${e.colno} ${e.error?.stack || ""}`);
  });
  window.addEventListener("unhandledrejection", (e) => {
    reportJsError("unhandledrejection", e.reason);
  });
  // Keep console.error lightweight — do NOT spam IPC/disk writes on routine mod polling messages
  const origConsoleError = console.error.bind(console);
  console.error = (...args) => {
    const first = String(args[0] || "");
    if (first.includes("Error getting track meta: Player element not found")) return;
    return origConsoleError(...args);
  };
  // Prevent mockServiceWorker registration errors on custom protocol
  if (navigator.serviceWorker) {
    const origRegister = navigator.serviceWorker.register.bind(navigator.serviceWorker);
    navigator.serviceWorker.register = function (scriptURL, options) {
      if (String(scriptURL).includes("mockServiceWorker")) {
        return Promise.resolve(null);
      }
      return origRegister(scriptURL, options).catch(() => null);
    };
  }

  // CORS-free transparent fetch bridge for Yandex / PulseSync / Last.fm / LRCLib APIs
  // NEVER touches http://ipc.localhost or http://tauri.localhost!
  const CORS_PROXY_HOSTS = [
    ".yandex.net",
    ".yandex.ru",
    ".yandex.by",
    ".yandex.kz",
    ".yandex.com",
    "pulsesync.dev",
    "audioscrobbler.com",
    "last.fm",
    "lrclib.net",
  ];
  const needsCorsProxy = (url) => {
    if (!url || typeof url !== "string") return false;
    if (!url.startsWith("http://") && !url.startsWith("https://")) return false;
    try {
      const u = new URL(url);
      if (u.hostname === "tauri.localhost" || u.hostname === "ipc.localhost") return false;
      if (u.hostname === "localhost" || u.hostname === "127.0.0.1") return false;
      return CORS_PROXY_HOSTS.some((h) => u.hostname === h || u.hostname.endsWith(h));
    } catch {
      return false;
    }
  };
  const textEncoder = new TextEncoder();
  const textDecoder = new TextDecoder("utf-8");
  const extractHeaders = (h) => {
    const out = {};
    if (!h) return out;
    if (h instanceof Headers) {
      h.forEach((v, k) => (out[k] = v));
    } else if (Array.isArray(h)) {
      for (const [k, v] of h) out[k] = String(v);
    } else if (typeof h === "object") {
      for (const [k, v] of Object.entries(h)) out[k] = String(v);
    }
    return out;
  };
  const encodeBodyBytes = async (body) => {
    if (body == null) return null;
    if (typeof body === "string") return Array.from(textEncoder.encode(body));
    if (body instanceof ArrayBuffer) return Array.from(new Uint8Array(body));
    if (ArrayBuffer.isView(body)) return Array.from(new Uint8Array(body.buffer, body.byteOffset, body.byteLength));
    if (body instanceof URLSearchParams) return Array.from(textEncoder.encode(body.toString()));
    if (body instanceof Blob) return Array.from(new Uint8Array(await body.arrayBuffer()));
    return Array.from(textEncoder.encode(String(body)));
  };
  // Decode zero-base64 binary packet from Rust `http_fetch`: [u32_le metaLen][JSON meta][raw body bytes]
  const decodeFetchPacket = (buf) => {
    const view = buf instanceof ArrayBuffer ? new Uint8Array(buf) : ArrayBuffer.isView(buf) ? new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength) : null;
    if (!view || view.byteLength < 4) return null;
    const dv = new DataView(view.buffer, view.byteOffset, view.byteLength);
    const metaLen = dv.getUint32(0, true);
    if (4 + metaLen > view.byteLength) return null;
    const meta = JSON.parse(textDecoder.decode(view.subarray(4, 4 + metaLen)));
    const body = view.subarray(4 + metaLen);
    return { ...meta, body };
  };

  const origFetch = window.fetch;
  if (typeof origFetch === "function") {
    window.fetch = async function (input, init) {
      const url = typeof input === "string" ? input : input instanceof URL ? input.href : input?.url || "";
      if (isBlockedTelemetry(url)) {
        return new Response("", { status: 204 });
      }
      if (isDeadModUrl(url)) {
        return new Response("{}", {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      if (needsCorsProxy(url) && window.__TAURI__?.core?.invoke) {
        try {
          const method = (init?.method || (typeof input === "object" && input?.method) || "GET").toUpperCase();
          const hdrs = {
            ...extractHeaders(typeof input === "object" ? input?.headers : null),
            ...extractHeaders(init?.headers),
          };
          const rawBody = init?.body !== undefined ? init.body : (typeof input === "object" && input instanceof Request && method !== "GET" && method !== "HEAD" ? await input.clone().arrayBuffer() : null);
          const bodyBytes = await encodeBodyBytes(rawBody);
          const rawResp = await window.__TAURI__.core.invoke("http_fetch", {
            url,
            method,
            headers: hdrs,
            bodyBytes,
          });
          const res = decodeFetchPacket(rawResp);
          if (res && typeof res.status === "number") {
            const noBody = res.status === 204 || res.status === 205 || res.status === 304 || method === "HEAD";
            return new Response(noBody ? null : res.body, {
              status: res.status,
              statusText: res.statusText || "",
              headers: res.headers || {},
            });
          }
        } catch (err) {
          reportJsError("http_fetch(" + url + ")", err);
        }
      }
      return origFetch.apply(this, arguments);
    };
  }

  // Also proxy cross-origin XMLHttpRequest (used by axios in mod plugins like PlusUnlocker!)
  // NEVER touches http://ipc.localhost or http://tauri.localhost!
  const OrigXHR = window.XMLHttpRequest;
  if (typeof OrigXHR === "function") {
    const origOpen = OrigXHR.prototype.open;
    const origSetHeader = OrigXHR.prototype.setRequestHeader;
    const origSend = OrigXHR.prototype.send;

    OrigXHR.prototype.open = function (method, url, asyncFlag) {
      this.__ymMethod = String(method || "GET").toUpperCase();
      this.__ymUrl = typeof url === "string" ? url : String(url || "");
      this.__ymAsync = asyncFlag !== false;
      this.__ymHeaders = {};
      return origOpen.apply(this, arguments);
    };

    OrigXHR.prototype.setRequestHeader = function (name, value) {
      if (this.__ymHeaders && name) {
        this.__ymHeaders[String(name)] = String(value);
      }
      return origSetHeader.apply(this, arguments);
    };

    OrigXHR.prototype.send = function (body) {
      const url = this.__ymUrl || "";
      if (isBlockedTelemetry(url) || isDeadModUrl(url)) {
        const fakeText = isDeadModUrl(url) ? "{}" : "";
        const fakeStatus = isDeadModUrl(url) ? 200 : 204;
        setTimeout(() => {
          Object.defineProperty(this, "readyState", { value: 4, configurable: true });
          Object.defineProperty(this, "status", { value: fakeStatus, configurable: true });
          Object.defineProperty(this, "responseText", { value: fakeText, configurable: true });
          Object.defineProperty(this, "response", { value: fakeText, configurable: true });
          this.dispatchEvent(new Event("readystatechange"));
          this.dispatchEvent(new Event("load"));
          this.dispatchEvent(new Event("loadend"));
        }, 0);
        return;
      }

      if (this.__ymAsync && needsCorsProxy(url) && window.__TAURI__?.core?.invoke) {
        const self = this;
        const method = this.__ymMethod || "GET";
        const hdrs = this.__ymHeaders || {};
        (async () => {
          try {
            const bodyBytes = await encodeBodyBytes(body);
            const rawResp = await window.__TAURI__.core.invoke("http_fetch", {
              url,
              method,
              headers: hdrs,
              bodyBytes,
            });
            const res = decodeFetchPacket(rawResp);
            if (!res || typeof res.status !== "number") throw new Error("Empty http_fetch response");
            const bytes = res.body;
            const text = textDecoder.decode(bytes);
            const rt = self.responseType || "";
            const responseVal =
              rt === "arraybuffer" ? bytes.buffer :
              rt === "blob" ? new Blob([bytes], { type: res.headers?.["content-type"] || "" }) :
              rt === "json" ? (() => { try { return JSON.parse(text); } catch { return null; } })() :
              text;
            const rawHdrs = Object.entries(res.headers || {})
              .map(([k, v]) => `${k}: ${v}`)
              .join("\r\n");

            Object.defineProperty(self, "readyState", { value: 4, configurable: true });
            Object.defineProperty(self, "status", { value: res.status, configurable: true });
            Object.defineProperty(self, "statusText", { value: res.statusText || "", configurable: true });
            Object.defineProperty(self, "responseURL", { value: res.url || url, configurable: true });
            Object.defineProperty(self, "response", { value: responseVal, configurable: true });
            if (rt === "" || rt === "text") {
              Object.defineProperty(self, "responseText", { value: text, configurable: true });
            }
            self.getAllResponseHeaders = () => rawHdrs;
            self.getResponseHeader = (k) => res.headers?.[String(k || "").toLowerCase()] ?? null;
            self.dispatchEvent(new Event("readystatechange"));
            self.dispatchEvent(new Event("load"));
            self.dispatchEvent(new Event("loadend"));
          } catch (err) {
            Object.defineProperty(self, "readyState", { value: 4, configurable: true });
            Object.defineProperty(self, "status", { value: 0, configurable: true });
            self.dispatchEvent(new Event("readystatechange"));
            self.dispatchEvent(new Event("error"));
            self.dispatchEvent(new Event("loadend"));
          }
        })();
        return;
      }

      return origSend.apply(this, arguments);
    };
  }
  if (navigator.sendBeacon) {
    const origBeacon = navigator.sendBeacon.bind(navigator);
    navigator.sendBeacon = (url, data) => {
      if (isBlockedTelemetry(String(url))) return true;
      return origBeacon(url, data);
    };
  }

  // ------------------------------------------------------------------
  // 1. Tauri IPC helpers
  // ------------------------------------------------------------------
  const tauri = () => window.__TAURI__;
  const invoke = (cmd, args) => {
    const t = tauri();
    if (!t?.core?.invoke) return Promise.resolve(null);
    return t.core.invoke(cmd, args || {}).catch((err) => {
      console.debug("[by:Maryf] invoke error:", cmd, err);
      return null;
    });
  };
  const listen = (event, cb) => {
    const t = tauri();
    if (!t?.event?.listen) return Promise.resolve(() => {});
    return t.event.listen(event, (ev) => cb(ev.payload)).catch(() => () => {});
  };

  // ------------------------------------------------------------------
  // 2. Local mirror of config & modStorage (sync reads for YM + mod)
  // ------------------------------------------------------------------
  const localCache = {
    config: {
      version: "1.3.1",
      isDevtoolsEnabled: false,
      sendAnonymizedMetrics: false,
      enableAutoUpdates: false,
      enableYnisonRemoteControl: true,
      ynisonInterceptPlayback: false,
      displayMaxFps: 60,
      defaultMusicExperimentOverrides: {
        WebNextPromoVeryBestRecommendations: "off",
        WebNextYnisonActivityInterception: "on",
        WebNextEnableVibeRepeatControl: "on",
        WebNextUseWaveQueue: "on",
        WebNextInsertAlbumPlaylistIntoContext: "on",
        WebNextCustomThumb: "on",
        WebNextWaveScreenWordsInWave: "on",
        WebNextNewWaveTabFeedbackForm: "on",
        WebNextNewWaveTabRedesign: "on",
      },
      modSettings: {
        discordRPC: {
          enable: true,
          applicationIDForRPC: "1586406871038693419",
          showButtons: true,
          showAuthorButton: true,
          showGitHubButton: true,
          showSmallIcon: true,
          showAlbum: true,
          showVersion: true,
          afkTimeout: 1,
          reconnectInterval: 15,
        },
        window: {
          toTray: true,
          autoStartup: false,
          minimizedStart: false,
          preventDisplaySleep: false,
          hidePulseSyncVersionInTitleBar: true,
        },
        globalShortcuts: { enable: true },
        playerBarEnhancement: {
          showCodecInsteadOfQualityMark: true,
          alwaysShowTimestamps: false,
          changeDislikeButtonPos: true,
          disablePerTrackColors: false,
          alwaysWideBar: false,
          playButtonType: "yellow",
        },
        vibeAnimationEnhancement: {
          maxFPS: 45,
          vibeIntensityCoefficient: 1.0,
          useDynamicEnergy: true,
          smoothDynamicEnergy: false,
          smoothDynamicEnergyCoefficient: 0.2,
          playVibeOnAnyEntity: true,
          useVibeWidgetColors: false,
          disableRendering: false,
          enableEndlessMusic: true,
        },
        scrobblers: { lastfm: { enable: true } },
        downloader: { useDefaultPath: false, defaultPath: "", useMP3: false },
      },
    },
    modStorage: {},
    autostart: false,
  };

  function getDot(obj, path) {
    if (!path) return obj;
    const parts = String(path).split(".");
    let cur = obj;
    for (const p of parts) {
      if (cur == null || typeof cur !== "object") return undefined;
      cur = cur[p];
    }
    return cur;
  }

  function setDot(obj, path, value) {
    const parts = String(path).split(".");
    let cur = obj;
    for (let i = 0; i < parts.length - 1; i++) {
      const k = parts[i];
      if (!cur[k] || typeof cur[k] !== "object") cur[k] = {};
      cur = cur[k];
    }
    cur[parts[parts.length - 1]] = value;
  }

  // Hydrate cache immediately from Rust
  const syncReady = invoke("get_config_snapshot").then((snap) => {
    if (snap && snap.config) {
      localCache.config = snap.config;
      if (snap.modStorage) localCache.modStorage = snap.modStorage;
      localCache.autostart = Boolean(snap.autostart);
      // Sync DEVICE_INFO uuid/device_id & real app version from persistent Rust store
      if (snap.modVersion) window.MARYF_VERSION = String(snap.modVersion);
      if (snap.config.uuid) window.DEVICE_INFO.uuid = String(snap.config.uuid);
      if (snap.config.deviceId) window.DEVICE_INFO.device_id = String(snap.config.deviceId);
      // Mirror modStorage to window event subscribers
      Object.entries(localCache.modStorage).forEach(([k, v]) => {
        emitLocal("yandexMusicMod.storageValueUpdated", k, v);
      });
    }
  });

  // ------------------------------------------------------------------
  // 3. In-page EventEmitter for desktopEvents / mod events
  // ------------------------------------------------------------------
  const listeners = new Map();
  let lastMpState = null;
  let lastMpSettings = null;
  function onLocal(channel, fn) {
    if (!listeners.has(channel)) listeners.set(channel, new Set());
    listeners.get(channel).add(fn);
    // Replay cached miniplayer payloads immediately if events arrived before React subscribed
    if (channel === "MINIPLAYER_PLAYER_STATE" && lastMpState) {
      queueMicrotask(() => {
        try {
          fn({ sender: null }, lastMpState);
        } catch {}
      });
    }
    if (channel === "MINIPLAYER_SETTINGS_STATE" && lastMpSettings) {
      queueMicrotask(() => {
        try {
          fn({ sender: null }, lastMpSettings);
        } catch {}
      });
    }
    return () => listeners.get(channel)?.delete(fn);
  }
  function offLocal(channel, fn) {
    listeners.get(channel)?.delete(fn);
  }
  function emitLocal(channel, ...args) {
    const set = listeners.get(channel);
    if (!set) return;
    set.forEach((fn) => {
      try {
        fn({ sender: null }, ...args);
      } catch (e) {
        console.debug("[by:Maryf] listener error:", channel, e);
      }
    });
  }

  // Subscribe to Rust events
  listen("native-store-update", (payload) => {
    if (payload && payload.key) {
      setDot(localCache.config, payload.key, payload.value);
      emitLocal("NATIVE_STORE_UPDATE", payload.key, payload.value);
    }
  });

  listen("mod-storage-update", (payload) => {
    if (payload && payload.key !== undefined) {
      localCache.modStorage[payload.key] = payload.value;
      emitLocal("yandexMusicMod.storageValueUpdated", payload.key, payload.value);
    }
  });

  listen("tray-player-action", (action) => {
    if (!dispatchMiniPlayerButton(action)) {
      emitLocal("PLAYER_ACTION", action);
    }
  });

  // Lightweight bounded image cache for avatars & track covers (zero redundant downloads)
  const warmedImages = new Set();
  function warmImageUrl(url) {
    if (!url || typeof url !== "string" || !url.startsWith("https://")) return;
    if (warmedImages.has(url)) return;
    if (warmedImages.size >= 60) {
      const first = warmedImages.values().next().value;
      warmedImages.delete(first);
    }
    warmedImages.add(url);
    if ("caches" in window) {
      caches.open("ym-maryf-img-v1").then((c) => {
        c.match(url).then((hit) => {
          if (!hit) c.add(url).catch(() => {});
        });
      }).catch(() => {});
    }
  }

  listen("miniplayer-state", (info) => {
    if (info && typeof info === "object") {
      lastMpState = info;
      const raw = info.track?.coverUri || info.track?.imageUrl;
      if (raw) warmImageUrl((raw.startsWith("http") ? raw : "https://" + raw).replace(/%%/g, "400x400"));
    }
    emitLocal("PLAYER_STATE", info);
    emitLocal("MINIPLAYER_PLAYER_STATE", info);
  });

  listen("miniplayer-settings", (settings) => {
    if (settings && typeof settings === "object") lastMpSettings = settings;
    emitLocal("MINIPLAYER_SETTINGS_STATE", settings);
  });

  // Single authoritative miniplayer action dispatcher (ZERO double-firing, works on BOTH
  // classic PLAYERBAR_DESKTOP and new VibePlayerBar_root layouts!)
  function dispatchMiniPlayerButton(action) {
    const scope =
      document.querySelector('[data-test-id="PLAYERBAR_DESKTOP"]') ||
      document.querySelector('[class*="VibePlayerBar_root"]') ||
      document;
    let btn = null;
    switch (action) {
      case "TOGGLE_PLAY":
      case "play":
      case "pause":
        btn =
          scope.querySelector('button[data-test-id="PAUSE_BUTTON"]') ||
          scope.querySelector('button[data-test-id="PLAY_BUTTON"]') ||
          document.querySelector('button[data-test-id="PAUSE_BUTTON"], button[data-test-id="PLAY_BUTTON"]');
        break;
      case "PLAY":
        btn =
          scope.querySelector('button[data-test-id="PLAY_BUTTON"]') ||
          document.querySelector('button[data-test-id="PLAY_BUTTON"]');
        break;
      case "PAUSE":
        btn =
          scope.querySelector('button[data-test-id="PAUSE_BUTTON"]') ||
          document.querySelector('button[data-test-id="PAUSE_BUTTON"]');
        break;
      case "MOVE_FORWARD":
      case "next":
        btn =
          scope.querySelector('button[data-test-id="NEXT_TRACK_BUTTON"]') ||
          document.querySelector('button[data-test-id="NEXT_TRACK_BUTTON"]');
        break;
      case "MOVE_BACKWARD":
      case "prev":
        btn =
          scope.querySelector('button[data-test-id="PREVIOUS_TRACK_BUTTON"]') ||
          document.querySelector('button[data-test-id="PREVIOUS_TRACK_BUTTON"]');
        break;
      case "TOGGLE_LIKE":
      case "like":
        btn =
          scope.querySelector('button[data-test-id="LIKE_BUTTON"]') ||
          document.querySelector('button[data-test-id="LIKE_BUTTON"]');
        break;
      case "TOGGLE_DISLIKE":
      case "dislike":
        btn =
          scope.querySelector('button[data-test-id="DISLIKE_BUTTON"]') ||
          document.querySelector('button[data-test-id="DISLIKE_BUTTON"]');
        break;
      case "TOGGLE_SHUFFLE":
      case "shuffle":
        btn =
          scope.querySelector('button[data-test-id="SHUFFLE_BUTTON"]') ||
          document.querySelector('button[data-test-id="SHUFFLE_BUTTON"]');
        break;
      case "TOGGLE_REPEAT":
      case "repeat":
        btn =
          scope.querySelector('button[data-test-id^="REPEAT_BUTTON"]') ||
          document.querySelector('button[data-test-id^="REPEAT_BUTTON"]');
        break;
      default:
        return false;
    }
    if (btn && !btn.disabled) {
      btn.click();
      return true;
    }
    return false;
  }

  listen("miniplayer-action", (payload) => {
    const action = payload && typeof payload === "object" && "action" in payload ? payload.action : payload;
    const value = payload && typeof payload === "object" && "value" in payload ? payload.value : undefined;
    if (action === "SET_VOLUME" && value !== undefined) {
      emitLocal("yandexMusicMod.miniPlayerVolume", value);
      emitLocal("PLAYER_ACTION", "SET_VOLUME", value);
      return;
    }
    if (action === "SET_PROGRESS" && value !== undefined) {
      emitLocal("yandexMusicMod.miniPlayerSeek", value);
      emitLocal("PLAYER_ACTION", "SET_PROGRESS", value);
      return;
    }
    // Click the real visible UI button once (handles both classic & new wave layouts cleanly);
    // fall back to PLAYER_ACTION only if the DOM button isn't mounted (e.g. shuffle/repeat on wave tab).
    if (!dispatchMiniPlayerButton(action)) {
      emitLocal("PLAYER_ACTION", action, value);
    }
  });

  listen("miniplayer-volume", (vol) => {
    emitLocal("yandexMusicMod.miniPlayerVolume", vol);
  });

  listen("miniplayer-seek", (pos) => {
    emitLocal("yandexMusicMod.miniPlayerSeek", pos);
  });

  listen("miniplayer-closed", () => {
    emitLocal("yandexMusicMod.miniPlayerClosed");
  });

  // ------------------------------------------------------------------
  // 4. Smart WebGL Wave Pause + Watchdog (prevents freeze after long idle/sleep!)
  //    Pauses animation ONLY when window is occluded, minimized, hidden in tray,
  //    or under a fullscreen app; auto-recovers if WebGL context stalls/resets.
  // ------------------------------------------------------------------
  let animPaused = false;
  window.__MARYF_ANIM_PAUSED__ = false;
  const vibeWorkers = new Set();
  const workerLastPong = new WeakMap();
  const OrigWorker = window.Worker;
  if (typeof OrigWorker === "function") {
    const WrappedWorker = function (scriptURL, options) {
      const w = new OrigWorker(scriptURL, options);
      try {
        w.addEventListener("message", (ev) => {
          const d = ev?.data;
          if (!d) return;
          if (d.type === "vibe-animation-worker-pong") {
            workerLastPong.set(w, Date.now());
            const p = d.payload || {};
            if (!animPaused && p.enabled && !p.lost && (!p.active || !p.visible)) {
              try {
                w.postMessage({ type: "vibe-animation-worker-visibility", payload: true });
                w.postMessage({ type: "vibe-animation-worker-enable" });
              } catch {}
            } else if (!animPaused && p.lost) {
              // Nudge Yandex Music layout so it rebuilds a fresh OffscreenCanvas/worker cleanly
              window.dispatchEvent(new Event("resize"));
            }
          }
        });
        const origPost = w.postMessage.bind(w);
        w.postMessage = function (msg, transfer) {
          if (msg && msg.type === "vibe-animation-worker-init" && !vibeWorkers.has(w)) {
            vibeWorkers.add(w);
            workerLastPong.set(w, Date.now());
            const origTerm = w.terminate.bind(w);
            w.terminate = function () {
              vibeWorkers.delete(w);
              return origTerm();
            };
            if (animPaused) {
              origPost(msg, transfer);
              try { origPost({ type: "vibe-animation-worker-visibility", payload: false }); } catch {}
              return;
            }
          }
          return origPost(msg, transfer);
        };
      } catch {}
      return w;
    };
    WrappedWorker.prototype = OrigWorker.prototype;
    window.Worker = WrappedWorker;
  }
  const origRAF = window.requestAnimationFrame.bind(window);
  const pausedRafQueue = new Map();
  let nextPausedRafId = 1;
  let watchdogTimer = null;
  window.requestAnimationFrame = function (cb) {
    if (animPaused) {
      const pid = nextPausedRafId++;
      const tid = setTimeout(() => {
        pausedRafQueue.delete(pid);
        try { cb(performance.now()); } catch {}
      }, 450);
      pausedRafQueue.set(pid, { tid, cb });
      return pid;
    }
    return origRAF(cb);
  };
  const wakeAndVerifyWorkers = () => {
    vibeWorkers.forEach((w) => {
      try { w.postMessage({ type: "vibe-animation-worker-visibility", payload: true }); } catch {}
    });
    if (watchdogTimer) clearTimeout(watchdogTimer);
    watchdogTimer = setTimeout(() => {
      watchdogTimer = null;
      if (animPaused) return;
      vibeWorkers.forEach((w) => {
        const sentAt = Date.now();
        try { w.postMessage({ type: "vibe-animation-worker-ping" }); } catch {}
        setTimeout(() => {
          if (animPaused) return;
          if ((workerLastPong.get(w) || 0) < sentAt) {
            try {
              w.postMessage({ type: "vibe-animation-worker-visibility", payload: true });
              w.postMessage({ type: "vibe-animation-worker-enable" });
            } catch {}
          }
        }, 650);
      });
    }, 250);
  };
  const setAnimActive = (active) => {
    const nextPaused = !active;
    if (nextPaused === animPaused) {
      if (active) wakeAndVerifyWorkers();
      return;
    }
    animPaused = nextPaused;
    window.__MARYF_ANIM_PAUSED__ = nextPaused;
    if (active) {
      if (pausedRafQueue.size > 0) {
        pausedRafQueue.forEach(({ tid, cb }) => {
          clearTimeout(tid);
          origRAF(cb);
        });
        pausedRafQueue.clear();
      }
      wakeAndVerifyWorkers();
    } else {
      if (watchdogTimer) {
        clearTimeout(watchdogTimer);
        watchdogTimer = null;
      }
      vibeWorkers.forEach((w) => {
        try { w.postMessage({ type: "vibe-animation-worker-visibility", payload: false }); } catch {}
      });
    }
  };
  listen("window-animation-active", (active) => setAnimActive(Boolean(active)));
  listen("window-visibility-changed", (visible) => setAnimActive(Boolean(visible)));
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden && !animPaused) wakeAndVerifyWorkers();
  });
  window.__MARYF_VIBE_WORKERS__ = vibeWorkers;

  // ------------------------------------------------------------------
  // 5. Expose YM & Mod globals expected by frontend/ & yandexMusicMod
  // ------------------------------------------------------------------
  const modSettings = () => localCache.config.modSettings || {};

  window.IS_PREMIUM_USER = () => Promise.resolve(false);
  window.HIDE_PULSESYNC_VERSION_IN_TITLEBAR = () => true;
  window.IS_DEVTOOLS_ENABLED = false;
  window.DISPLAY_MAX_FPS = 60;
  window.ENABLE_YNISON_REMOTE_CONTROL = Boolean(localCache.config.enableYnisonRemoteControl ?? true);
  window.YNISON_INTERCEPT_PLAYBACK = Boolean(localCache.config.ynisonInterceptPlayback ?? false);
  window.GLOBAL_SHORTCUTS = Boolean(modSettings().globalShortcuts?.enable ?? true);
  window.MARYF_VERSION = "1.3.1";
  window.VERSION = "5.97.3";
  window.PULSE_VERSION = "1.3.1 by:Maryf";
  window.HOST_VERSION = "5.97.3";
  window.BRANCH = "maryf";
  window.PLATFORM = "win32";
  window.ENABLED_ADDONS = async () => [];
  // Persistent fallback IDs (overridden immediately once Rust config snapshot resolves)
  const fallbackUuid = (() => {
    try {
      let id = localStorage.getItem("__ym_maryf_uuid");
      if (!id) {
        id = crypto.randomUUID ? crypto.randomUUID() : "00000000-0000-4000-8000-000000000001";
        localStorage.setItem("__ym_maryf_uuid", id);
      }
      return id;
    } catch {
      return "00000000-0000-4000-8000-000000000001";
    }
  })();
  window.DEVICE_HOSTNAME = "DESKTOP-MARYF";
  window.DEVICE_INFO = {
    manufacturer: "",
    model: "",
    uuid: fallbackUuid,
    os: "win32",
    os_version: "",
    device_id: fallbackUuid,
    clid: 0,
  };
  window.PLAYER_ACTIONS = {
    PLAY: "PLAY",
    PAUSE: "PAUSE",
    TOGGLE_PLAY: "TOGGLE_PLAY",
    MOVE_FORWARD: "MOVE_FORWARD",
    MOVE_BACKWARD: "MOVE_BACKWARD",
    TOGGLE_LIKE: "TOGGLE_LIKE",
    LIKE: "LIKE",
    LIKE_NONE: "LIKE_NONE",
    TOGGLE_DISLIKE: "TOGGLE_DISLIKE",
    DISLIKE: "DISLIKE",
    DISLIKE_NONE: "DISLIKE_NONE",
    TOGGLE_REPEAT: "TOGGLE_REPEAT",
    REPEAT_NONE: "REPEAT_NONE",
    REPEAT_CONTEXT: "REPEAT_CONTEXT",
    REPEAT_ONE: "REPEAT_ONE",
    TOGGLE_SHUFFLE: "TOGGLE_SHUFFLE",
    SHUFFLE: "SHUFFLE",
    SHUFFLE_NONE: "SHUFFLE_NONE",
    SET_VOLUME: "SET_VOLUME",
    SET_PROGRESS: "SET_PROGRESS",
  };

  window.SHOW_CODEC_INSTEAD_OF_QUALITY_MARK = () =>
    Boolean(modSettings().playerBarEnhancement?.showCodecInsteadOfQualityMark ?? true);
  window.VIBE_ANIMATION_INTENSITY_COEFFICIENT = () =>
    modSettings().vibeAnimationEnhancement?.vibeIntensityCoefficient ?? 1.3;
  window.VIBE_ANIMATION_MAX_FPS = () =>
    modSettings().vibeAnimationEnhancement?.maxFPS ?? 60;
  window.VIBE_ANIMATION_USE_DYNAMIC_ENERGY = () =>
    modSettings().vibeAnimationEnhancement?.useDynamicEnergy ?? true;
  window.VIBE_ANIMATION_SMOOTH_DYNAMIC_ENERGY = () =>
    modSettings().vibeAnimationEnhancement?.smoothDynamicEnergy ?? false;
  window.VIBE_ANIMATION_SMOOTH_DYNAMIC_ENERGY_COEFFICIENT = () =>
    modSettings().vibeAnimationEnhancement?.smoothDynamicEnergyCoefficient ?? 0.2;
  // Original Yandex Music frontend typo alias (missing 'I')
  window.VIBE_ANIMATION_SMOOTH_DYNAMIC_ENERGY_COEFFICENT =
    window.VIBE_ANIMATION_SMOOTH_DYNAMIC_ENERGY_COEFFICIENT;
  window.VIBE_ANIMATION_PLAY_ON_ANY_ENTITY = () =>
    modSettings().vibeAnimationEnhancement?.playVibeOnAnyEntity ?? true;
  window.VIBE_ANIMATION_USE_VIBE_WIDGET_COLORS = () =>
    modSettings().vibeAnimationEnhancement?.useVibeWidgetColors ?? false;
  window.VIBE_ANIMATION_DISABLE_RENDERING = () =>
    modSettings().vibeAnimationEnhancement?.disableRendering ?? false;
  window.ALWAYS_SHOW_PLAYER_TIMESTAMPS = () =>
    modSettings().playerBarEnhancement?.alwaysShowTimestamps ?? false;
  window.CHANGE_DISLIKE_BUTTON_POS = () =>
    modSettings().playerBarEnhancement?.changeDislikeButtonPos ?? true;
  window.DISABLE_PER_TRACK_COLORS = () =>
    modSettings().playerBarEnhancement?.disablePerTrackColors ?? false;
  window.ALWAYS_WIDE_BAR = () =>
    modSettings().playerBarEnhancement?.alwaysWideBar ?? false;
  window.DEFAULT_MUSIC_EXPERIMENT_OVERRIDES = () => {
    const base = { ...(localCache.config.defaultMusicExperimentOverrides || {}) };
    const classic = Boolean(modSettings().vibeAnimationEnhancement?.classicWaveLayout);
    base.WebNextNewWaveTabRedesign = classic ? "off" : "on";
    return base;
  };
  window.ENABLE_ENDLESS_MUSIC = () =>
    modSettings().vibeAnimationEnhancement?.enableEndlessMusic ?? true;

  window.ALLOWED_URLS = {
    get: () => invoke("get_allowed_urls"),
  };

  const isMiniPlayerWindow = location.pathname.includes("miniplayer-ui");

  // desktopEvents bridge
  window.desktopEvents = {
    send(channel, ...args) {
      switch (channel) {
        case "WINDOW_MINIMIZE":
          return isMiniPlayerWindow ? invoke("close_miniplayer") : invoke("window_action", { action: "minimize" });
        case "WINDOW_MAXIMIZE":
          return isMiniPlayerWindow ? undefined : invoke("window_action", { action: "maximize" });
        case "WINDOW_CLOSE":
          return isMiniPlayerWindow ? invoke("close_miniplayer") : invoke("window_action", { action: "close" });
        case "APPLICATION_RESTART":
          return invoke("window_action", { action: "restart" });
        case "PLAYER_STATE": {
          const rawPayload = args[0] || {};
          if (rawPayload && rawPayload.track && rawPayload.track.title) {
            window.__MARYF_LAST_TRACK__ = rawPayload.track;
          }
          if (window.__MARYF_PRELOADING__) {
            return invoke("player_state_update", {
              payload: { ...rawPayload, isPlaying: false, status: "paused" },
            });
          }
          return invoke("player_state_update", { payload: rawPayload });
        }
        case "YNISON_STATE":
          if (modSettings().discordRPC?.fromYnison) {
            return invoke("player_state_update", { payload: args[0] || {} });
          }
          return;
        case "APPLICATION_READY":
          return;
        case "TOGGLE_MINIPLAYER":
          return invoke("toggle_miniplayer");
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
                lastMpState = res.state;
                emitLocal("MINIPLAYER_PLAYER_STATE", res.state);
              }
              if (res.settings) {
                lastMpSettings = res.settings;
                emitLocal("MINIPLAYER_SETTINGS_STATE", res.settings);
              }
            });
          hydrate();
          setTimeout(() => {
            const root = document.getElementById("root");
            if (!root || !root.firstElementChild) hydrate();
          }, 300);
          setTimeout(() => {
            const root = document.getElementById("root");
            if (!root || !root.firstElementChild) hydrate();
          }, 900);
          return;
        }
        case "autoStartupStatus":
          return invoke("set_autostart", { enabled: Boolean(args[0]), minimized: false });
        default:
          return;
      }
    },
    on: onLocal,
    off: offLocal,
    emit: emitLocal,
    invoke(channel, ...args) {
      switch (channel) {
        case "NATIVE_STORE_GET":
          return invoke("store_get", { key: String(args[0] || "") });
        case "NATIVE_STORE_SET":
          setDot(localCache.config, args[0], args[1]);
          return invoke("store_set", { key: String(args[0] || ""), value: args[1] });
        case "GET_CORS":
          return invoke("get_allowed_urls");
        case "GET_PASSPORT_LOGIN":
          return invoke("get_yandex_cookie", { name: "yandex_login" });
        case "GET_YANDEX_UID":
          return invoke("get_yandex_cookie", { name: "yandexuid" });
        case "PULSESYNC_SETTINGS_SNAPSHOT":
          return Promise.resolve(localCache.config.modSettings || {});
        case "openConfigFile":
          return invoke("open_config_file");
        default:
          return Promise.resolve(null);
      }
    },
  };

  window.nativeSettings = {
    get: (key) => getDot(localCache.config, key),
    getAsync: (key) => invoke("store_get", { key: String(key || "") }),
    set: (key, value) => {
      setDot(localCache.config, key, value);
      return invoke("store_set", { key: String(key || ""), value });
    },
    setPathWithNativeDialog: async (key) => {
      const dialog = tauri()?.dialog;
      if (!dialog?.open) return null;
      const selected = await dialog.open({ directory: true, multiple: false });
      if (selected && typeof selected === "string") {
        setDot(localCache.config, key, selected);
        await invoke("store_set", { key: String(key), value: selected });
        return selected;
      }
      return null;
    },
  };

  window.globalShortcutsControl = { setRecordingState: () => {} };

  window.scrobble = {
    login: () => invoke("lastfm_login"),
    logout: () => invoke("lastfm_logout"),
    lastfmLogin: () => invoke("lastfm_login"),
    lastfmLogout: () => invoke("lastfm_logout"),
    lastfmGetUser: () => invoke("lastfm_get_user"),
    lastfmGetResnet: (limit) => invoke("lastfm_get_recent", { limit }),
  };

  window.zoomControl = {
    zoomIn: async () => {
      const cur = (await invoke("get_zoom")) || 1.0;
      return invoke("set_zoom", { zoom: Math.min(2.0, +(cur + 0.1).toFixed(2)) });
    },
    zoomOut: async () => {
      const cur = (await invoke("get_zoom")) || 1.0;
      return invoke("set_zoom", { zoom: Math.max(0.5, +(cur - 0.1).toFixed(2)) });
    },
    resetZoom: () => invoke("set_zoom", { zoom: 1.0 }),
    getZoomLevel: () => invoke("get_zoom"),
    setZoomLevel: (z) => invoke("set_zoom", { zoom: Number(z) || 1.0 }),
  };

  window.autoStartupStatus = (enabled) =>
    invoke("set_autostart", { enabled: Boolean(enabled), minimized: false });
  window.openConfigFile = () => invoke("open_config_file");
  window.playlistLinkImporter = {
    prefetchTrack: async () => null,
    importTrack: async () => null,
    onTrackImported: () => () => {},
  };

  // Worker loader: MUST return UTF-8 JS source string (matches Electron preload.js)
  // because YM calls: new Blob([window.getWorker("vibeAnimation")], { type: "application/javascript" })
  const loadedWorkers = new Map();
  window.getWorker = (name) => {
    const safeName = String(name || "").replace(/[^a-zA-Z0-9_-]/g, "");
    if (!loadedWorkers.has(safeName)) {
      try {
        const xhr = new XMLHttpRequest();
        xhr.open("GET", `/workers/${safeName}.js`, false);
        xhr.send(null);
        if (xhr.status >= 200 && xhr.status < 300 && xhr.responseText) {
          loadedWorkers.set(safeName, xhr.responseText);
        } else {
          loadedWorkers.set(safeName, "");
        }
      } catch (e) {
        reportJsError("getWorker(" + safeName + ")", e);
        loadedWorkers.set(safeName, "");
      }
    }
    return loadedWorkers.get(safeName);
  };

  // Mod settings bridges
  function makeModSettingsBridge(storeKey) {
    return {
      get: () => getDot(localCache.config, "modSettings." + storeKey) ?? null,
      set: (value) => {
        if (value && typeof value === "object") {
          Object.keys(value).forEach((k) => {
            const full = "modSettings." + storeKey + "." + k;
            setDot(localCache.config, full, value[k]);
            invoke("store_set", { key: full, value: value[k] });
          });
        } else {
          const full = "modSettings." + storeKey;
          setDot(localCache.config, full, value);
          invoke("store_set", { key: full, value });
        }
      },
    };
  }
  window.modVibeSettings = makeModSettingsBridge("vibeAnimationEnhancement");
  window.modPlayerSettings = makeModSettingsBridge("playerBarEnhancement");
  window.modSystemSettings = {
    get: () => ({
      enableHardwareAcceleration: true,
      preventDisplaySleep: Boolean(modSettings().window?.preventDisplaySleep ?? false),
      tryEnableSurroundAudio: Boolean(localCache.config.modSettings?.enableSurroundAudioCompatibility ?? false),
      autoStartup: localCache.autostart,
      minimizedStart: Boolean(modSettings().window?.minimizedStart ?? false),
    }),
    set: (value) => {
      if (!value) return;
      if (value.preventDisplaySleep !== undefined)
        invoke("store_set", { key: "modSettings.window.preventDisplaySleep", value: value.preventDisplaySleep });
      if (value.autoStartup !== undefined)
        invoke("set_autostart", {
          enabled: Boolean(value.autoStartup),
          minimized: Boolean(value.minimizedStart ?? modSettings().window?.minimizedStart),
        });
      if (value.minimizedStart !== undefined)
        invoke("store_set", { key: "modSettings.window.minimizedStart", value: value.minimizedStart });
    },
  };

  // Full yandexMusicMod bridge
  window.yandexMusicMod = {
    getStorageValue: async (key) => {
      await syncReady;
      const v = localCache.modStorage[key];
      return v !== undefined ? v : invoke("mod_storage_get", { key });
    },
    setStorageValue: (key, value) => {
      localCache.modStorage[key] = value;
      if (key === "discordRPC/enabled") setDot(localCache.config, "modSettings.discordRPC.enable", Boolean(value));
      if (key === "discordRPC/showAuthorButton") setDot(localCache.config, "modSettings.discordRPC.showAuthorButton", Boolean(value));
      if (key === "discordRPC/showGitHubButton") setDot(localCache.config, "modSettings.discordRPC.showGitHubButton", Boolean(value));
      if (key === "discordRPC/showModButton") setDot(localCache.config, "modSettings.discordRPC.showButtons", Boolean(value));
      invoke("mod_storage_set", { key, value });
    },
    onStorageChanged: (cb) => onLocal("yandexMusicMod.storageValueUpdated", (_e, k, v) => cb(k, v)),
    downloadTrack: (downloadInfo, trackMeta, customDownloadPath, downloadCover) =>
      invoke("download_track", {
        downloadInfo,
        trackMeta,
        customDownloadPath: customDownloadPath || null,
        downloadCover: downloadCover !== false,
      }),
    openDownloadDirectory: () => invoke("open_download_directory"),
    selectDownloadFolder: async () => {
      const dialog = tauri()?.dialog;
      if (!dialog?.open) return null;
      const selected = await dialog.open({ directory: true, multiple: false });
      return typeof selected === "string" ? selected : null;
    },
    openFolder: (folderPath) => invoke("open_folder", { path: folderPath }),
    setAutoStart: (enabled, minimized) =>
      invoke("set_autostart", { enabled: Boolean(enabled), minimized: Boolean(minimized) }),
    getAutoStartStatus: () => invoke("get_autostart_status"),
    openMiniPlayer: (trackInfo) => invoke("open_miniplayer", { trackInfo: trackInfo || null }),
    updateMiniPlayer: (trackInfo) => invoke("update_miniplayer", { trackInfo }),
    closeMiniPlayer: () => invoke("close_miniplayer"),
    miniPlayerAction: (action) => invoke("miniplayer_action", { action }),
    onMiniPlayerAction: (cb) => onLocal("yandexMusicMod.miniPlayerAction", (_e, a) => cb(a)),
    onGlobalMediaKey: (cb) => onLocal("PLAYER_ACTION", (_e, a) => cb(a)),
    onMiniPlayerVolume: (cb) => onLocal("yandexMusicMod.miniPlayerVolume", (_e, v) => cb(v)),
    onMiniPlayerSeek: (cb) => onLocal("yandexMusicMod.miniPlayerSeek", (_e, p) => cb(p)),
    onMiniPlayerClosed: (cb) => onLocal("yandexMusicMod.miniPlayerClosed", () => cb()),
    setMiniPlayerAlwaysOnTop: (enabled) =>
      invoke("set_miniplayer_always_on_top", { enabled: Boolean(enabled) }),
    selectFontFile: async () => {
      const dialog = tauri()?.dialog;
      if (!dialog?.open) return null;
      const selected = await dialog.open({
        multiple: false,
        filters: [{ name: "Шрифты", extensions: ["ttf", "otf", "woff", "woff2"] }],
      });
      return typeof selected === "string" ? selected : null;
    },
    loadCustomFont: async () => ({ success: false }),
  };

  // ------------------------------------------------------------------
  // 6. Frameless titlebar dragging + branding ("Яндекс Музыка by:Maryf")
  // ------------------------------------------------------------------
  function installTitlebarDrag() {
    document.addEventListener("mousedown", (e) => {
      if (e.button !== 0) return;
      const bar = e.target.closest?.('[class*="TitleBar_root"], [class*="TitleBar_dragArea"], header.TitleBar, .titlebar-drag');
      if (!bar) return;
      // Ignore clicks on buttons/links/inputs inside the titlebar
      if (e.target.closest?.("button, a, input, select, [role='button']")) return;
      const appWin = tauri()?.window?.getCurrentWindow?.();
      if (appWin?.startDragging) {
        if (e.detail === 2) {
          invoke("window_action", { action: "maximize" });
        } else {
          appWin.startDragging().catch(() => {});
        }
      }
    });
  }

  function applyBranding() {
    const BRAND = "Яндекс Музыка by:Maryf";
    if (document.title !== BRAND) {
      document.title = BRAND;
    }
    if (!window.__MARYF_TITLE_OBS__ && document.head) {
      const obs = new MutationObserver(() => {
        if (document.title !== BRAND) {
          document.title = BRAND;
        }
      });
      // Lightweight: watch direct children of <head> (catches Next.js <title> swaps without subtree spam!)
      obs.observe(document.head, { childList: true });
      const titleEl = document.head.querySelector("title");
      if (titleEl) {
        obs.observe(titleEl, { childList: true, characterData: true });
      }
      window.__MARYF_TITLE_OBS__ = obs;
    }
  }

  // ------------------------------------------------------------------
  // 7. Non-blocking GitHub Auto-Update Card (graphite + #ff7600 accent)
  //    - "Скачать": downloads YMbyMar.exe, replaces current binary, refreshes Desktop shortcut, relaunches
  //    - "Позже": snoozes auto-popup for exactly 48 hours (2 суток), then shows again
  // ------------------------------------------------------------------
  const TOAST_ID = "maryf-update-toast";
  const STYLE_ID = "maryf-update-toast-style";
  const SNOOZE_KEY = "maryf_update_snooze_until";
  const SNOOZE_MS = 48 * 60 * 60 * 1000;

  function injectToastStyles() {
    if (document.getElementById(STYLE_ID)) return;
    const style = document.createElement("style");
    style.id = STYLE_ID;
    style.textContent = `
      #${TOAST_ID} {
        position: fixed;
        inset-block-end: 88px;
        inset-inline-end: 20px;
        z-index: 99999;
        width: min(384px, calc(100vw - 32px));
        background: rgba(23, 23, 26, 0.94);
        border: 1px solid rgba(255, 255, 255, 0.09);
        border-radius: 16px;
        box-shadow: 0 18px 44px rgba(0, 0, 0, 0.52), 0 2px 10px rgba(0, 0, 0, 0.28);
        padding: 16px 18px;
        color: #f4f4f5;
        font-family: var(--ym-font-text, "YSText", system-ui, -apple-system, sans-serif);
        font-size: 13.5px;
        line-height: 1.45;
        display: flex;
        flex-direction: column;
        gap: 12px;
        opacity: 0;
        transform: translateY(12px);
        transition: opacity 0.2s ease-out, transform 0.2s ease-out;
        backdrop-filter: blur(16px);
        -webkit-backdrop-filter: blur(16px);
        pointer-events: auto;
      }
      #${TOAST_ID}.maryf-visible {
        opacity: 1;
        transform: translateY(0);
      }
      #${TOAST_ID} .maryf-toast-header {
        display: flex;
        align-items: flex-start;
        justify-content: space-between;
        gap: 12px;
      }
      #${TOAST_ID} .maryf-toast-heading {
        display: flex;
        align-items: center;
        gap: 8px;
        margin: 0;
        font-weight: 600;
        font-size: 14px;
        color: #ffffff;
        letter-spacing: -0.01em;
      }
      #${TOAST_ID} .maryf-dot {
        width: 8px;
        height: 8px;
        border-radius: 50%;
        background: #ff7600;
        flex-shrink: 0;
      }
      #${TOAST_ID} .maryf-toast-sub {
        font-size: 12px;
        color: rgba(255, 255, 255, 0.56);
        margin: 3px 0 0 16px;
        font-variant-numeric: tabular-nums;
      }
      #${TOAST_ID} .maryf-toast-close {
        background: transparent;
        border: none;
        color: rgba(255, 255, 255, 0.48);
        width: 28px;
        height: 28px;
        border-radius: 8px;
        cursor: pointer;
        display: inline-flex;
        align-items: center;
        justify-content: center;
        padding: 0;
        font-size: 18px;
        line-height: 1;
        transition: background-color 0.15s ease, color 0.15s ease;
        flex-shrink: 0;
      }
      #${TOAST_ID} .maryf-toast-close:hover {
        background: rgba(255, 255, 255, 0.08);
        color: #ffffff;
      }
      #${TOAST_ID} .maryf-toast-notes {
        max-height: 132px;
        overflow-y: auto;
        padding: 10px 12px;
        border-radius: 10px;
        background: rgba(255, 255, 255, 0.04);
        border: 1px solid rgba(255, 255, 255, 0.06);
        display: flex;
        flex-direction: column;
        gap: 4px;
        font-size: 12.5px;
        color: rgba(255, 255, 255, 0.78);
        scrollbar-width: thin;
      }
      #${TOAST_ID} .maryf-toast-note-line {
        margin: 0;
        word-break: break-word;
      }
      #${TOAST_ID} .maryf-toast-note-head {
        margin: 4px 0 0 0;
        font-size: 12px;
        font-weight: 600;
        color: rgba(255, 255, 255, 0.92);
      }
      #${TOAST_ID} .maryf-progress-wrap {
        display: flex;
        flex-direction: column;
        gap: 6px;
      }
      #${TOAST_ID} .maryf-progress-label {
        margin: 0;
        font-size: 12px;
        color: rgba(255, 255, 255, 0.72);
        font-variant-numeric: tabular-nums;
      }
      #${TOAST_ID} .maryf-progress-track {
        width: 100%;
        height: 6px;
        border-radius: 999px;
        background: rgba(255, 255, 255, 0.08);
        overflow: hidden;
      }
      #${TOAST_ID} .maryf-progress-fill {
        height: 100%;
        width: 0%;
        border-radius: 999px;
        background: #ff7600;
        transition: width 0.15s ease-out;
      }
      #${TOAST_ID} .maryf-toast-actions {
        display: flex;
        align-items: center;
        justify-content: flex-end;
        gap: 8px;
      }
      #${TOAST_ID} .maryf-btn-primary {
        background: #ff7600;
        color: #000000;
        border: none;
        border-radius: 10px;
        padding: 8px 16px;
        font-family: inherit;
        font-size: 13px;
        font-weight: 600;
        cursor: pointer;
        transition: background-color 0.15s ease, transform 0.1s ease;
        min-width: 96px;
      }
      #${TOAST_ID} .maryf-btn-primary:hover {
        background: #ff8c26;
      }
      #${TOAST_ID} .maryf-btn-primary:active {
        transform: scale(0.97);
      }
      #${TOAST_ID} .maryf-btn-primary:disabled,
      #${TOAST_ID} .maryf-btn-secondary:disabled {
        opacity: 0.55;
        cursor: default;
      }
      #${TOAST_ID} .maryf-btn-secondary {
        background: rgba(255, 255, 255, 0.07);
        color: rgba(255, 255, 255, 0.88);
        border: 1px solid rgba(255, 255, 255, 0.08);
        border-radius: 10px;
        padding: 8px 14px;
        font-family: inherit;
        font-size: 13px;
        font-weight: 500;
        cursor: pointer;
        transition: background-color 0.15s ease;
      }
      #${TOAST_ID} .maryf-btn-secondary:hover {
        background: rgba(255, 255, 255, 0.12);
      }
    `;
    (document.head || document.documentElement).appendChild(style);
  }

  function dismissToast() {
    const el = document.getElementById(TOAST_ID);
    if (!el) return;
    el.classList.remove("maryf-visible");
    setTimeout(() => el.remove(), 220);
  }

  function isUpdateSnoozed() {
    try {
      const until = Number(localStorage.getItem(SNOOZE_KEY) || "0");
      return Number.isFinite(until) && Date.now() < until;
    } catch {
      return false;
    }
  }

  function snoozeUpdateTwoDays() {
    try {
      localStorage.setItem(SNOOZE_KEY, String(Date.now() + SNOOZE_MS));
    } catch {}
    dismissToast();
  }

  function formatMb(bytes) {
    return (bytes / (1024 * 1024)).toFixed(1);
  }

  let activeUpdateProgressEl = null;

  function showUpdateToast(info, isManual) {
    if (!info) return;
    if (!info.available && !isManual) return;
    if (!isManual && info.available && isUpdateSnoozed()) return;

    const mount = () => {
      injectToastStyles();
      const prev = document.getElementById(TOAST_ID);
      if (prev) prev.remove();

      const toast = document.createElement("div");
      toast.id = TOAST_ID;
      toast.setAttribute("role", "status");

      const header = document.createElement("div");
      header.className = "maryf-toast-header";

      const textWrap = document.createElement("div");
      const heading = document.createElement("p");
      heading.className = "maryf-toast-heading";
      const dot = document.createElement("span");
      dot.className = "maryf-dot";
      const headingText = document.createElement("span");

      const sub = document.createElement("p");
      sub.className = "maryf-toast-sub";

      if (info.available) {
        headingText.textContent = `Новая версия v${info.latestVersion}`;
        const sizeTxt = info.assetSize > 0 ? ` · ${formatMb(info.assetSize)} MB` : "";
        sub.textContent = `Сейчас v${info.currentVersion} → v${info.latestVersion}${sizeTxt}`;
      } else {
        headingText.textContent = "Обновлений нет";
        sub.textContent = `Установлена актуальная версия v${info.currentVersion}`;
      }
      heading.appendChild(dot);
      heading.appendChild(headingText);
      textWrap.appendChild(heading);
      textWrap.appendChild(sub);

      const closeBtn = document.createElement("button");
      closeBtn.className = "maryf-toast-close";
      closeBtn.type = "button";
      closeBtn.setAttribute("aria-label", "Закрыть");
      closeBtn.textContent = "×";
      closeBtn.onclick = dismissToast;

      header.appendChild(textWrap);
      header.appendChild(closeBtn);
      toast.appendChild(header);

      // Safe markdown-lite changelog preview (never uses innerHTML!)
      if (info.available && info.body && typeof info.body === "string") {
        const rawLines = info.body
          .split(/\r?\n/)
          .map((l) => l.trim())
          .filter((l) => l && !l.startsWith("## Что нового"))
          .slice(0, 10);
        if (rawLines.length > 0) {
          const notes = document.createElement("div");
          notes.className = "maryf-toast-notes";
          rawLines.forEach((raw) => {
            const p = document.createElement("p");
            const clean = raw.replace(/\*\*/g, "").replace(/`/g, "");
            if (clean.startsWith("### ")) {
              p.className = "maryf-toast-note-head";
              p.textContent = clean.slice(4);
            } else if (clean.startsWith("- ") || clean.startsWith("* ")) {
              p.className = "maryf-toast-note-line";
              p.textContent = "• " + clean.slice(2);
            } else {
              p.className = "maryf-toast-note-line";
              p.textContent = clean;
            }
            notes.appendChild(p);
          });
          toast.appendChild(notes);
        }
      }

      if (info.available) {
        const progressWrap = document.createElement("div");
        progressWrap.className = "maryf-progress-wrap";
        progressWrap.style.display = "none";
        const progressLabel = document.createElement("p");
        progressLabel.className = "maryf-progress-label";
        const progressTrack = document.createElement("div");
        progressTrack.className = "maryf-progress-track";
        const progressFill = document.createElement("div");
        progressFill.className = "maryf-progress-fill";
        progressTrack.appendChild(progressFill);
        progressWrap.appendChild(progressLabel);
        progressWrap.appendChild(progressTrack);
        toast.appendChild(progressWrap);

        const actions = document.createElement("div");
        actions.className = "maryf-toast-actions";

        const laterBtn = document.createElement("button");
        laterBtn.className = "maryf-btn-secondary";
        laterBtn.type = "button";
        laterBtn.textContent = "Позже";
        laterBtn.title = "Напомнить через 2 суток";
        laterBtn.onclick = snoozeUpdateTwoDays;

        const dlBtn = document.createElement("button");
        dlBtn.className = "maryf-btn-primary";
        dlBtn.type = "button";
        dlBtn.textContent = "Скачать";
        dlBtn.onclick = async () => {
          if (!info.downloadUrl) {
            invoke("open_external", {
              url: info.htmlUrl || "https://github.com/izumimiamuragod-dev/YMbyMar/releases/latest",
            });
            dismissToast();
            return;
          }
          dlBtn.disabled = true;
          laterBtn.disabled = true;
          closeBtn.disabled = true;
          dlBtn.textContent = "Загрузка...";
          progressWrap.style.display = "flex";
          progressLabel.textContent = "Подготовка загрузки...";
          progressFill.style.width = "4%";
          activeUpdateProgressEl = { label: progressLabel, fill: progressFill };
          try {
            await invoke("download_and_install_update", { downloadUrl: info.downloadUrl });
            progressLabel.textContent = "Замена файла и обновление ярлыка...";
            progressFill.style.width = "100%";
          } catch (err) {
            activeUpdateProgressEl = null;
            dlBtn.disabled = false;
            laterBtn.disabled = false;
            closeBtn.disabled = false;
            dlBtn.textContent = "Открыть GitHub";
            progressLabel.textContent = "Ошибка автообновления: " + String(err || "неизвестно");
            dlBtn.onclick = () => {
              invoke("open_external", {
                url: info.htmlUrl || "https://github.com/izumimiamuragod-dev/YMbyMar/releases/latest",
              });
              dismissToast();
            };
          }
        };

        actions.appendChild(laterBtn);
        actions.appendChild(dlBtn);
        toast.appendChild(actions);
      } else {
        setTimeout(dismissToast, 3500);
      }

      document.body.appendChild(toast);
      origRAF(() => toast.classList.add("maryf-visible"));
    };

    if (!isManual && typeof window.requestIdleCallback === "function") {
      window.requestIdleCallback(mount, { timeout: 1500 });
    } else {
      mount();
    }
  }

  listen("maryf:update-progress", (p) => {
    if (!activeUpdateProgressEl || !p) return;
    if (p.stage === "installing") {
      activeUpdateProgressEl.fill.style.width = "100%";
      activeUpdateProgressEl.label.textContent = "Замена YMbyMar.exe, обновление ярлыка и перезапуск...";
    } else {
      const pct = Math.max(0, Math.min(100, Number(p.percent || 0)));
      activeUpdateProgressEl.fill.style.width = pct + "%";
      const dl = p.downloaded ? formatMb(p.downloaded) : "0.0";
      const tot = p.total ? ` / ${formatMb(p.total)} MB` : " MB";
      activeUpdateProgressEl.label.textContent = `Скачивание: ${pct}% · ${dl}${tot}`;
    }
  });

  listen("maryf:update-available", (info) => showUpdateToast(info, false));
  listen("maryf:update-check-result", (info) => showUpdateToast(info, true));

  // Manual debug/test helper (bypasses 48h snooze)
  window.__MARYF_CHECK_UPDATES__ = async () => {
    const info = await invoke("check_updates");
    showUpdateToast(info, true);
    return info;
  };
  window.__MARYF_SHOW_UPDATE_PREVIEW__ = (info) => showUpdateToast(info, true);

  // Init DOM hooks
  function installProfileMenuFallback() {
    const MENU_STYLE_ID = "maryf-profile-menu-style";
    if (!document.getElementById(MENU_STYLE_ID)) {
      const st = document.createElement("style");
      st.id = MENU_STYLE_ID;
      st.textContent = `
        .UserWidget-Dialog.maryf-dialog-active {
          width: 276px !important;
          min-width: 276px !important;
          max-width: calc(100vw - 24px) !important;
          height: auto !important;
          min-height: 290px !important;
          max-height: calc(100vh - 24px) !important;
          overflow: hidden !important;
          border-radius: var(--ym-radius-size-xl, 16px) !important;
        }
        .UserWidget-Dialog.maryf-dialog-active .UserID-CloseButton {
          z-index: 25 !important;
        }
        .UserWidget-Content.maryf-fallback-active {
          width: 276px !important;
          min-width: 276px !important;
          height: auto !important;
          min-height: 290px !important;
          max-height: calc(100vh - 24px) !important;
          overflow-y: auto !important;
          position: relative !important;
        }
        .UserWidget-Content.maryf-fallback-active .UserWidget-Iframe,
        .UserWidget-Content.maryf-fallback-active .UserWidget-Spin {
          display: none !important;
        }
        .maryf-profile-fallback {
          position: relative;
          width: 100%;
          min-height: 330px;
          background: var(--ym-background-color-primary-enabled-popover, #1a1a1a);
          color: var(--ym-controls-color-primary-text-enabled_variant, #ffffff);
          border-radius: inherit;
          padding: 16px;
          display: flex;
          flex-direction: column;
          gap: 4px;
          font-family: var(--ym-font-text, "YSText", system-ui, sans-serif);
          z-index: 10;
          box-sizing: border-box;
        }
        .maryf-profile-head {
          display: flex;
          align-items: center;
          gap: 10px;
          padding: 2px 32px 12px 2px;
          border-bottom: 1px solid var(--ym-outline-color-primary-disabled, rgba(255,255,255,0.08));
          margin-bottom: 6px;
        }
        .maryf-profile-avatar {
          width: 36px;
          height: 36px;
          border-radius: 50%;
          object-fit: cover;
          flex-shrink: 0;
          background: rgba(255,255,255,0.08);
        }
        .maryf-profile-name {
          font-size: 14px;
          font-weight: 600;
          overflow: hidden;
          text-overflow: ellipsis;
          white-space: nowrap;
        }
        .maryf-profile-sub {
          font-size: 11.5px;
          color: var(--ym-controls-color-secondary-text-enabled, rgba(255,255,255,0.55));
        }
        .maryf-profile-item {
          display: flex;
          align-items: center;
          gap: 10px;
          width: 100%;
          padding: 10px 12px;
          border: none;
          border-radius: var(--ym-radius-size-l, 10px);
          background: transparent;
          color: inherit;
          font-family: inherit;
          font-size: 13.5px;
          font-weight: 500;
          text-align: left;
          cursor: pointer;
          transition: background-color 0.14s ease;
        }
        .maryf-profile-item:hover {
          background: var(--ym-controls-color-secondary-default-hovered, rgba(255,255,255,0.09));
        }
        .maryf-profile-item.maryf-danger {
          color: #ff5c5c;
          margin-top: auto;
        }
        .maryf-profile-item.maryf-danger:hover {
          background: rgba(255,92,92,0.12);
        }
        .maryf-profile-sep {
          height: 1px;
          background: var(--ym-outline-color-primary-disabled, rgba(255,255,255,0.08));
          margin: 4px 0;
        }
      `;
      (document.head || document.documentElement).appendChild(st);
    }

    const closePopup = () => {
      document.querySelectorAll(".UserWidget-Dialog_visible .UserID-CloseButton").forEach((b) => b.click());
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    };

    const navigateSpa = (path) => {
      closePopup();
      // 1) Prefer clicking an existing sidebar React link (true zero-reload transition)
      const link = document.querySelector(`a[href="${path}"]`);
      if (link) {
        link.click();
        return;
      }
      // 2) Use Next.js 15 App Router directly (zero page reload, music keeps playing!)
      if (window.next && window.next.router && typeof window.next.router.push === "function") {
        try {
          window.next.router.push(path);
          return;
        } catch {}
      }
      // 3) Fallback only if router isn't ready yet
      window.location.href = path;
    };

    const mountFallback = (container) => {
      if (!container || container.querySelector(".maryf-profile-fallback")) return;
      container.classList.add("maryf-fallback-active");
      const dialog = container.closest(".UserWidget-Dialog");
      if (dialog) dialog.classList.add("maryf-dialog-active");

      const metaEl = document.querySelector('[class*="UserProfile_meta"]');
      const nameEl = metaEl?.querySelector('span, div') || document.querySelector('[class*="UserProfile_name"]');
      const rawName = (nameEl?.textContent || "").replace(/Плюс/gi, "").trim();
      const userName = rawName || "Аккаунт Яндекс";
      const avatarSrc = document.querySelector("img.UserID-Avatar-Image")?.src || "";

      const wrap = document.createElement("div");
      wrap.className = "maryf-profile-fallback";

      const head = document.createElement("div");
      head.className = "maryf-profile-head";
      if (avatarSrc) {
        const img = document.createElement("img");
        img.className = "maryf-profile-avatar";
        img.src = avatarSrc;
        head.appendChild(img);
      }
      const info = document.createElement("div");
      info.style.minWidth = "0";
      const nm = document.createElement("div");
      nm.className = "maryf-profile-name";
      nm.textContent = userName;
      const sb = document.createElement("div");
      sb.className = "maryf-profile-sub";
      sb.textContent = "Яндекс Музыка by:Maryf";
      info.appendChild(nm);
      info.appendChild(sb);
      head.appendChild(info);
      wrap.appendChild(head);

      const addBtn = (label, onClick, isDanger = false, svgPath = "") => {
        const b = document.createElement("button");
        b.type = "button";
        b.className = "maryf-profile-item" + (isDanger ? " maryf-danger" : "");
        if (svgPath) {
          const ic = document.createElementNS("http://www.w3.org/2000/svg", "svg");
          ic.setAttribute("width", "16");
          ic.setAttribute("height", "16");
          ic.setAttribute("viewBox", "0 0 24 24");
          ic.setAttribute("fill", "none");
          ic.setAttribute("stroke", "currentColor");
          ic.setAttribute("stroke-width", "1.8");
          ic.setAttribute("stroke-linecap", "round");
          ic.setAttribute("stroke-linejoin", "round");
          ic.style.flexShrink = "0";
          ic.style.opacity = "0.85";
          ic.innerHTML = svgPath;
          b.appendChild(ic);
        }
        const span = document.createElement("span");
        span.textContent = label;
        b.appendChild(span);
        b.onclick = (e) => {
          e.stopPropagation();
          onClick();
        };
        wrap.appendChild(b);
      };

      addBtn("Настройки", () => navigateSpa("/settings"), false,
        '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.604.852.997 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>');
      addBtn("Коллекция", () => navigateSpa("/collection"), false,
        '<path d="M20.84 4.61a5.5 5.5 0 0 0-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 0 0-7.78 7.78l1.06 1.06L12 21.23l7.78-7.78 1.06-1.06a5.5 5.5 0 0 0 0-7.78z"/>');
      addBtn("Моя волна", () => navigateSpa("/"), false,
        '<circle cx="12" cy="12" r="9"/><polygon points="10 8 16 12 10 16 10 8"/>');
      const sep = document.createElement("div");
      sep.className = "maryf-profile-sep";
      wrap.appendChild(sep);
      addBtn("Проверить обновления", () => {
        closePopup();
        window.__MARYF_CHECK_UPDATES__?.();
      }, false, '<polyline points="23 4 23 10 17 10"/><path d="M20.49 15a9 9 0 1 1-2.12-9.36L23 10"/>');
      addBtn("Папка загрузок", () => {
        closePopup();
        invoke("open_download_directory");
      }, false, '<path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/>');
      addBtn("Выйти из аккаунта", async () => {
        closePopup();
        try {
          localStorage.removeItem("oauth");
          localStorage.removeItem("oauthState");
          document.cookie = "oauth=; path=/; max-age=0";
          document.cookie = "oauthState=; path=/; max-age=0";
        } catch {}
        await invoke("clear_auth_session");
        window.location.href = "/";
      }, true, '<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><polyline points="16 17 21 12 16 7"/><line x1="21" y1="12" x2="9" y2="12"/>');

      container.appendChild(wrap);
    };

    const checkAll = () => {
      document.querySelectorAll(".UserWidget-Content").forEach((box) => {
        if (box.dataset.maryfWatched) return;
        box.dataset.maryfWatched = "1";
        setTimeout(() => {
          const spin = box.querySelector(".UserWidget-Spin");
          if (box.isConnected && (spin || box.classList.contains("UserWidget-Content_loading"))) {
            mountFallback(box);
          }
        }, 200);
      });
    };

    let checkTimer = null;
    let settled = false;
    const obs = new MutationObserver(() => {
      if (checkTimer) return;
      checkTimer = setTimeout(() => {
        checkTimer = null;
        checkAll();
        if (!settled && document.querySelector(".UserWidget-Content[data-maryf-watched='1']")) {
          const spin = document.querySelector(".UserWidget-Content .UserWidget-Spin");
          if (!spin) {
            settled = true;
            obs.disconnect();
          }
        }
      }, 150);
    });
    obs.observe(document.documentElement, { childList: true, subtree: true });
    checkAll();
  }

  // Mini-player UI keeps its own <title> & doesn't need profile fallback,
  // but DOES need frameless window dragging!
  if (location.pathname.includes("miniplayer-ui")) {
    if (document.readyState === "loading") {
      document.addEventListener("DOMContentLoaded", installTitlebarDrag);
    } else {
      installTitlebarDrag();
    }
    return;
  }

  // ------------------------------------------------------------------
  // 8. Unified UI polish for BOTH new & classic "Моя волна" layouts:
  //    - Smooth feathered sticky header blur across all sections (no hard cutoff line)
  //    - Hide Yandex AI sparkle promos, ads, donations, freemium banners,
  //      top-right "Моя волна обновилась" + version badge, and bottom wave text
  //    - Zero text-shadow, static artist name, balanced typography & clean cutout photos
  //      modeled directly on the redesigned interface!
  //    - Classic layout centers wave & moves preset widgets into a crisp horizontal strip
  // ------------------------------------------------------------------
  const WAVE_STYLE_ID = "maryf-wave-polish-style";
  function applyWavePolish() {
    let st = document.getElementById(WAVE_STYLE_ID);
    if (!st) {
      st = document.createElement("style");
      st.id = WAVE_STYLE_ID;
      (document.head || document.documentElement).appendChild(st);
    }
    const classic = Boolean(modSettings().vibeAnimationEnhancement?.classicWaveLayout);
    st.textContent = `
      /* Orange brand logo override inside the app + miniplayer accent */
      :root,
      html,
      body,
      [class*="Theme"],
      [class*="NavbarDesktop_logo"],
      [class*="Navbar_logo"],
      .main {
        --ym-logo-color-primary-variant: #ff7600 !important;
        --ym-logo-color-primary-player: #ff7600 !important;
        --controls-yellow-play-color: #ff7600 !important;
      }

      /* Smooth feathered sticky header blur across ALL sections (no hard horizontal cutoff line!) */
      [class*="InnerHeader_backdrop"],
      [class*="StickyHeader_backdrop"],
      [class*="TextHeader_backdrop"],
      [class*="BrandedPlaylistHeader_backdrop"],
      [class*="PromoLandingHeader_backdrop"] {
        inset-block-end: -22px !important;
        -webkit-backdrop-filter: blur(18px) saturate(140%) !important;
        backdrop-filter: blur(18px) saturate(140%) !important;
        background: linear-gradient(
          to bottom,
          rgba(18, 18, 18, 0.88) 0%,
          rgba(18, 18, 18, 0.56) 44%,
          rgba(18, 18, 18, 0.16) 76%,
          rgba(18, 18, 18, 0) 100%
        ) !important;
        -webkit-mask-image: linear-gradient(
          to bottom,
          #000 0%,
          #000 28%,
          rgba(0, 0, 0, 0.5) 62%,
          rgba(0, 0, 0, 0.12) 86%,
          transparent 100%
        ) !important;
        mask-image: linear-gradient(
          to bottom,
          #000 0%,
          #000 28%,
          rgba(0, 0, 0, 0.5) 62%,
          rgba(0, 0, 0, 0.12) 86%,
          transparent 100%
        ) !important;
        border: none !important;
        box-shadow: none !important;
        pointer-events: none !important;
      }

      /* Hide ALL Yandex AI sparkle promos, ads, donations, freemium banners,
         top-right "Моя волна обновилась" + version badge, and bottom wave description text
         (applies identically to BOTH new & classic wave layouts) */
      [class*="AiBadge_"],
      [class*="WordsCard_badge_"],
      [class*="WordsCard_"],
      [class*="VibePage_words"],
      [class*="VibePage_freemiumBlock"],
      [class*="MainPage_actionsContainerRight"],
      [class*="MainPage_feedbackForm"],
      [class*="DonationButton"],
      [class*="DonationCard"],
      [class*="DonationCarousel"],
      [class*="ArtistDonation"],
      [class*="NotificationAd_"],
      [class*="AdBanner"],
      [class*="PromoBanner"],
      [class*="PlusBanner"],
      [class*="Freemium"] {
        display: none !important;
      }

      /* Shared clean wave typography & artist cutout framing for BOTH new & classic layouts:
         - NO text-shadow anywhere
         - Static artist name (no float/fade/jump animations)
         - Clean balanced size modeled on the redesigned interface
         - Cutout photo cleanly framed underneath artist name without clipping */
      [class*="VibePage_entityMeta"] {
        position: relative !important;
        display: flex !important;
        flex: 1 1 auto !important;
        flex-direction: column !important;
        align-items: center !important;
        justify-content: center !important;
        width: 100% !important;
        min-height: 0 !important;
        height: auto !important;
        text-align: center !important;
        animation: none !important;
        transition: none !important;
        transform: none !important;
        box-sizing: border-box !important;
      }
      [class*="VibePage_textContainer"] {
        display: flex !important;
        flex-direction: column !important;
        align-items: center !important;
        justify-content: center !important;
        width: 100% !important;
        box-sizing: border-box !important;
        text-shadow: none !important;
        animation: none !important;
        transition: none !important;
        transform: none !important;
      }
      [class*="VibePage_textContainer"]:not([class*="VibePage_textContainer_withCover"]) {
        position: relative !important;
        padding-inline: 24px !important;
        padding-block-end: var(--play-button-size, 84px) !important;
        height: auto !important;
      }
      [class*="VibePage_textContainer_withCover"] {
        position: absolute !important;
        inset-block-start: 4px !important;
        inset-inline: 0 !important;
        height: auto !important;
        min-height: 40px !important;
        padding: 0 24px !important;
        z-index: 2 !important;
        justify-content: flex-start !important;
        pointer-events: auto !important;
      }
      [class*="VibePage_entityMeta"] [class*="VibePage_text"]:not([class*="VibePage_textContainer"]),
      [class*="VibePage_entityMeta"] h1,
      [class*="VibePage_entityMeta"] h2 {
        font-family: var(--ym-font-heading, var(--ym-font-text, system-ui, sans-serif)) !important;
        font-size: clamp(28px, 3.6vw, 48px) !important;
        font-weight: 700 !important;
        line-height: 1.1 !important;
        letter-spacing: -0.025em !important;
        text-align: center !important;
        max-width: min(640px, 88%) !important;
        margin: 0 auto !important;
        overflow-wrap: break-word !important;
        text-shadow: none !important;
        filter: none !important;
        -webkit-font-smoothing: antialiased !important;
        transform: none !important;
        animation: none !important;
        transition: none !important;
      }
      [class*="VibePage_textContainer_withCover"] [class*="VibePage_text"],
      [class*="VibePage_textContainer_withCover"] h1,
      [class*="VibePage_textContainer_withCover"] h2,
      [class*="VibePage_textContainer_withCover"] a,
      [class*="VibePage_textContainer_withCover"] span {
        font-size: clamp(22px, 2.8vw, 36px) !important;
        line-height: 1.12 !important;
        letter-spacing: -0.02em !important;
        text-shadow: none !important;
        filter: none !important;
        transform: none !important;
        animation: none !important;
        transition: none !important;
      }
      [class*="VibePage_entityMeta"] a,
      [class*="VibePage_entityMeta"] span {
        text-shadow: none !important;
        animation: none !important;
        transition: none !important;
      }
      [class*="VibeArtistCover_root"] {
        position: absolute !important;
        inset-block-start: 48px !important;
        inset-block-end: 0 !important;
        inset-inline: 0 !important;
        height: auto !important;
        width: 100% !important;
        display: flex !important;
        flex-direction: column !important;
        align-items: center !important;
        justify-content: flex-end !important;
        overflow: hidden !important;
        transform: none !important;
        transition: none !important;
        animation: none !important;
        z-index: 1 !important;
      }
      [class*="VibeArtistCover_root"]:hover,
      [class*="VibeArtistCover_root"]:focus-visible {
        transform: none !important;
      }
      [class*="VibeArtistCover_cover"],
      [class*="VibeArtistCover_root"] img,
      [class*="VibePage_entityMeta"] img {
        max-height: min(100%, 400px) !important;
        max-width: min(82%, 460px) !important;
        width: auto !important;
        height: auto !important;
        aspect-ratio: auto !important;
        object-fit: contain !important;
        object-position: center bottom !important;
        margin: 0 auto !important;
        border-radius: 0 !important;
        -webkit-mask-image: linear-gradient(180deg, #000 0%, #000 78%, transparent 100%) !important;
        mask-image: linear-gradient(180deg, #000 0%, #000 78%, transparent 100%) !important;
        transform: none !important;
        animation: none !important;
        transition: none !important;
      }

      /* Instant zero-flicker fullscreen cover/lyrics blur (0ms lag, 0% CPU — replaces 1500ms polling!) */
      [data-test-id="FULLSCREEN_PLAYER_MODAL"] {
        transition: none !important;
      }
      [data-test-id="FULLSCREEN_PLAYER_MODAL"]:has([data-test-id="SYNC_LYRICS_CONTENT"]) {
        --player-average-color-background: transparent !important;
        backdrop-filter: blur(28px) saturate(135%) !important;
        -webkit-backdrop-filter: blur(28px) saturate(135%) !important;
      }

      /* Kill Yandex's built-in blur on non-active swiper slides across BOTH layouts */
      [class*="VibePage_root"] > section.swiper *,
      [class*="VibePage_wheel"] * {
        filter: none !important;
        -webkit-filter: none !important;
        backdrop-filter: none !important;
        -webkit-backdrop-filter: none !important;
      }

      ${classic ? `
      /* Classic centered "Моя волна" layout — tight, harmonious vertical rhythm:
         "Моя волна" + artist name moderately bigger & lower, cutout photo nestled closer to controls! */
      [class*="VibePage_root_legacy"] {
        display: flex !important;
        justify-content: center !important;
        align-items: stretch !important;
        position: relative !important;
        width: 100% !important;
        height: 100% !important;
        overflow: hidden !important;
        grid-template-columns: none !important;
        grid-template-areas: none !important;
      }
      [class*="VibePage_root_legacy"] [class*="VibePage_meta"] {
        --player-block-height: auto !important;
        --reset-button-height: auto !important;
        width: 100% !important;
        max-width: 860px !important;
        height: 100% !important;
        margin: 0 auto !important;
        padding: 18px 28px 34px 28px !important;
        display: flex !important;
        flex-direction: column !important;
        align-items: center !important;
        justify-content: flex-end !important;
        text-align: center !important;
        position: relative !important;
        z-index: 2 !important;
        box-sizing: border-box !important;
        grid-area: auto !important;
        min-height: 0 !important;
      }
      [class*="VibePage_root_legacy"] [class*="VibePage_vibeAnimation"] {
        left: 50% !important;
        top: 50% !important;
        right: auto !important;
        bottom: auto !important;
        transform: translate(-50%, -50%) !important;
        pointer-events: none !important;
      }
      [class*="VibePage_root_legacy"] [class*="VibePage_context"] {
        flex: 0 0 auto !important;
        margin: auto auto 6px auto !important;
        display: flex !important;
        justify-content: center !important;
        align-items: center !important;
        text-align: center !important;
        width: 100% !important;
        max-width: 520px !important;
        font-size: clamp(16px, 1.8vw, 20px) !important;
        z-index: 4 !important;
      }
      [class*="VibePage_root_legacy"] [class*="VibePage_context"] * {
        font-size: clamp(16px, 1.8vw, 20px) !important;
        line-height: 1.2 !important;
        letter-spacing: -0.01em !important;
      }
      [class*="VibePage_root_legacy"] [class*="VibePage_entityMeta"] {
        flex: 0 0 auto !important;
        justify-content: flex-end !important;
        padding-block-end: 0 !important;
        overflow: visible !important;
      }
      [class*="VibePage_root_legacy"] [class*="VibePage_textContainer"]:not([class*="VibePage_textContainer_withCover"]) {
        justify-content: center !important;
        padding-block-end: 0 !important;
        margin: 0 0 12px 0 !important;
      }
      [class*="VibePage_root_legacy"] [class*="VibePage_textContainer"]:not([class*="VibePage_textContainer_withCover"]) [class*="VibePage_text"],
      [class*="VibePage_root_legacy"] [class*="VibePage_textContainer"]:not([class*="VibePage_textContainer_withCover"]) h1,
      [class*="VibePage_root_legacy"] [class*="VibePage_textContainer"]:not([class*="VibePage_textContainer_withCover"]) h2 {
        font-size: clamp(38px, 5.1vw, 62px) !important;
      }
      [class*="VibePage_root_legacy"] [class*="VibePage_textContainer_withCover"] {
        position: relative !important;
        inset: auto !important;
        margin: 2px auto -16px auto !important;
        min-height: 0 !important;
        z-index: 4 !important;
      }
      [class*="VibePage_root_legacy"] [class*="VibePage_textContainer_withCover"] [class*="VibePage_text"],
      [class*="VibePage_root_legacy"] [class*="VibePage_textContainer_withCover"] h1,
      [class*="VibePage_root_legacy"] [class*="VibePage_textContainer_withCover"] h2,
      [class*="VibePage_root_legacy"] [class*="VibePage_textContainer_withCover"] a,
      [class*="VibePage_root_legacy"] [class*="VibePage_textContainer_withCover"] span {
        font-size: clamp(34px, 4.5vw, 54px) !important;
        line-height: 1.08 !important;
        letter-spacing: -0.025em !important;
        text-shadow: none !important;
      }
      [class*="VibePage_root_legacy"] [class*="VibeArtistCover_root"] {
        position: relative !important;
        inset: auto !important;
        margin: -6px auto -62px auto !important;
        flex: 0 1 auto !important;
        justify-content: flex-end !important;
        align-items: center !important;
        overflow: visible !important;
        z-index: 1 !important;
      }
      [class*="VibePage_root_legacy"] [class*="VibeArtistCover_cover"],
      [class*="VibePage_root_legacy"] [class*="VibeArtistCover_root"] img {
        max-height: min(56vh, 430px) !important;
        max-width: min(86%, 480px) !important;
        -webkit-mask-image: linear-gradient(180deg, #000 0%, #000 72%, transparent 100%) !important;
        mask-image: linear-gradient(180deg, #000 0%, #000 72%, transparent 100%) !important;
      }
      [class*="VibePage_root_legacy"] [class*="VibePage_playerBlock"] {
        position: relative !important;
        flex: 0 0 auto !important;
        margin: 0 auto !important;
        width: 100% !important;
        max-width: 560px !important;
        display: flex !important;
        flex-direction: column !important;
        align-items: center !important;
        justify-content: center !important;
        gap: 10px !important;
        height: auto !important;
        z-index: 5 !important;
      }

      /* Move wave preset widgets to a crisp, unblurred, subtle horizontal strip above the player bar! */
      [class*="VibePage_root_legacy"] > section.swiper,
      [class*="VibePage_root_legacy"] [class*="VibePage_wheel"] {
        position: absolute !important;
        left: 50% !important;
        right: auto !important;
        top: auto !important;
        bottom: 14px !important;
        transform: translateX(-50%) !important;
        width: min(920px, calc(100% - 40px)) !important;
        height: 58px !important;
        overflow-x: auto !important;
        overflow-y: hidden !important;
        z-index: 4 !important;
        grid-area: auto !important;
        opacity: 0.72 !important;
        transition: opacity 0.2s ease !important;
        scrollbar-width: none !important;
        filter: none !important;
        -webkit-mask-image: linear-gradient(to right, transparent 0%, #000 32px, #000 calc(100% - 32px), transparent 100%) !important;
        mask-image: linear-gradient(to right, transparent 0%, #000 32px, #000 calc(100% - 32px), transparent 100%) !important;
      }
      [class*="VibePage_root_legacy"] > section.swiper::-webkit-scrollbar,
      [class*="VibePage_root_legacy"] [class*="VibePage_wheel"]::-webkit-scrollbar {
        display: none !important;
      }
      [class*="VibePage_root_legacy"] > section.swiper:hover,
      [class*="VibePage_root_legacy"] [class*="VibePage_wheel"]:hover {
        opacity: 1 !important;
      }
      [class*="VibePage_root_legacy"] > section.swiper > .swiper-wrapper,
      [class*="VibePage_root_legacy"] [class*="VibePage_wheel"] .swiper-wrapper {
        display: flex !important;
        flex-direction: row !important;
        align-items: center !important;
        gap: 12px !important;
        transform: none !important;
        width: max-content !important;
        height: 100% !important;
        padding-inline: 36px !important;
        transition: none !important;
      }
      [class*="VibePage_root_legacy"] > section.swiper .swiper-slide,
      [class*="VibePage_root_legacy"] [class*="VibePage_wheel"] .swiper-slide {
        width: auto !important;
        min-width: fit-content !important;
        height: 44px !important;
        margin: 0 !important;
        padding: 0 12px !important;
        display: inline-flex !important;
        align-items: center !important;
        gap: 8px !important;
        border-radius: 9999px !important;
        background: rgba(255, 255, 255, 0.08) !important;
        border: 1px solid rgba(255, 255, 255, 0.1) !important;
        flex: 0 0 auto !important;
        opacity: 1 !important;
        transform: none !important;
        cursor: pointer !important;
        transition: background-color 0.15s ease, border-color 0.15s ease !important;
      }
      [class*="VibePage_root_legacy"] > section.swiper .swiper-slide:hover,
      [class*="VibePage_root_legacy"] [class*="VibePage_wheel"] .swiper-slide:hover {
        background: rgba(255, 255, 255, 0.16) !important;
        border-color: rgba(255, 255, 255, 0.22) !important;
      }
      ` : `
      /* Redesigned "Моя волна" layout parity polish:
         Keep generous room above Play button (NO overlap!) & bump artist name slightly! */
      [class*="VibePage_root"]:not([class*="VibePage_root_legacy"]) {
        grid-template-columns: minmax(360px, 4.4fr) 0.25fr 7.35fr !important;
      }
      [class*="VibePage_root"]:not([class*="VibePage_root_legacy"]) [class*="VibePage_meta"] {
        min-height: 0 !important;
        padding-block: 24px 28px !important;
        gap: 10px !important;
        justify-content: center !important;
      }
      [class*="VibePage_root"]:not([class*="VibePage_root_legacy"]) [class*="VibePage_context"] {
        flex: 0 0 auto !important;
        margin: auto auto 6px auto !important;
        min-height: 0 !important;
        height: auto !important;
      }
      [class*="VibePage_root"]:not([class*="VibePage_root_legacy"]) [class*="VibePage_entityMeta"] {
        flex: 0 0 auto !important;
        min-height: 0 !important;
        height: auto !important;
        justify-content: center !important;
        margin-bottom: 16px !important;
      }
      /* Reserve room for the absolute-positioned AlbumCover_playButton (104px) floating up from playerBlock */
      [class*="VibePage_root"]:not([class*="VibePage_root_legacy"]) [class*="VibePage_textContainer"]:not([class*="VibePage_textContainer_withCover"]) {
        padding-block-end: 128px !important;
      }
      [class*="VibePage_root"]:not([class*="VibePage_root_legacy"]) [class*="VibePage_entityMeta"] [class*="VibePage_text"]:not([class*="VibePage_textContainer"]),
      [class*="VibePage_root"]:not([class*="VibePage_root_legacy"]) [class*="VibePage_entityMeta"] h1,
      [class*="VibePage_root"]:not([class*="VibePage_root_legacy"]) [class*="VibePage_entityMeta"] h2 {
        font-size: clamp(32px, 4.1vw, 54px) !important;
      }
      [class*="VibePage_root"]:not([class*="VibePage_root_legacy"]) [class*="VibePage_textContainer_withCover"] [class*="VibePage_text"],
      [class*="VibePage_root"]:not([class*="VibePage_root_legacy"]) [class*="VibePage_textContainer_withCover"] h1,
      [class*="VibePage_root"]:not([class*="VibePage_root_legacy"]) [class*="VibePage_textContainer_withCover"] h2,
      [class*="VibePage_root"]:not([class*="VibePage_root_legacy"]) [class*="VibePage_textContainer_withCover"] a,
      [class*="VibePage_root"]:not([class*="VibePage_root_legacy"]) [class*="VibePage_textContainer_withCover"] span {
        font-size: clamp(26px, 3.2vw, 42px) !important;
      }
      [class*="VibePage_root"]:not([class*="VibePage_root_legacy"]) [class*="VibePage_playerBlock"] {
        position: relative !important;
        z-index: 4 !important;
        margin-top: 8px !important;
        margin-bottom: auto !important;
      }
      [class*="VibePage_root"]:not([class*="VibePage_root_legacy"]) [class*="VibePage_wheel"] {
        scrollbar-width: none !important;
        padding-inline-end: 14px !important;
        box-sizing: border-box !important;
      }
      [class*="VibePage_root"]:not([class*="VibePage_root_legacy"]) [class*="VibePage_wheel"] .swiper-slide {
        max-width: 100% !important;
        box-sizing: border-box !important;
      }
      `}
    `;
  }

  // Smooth vertical-wheel -> horizontal scroll for horizontal wave preset strips on BOTH layouts
  function installWaveStripScroll() {
    document.addEventListener(
      "wheel",
      (e) => {
        const strip = e.target.closest?.(
          '[class*="VibePage_root_legacy"] > section.swiper, ' +
          '[class*="VibePage_root"] > section.swiper, ' +
          '[class*="VibePage_wheel"]'
        );
        if (!strip) return;
        if (strip.scrollWidth <= strip.clientWidth + 4) return;
        if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
          e.preventDefault();
          e.stopPropagation();
          strip.scrollLeft += e.deltaY * 1.1;
        }
      },
      { passive: false, capture: true }
    );
  }

  // Auto-preload "Моя волна" ONLY (strictly NO autoplay!) on BOTH classic & redesigned wave layouts.
  // Retries silently until Yandex Music actually hydrates a track (so native "Artist — Title" pill appears on pause!).
  function installWaveAutoPreload() {
    if (window.__MARYF_WAVE_PRELOADED__) return;
    window.__MARYF_WAVE_PRELOADED__ = true;
    const dbg = { clicks: 0, state: "init", path: location.pathname, foundPlay: false, loaded: false };
    window.__MARYF_PRELOAD_DEBUG__ = dbg;

    const isWavePath = () => location.pathname === "/" || location.pathname === "/wave" || location.pathname.startsWith("/wave/");
    const findPlayBtn = () => {
      const direct = document.querySelector(
        '[class*="VibePlayerBar_root"] button[data-test-id="PLAY_BUTTON"], ' +
        '[class*="VibePage_playerBlock"] button[data-test-id="PLAY_BUTTON"], ' +
        'button[data-test-id="PLAY_BUTTON"], ' +
        '[class*="VibePlayerBar_root"] button[aria-label*="Воспроизв"], ' +
        '[class*="VibePlayerBar_root"] button[aria-label*="Play"], ' +
        '[class*="PlayerBar_root"] button[aria-label*="Воспроизв"], ' +
        '[class*="VibePage_playerBlock"] button[aria-label*="Воспроизв"]'
      );
      if (direct && !direct.disabled) return direct;
      // Fallback for redesigned wave UI where the center play button only carries an SVG sprite `#play` icon
      const vibeBtns = document.querySelectorAll('[class*="VibePlayerBar_root"] button, [class*="VibePage_playerBlock"] button');
      for (const b of vibeBtns) {
        if (b.disabled) continue;
        const useEl = b.querySelector("use");
        const href = useEl ? (useEl.getAttribute("xlink:href") || useEl.getAttribute("href") || "") : "";
        if (/play/i.test(href) && !/playlist|replay/i.test(href)) return b;
      }
      return null;
    };
    const findPauseBtn = () => {
      const direct = document.querySelector(
        '[class*="VibePlayerBar_root"] button[data-test-id="PAUSE_BUTTON"], ' +
        '[class*="VibePage_playerBlock"] button[data-test-id="PAUSE_BUTTON"], ' +
        'button[data-test-id="PAUSE_BUTTON"], ' +
        '[class*="VibePlayerBar_root"] button[aria-label*="Пауз"], ' +
        '[class*="VibePlayerBar_root"] button[aria-label*="Pause"], ' +
        '[class*="PlayerBar_root"] button[aria-label*="Пауз"], ' +
        '[class*="VibePage_playerBlock"] button[aria-label*="Пауз"]'
      );
      if (direct) return direct;
      const vibeBtns = document.querySelectorAll('[class*="VibePlayerBar_root"] button, [class*="VibePage_playerBlock"] button');
      for (const b of vibeBtns) {
        const useEl = b.querySelector("use");
        const href = useEl ? (useEl.getAttribute("xlink:href") || useEl.getAttribute("href") || "") : "";
        if (/pause/i.test(href)) return b;
      }
      return null;
    };
    const hasTrackLoaded = () => {
      if (window.__MARYF_LAST_TRACK__?.title) return true;
      const tn = document.querySelector('[class*="VibePlayerBar_trackName"]');
      if (tn && (tn.textContent || "").trim().length > 0) return true;
      const bar = document.querySelector('[class*="VibePlayerBar_root"], [class*="PlayerBar_root"]');
      if (bar) {
        const imgs = bar.querySelectorAll('img[src*="get-music-content"], img[src*="get-music-user-playlist"]');
        if (imgs.length > 0) return true;
      }
      if (typeof window.__getPlayerState === "function") {
        try {
          if (window.__getPlayerState()?.data?.trackMeta?.title) return true;
        } catch {}
      }
      return false;
    };

    const muteAll = () => {
      if (typeof window.__MARYF_SILENCE_ALL_MEDIA__ === "function") {
        window.__MARYF_SILENCE_ALL_MEDIA__();
      } else {
        document.querySelectorAll("audio").forEach((a) => { a.muted = true; a.volume = 0; });
      }
    };
    const restoreAll = () => {
      window.__MARYF_PRELOADING__ = false;
      if (typeof window.__MARYF_RESTORE_ALL_MEDIA__ === "function") {
        window.__MARYF_RESTORE_ALL_MEDIA__();
      }
    };
    const forcePauseAll = () => {
      const pb = findPauseBtn();
      if (pb) pb.click();
      emitLocal("PLAYER_ACTION", "PAUSE");
      // Strictly pause ONLY <audio> — NEVER touch <video> (like SplashScreen_video.webm)!
      document.querySelectorAll("audio").forEach((a) => {
        try {
          a.pause();
          if (a.currentTime < 3) a.currentTime = 0;
        } catch {}
      });
    };

    // Keep muting immediately on any <audio> `play` / `playing` event during preload
    const onPlayCapture = (e) => {
      if (window.__MARYF_PRELOADING__ && e.target instanceof HTMLAudioElement) {
        muteAll();
        if (hasTrackLoaded()) {
          try {
            e.target.pause();
            e.target.currentTime = 0;
          } catch {}
        }
      }
    };
    document.addEventListener("play", onPlayCapture, true);
    document.addEventListener("playing", onPlayCapture, true);

    // Cancel silent preload if the user clicks anywhere on the page manually
    let finished = false;
    let clicks = 0;
    const tStart = Date.now();
    const maxClicks = 5;
    const cleanupListeners = () => {
      document.removeEventListener("pointerdown", cancelIfManual, true);
      document.removeEventListener("play", onPlayCapture, true);
      document.removeEventListener("playing", onPlayCapture, true);
    };
    const cancelIfManual = (e) => {
      if (e.isTrusted && !finished) {
        finished = true;
        clearInterval(loop);
        cleanupListeners();
        restoreAll();
      }
    };
    document.addEventListener("pointerdown", cancelIfManual, { capture: true, once: true });

    const finishWithPause = () => {
      if (finished) return;
      finished = true;
      clearInterval(loop);
      muteAll();
      forcePauseAll();
      setTimeout(() => { muteAll(); forcePauseAll(); }, 100);
      setTimeout(() => { muteAll(); forcePauseAll(); }, 300);
      setTimeout(() => { muteAll(); forcePauseAll(); }, 600);
      setTimeout(() => {
        forcePauseAll();
        cleanupListeners();
        restoreAll();
      }, 950);
    };

    let lastClickAt = 0;
    const loop = setInterval(() => {
      if (finished) return;
      dbg.path = location.pathname;
      if (!isWavePath()) {
        finished = true;
        dbg.state = "left-wave";
        clearInterval(loop);
        restoreAll();
        return;
      }
      if (Date.now() - tStart > 16000) {
        finished = true;
        dbg.state = "timeout";
        clearInterval(loop);
        restoreAll();
        return;
      }
      if (window.__MARYF_PRELOADING__) muteAll();

      const loaded = hasTrackLoaded();
      dbg.loaded = loaded;
      const pauseBtn = findPauseBtn();
      if (loaded && pauseBtn) {
        dbg.state = "loaded-and-pausing";
        finishWithPause();
        return;
      }
      if (loaded && !pauseBtn) {
        finished = true;
        dbg.state = "already-loaded-paused";
        clearInterval(loop);
        restoreAll();
        return;
      }

      // Click Play once React/Sonata mounts (wait 1.6s initially, retry every 1.5s if click was swallowed during hydration)
      const now = Date.now();
      const playBtn = findPlayBtn();
      dbg.foundPlay = Boolean(playBtn);
      if (playBtn && !playBtn.disabled && !pauseBtn && clicks < maxClicks && now - lastClickAt >= 1500 && now - tStart >= 1600) {
        clicks++;
        dbg.clicks = clicks;
        dbg.state = "clicking-play";
        lastClickAt = now;
        window.__MARYF_PRELOADING__ = true;
        muteAll();
        playBtn.click();
      }
    }, 150);
  }

  // Safety net: ensure SplashScreen overlay can never stay stuck over the app forever
  setTimeout(() => {
    const splash = document.querySelector('[class*="SplashScreen_root"]');
    if (splash) {
      splash.style.transition = "opacity 0.25s ease";
      splash.style.opacity = "0";
      splash.style.pointerEvents = "none";
      setTimeout(() => splash.remove(), 300);
    }
  }, 4000);

  syncReady.then(applyWavePolish);

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", () => {
      applyBranding();
      installTitlebarDrag();
      installProfileMenuFallback();
      applyWavePolish();
      installWaveStripScroll();
      installWaveAutoPreload();
    });
  } else {
    applyBranding();
    installTitlebarDrag();
    installProfileMenuFallback();
    applyWavePolish();
    installWaveStripScroll();
    installWaveAutoPreload();
  }
})();
