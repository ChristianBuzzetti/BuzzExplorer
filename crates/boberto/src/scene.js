// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

// Boberto's scene: what is behind him and the border around it. BuzzAgent draws these with CSS
// (estudio.css, boberto-dock.css, boberto-estudio.css); here the same figures on a canvas.
((PAGE, theme) => {
  'use strict';
  const TAU = Math.PI * 2;
  const rgb = (c) => [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16));
  const fade = (c, a) => `rgba(${rgb(c).join(',')},${a})`;
  const mix = (a, part, b) => '#' + rgb(a).map((v, i) => Math.round(v * part + rgb(b)[i] * (1 - part)).toString(16).padStart(2, '0')).join('');

  // A layer of a CSS background: stops are [color, opacity, place], places from 0 to 1.
  const stops = (g, l) => { for (const [c, a, at] of l) g.addColorStop(Math.max(0, Math.min(1, at)), fade(c, a)); return g; };
  function linear(c, w, h, deg, l) {
    const a = deg * Math.PI / 180, dx = Math.sin(a), dy = -Math.cos(a), r = (Math.abs(w * dx) + Math.abs(h * dy)) / 2;
    c.fillStyle = stops(c.createLinearGradient(w / 2 - dx * r, h / 2 - dy * r, w / 2 + dx * r, h / 2 + dy * r), l);
    c.fillRect(0, 0, w, h);
  }
  // `rx` and `ry` are where place 1 is; `times`: how often the stops are repeated outwards.
  function radial(c, w, h, x, y, rx, ry, l, times = 1) {
    c.save();
    c.beginPath(); c.rect(0, 0, w, h); c.clip();
    c.translate(x, y); c.scale(rx, ry);
    const all = [];
    for (let k = 0; k < times; k++) for (const [col, a, at] of l) all.push([col, a, (at + k) / times]);
    c.fillStyle = stops(c.createRadialGradient(0, 0, 0, 0, 0, times), all);
    c.fillRect(-x / rx, -y / ry, w / rx, h / ry);
    c.restore();
  }
  // A CSS ellipse without a size reaches the farthest corner.
  const corner = (c, w, h, px, py, l) => radial(c, w, h, w * px, h * py,
    Math.max(px, 1 - px) * w * Math.SQRT2, Math.max(py, 1 - py) * h * Math.SQRT2, l);
  // Rays from a corner: from no color to `color` over `on` degrees of each `each`.
  function rays(c, x0, w, h, x, y, color, a, from, on, each) {
    c.save();
    c.beginPath(); c.rect(x0, 0, w, h); c.clip();
    const r = Math.hypot(w, h) * 1.1, rad = (d) => (d - 90) * Math.PI / 180;
    for (let d = from; d < from + 360; d += each) {
      for (let k = 0; k < 4; k++) {
        c.beginPath(); c.moveTo(x, y);
        c.arc(x, y, r, rad(d + on * k / 4), rad(d + on * (k + 1) / 4)); c.closePath();
        c.fillStyle = fade(color, a * (1 - (k + .5) / 4)); c.fill();
      }
    }
    c.restore();
  }
  function dots(c, w, h, dx, dy, x, y, r, color, a) {
    c.fillStyle = fade(color, a);
    for (let j = y - dy; j < h + dy; j += dy) for (let i = x - dx; i < w + dx; i += dx) { c.beginPath(); c.arc(i, j, r, 0, TAU); c.fill(); }
  }

  const ORB = [
    (c, w, h, t) => { c.fillStyle = t.surface; c.fillRect(0, 0, w, h); },
    (c, w, h, t) => {
      corner(c, w, h, .25, .1, [[t.b, .29, 0], [t.b, 0, .59]]);
      dots(c, w, h, 22, 22, w / 2 % 22, h / 2 % 22, 1.2, t.a, .35);
    },
    (c, w, h, t) => {
      for (let y = h; y > h * .55; y -= 9) { c.fillStyle = fade(t.a, .24); c.fillRect(0, y - 1.5, w, 1.5); }
      linear(c, w, h, 180, [[t.a, 0, .41], [t.a, .35, .54], [t.a, 0, .544], [t.b, 0, .544], [t.b, .29, .55], [t.b, 0, .76]]);
    },
    (c, w, h, t) => {
      linear(c, w, h, 135, [[t.b, .29, 0], [t.b, 0, .38], [t.a, 0, .61], [t.a, .35, 1]]);
      radial(c, w, h, w * 1.15, h * -.12, w * 1.08, h * .75, [[t.b, 0, .6], [t.b, .29, .77], [t.b, 0, .78]]);
      radial(c, w, h, w * .08, h * 1.01, w * .92, h * .67, [[t.a, 0, .58], [t.a, .35, .69], [t.a, 0, .7]]);
    },
    (c, w, h, t) => {
      const ring = (col, a) => [[col, 0, 0], [col, 0, .5], [col, a, .545], [col, 0, .59], [col, 0, 1]];
      radial(c, w, h, w, h * .22, w * .34 * .22, h * .53 * .22, ring(t.b, .29), 14);
      radial(c, w, h, 0, h * .74, w * .37 * .22, h * .58 * .22, ring(t.a, .35), 14);
    },
    (c, w, h, t) => {
      linear(c, w, h, 57, [[t.b, .29, 0], [t.b, 0, .3], [t.a, 0, .67], [t.a, .35, 1]]);
      linear(c, w, h, 122, [[t.a, 0, .13], [t.a, .35, .29], [t.a, 0, .293], [t.b, 0, .7], [t.b, .29, .704], [t.b, 0, .93]]);
    },
    (c, w, h, t) => {
      corner(c, w, h, .85, .18, [[t.b, .29, 0], [t.b, 0, .56]]);
      corner(c, w, h, .13, .8, [[t.a, .35, 0], [t.a, 0, .51]]);
      dots(c, w, h, 37, 49, 26, 7, .8, t.a, .9);
      dots(c, w, h, 61, 59, 12, 44, 1, t.b, .9);
    },
    (c, w, h, t) => {
      const ring = (col, a) => [[col, 0, 0], [col, 0, .67], [col, a, .71], [col, 0, .77], [col, 0, 1]];
      radial(c, w, h, w * 1.05, h * -.09, w * .9 * .07, h * .76 * .07, ring(t.b, .29), 26);
      radial(c, w, h, 0, h * 1.12, w * 1.1 * .06, h * .72 * .06, ring(t.a, .35), 28);
    },
    (c, w, h, t) => {
      rays(c, w / 2, w / 2, h, w, 0, t.b, .29, 9, 3, 10);
      rays(c, 0, w / 2, h, 0, h, t.a, .24, 4, 3, 10);
    },
    (c, w, h, t) => {
      const side = 88, l = [[t.a, .35, 0], [t.a, 0, .25], [t.b, 0, .25], [t.b, .29, .5], [t.b, 0, .75], [t.a, 0, .75], [t.a, .35, 1]];
      for (let y = h / 2 % side - side; y < h; y += side) for (let x = w / 2 % side - side; x < w; x += side) {
        c.fillStyle = stops(c.createConicGradient(-55 * Math.PI / 180, x + 22, y + 22), l);
        c.fillRect(x, y, side, side);
      }
    },
  ];

  const make = (w, h, dpr) => {
    const el = document.createElement('canvas');
    el.width = Math.max(1, Math.round(w * dpr)); el.height = Math.max(1, Math.round(h * dpr));
    const c = el.getContext('2d');
    c.scale(dpr, dpr);
    return [el, c];
  };
  const keep = (c, w, h, x0, y0, x1, y1, l) => {
    const g = c.createLinearGradient(x0, y0, x1, y1);
    for (const [a, at] of l) g.addColorStop(at, `rgba(0,0,0,${a})`);
    c.globalCompositeOperation = 'destination-in'; c.fillStyle = g; c.fillRect(0, 0, w, h);
    c.globalCompositeOperation = 'source-over';
  };
  function back(id, w, h, dpr) {
    const it = BOBERTO.listFondos().find((f) => f.id === id);
    const [el, c] = make(w, h, dpr);
    if (!it || id === 'ninguno') return el;
    const t = { a: theme.get('--accent') || '#2684ff', b: theme.get('--violet') || '#818cf8', surface: theme.get('--s3') || '#162540' };
    if (it.grupo === 'orbe') {
      ORB[it.orbe](c, w, h, t);
      if (it.orbe) keep(c, w, h, 0, 0, w, 0, [[1, 0], [1, .18], [.07, .38], [.07, .62], [1, .82], [1, 1]]);
      return el;
    }
    radial(c, w, h, 0, h * .85, w * .34, h * .9, [[t.a, .23, 0], [t.a, 0, 1]]);
    radial(c, w, h, w, h * .15, w * .34, h * .85, [[t.b, .22, 0], [t.b, 0, 1]]);
    const light = mix(t.a, .52, theme.get('--text') || '#e8f0fe');
    $.svg(el._pixels(), BOBERTO.fondoSVG(id)
      .replace('<svg ', `<svg xmlns="http://www.w3.org/2000/svg" width="${el.width}" height="${el.height}" `)
      .replaceAll('var(--pf-luz)', light).replaceAll('var(--orbe-a)', t.a).replaceAll('var(--orbe-b)', t.b));
    return el;
  }

  const FRAMES = {
    filete(f) {
      f.line(1, f.thread);
      f.c.fillStyle = stops(f.c.createLinearGradient(0, 0, f.w, 0), [['#ffffff', 1, 0], ['#ffffff', 0, .36], ['#ffffff', 0, .64], ['#ffffff', 1, 1]]);
      f.c.fillRect(0, 0, f.w, 2);
    },
    doble(f) { f.glow(10, '#bb7839', .3); f.line(4, '#492f20'); f.line(2, '#d3a362'); f.line(1, '#ffde9a', 1, 5); },
    vidrio(f) { f.glow(14, '#b9e4ff', .27); f.glow(4, '#ffffff', .4); f.line(1, '#c5ebff', .52); },
    foto(f) { f.line(4, '#fff6e3'); f.c.fillStyle = '#fff6e3'; f.c.fillRect(0, f.h - 9, f.w, 9); },
    guion(f) { f.line(6, '#815349'); f.c.setLineDash([4, 3]); f.line(1, '#ffe2bf', 1, 2.5); f.c.setLineDash([]); },
    visor(f) {
      f.c.fillStyle = '#81ffd5';
      const { w, h } = f;
      for (const x of [0, w * .81]) for (const y of [0, h - 3]) f.c.fillRect(x, y, w * .19, 3);
      for (const x of [0, w - 3]) for (const y of [0, h * .72]) f.c.fillRect(x, y, 3, h * .28);
    },
    esquina(f) {
      f.glow(12, '#419473', .33); f.line(1, '#70c5a1');
      const s = Math.min(f.w, f.h) / 9;
      const leaf = (x, y, k, a, b) => {
        f.c.beginPath(); f.c.moveTo(x, y);
        f.c.quadraticCurveTo(x + k, y, x + k, y + k); f.c.quadraticCurveTo(x, y + k, x, y);
        f.c.fillStyle = stops(f.c.createLinearGradient(x, y, x + k, y + k), [[a, 1, 0], [b, 1, 1]]); f.c.fill();
      };
      for (const turn of [0, 1]) {
        f.c.save();
        if (turn) { f.c.translate(f.w, f.h); f.c.rotate(Math.PI); }
        leaf(s * 1.1, s * .1, s * .8, '#99de8e', '#99de8e'); leaf(s * .4, s * .6, s * .9, '#55b68e', '#55b68e'); leaf(0, 0, s * 1.2, '#cff3af', '#31b18c');
        f.c.restore();
      }
    },
    arcade(f) {
      f.line(5, '#2e2353'); f.line(3, '#9183e6');
      f.c.fillStyle = '#c9baff'; f.c.fillRect(0, 0, f.w, 3); f.c.fillStyle = '#6555b9'; f.c.fillRect(0, f.h - 3, f.w, 3);
      ['#ff7091', '#ffda75', '#61f6d2'].forEach((col, i) => { f.c.beginPath(); f.c.arc(f.w - 10 - i * 8, f.h - 8, 2.5, 0, TAU); f.c.fillStyle = col; f.c.fill(); });
    },
    cine(f) {
      for (const y of [0, f.h - 9]) {
        f.c.fillStyle = '#151621'; f.c.fillRect(0, y, f.w, 9);
        f.c.fillStyle = '#e3d8b8';
        for (let x = 5; x < f.w; x += 13) f.c.fillRect(x, y + 2, 4, 5);
      }
    },
    banda(f) {
      f.ring(4, '#fff5d6');
      f.c.save(); f.ringPath(4); f.c.clip('evenodd');
      f.c.strokeStyle = '#ff879b'; f.c.lineWidth = 6;
      for (let x = -f.h; x < f.w + f.h; x += 17) { f.c.beginPath(); f.c.moveTo(x, f.h + 4); f.c.lineTo(x + f.h + 8, -4); f.c.stroke(); }
      f.c.restore();
    },
    chispa(f) {
      f.glow(14, '#9b67ec', .35); f.line(1, '#bba7ec');
      const star = (x, y, r) => {
        f.c.save(); f.c.translate(x, y); f.c.scale(r, r); f.c.beginPath(); f.c.moveTo(0, -1);
        for (const [a, b] of [[1, 0], [0, 1], [-1, 0], [0, -1]]) f.c.quadraticCurveTo(0, 0, a, b);
        f.c.fillStyle = '#ffde90'; f.c.fill(); f.c.restore();
      };
      for (const [x, y] of [[f.w - 30, 12], [32, f.h - 12]]) { star(x - 16, y, 7); star(x, y - 3, 2.5); star(x + 16, y, 6); }
    },
    neon(f) {
      f.glow(13, '#7ec4ff', .24);
      f.ring(2, f.slant(120, [['#60ffd8', 1, 0], ['#49a4ff', 1, .45], ['#ca7cff', 1, .76], ['#ffaed2', 1, 1]]));
    },
    pulso(f) { f.glow(19, '#ff6290', .6); f.line(2, '#ffadba'); },
    barrido(f) { f.line(1, '#b4d6ff', .29); },
    estela(f) {
      const g = f.c.createConicGradient(-55 * Math.PI / 180, f.w / 2, f.h / 2);
      f.ring(3, stops(g, [['#ffdc96', 1, 0], ['#fb6997', 1, .18], ['#f25faf', .13, .46], ['#f25faf', .13, .86], ['#fff7d6', 1, 1]]));
    },
    gemelos(f) { f.line(1, '#b4d6ff', .29); },
    flujo(f) {
      f.glow(17, '#309bd6', .2);
      for (const [cx, rx, ry, col] of [[.73, .6, .15, '#45bbec'], [.18, .58, .11, '#55ffe9']]) {
        f.c.beginPath(); f.c.ellipse(f.w * cx, f.h, f.w * rx * .7, f.h * ry * .8, 0, 0, TAU); f.c.fillStyle = fade(col, .67); f.c.fill();
      }
      f.c.fillStyle = '#69e3ff'; f.c.fillRect(0, f.h - 2, f.w, 2);
    },
    cruce(f) {
      f.ring(3, f.slant(140, [['#ffd484', 1, .04], ['#ff8c6d', 1, .16], ['#ff9568', .13, .38], ['#6acaff', .13, .62], ['#61deff', 1, .84], ['#bfefff', 1, 1]]));
    },
  };
  function border(id, w, h, dpr, r) {
    const [el, c] = make(w, h, dpr);
    if (!FRAMES[id]) return el;
    const box = (i) => c.roundRect(i, i, w - i * 2, h - i * 2, Math.max(.5, r - i));
    const f = {
      c, w, h, thread: mix(theme.get('--accent') || '#4288ff', .56, '#d8f6ff'),
      line(wide, color, a = 1, at = 0) {
        c.beginPath(); box(at + wide / 2); c.lineWidth = wide; c.strokeStyle = color[0] === '#' ? fade(color, a) : color; c.stroke();
      },
      glow(far, color, a) { for (let i = 0; i < far; i++) f.line(1, color, a * (1 - i / far) ** 2, i); },
      ringPath(wide) { c.beginPath(); box(0); box(wide); },
      ring(wide, style) { f.ringPath(wide); c.fillStyle = style; c.fill('evenodd'); },
      slant(deg, l) {
        const a = deg * Math.PI / 180, dx = Math.sin(a), dy = -Math.cos(a), k = (Math.abs(w * dx) + Math.abs(h * dy)) / 2;
        return stops(c.createLinearGradient(w / 2 - dx * k, h / 2 - dy * k, w / 2 + dx * k, h / 2 + dy * k), l);
      },
    };
    c.beginPath(); box(0); c.clip();
    FRAMES[id](f);
    return el;
  }

  const taken = (el) => { const id = el._pixels(); el._id = 0; return id; };
  PAGE.back = (id, w, h, dpr) => taken(back(id, w, h, dpr));
  PAGE.border = (id, w, h, dpr, r) => taken(border(id, w, h, dpr, r));

  // -- What the Studio lists, and what is chosen -------------------------------------------------
  const B = () => BOBERTO;
  const HELP = {
    cursor: ['Sin reacción', 'Te sigue con los ojos', 'Se asoma sorprendido hacia el mouse', 'Cierra los ojos y sonríe: acaricialo', 'Se encoge y se tapa la cara'],
    clic: ['Sin reacción', 'Guiña el ojo más cercano', 'Levanta la mano del lado que tocaste', 'Sonríe y se acurruca', 'Toma impulso y salta'],
  };
  const pick = (l) => l.map((x) => ({ id: x.id, name: x.name || x.id, icon: x.icon || '', color: x.color || x.muestra || '', group: x.grupo || '', help: x.desc || '' }));
  PAGE.catalog = () => ({
    gestures: pick(B().listGestures()), hats: pick(B().listHats()),
    hat_colors: pick(B().listHatColors()), hat_details: pick(B().listHatColors2()),
    skins: pick(B().listSkins()), eyes: pick(B().listEyes()),
    materials: pick(B().listCharacters().filter((c) => c.serie === 'Materiales')),
    visors: pick(B().listVisores()), glows: pick(B().listGlowColors()),
    body_effects: pick(B().listFxEffects('body')), hat_effects: pick(B().listFxEffects('acc')),
    backs: pick(B().listFondos()), borders: pick(B().listBordes()),
    ...Object.fromEntries(['cursor', 'clic'].map((k) => [k === 'clic' ? 'click' : k,
      B().listInteraccion(k).map((id, i) => ({ id, name: B().nombreInteraccion(k, id), icon: (k === 'cursor' ? '∅◉◎♡◡' : '∅◠✋♡↑')[i], color: '', group: '', help: HELP[k][i] || '' }))])),
  });
  PAGE.state = () => {
    const name = (l, id) => (l.find((x) => String(x.id).toLowerCase() === String(id || '').toLowerCase()) || {}).name || '';
    const material = B().getCharacter() || '', hat = B().getHat(), skin = B().getSkin(), visor = B().getVisor(), does = B().getInteraccion();
    const on = (t) => B().listFxEffects(t).filter((x) => B().isFxOn(t, x.id)).map((x) => x.id);
    const body = material ? name(B().listCharacters(), material) : skin === 'custom' ? 'Color propio' : name(B().listSkins(), skin);
    return {
      material, hat, skin, skin_color: B().getSkinColor() || '', eyes: B().getEyeColor(), hat_color: B().getHatColor(), hat_detail: B().getHatColor2(),
      visor: visor.estilo, visor_color: visor.color, glow: B().getGlow('body') || 'auto', body_effects: on('body'), hat_effects: on('acc'),
      back: B().getFondo(), back_opacity: B().getFondoOpacidad(B().getFondo()), border: B().getBorde(), cursor: does.cursor, click: does.clic,
      look: [name(B().listHats(), hat), body].filter(Boolean).join(' · '), hat_name: name(B().listHats(), hat),
    };
  };
})
