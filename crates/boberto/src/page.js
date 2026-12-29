// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

// The page the engine believes it is in: elements, events, clocks, storage, a canvas, and the CSS
// animations and particles it relies on. Only what boberto.js uses. `$` is the native side.
(() => {
  'use strict';
  const G = globalThis;
  let now = 0;

  // -- Clocks ------------------------------------------------------------------------------------
  let nextId = 1;
  const timers = new Map();
  let frames = new Map();
  const later = (fn, ms, every) => {
    const id = nextId++;
    timers.set(id, { fn, at: now + Math.max(0, +ms || 0), every: every ? Math.max(4, +ms || 0) : 0 });
    return id;
  };
  G.setTimeout = (fn, ms) => later(fn, ms, false);
  G.setInterval = (fn, ms) => later(fn, ms, true);
  G.clearTimeout = G.clearInterval = (id) => { timers.delete(id); };
  G.requestAnimationFrame = (fn) => { const id = nextId++; frames.set(id, fn); return id; };
  G.cancelAnimationFrame = (id) => { frames.delete(id); };
  G.performance = { now: () => now };
  G.console = { log() {}, warn() {}, error(...a) { $.log(a.map(String).join(' ')); } };

  // -- Events ------------------------------------------------------------------------------------
  class Event {
    constructor(type, op) { Object.assign(this, op); this.type = type; }
    preventDefault() {}
    stopPropagation() { this.stopped = true; }
  }
  G.Event = Event;
  G.CustomEvent = class CustomEvent extends Event {
    constructor(type, op) { super(type, op); this.detail = op && op.detail; }
  };
  class Target {
    addEventListener(type, fn, op) {
      const o = typeof op === 'object' && op ? op : { capture: !!op };
      const l = { type, fn, capture: !!o.capture, once: !!o.once };
      (this._on ||= []).push(l);
      if (o.signal) o.signal._then.push(() => { this._on = this._on.filter((x) => x !== l); });
    }
    removeEventListener(type, fn) { this._on = (this._on || []).filter((l) => l.type !== type || l.fn !== fn); }
    _fire(e) {
      for (const l of (this._on || []).slice()) {
        if (l.type !== e.type) continue;
        if (l.once) this._on = this._on.filter((x) => x !== l);
        e.currentTarget = this;
        try { l.fn.call(this, e); } catch (err) { $.log(String(err) + (err && err.stack || '')); }
      }
    }
    dispatchEvent(e) {
      e.target ||= this;
      const way = [];
      for (let t = this; t; t = t.parentNode) way.push(t);
      if (way.at(-1) !== document && way.at(-1) === document.documentElement) way.push(document);
      for (const t of way) { if (e.stopped) break; t._fire(e); }
      return true;
    }
  }
  G.AbortController = class {
    constructor() { this.signal = { _then: [], aborted: false }; }
    abort() { this.signal.aborted = true; this.signal._then.splice(0).forEach((f) => f()); }
  };

  // -- Elements ----------------------------------------------------------------------------------
  const camel = (s) => s.replace(/-([a-z])/g, (_, c) => c.toUpperCase());
  const kebab = (s) => s.replace(/[A-Z]/g, (c) => '-' + c.toLowerCase());
  class Style {
    setProperty(k, v) { this[k] = String(v); }
    getPropertyValue(k) { return this[k] ?? ''; }
    removeProperty(k) { delete this[k]; }
  }
  class Classes {
    constructor(el) { this.el = el; this.since = new Map(); }
    add(...l) { for (const c of l) if (!this.since.has(c)) this.since.set(c, now); }
    remove(...l) { for (const c of l) this.since.delete(c); }
    contains(c) { return this.since.has(c); }
    toggle(c, on = !this.since.has(c)) { on ? this.add(c) : this.remove(c); return on; }
  }
  // `:scope > .a > .b`, `[attr]`, `[attr="v"]`, `.a`, `#id`, `tag`.
  const one = (el, s) => {
    for (const [, k, v] of s.matchAll(/\[([\w-]+)(?:=["']?([^"'\]]*)["']?)?\]/g))
      if (!el.hasAttribute(k) || (v !== undefined && el.getAttribute(k) !== v)) return false;
    s = s.replace(/\[[^\]]*\]/g, '');
    for (const [, kind, name] of s.matchAll(/([.#]?)([\w-]+)/g)) {
      if (kind === '.' ? !el.classList.contains(name)
        : kind === '#' ? el.id !== name : el.localName !== name) return false;
    }
    return true;
  };
  class Element extends Target {
    constructor(tag) {
      super();
      this.localName = tag; this.tagName = tag.toUpperCase();
      this.childNodes = []; this.parentNode = null; this.id = '';
      this.style = new Style(); this.classList = new Classes(this); this._a = new Map();
      this.textContent = ''; this.innerHTML = '';
      this._w = 0; this._h = 0; this.offsetLeft = 0; this.offsetTop = 0;
      this.dataset = new Proxy({}, {
        get: (_, k) => (typeof k === 'string' ? this.getAttribute('data-' + kebab(k)) ?? undefined : undefined),
        set: (_, k, v) => { this.setAttribute('data-' + kebab(k), v); return true; },
      });
    }
    get className() { return [...this.classList.since.keys()].join(' '); }
    set className(v) { this.classList.since.clear(); this.classList.add(...String(v).split(/\s+/).filter(Boolean)); }
    get children() { return this.childNodes; }
    get firstChild() { return this.childNodes[0] || null; }
    get parentElement() { return this.parentNode; }
    get isConnected() { let t = this; while (t.parentNode) t = t.parentNode; return t === document.documentElement; }
    get clientWidth() { return this._w; }
    get clientHeight() { return this._h; }
    get offsetWidth() { return this._w; }
    get offsetHeight() { return this._h; }
    get offsetParent() { return this.parentNode; }
    getAttribute(k) { return this._a.has(k) ? this._a.get(k) : null; }
    setAttribute(k, v) { this._a.set(k, String(v)); }
    hasAttribute(k) { return this._a.has(k); }
    removeAttribute(k) { this._a.delete(k); }
    toggleAttribute(k, on = !this._a.has(k)) { on ? this._a.set(k, '') : this._a.delete(k); return on; }
    appendChild(c) { return this.insertBefore(c, null); }
    append(...l) { l.forEach((c) => this.appendChild(c)); }
    insertBefore(c, before) {
      c.remove();
      const i = before ? this.childNodes.indexOf(before) : -1;
      i < 0 ? this.childNodes.push(c) : this.childNodes.splice(i, 0, c);
      c.parentNode = this;
      return c;
    }
    removeChild(c) { c.remove(); return c; }
    remove() {
      if (!this.parentNode) return;
      this.parentNode.childNodes = this.parentNode.childNodes.filter((c) => c !== this);
      this.parentNode = null;
    }
    contains(el) { for (let t = el; t; t = t.parentNode) if (t === this) return true; return false; }
    closest(s) { for (let t = this; t instanceof Element; t = t.parentNode) if (one(t, s)) return t; return null; }
    querySelector(s) {
      if (s.startsWith(':scope >')) {
        let at = [this];
        for (const part of s.split('>').slice(1).flatMap((p) => p.trim())) {
          const [direct, deep] = part.split(/\s+/);
          at = at.flatMap((e) => e.childNodes.filter((c) => one(c, direct)));
          if (deep) at = at.map((e) => e.querySelector(deep)).filter(Boolean);
        }
        return at[0] || null;
      }
      for (const c of this.childNodes) {
        if (one(c, s)) return c;
        const in_ = c.querySelector(s);
        if (in_) return in_;
      }
      return null;
    }
    getClientRects() { return this.isConnected ? [this.getBoundingClientRect()] : []; }
    getBoundingClientRect() {
      const width = parseFloat(this.style.width) || this._w, height = parseFloat(this.style.height) || this._h;
      return { left: 0, top: 0, right: width, bottom: height, width, height };
    }
    focus() {}
  }

  // -- Canvas ------------------------------------------------------------------------------------
  const KEPT = ['fillStyle', 'strokeStyle', 'lineWidth', 'lineCap', 'lineJoin', 'lineDashOffset', 'miterLimit',
    'globalAlpha', 'globalCompositeOperation', 'shadowBlur', 'shadowColor', 'imageSmoothingEnabled', '_dash'];
  class Gradient {
    constructor(kind, n) { this.kind = kind; this.n = n; this.at = []; this.colors = []; }
    addColorStop(at, color) { this.at.push(at); this.colors.push(String(color)); }
  }
  G.Path2D = class Path2D { constructor(d) { this.d = d; } };
  const TAU = Math.PI * 2;
  class Context {
    constructor(canvas) { this.canvas = canvas; this._saved = []; this._reset(); }
    _reset() {
      this.fillStyle = this.strokeStyle = '#000000'; this.lineWidth = 1; this.lineCap = 'butt'; this.lineJoin = 'miter';
      this.lineDashOffset = 0; this.miterLimit = 10; this.globalAlpha = 1; this.globalCompositeOperation = 'source-over';
      this.shadowBlur = 0; this.shadowColor = 'transparent'; this.imageSmoothingEnabled = true; this._dash = [];
      this._saved.length = 0;
    }
    get _n() { return this.canvas._pixels(); }
    save() { this._saved.push(KEPT.map((k) => this[k])); $.save(this._n); }
    restore() {
      const s = this._saved.pop();
      if (s) { KEPT.forEach((k, i) => { this[k] = s[i]; }); $.restore(this._n); }
    }
    translate(x, y) { $.multiply(this._n, 1, 0, 0, 1, x, y); }
    scale(x, y) { $.multiply(this._n, x, 0, 0, y, 0, 0); }
    rotate(a) { const c = Math.cos(a), s = Math.sin(a); $.multiply(this._n, c, s, -s, c, 0, 0); }
    transform(a, b, c, d, e, f) { $.multiply(this._n, a, b, c, d, e, f); }
    setTransform(a, b, c, d, e, f) {
      if (typeof a === 'object') ({ a, b, c, d, e, f } = a);
      $.setTransform(this._n, a, b, c, d, e, f);
    }
    resetTransform() { this.setTransform(1, 0, 0, 1, 0, 0); }
    getTransform() { const [a, b, c, d, e, f] = $.getTransform(this._n); return { a, b, c, d, e, f }; }
    beginPath() { $.begin(this._n); }
    closePath() { $.close(this._n); }
    moveTo(x, y) { $.move(this._n, x, y); }
    lineTo(x, y) { $.line(this._n, x, y); }
    quadraticCurveTo(a, b, x, y) { $.quad(this._n, a, b, x, y); }
    bezierCurveTo(a, b, c, d, x, y) { $.cubic(this._n, a, b, c, d, x, y); }
    arc(x, y, r, a, b, back) { $.ellipse(this._n, [x, y, r, r, 0, a, b], !!back); }
    ellipse(x, y, rx, ry, turn, a, b, back) { $.ellipse(this._n, [x, y, rx, ry, turn, a, b], !!back); }
    arcTo(a, b, c, d, r) { $.arcTo(this._n, a, b, c, d, r); }
    rect(x, y, w, h) { $.rect(this._n, x, y, w, h); }
    roundRect(x, y, w, h, r) {
      r = Math.max(0, Math.min(Array.isArray(r) ? r[0] : r || 0, w / 2, h / 2));
      this.moveTo(x + r, y);
      this.arcTo(x + w, y, x + w, y + h, r); this.arcTo(x + w, y + h, x, y + h, r);
      this.arcTo(x, y + h, x, y, r); this.arcTo(x, y, x + w, y, r); this.closePath();
    }
    setLineDash(l) { this._dash = Array.from(l); }
    getLineDash() { return this._dash.slice(); }
    createLinearGradient(...n) { return new Gradient(0, n); }
    createRadialGradient(...n) { return new Gradient(1, n); }
    createConicGradient(...n) { return new Gradient(2, n); }
    _ink(s) { return s instanceof Gradient ? [s.kind, s.n, s.at, s.colors] : [-1, [], [], [String(s)]]; }
    _draw(what, style, n) {
      const [kind, args, at, colors] = this._ink(style);
      $.draw(this._n, what, [kind, this.globalAlpha, this.shadowBlur, this.lineWidth, this.lineDashOffset, ...n], args, at,
        [this.globalCompositeOperation, this.shadowColor, this.lineCap, this.lineJoin, ...colors], what === 'stroke' ? this._dash : []);
    }
    _path(p) { if (p instanceof Path2D) { this.beginPath(); $.text(this._n, p.d); } }
    fill(p, rule) { this._path(p); this._draw((typeof p === 'string' ? p : rule) === 'evenodd' ? 'evenodd' : 'fill', this.fillStyle, []); }
    stroke(p) { this._path(p); this._draw('stroke', this.strokeStyle, []); }
    clip(p, rule) { this._path(p); $.clip(this._n, (typeof p === 'string' ? p : rule) === 'evenodd'); }
    fillRect(x, y, w, h) { this._draw('rect', this.fillStyle, [x, y, w, h]); }
    clearRect(x, y, w, h) { this.canvas._version++; $.clear(this._n, x, y, w, h); }
    drawImage(from, x, y, w = from.width, h = from.height) { this._image(from, x, y, w, h, 0, 'transparent'); }
    _image(from, x, y, w, h, blur, color) {
      $.image(this._n, from._pixels(), [x, y, w, h, this.globalAlpha, blur], this.imageSmoothingEnabled, this.globalCompositeOperation, color);
    }
    getImageData(x, y, width, height) { return { width, height, data: new Uint8Array($.read(this._n, x, y, width, height)) }; }
    fillText() {}
    measureText() { return { width: 0 }; }
  }
  class Canvas extends Element {
    constructor() { super('canvas'); this._width = 300; this._height = 150; this._id = 0; this._version = 0; }
    get width() { return this._width; }
    set width(v) { this._width = v | 0; this._drop(); }
    get height() { return this._height; }
    set height(v) { this._height = v | 0; this._drop(); }
    _drop() { if (this._id) { $.drop(this._id); this._id = 0; } if (this._ctx) this._ctx._reset(); this._version++; }
    _pixels() { return this._id ||= $.make(this._width, this._height); }
    getContext() { return this._ctx ||= new Context(this); }
  }

  // -- Document ----------------------------------------------------------------------------------
  const document = new Element('#document');
  document.documentElement = new Element('html');
  document.head = document.documentElement.appendChild(new Element('head'));
  document.body = document.documentElement.appendChild(new Element('body'));
  document.readyState = 'complete';
  document.hidden = false;
  document.createElement = (tag) => (tag === 'canvas' ? new Canvas() : new Element(tag));
  document.querySelector = (s) => document.documentElement.querySelector(s);
  G.document = document;
  const win = new Target();
  for (const m of ['addEventListener', 'removeEventListener', 'dispatchEvent']) G[m] = win[m].bind(win);
  G.window = G;
  G.devicePixelRatio = 1; G.innerWidth = 1280; G.innerHeight = 800;
  G.navigator = { userAgent: '' };
  G.matchMedia = () => ({ matches: false, addEventListener() {} });
  G.MutationObserver = G.ResizeObserver = class { observe() {} disconnect() {} };
  const theme = new Map();
  G.getComputedStyle = () => ({
    getPropertyValue: (k) => theme.get(k) || '', position: 'relative',
    paddingLeft: '0', paddingRight: '0', paddingBottom: '0',
  });
  const kept = new Map(JSON.parse($.stored()));
  G.localStorage = {
    get length() { return kept.size; },
    key: (i) => [...kept.keys()][i] ?? null,
    getItem: (k) => (kept.has(k) ? kept.get(k) : null),
    setItem(k, v) { v = String(v); if (kept.get(k) !== v) { kept.set(k, v); $.keep(k, v); } },
    removeItem(k) { if (kept.delete(k)) $.keep(k, null); },
  };

  // -- CSS animations ----------------------------------------------------------------------------
  // The engine's own style sheet has them: keyframes, and which class of the canvas plays which.
  const moves = new Map(), plays = [];
  const EASE = {
    linear: [0, 0, 1, 1], ease: [.25, .1, .25, 1], 'ease-in': [.42, 0, 1, 1], 'ease-out': [0, 0, .58, 1],
    'ease-in-out': [.42, 0, .58, 1],
  };
  const eased = ([a, b, c, d], x) => {
    const at = (p, q, t) => 3 * p * t * (1 - t) ** 2 + 3 * q * t * t * (1 - t) + t ** 3;
    let lo = 0, hi = 1;
    for (let i = 0; i < 18; i++) { const m = (lo + hi) / 2; at(a, c, m) < x ? lo = m : hi = m; }
    return at(b, d, (lo + hi) / 2);
  };
  // x, y in px and in parts of the canvas, a turn, and a scale each way.
  const pose = (text) => {
    const p = [0, 0, 0, 0, 0, 1, 1];
    for (const [, f, v] of text.matchAll(/(\w+)\(([^)]*)\)/g)) {
      const n = parseFloat(v), part = v.includes('%');
      if (f === 'translateX') p[part ? 2 : 0] += part ? n / 100 : n;
      else if (f === 'translateY') p[part ? 3 : 1] += part ? n / 100 : n;
      else if (f === 'rotate') p[4] += n * Math.PI / 180;
      else if (f === 'rotateY') p[5] *= Math.cos(n * Math.PI / 180);
      else if (f === 'scaleX') p[5] *= n;
      else if (f === 'scaleY') p[6] *= n;
      else if (f === 'scale') { p[5] *= n; p[6] *= n; }
    }
    return p;
  };
  function readStyles(css) {
    css = css.replace(/\/\*[^]*?\*\//g, '');
    for (const [, name, body] of css.matchAll(/@keyframes\s+([\w-]+)\s*\{((?:[^{}]*\{[^{}]*\})*)/g)) {
      const l = [];
      for (const [, at, rule] of body.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
        const t = /transform:([^;]*)/.exec(rule);
        if (t && !t[1].includes('var(')) for (const k of at.split(','))
          l.push([({ from: 0, to: 100 })[k.trim()] ?? parseFloat(k), pose(t[1])]);
      }
      if (l.length) moves.set(name, l.sort((a, b) => a[0] - b[0]));
    }
    for (const [, cls, body] of css.matchAll(/canvas\.([\w-]+)\s*\{([^}]*)\}/g)) {
      const a = /animation:([^;]*)/.exec(body);
      if (!a) continue;
      const each = a[1].split(/,(?![^(]*\))/).map((s) => {
        const times = [...s.matchAll(/(?:^|\s)(\d*\.?\d+)(m?s)\b/g)].map((m) => m[1] * (m[2] === 's' ? 1000 : 1));
        const bez = /cubic-bezier\(([^)]*)\)/.exec(s);
        const word = Object.keys(EASE).reverse().find((k) => s.includes(k));
        return { name: s.trim().split(/\s+/)[0], ms: times[0], wait: times[1] || 0, loop: s.includes('infinite'),
          ease: bez ? bez[1].split(',').map(Number) : EASE[word || 'ease'] };
      });
      plays.push([cls, each]);
    }
  }
  // Where the canvas is by its animations; null when none moves it.
  function moved(canvas) {
    let found = null;
    // The last rule wins, as in the sheet.
    for (const [cls, each] of plays) {
      const since = canvas.classList.since.get(cls);
      if (since === undefined) continue;
      let here = null;
      for (const a of each) {
        const t = now - since - a.wait, l = moves.get(a.name);
        if (!l || t < 0 || (!a.loop && t >= a.ms)) continue;
        const at = (t / a.ms) % 1 * 100;
        let i = l.findIndex((k) => k[0] > at);
        if (i < 0) i = l.length - 1;
        const [p, q] = [l[Math.max(0, i - 1)], l[i]];
        const u = q[0] > p[0] ? eased(a.ease, (at - p[0]) / (q[0] - p[0])) : 1;
        here = p[1].map((v, k) => v + (q[1][k] - v) * u);
      }
      if (here) found = here;
    }
    return found;
  }

  // -- Particles ---------------------------------------------------------------------------------
  const mix = (a, part, b) => {
    const n = (c) => [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16));
    const [x, y] = [n(a), n(b)];
    return '#' + x.map((v, i) => Math.round(v * part + y[i] * (1 - part)).toString(16).padStart(2, '0')).join('');
  };
  const accent = () => theme.get('--accent') || '#2684ff';
  const text = () => theme.get('--text') || '#e8f4ff';
  const poly = (w, h, l) => (c) => {
    c.beginPath();
    l.forEach(([x, y], i) => (i ? c.lineTo : c.moveTo).call(c, (x / 100 - .5) * w, (y / 100 - .5) * h));
    c.closePath(); c.fill();
  };
  const dot = (r) => (c) => { c.beginPath(); c.arc(0, 0, r, 0, TAU); c.fill(); };
  const bar = (w, h) => (c) => { c.beginPath(); c.roundRect(-w / 2, -h / 2, w, h, h / 2); c.fill(); };
  const spark = poly(7, 7, [[50, 0], [62, 38], [100, 50], [62, 62], [50, 100], [38, 62], [0, 50], [38, 38]]);
  const heart = poly(7, 6, [[50, 100], [8, 58], [0, 35], [4, 15], [18, 3], [34, 2], [50, 16], [66, 2], [82, 3], [96, 15], [100, 35], [92, 58]]);
  const star = poly(7, 7, [[50, 0], [61, 35], [98, 35], [68, 57], [79, 91], [50, 70], [21, 91], [32, 57], [2, 35], [39, 35]]);
  const zed = poly(6, 6, [[0, 0], [100, 0], [100, 22], [36, 78], [100, 78], [100, 100], [0, 100], [0, 78], [64, 22], [0, 22]]);
  const line = (c, w, f) => { c.strokeStyle = c.fillStyle; c.lineWidth = w; c.lineCap = 'round'; c.beginPath(); f(c); c.stroke(); };
  const note = (c, p) => {
    const two = p.textContent === '♫';
    c.beginPath(); c.ellipse(-2.2, 4, 2.1, 1.6, -.3, 0, TAU); c.fill();
    if (two) { c.beginPath(); c.ellipse(3.6, 3, 2.1, 1.6, -.3, 0, TAU); c.fill(); }
    line(c, 1.2, () => {
      c.moveTo(-.3, 3.6); c.lineTo(-.3, -5);
      if (two) { c.lineTo(5.5, -6); c.lineTo(5.5, 2.6); } else { c.quadraticCurveTo(3.4, -3.4, 2.6, .4); }
    });
  };
  const sign = (c, p) => {
    line(c, 1.9, () => {
      if (p.textContent === '!') { c.moveTo(0, -5); c.lineTo(0, 1); }
      else { c.moveTo(-2.6, -2.8); c.bezierCurveTo(-2.4, -6.2, 3, -5.8, 2.6, -2.6); c.bezierCurveTo(2.4, -.8, 0, -.8, 0, 1.4); }
    });
    c.beginPath(); c.arc(0, 4.3, 1.2, 0, TAU); c.fill();
  };
  const plane = (c) => {
    c.save(); c.scale(.5, .5); c.translate(-12, -8); c.lineWidth = 1.6; c.lineJoin = 'round'; c.strokeStyle = '#22262e';
    for (const [d, f] of [['M23 7L4 8L8 14Z', '#b9bdc6'], ['M23 7L1 1L4 8Z', '#f7f5ef']]) {
      const p = new Path2D(d); c.fillStyle = f; c.fill(p); c.stroke(p);
    }
    c.restore();
  };
  // Color, drawing, opacity along its life, scale at both ends, and whether it turns.
  const KINDS = {
    dot: [() => mix(accent(), .55, text()), dot(2), [[0, 0], [18, .9], [60, .9], [92, 0]], 1, 1, 's'],
    bit: [() => mix(accent(), .7, '#ffffff'), bar(6, 2), [[0, 0], [18, .9], [60, .9], [92, 0]], 1, 1, 's'],
    shine: [() => mix(accent(), .6, '#ffffff'), spark, [[0, 0], [18, 1], [100, 0]], .45, 1.4, 'r'],
    note: [() => mix(accent(), .7, '#ffffff'), note, [[0, 0], [18, 1], [100, 0]], .35, 1.15, 'r'],
    dash: [() => mix(accent(), .7, '#ffffff'), bar(9, 2), [[0, 0], [20, .75], [88, 0]], .8, 1.2, 'x'],
    polvo: [() => mix(text(), .45, '#9aa3ae'), dot(2.5), [[0, 0], [18, .55], [85, 0]], .5, 1.6, ''],
    vapor: [() => text(), (c) => line(c, 1.2, () => { c.moveTo(.8, -5); c.quadraticCurveTo(-2.4, -2.5, 0, 0); c.quadraticCurveTo(2.4, 2.5, -.8, 5); }),
      [[0, 0], [22, .6], [50, .45], [88, 0]], .7, 1.15, ''],
    estrella: [() => mix('#ffd166', .82, accent()), star, [[0, 0], [15, 1], [70, .85], [100, 0]], .5, 1, 'r'],
    chispa: [() => mix(accent(), .45, '#ffffff'), spark, [[0, 0], [25, 1], [100, 0]], .4, 1.1, 'r'],
    aviso: [() => mix('#ffd166', .85, accent()), (c) => sign(c, { textContent: '!' }), [[0, 0], [16, 1], [70, 1], [92, 0]], 1, 1, 'pop'],
    pregunta: [() => mix(accent(), .55, '#ffffff'), sign, [[0, 0], [16, 1], [70, 1], [92, 0]], 1, 1, 'pop'],
    burbujita: [() => mix('#d9f1ff', .8, accent()), (c) => line(c, 1, () => c.arc(0, 0, 2, 0, TAU)), [[0, 0], [20, .9], [70, .6], [100, 0]], .5, 1, 's'],
    salpica: [() => mix('#d9f1ff', .8, accent()), (c) => { c.setLineDash([2.2, 2]); line(c, 1.2, () => c.arc(0, 0, 5, 0, TAU)); }, [[0, 0], [15, .9], [100, 0]], .4, 1.5, 'o'],
    gota: [() => mix('#d9f1ff', .85, accent()), dot(1.5), [[0, 0], [15, .95], [100, 0]], 1, .6, ''],
    zeta: [() => mix(text(), .75, '#7fb0dd'), zed, [[0, 0], [20, .9], [70, .75], [100, 0]], .5, 1, 's'],
    corazon: [() => '#ff5d8f', heart, [[0, 0], [18, .95], [70, .8], [100, 0]], .6, 1, 's'],
    avion: [() => '#f7f5ef', plane, [[0, 1], [62, 1], [90, .85], [100, 0]], .9, .5, 'fly'],
    flash: [() => '#fffce8', (c) => {
      const g = c.createRadialGradient(0, 0, 0, 0, 0, 6);
      g.addColorStop(0, '#ffffff'); g.addColorStop(.28, '#ffffff'); g.addColorStop(.46, 'rgba(255,252,232,.8)'); g.addColorStop(.72, 'rgba(255,250,220,0)');
      c.fillStyle = g; dot(6)(c);
    }, [[0, 0], [15, 1], [100, 0]], .2, 2.6, 'os'],
  };
  const along = (l, at) => {
    let i = l.findIndex((k) => k[0] > at);
    if (i < 0) return l.at(-1)[1];
    if (!i) return l[0][1];
    const [p, q] = [l[i - 1], l[i]];
    return p[1] + (q[1] - p[1]) * (at - p[0]) / (q[0] - p[0]);
  };
  const LOOP = [[0, 0, 0, -12], [12, 12, -6, -10], [22, 24, -9, 0], [27, 29, -11, -45], [32, 31, -16, -90], [37, 29, -21, -135],
    [42, 24, -23, -180], [47, 19, -21, -225], [52, 17, -16, -270], [57, 19, -11, -315], [62, 24, -9, -360]];
  // `k`: pixels per px of the engine's own small size (2 per unit); marks grow to twice at most.
  function particle(c, p, k, dpr) {
    const kind = KINDS[[...p.classList.since.keys()].find((x) => x.startsWith('plt-pt-'))?.slice(7)];
    const since = p.classList.since.get('go');
    if (!kind || since === undefined) return;
    const v = (n, d) => { const x = parseFloat(p.style['--pt-' + n]); return Number.isFinite(x) ? x : d; };
    const [color, draw, life, s0, s1, how] = kind;
    const u = Math.min(1, (now - since) / v('dur', 1000));
    const e = how === 'fly' ? u : 1 - (1 - u) ** 2;
    const mark = Math.min(k, 2) * dpr, at = k * dpr;
    let dx = v('dx', 0) * e, dy = how === 'x' ? 0 : v('dy', 0) * e, turn = how === 'r' ? v('rot', 120) * e : 0;
    let size = s0 + (s1 - s0) * e;
    if (how.includes('s')) size *= v('scale', 1);
    if (how.includes('o')) dx = dy = 0;
    if (how === 'pop') size = u < .16 ? .3 + .95 * u / .16 : u < .3 ? 1.25 - .25 * (u - .16) / .14 : 1;
    if (how === 'fly') {
      const on = u * 100, col = (i) => along(LOOP.map((l) => [l[0], l[i]]), on), end = Math.max(0, (on - 62) / 38);
      dx = col(1) + (v('dx', 100) - 24) * end; dy = col(2) + (v('dy', -36) + 9) * end; turn = col(3) - 18 * end;
      size = .9 - .4 * end;
    }
    c.save();
    c.translate(parseFloat(p.style.left) * at, parseFloat(p.style.top) * at);
    c.translate(dx * mark, dy * mark); c.rotate(turn * Math.PI / 180); c.scale(size * mark, size * mark);
    c.globalAlpha = Math.max(0, along(life, u * 100));
    c.fillStyle = color();
    draw(c, p);
    c.restore();
  }

  // -- The stage ---------------------------------------------------------------------------------
  // What is shown: the engine's canvas where its animations put it, with room around it for its
  // jumps and particles, and in the sidebar its reflection on the floor.
  const ROOM = { side: 5, top: 5.5, bottom: 3.4 };
  const slot = new Element('div'), dialog = new Element('div'), host = new Element('div');
  let out = null, seen = '', wrap = null, canvas = null;
  function size(unit) { return [(20 + ROOM.side * 2) * unit, (21 + ROOM.top + ROOM.bottom) * unit]; }
  function shown() {
    const staged = BOBERTO.isStaged(), dpr = G.devicePixelRatio;
    if (!staged && !BOBERTO.isEnabled()) { const was = seen; seen = 'off'; if (was !== seen) $.show(0); return false; }
    const unit = parseFloat(canvas.style.width) / 20;
    const m = moved(canvas), parts = [];
    for (const el of wrap.childNodes) {
      if (el.classList.contains('plt-particle')) parts.push(el);
      else if (el.classList.contains('plt-fx-capa')) parts.push(...el.childNodes);
    }
    const flip = wrap.classList.contains('fl') ? -1 : 1;
    const filter = canvas.style.filter || 'none';
    const key = [canvas._version, unit, dpr, staged, flip, filter, m && m.map((v) => v.toFixed(3)), parts.length && now].join();
    if (key === seen) return m !== null;
    seen = key;
    const [w, h] = size(unit * dpr).map(Math.round);
    out ||= new Canvas();
    if (out.width !== w || out.height !== h) { out.width = w; out.height = h; }
    const c = out.getContext(), W = canvas.width, H = canvas.height, x = ROOM.side * unit * dpr, y = ROOM.top * unit * dpr;
    c.setTransform(1, 0, 0, 1, 0, 0); c.clearRect(0, 0, w, h);
    if (!staged) {
      const air = parseFloat(slot.style['--plt-dock-aire']) || 0, floor = y + H - (air - 4) * dpr;
      c.save();
      c.globalAlpha = .18;
      c.translate(x + W / 2, floor + 4 * dpr); c.scale(flip, -1);
      c.drawImage(canvas, -W / 2, -H + air * dpr);
      c.restore();
      const g = c.createLinearGradient(0, floor, 0, h);
      g.addColorStop(0, '#000000'); g.addColorStop(1, 'transparent');
      c.globalCompositeOperation = 'destination-in'; c.fillStyle = g; c.fillRect(0, 0, w, h);
      c.globalCompositeOperation = 'source-over';
    }
    c.save();
    c.translate(x + W / 2, y + H); c.scale(flip, 1);
    if (m) {
      c.translate(m[0] * dpr + m[2] * W, m[1] * dpr + m[3] * H); c.rotate(m[4]);
      c.scale(m[5] || .001, m[6] || .001);
    }
    const glow = [...filter.matchAll(/drop-shadow\(0 0 ([\d.]+)px ([^)]+)\)/g)].at(-1);
    if (glow) c._image(canvas, -W / 2, -H, W, H, glow[1] * dpr / 2, glow[2]);
    else c.drawImage(canvas, -W / 2, -H);
    c.restore();
    c.save();
    c.translate(x + W / 2, y); c.scale(flip, 1); c.translate(-W / 2, 0);
    for (const p of parts) particle(c, p, unit / 2, dpr);
    c.restore();
    $.show(out._pixels());
    return m !== null || parts.length > 0;
  }

  // -- What the app calls ------------------------------------------------------------------------
  const point = (type, x, y, extra) => {
    const at = canvas.parentNode && canvas.isConnected ? canvas : slot;
    at.dispatchEvent(new Event(type, { clientX: x, clientY: y, pointerType: 'mouse', detail: 1, ...extra }));
  };
  G.PAGE = {
    theme_: theme,
    start(unit, dpr) {
      G.devicePixelRatio = dpr;
      slot.setAttribute('data-boberto-dock', '');
      slot.setAttribute('data-boberto-escala-max', unit);
      slot._w = 400; slot._h = 200;
      document.body.appendChild(slot);
      dialog.className = 'bes-dialogo'; host.className = 'bes-escenario';
      dialog.appendChild(host); document.body.appendChild(dialog);
      host._w = host._h = 400;
    },
    ready() {
      readStyles(document.head.querySelector('style').textContent);
      wrap = slot.querySelector('#plt-wrap') || slot.childNodes.find((c) => c.id === 'plt-wrap');
      canvas = wrap.querySelector('canvas');
      BOBERTO.activarInteraccion(host);
    },
    // Runs what is due at `t`; when there is something to do again (ms from now, or -1).
    tick(t) {
      now = Math.max(now, t);
      for (const [id, x] of [...timers].sort((a, b) => a[1].at - b[1].at)) {
        if (x.at > now || !timers.has(id)) continue;
        if (x.every) x.at = now + x.every; else timers.delete(id);
        try { x.fn(); } catch (e) { $.log(String(e)); }
      }
      const due = frames; frames = new Map();
      for (const f of due.values()) { try { f(now); } catch (e) { $.log(String(e) + (e && e.stack || '')); } }
    },
    // After what the tick left pending has run.
    draw() {
      const moving = shown();
      if (frames.size) return 0;
      // On the stage he is looked at, so he breathes as smoothly as he moves.
      const idle = canvas.classList.contains('plt-idle') && !BOBERTO.isStaged();
      let next = moving && !document.hidden ? (idle ? 50 : 0) : Infinity;
      for (const x of timers.values()) next = Math.min(next, Math.max(0, x.at - now));
      return Number.isFinite(next) ? next : -1;
    },
    pointer(x, y) { point('pointermove', x, y); },
    leave() { point('pointerleave', 0, 0); slot._fire(new Event('pointerleave', { target: slot })); dialog._fire(new Event('pointerleave', { target: dialog })); document._fire(new Event('pointerleave', { target: document })); },
    click(x, y) { point('click', x, y); },
    hidden(on) { if (document.hidden !== on) { document.hidden = on; document.dispatchEvent(new Event('visibilitychange')); } },
    still(on) { document.documentElement.setAttribute('data-animations', on ? 'off' : 'on'); seen = ''; },
    unit(unit, dpr) {
      G.devicePixelRatio = dpr; slot.setAttribute('data-boberto-escala-max', unit); seen = '';
      document.dispatchEvent(new CustomEvent('boberto-skin-changed'));
    },
    stage(unit) { unit ? BOBERTO.mountStage(host, unit, { autoplay: false }) : BOBERTO.releaseStage(host); },
    theme(l) { for (const [k, v] of Object.entries(l)) theme.set(k, v); document.dispatchEvent(new CustomEvent('boberto-skin-changed')); },
    call(name, args) { const r = BOBERTO[name](...args); return r === undefined ? null : r; },
    try_(field) { host.dispatchEvent(new CustomEvent('boberto-probar', { detail: field })); },
    // A still picture: a pose at `unit`, in some clothes.
    picture(unit, op) {
      const c = new Canvas();
      BOBERTO.renderPose(c, op.pose || 'base', unit, op);
      const id = c._pixels();
      c._id = 0;
      return id;
    },
    gesture() { const d = slot.querySelector('.plt-dock-dato'); return d ? d.textContent : ''; },
  };
})();
