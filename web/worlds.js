// The pixel worlds of the overview. The program chooses the world that fits the work of an agent.
//
// Each world has two parts. `still` is the background, which is drawn once. `live` is drawn again for
// each frame, where `t` counts the frames and `busy` tells if the agent works.

import { THINGS, shade, sprite } from './people.js';

// The colors of Moba, from the tokens of its design system, with some lighter and darker steps.
const INK = '#041423';
const CREAM = '#fdeccc';
const YELLOW = '#f7cf86';
const AMBER = '#f1a635';
const ORANGE = '#e38f59';
const RED = '#bd3017';
const WINE = '#0c3966';
const SKY = '#b6d8f8';
const BLUE = '#3d82c4';
const ROYAL = '#0c467f';
const NAVY = '#042e56';
const GREEN = '#6fca80';
const PINE = '#183d23';
const PLUM = '#041423';
const STEEL = '#9eb2bd';
const SLATE = '#4d636b';
const WOOD = '#c17d4d';
const BARK = '#7a4a26';
const LAYERS = [ROYAL, BLUE, ORANGE, AMBER];

/** Drawing tools for one canvas. The ground starts at `g`, and `c` is the center. */
function painter(ctx, w, h) {
  const floor = h < 62 ? 8 : 12;
  const g = h - floor;
  const c = Math.floor(w / 2);
  const box = (x, y, width, height, color) => {
    ctx.fillStyle = color;
    ctx.fillRect(Math.round(x), Math.round(y), width, height);
  };
  const map = (rows, x, y, colors) => rows.forEach((row, dy) => [...row].forEach((letter, dx) => {
    if (colors[letter]) box(x + dx, y + dy, 1, 1, colors[letter]);
  }));
  const tiles = (a, b, size = 8) => {
    box(0, 0, w, h, a);
    for (let y = 0; y * size < h; y += 1) for (let x = y % 2; x * size < w; x += 2) box(x * size, y * size, size, size, b);
  };
  const bands = (colors, bottom = g) => {
    const high = Math.ceil(bottom / colors.length);
    colors.forEach((color, n) => box(0, n * high, w, high, color));
  };
  const ground = (top, body, seam) => {
    box(0, g, w, floor, body);
    box(0, g, w, 2, top);
    for (let x = 6; x < w; x += 14) box(x, g + 5, 5, 1, seam);
    for (let x = 0; x < w; x += 14) box(x, g + 9, 7, 1, seam);
  };
  const disc = (x, y, r, color) => {
    for (let dy = -r; dy <= r; dy += 1) {
      const half = Math.round(Math.sqrt((r + 0.4) ** 2 - dy * dy));
      box(x - half, y + dy, half * 2 + 1, 1, color);
    }
  };
  const cloud = (x, y, color) => { box(x + 3, y, 7, 2, color); box(x, y + 2, 14, 3, color); };
  const line = (x0, y0, x1, y1, color) => {
    const steps = Math.max(Math.abs(x1 - x0), Math.abs(y1 - y0));
    for (let n = 0; n <= steps; n += 1) box(x0 + ((x1 - x0) * n) / steps, y0 + ((y1 - y0) * n) / steps, 1, 1, color);
  };
  return { ctx, w, h, g, c, box, map, tiles, bands, ground, disc, cloud, line };
}

/** Numbers that look random, but are the same each time. */
const dice = (seed) => () => {
  seed = (seed * 16807) % 2147483647;
  return seed / 2147483647;
};
/** How many of `n` parts are ready: they come one by one during the work, and are all there without it. */
const built = (t, n, busy, pace = 3) => (busy ? Math.min(Math.floor(t / pace) % (n + 5), n) : n);

const CHECK = ['......g', '.....gg', 'g...gg.', 'gg.gg..', '.ggg...', '..g....'];
const BEETLE = [['.r.k.r..', '..rrrkk.', '.rrkrrkk', '..rrrkk.', '.r.r.r..'], ['r..k..r.', '..rrrkk.', '.rrkrrkk', '..rrrkk.', '..r.r.r.']];
const ROCKET = ['.....r.....', '....rrr....', '....rrr....', '...wwwww...', '...wwwww...', '..wwwwwww..', '..wwbbbww..', '..wwbBbww..',
  '..wwbbbww..', '..wwwwwwg..', '..wwwwwwg..', '..wwwwwwg..', '..rrrrrrr..', '..wwwwwwg..', '.owwwwwwgo.', 'oowwwwwwgoo', 'oowwwwwwgoo', 'oo.kkkkk.oo'];
const EGG = ['...ee...', '..elee..', '.elleee.', '.eleeed.', 'eeessede', 'eeessedd', 'eeeeeedd', '.eeeedd.', '..dddd..'];
const COIN = [['..yyyy..', '.yooooy.', 'yooyyooy', 'yooyyooy', 'yooyyooy', '.yooooy.', '..yyyy..'], ['...yy...', '..yooy..', '..yooy..', '..yooy..', '..yooy..', '..yooy..', '...yy...']];
const LETTER = ['wwwwwwwwwww', 'wrwwwwwwwrw', 'wwrwwwwwrww', 'wwwrwwwrwww', 'wwwwrrrwwww', 'wwwwwwwwwww', 'wwwwwwwwwww'];
const TELESCOPE = ['...........bb.', '........bbbbbb', '.....yybbbbbb.', '..bbbyybbbb...', 'kkbbbbyb......', 'kkbbb.........', '...ww.........', '..w.ww........', '..w..w........', '.w...ww.......', '.w....w.......', 'w.....ww......'];

export const WORLDS = {
  code: {
    label: 'Building site',
    tool: 'hammer',
    still(p) {
      p.box(0, 0, p.w, p.h, INK);
      for (let x = p.c % 14; x < p.w; x += 14) p.box(x, 0, 1, p.g, '#12283c');
      for (let y = p.g % 14; y < p.g; y += 14) p.box(0, y, p.w, 1, '#12283c');
      p.box(p.c - 52, p.g - 11, 11, 11, ORANGE);
      p.box(p.c - 52, p.g - 11, 11, 2, '#efae85');
      p.ground(YELLOW, AMBER, '#d08e08');
    },
    live(p, t, busy) {
      const [x, wide] = [p.c - 4, 11];
      const brick = (n, y) => {
        const color = LAYERS[Math.floor(n / 4) % 4];
        p.box(x + (n % 4) * wide, y, wide - 1, 9, color);
        p.box(x + (n % 4) * wide, y, wide - 1, 2, shade(color, 0.30));
      };
      const total = built(t, 16, busy, 5);
      for (let n = 0; n < total; n += 1) brick(n, p.g - 9 - Math.floor(n / 4) * 10);
      if (busy && total < 16) {
        const end = p.g - 9 - Math.floor(total / 4) * 10;
        const y = Math.max(2, end - 24 + (t % 5) * 6);
        p.box(x + (total % 4) * wide + 4, 0, 1, y, STEEL);
        p.box(x + (total % 4) * wide + 2, y - 2, 5, 2, SLATE);
        brick(total, y);
      }
    },
  },
  web: {
    label: 'Billboard',
    tool: 'brush',
    still(p) {
      p.tiles('#b6d8f8', '#aad0f4');
      p.cloud(p.c - 48, 9, '#ffffff');
      p.cloud(p.c - 22, 19, '#dfebf7');
      p.ground(BLUE, ROYAL, WINE);
      const [x, y] = [p.c - 6, p.g - 46];
      p.box(x + 8, p.g - 8, 3, 8, NAVY);
      p.box(x + 41, p.g - 8, 3, 8, NAVY);
      p.box(x, y, 52, 40, INK);
      p.box(x + 1, y + 1, 50, 6, ORANGE);
      [YELLOW, CREAM, SKY].forEach((color, n) => p.box(x + 3 + n * 4, y + 3, 2, 2, color));
      p.box(x + 1, y + 7, 50, 32, CREAM);
    },
    live(p, t, busy) {
      const [x, y] = [p.c - 4, p.g - 38];
      const parts = [[1, 2, 46, 7, ROYAL], [4, 4, 18, 3, AMBER], [1, 11, 16, 12, BLUE], [6, 15, 6, 8, NAVY], [20, 11, 27, 2, SLATE], [20, 15, 23, 2, STEEL],
        [20, 19, 13, 4, AMBER], [1, 25, 14, 5, SKY], [17, 25, 14, 5, STEEL], [33, 25, 14, 5, ORANGE]];
      parts.slice(0, built(t, parts.length, busy, 5)).forEach(([dx, dy, w, h, color]) => p.box(x + dx, y + dy, w, h, color));
    },
  },
  bugs: {
    label: 'Bug garden',
    tool: 'net',
    still(p) {
      p.tiles('#1f5a2c', '#246432');
      p.disc(p.c + 40, 12, 7, CREAM);
      p.disc(p.c + 43, 10, 6, '#246432');
      for (const [x, r] of [[-54, 9], [-40, 6], [50, 12], [62, 8], [-70, 12]]) p.disc(p.c + x, p.g - r + 4, r, PINE);
      p.box(p.c + 2, p.g - 20, 40, 3, BARK);
      p.box(p.c + 38, p.g - 30, 5, 30, BARK);
      p.box(p.c + 6, p.g - 25, 7, 5, GREEN);
      p.box(p.c + 24, p.g - 17, 8, 4, GREEN);
      p.ground(GREEN, '#237a33', PINE);
      const next = dice(11);
      for (let x = 2; x < p.w; x += 4 + Math.floor(next() * 7)) p.box(x, p.g - 2 - Math.floor(next() * 2), 1, 4, GREEN);
    },
    live(p, t, busy) {
      const colors = { r: AMBER, k: INK };
      const step = busy ? t : 0;
      const walk = (n, speed, long) => { const at = (step * speed + n * 19) % (long * 2); return at < long ? at : long * 2 - at; };
      p.map(BEETLE[step % 2], p.c - 6 + walk(0, 1, 34), p.g - 5, colors);
      p.map(BEETLE[(step + 1) % 2], p.c + 4 + walk(1, 0.6, 28), p.g - 25, { r: SKY, k: INK });
      p.map(BEETLE[step % 2], p.c + 6 + walk(2, 1.4, 26), p.g - 5, { r: RED, k: INK });
      for (let n = 0; n < 5; n += 1) if ((t + n * 5) % 16 < 9) p.box(p.c - 44 + n * 23, 14 + ((n * 13 + (t >> 2)) % 20), 2, 2, YELLOW);
    },
  },
  tests: {
    label: 'Laboratory',
    tool: 'tube',
    still(p) {
      p.tiles('#dbe1e5', '#e5e9ec');
      p.box(p.c + 18, p.g - 36, 32, 2, '#4d636b');
      [[20, ROYAL], [26, AMBER], [32, BLUE], [38, ORANGE], [44, SKY]].forEach(([x, color], n) => {
        const high = 6 + (n % 2) * 3;
        p.box(p.c + x, p.g - 36 - high, 4, high, '#ffffff');
        p.box(p.c + x, p.g - 36 - high + 3, 4, high - 3, color);
      });
      p.ground(STEEL, SLATE, '#3d4f54');
      p.box(p.c - 8, p.g - 12, 58, 3, NAVY);
      p.box(p.c - 5, p.g - 9, 3, 9, NAVY);
      p.box(p.c + 44, p.g - 9, 3, 9, NAVY);
    },
    live(p, t, busy) {
      const [x, base] = [p.c + 4, p.g - 13];
      p.box(x - 3, base - 21, 7, 2, '#ffffff');
      p.box(x - 2, base - 19, 5, 7, '#f3f3f3');
      for (let row = 0; row < 12; row += 1) {
        const half = 3 + Math.floor(row * 0.6);
        p.box(x - half, base - 12 + row, half * 2 + 1, 1, '#ffffff');
        p.box(x - half + 1, base - 12 + row, half * 2 - 1, 1, row < 4 ? '#f3f3f3' : row === 4 + (busy ? t % 2 : 0) ? CREAM : AMBER);
      }
      if (busy) for (let n = 0; n < 4; n += 1) p.box(x - 4 + ((n * 5 + t) % 9), base - 2 - ((t * 2 + n * 7) % 20), 2, 2, '#f1a635');
      for (let n = 0; n < 3; n += 1) {
        const up = busy ? (t + n * 11) % 33 : n * 9;
        p.map(CHECK, p.c + 24 + n * 8, p.g - 21 - (busy ? Math.floor(up / 3) : 0), { g: busy && up > 26 ? '#a5e0b0' : '#237a33' });
      }
    },
  },
  data: {
    label: 'Data hills',
    tool: 'block',
    still(p) {
      p.tiles('#f1a635', '#f3b04b');
      p.disc(p.c - 44, 14, 7, CREAM);
      p.ground(BLUE, ROYAL, WINE);
      const x = p.c - 58;
      for (let n = 0; n < 3; n += 1) {
        p.box(x, p.g - 8 - n * 8, 17, 7, ROYAL);
        p.box(x, p.g - 8 - n * 8, 17, 2, BLUE);
        p.box(x + 13, p.g - 4 - n * 8, 2, 2, YELLOW);
      }
    },
    live(p, t, busy) {
      [12, 19, 15, 27, 33, 41].forEach((high, n) => {
        const now = Math.max(5, Math.round(high + (busy ? Math.sin(t / 4 + n * 1.3) * 6 : 0)));
        const color = [INK, NAVY, ROYAL, '#2f6aa6', BLUE, '#ffffff'][n];
        p.box(p.c - 6 + n * 9, p.g - now, 8, now, color);
        p.box(p.c - 6 + n * 9, p.g - now, 8, 2, shade(color, 0.35));
      });
    },
  },
  docs: {
    label: 'Library',
    tool: 'quill',
    still(p) {
      p.box(0, 0, p.w, p.h, '#43310f');
      const next = dice(23);
      const colors = [ROYAL, AMBER, BLUE, ORANGE, CREAM, STEEL, SLATE, SKY, '#2f6aa6'];
      for (let y = p.g; y > -14; y -= 17) {
        p.box(0, y - 2, p.w, 2, WOOD);
        for (let x = 1; x < p.w;) {
          const wide = 2 + Math.floor(next() * 4);
          const high = 9 + Math.floor(next() * 5);
          if (next() > 0.12) {
            const color = colors[Math.floor(next() * colors.length)];
            p.box(x, y - 2 - high, wide, high, shade(color, -0.42));
          }
          x += wide + 1;
        }
      }
      p.ground(WOOD, BARK, '#43310f');
      p.box(p.c - 7, p.g - 45, 48, 45, WOOD);
      p.box(p.c - 5, p.g - 47, 48, 45, CREAM);
      p.box(p.c - 5, p.g - 47, 48, 1, '#ffffff');
    },
    live(p, t, busy) {
      const lines = [22, 38, 34, 39, 28, 0, 37, 40, 33, 19];
      const chars = lines.reduce((sum, n) => sum + n, 0);
      let left = busy ? (t * 3) % (chars + 40) : chars;
      lines.forEach((long, n) => {
        const now = Math.min(long, left);
        left = Math.max(0, left - long);
        if (now) p.box(p.c - 1, p.g - 43 + n * 4, now, n ? 2 : 3, n ? '#8799a2' : ROYAL);
        if (busy && now && now < long) p.box(p.c - 1 + now, p.g - 44 + n * 4, 2, 4, INK);
      });
    },
  },
  shop: {
    label: 'Market stall',
    tool: 'coin',
    still(p) {
      p.tiles('#dfebf7', '#d2e4f5');
      p.cloud(p.c - 50, 10, '#ffffff');
      p.ground(CREAM, '#f7cf86', AMBER);
      const x = p.c - 6;
      p.box(x + 1, p.g - 36, 2, 36, BARK);
      p.box(x + 51, p.g - 36, 2, 36, BARK);
      p.box(x, p.g - 13, 54, 13, WOOD);
      p.box(x, p.g - 13, 54, 2, '#e38f59');
      for (let n = 0; n < 5; n += 1) p.box(x + 10 + n * 10, p.g - 11, 1, 11, BARK);
      for (let n = 0; n < 9; n += 1) {
        const color = n % 2 ? '#ffffff' : ROYAL;
        p.box(x - 2 + n * 6 + (n ? 2 : 0), p.g - 44, 6, 9, color);
        p.box(x - 1 + n * 6 + (n ? 2 : 0), p.g - 35, 4, 2, color);
      }
      p.box(x, p.g - 45, 56, 1, INK);
      [[4, ORANGE], [20, AMBER], [36, BLUE]].forEach(([at, color]) => {
        for (let n = 0; n < 7; n += 1) {
          const [dx, dy] = n < 4 ? [n * 3, 0] : [(n - 4) * 3 + 1, -3];
          p.box(x + at + dx, p.g - 16 + dy, 3, 3, color);
          p.box(x + at + dx, p.g - 16 + dy, 1, 1, '#ffffff');
        }
      });
    },
    live(p, t, busy) {
      if (!busy) return;
      for (let n = 0; n < 2; n += 1) {
        const up = (t + n * 9) % 18;
        p.map(COIN[(t >> 1) % 2], p.c + 6 + n * 22, p.g - 20 - up, { y: YELLOW, o: AMBER });
      }
    },
  },
  ops: {
    label: 'Launch pad',
    tool: 'wrench',
    still(p) {
      p.tiles('#042e56', '#06325c');
      const next = dice(5);
      for (let n = 0; n < 26; n += 1) p.box(next() * p.w, next() * (p.g - 8), 1, 1, n % 4 ? '#3d82c4' : '#ffffff');
      p.disc(p.c - 46, 13, 6, SKY);
      p.box(p.c - 49, 11, 3, 2, '#8ec1f0');
      p.ground(STEEL, SLATE, '#3d4f54');
      for (let y = p.g - 46; y < p.g; y += 6) {
        p.box(p.c + 34, y, 2, 6, ORANGE);
        p.box(p.c + 43, y, 2, 6, ORANGE);
        p.line(p.c + 35, y, p.c + 43, y + 5, AMBER);
      }
      p.box(p.c + 10, p.g - 3, 22, 3, SLATE);
    },
    live(p, t, busy) {
      const [x, y] = [p.c + 15, p.g - 24 - (busy ? [0, 1, 1, 0, 2, 1][t % 6] : -3)];
      if (busy) {
        [[2, 7, YELLOW], [3, 5, CREAM], [4, 3, '#ffffff']].forEach(([dx, w, color], n) => p.box(x + dx, y + 18, w, 3 + ((t + n) % 3), color));
        for (let n = 0; n < 9; n += 1) {
          const far = (t * 2 + n * 5) % 26;
          p.disc(x + 5 + (n % 2 ? far : -far) * 0.9, p.g - 2 - (far > 14 ? 3 : 0), far > 18 ? 1 : 3, n % 3 ? '#e5e3e3' : STEEL);
        }
      }
      p.map(ROCKET, x, y, { r: AMBER, w: '#ffffff', g: '#cfd9e0', b: ROYAL, B: SKY, o: ORANGE, k: SLATE });
      for (let n = 0; n < 4; n += 1) p.box(p.c + 39, p.g - 40 + n * 11, 1, 2, (t + n) % 4 ? YELLOW : RED);
    },
  },
  security: {
    label: 'Castle',
    tool: 'key',
    still(p) {
      p.tiles('#2f6aa6', '#3570ad');
      p.cloud(p.c - 46, 9, '#8ec1f0');
      p.ground(BLUE, NAVY, INK);
      const x = p.c - 6;
      const wall = (at, top, wide) => {
        p.box(at, p.g - top, wide, top, STEEL);
        for (let y = p.g - top + 4, row = 0; y < p.g; y += 5, row += 1) {
          p.box(at, y, wide, 1, '#8799a2');
          for (let dx = row % 2 ? 3 : 7; dx < wide; dx += 8) p.box(at + dx, y - 4, 1, 4, '#8799a2');
        }
        for (let dx = 0; dx < wide; dx += 5) p.box(at + dx, p.g - top - 3, 3, 3, STEEL);
      };
      wall(x + 8, 26, 38);
      wall(x, 38, 12);
      wall(x + 42, 38, 12);
      p.box(x + 4, p.g - 30, 3, 6, NAVY);
      p.box(x + 46, p.g - 30, 3, 6, NAVY);
      p.box(x + 18, p.g - 17, 18, 17, NAVY);
      p.box(x + 20, p.g - 19, 14, 2, NAVY);
    },
    live(p, t, busy) {
      const x = p.c - 6;
      for (const at of [6, 48]) {
        p.box(x + at - 1, p.g - 47, 1, 9, INK);
        p.box(x + at, p.g - 47 + (t % 6 < 3 ? 0 : 1), 6, 4, AMBER);
      }
      const loose = busy && t % 14 < 7 ? 2 : 0;
      p.box(x + 23, p.g - 14 - loose, 8, 5, STEEL);
      p.box(x + 25, p.g - 12 - loose, 4, 5, NAVY);
      p.box(x + 21, p.g - 9, 12, 8, AMBER);
      p.box(x + 21, p.g - 9, 12, 2, YELLOW);
      p.box(x + 26, p.g - 6, 2, 3, INK);
      for (const at of [14, 38]) {
        p.box(x + at, p.g - 14, 2, 6, BARK);
        p.box(x + at - 1, p.g - 17 - (t % 2), 4, 3 + (t % 2), AMBER);
        p.box(x + at, p.g - 16, 2, 2, YELLOW);
      }
    },
  },
  design: {
    label: 'Studio in the hills',
    tool: 'brush',
    still(p) {
      p.bands([CREAM, YELLOW, AMBER, ORANGE]);
      p.disc(p.c - 40, 22, 9, '#ffffff');
      for (const [x, high, color] of [[-66, 22, WINE], [-26, 16, ROYAL], [58, 26, WINE], [30, 15, ROYAL]]) {
        for (let n = 0; n < high; n += 2) p.box(p.c + x - n, p.g - high + n, n * 2 + 2, 2, color);
      }
      p.ground(ROYAL, NAVY, INK);
      const x = p.c - 3;
      p.line(x + 6, p.g - 1, x + 12, p.g - 46, BARK);
      p.line(x + 7, p.g - 1, x + 13, p.g - 46, BARK);
      p.line(x + 36, p.g - 1, x + 30, p.g - 46, BARK);
      p.line(x + 37, p.g - 1, x + 31, p.g - 46, BARK);
      p.box(x, p.g - 42, 44, 31, BARK);
      p.box(x + 1, p.g - 41, 42, 29, '#ffffff');
      p.box(x - 1, p.g - 11, 46, 2, WOOD);
    },
    live(p, t, busy) {
      const [x, y] = [p.c, p.g - 39];
      const wide = busy ? Math.min(38, (t * 1.5) % 52) : 38;
      for (let n = 0; n < wide; n += 1) {
        const hill = Math.round(8 + Math.sin(n / 5) * 4);
        const near = Math.round(4 + Math.sin(n / 7 + 2) * 3);
        p.box(x + n, y, 1, 25, SKY);
        p.box(x + n, y + 25 - hill - 4, 1, hill + 4, BLUE);
        p.box(x + n, y + 25 - near - 3, 1, near + 3, ROYAL);
      }
      if (wide > 32) p.disc(x + 28, y + 6, 3, AMBER);
    },
  },
  machine: {
    label: 'Egg line',
    tool: 'wrench',
    still(p) {
      p.tiles('#9eb2bd', '#a8bac4');
      p.box(0, 6, p.w, 4, '#4d636b');
      for (let x = 10; x < p.w; x += 26) p.box(x, 4, 4, 8, '#3d4f54');
      p.ground(ROYAL, NAVY, INK);
      p.box(p.c - 8, p.g - 10, p.w, 3, INK);
      for (let x = p.c - 4; x < p.w; x += 14) p.box(x, p.g - 5, 3, 5, SLATE);
    },
    live(p, t, busy) {
      const step = busy ? t : 0;
      for (let x = p.c - 8 + (step % 6); x < p.w; x += 6) p.box(x, p.g - 9, 2, 1, AMBER);
      for (let x = p.c - 6; x < p.w; x += 9) p.disc(x, p.g - 6, 1, STEEL);
      for (let n = 0; n < 5; n += 1) {
        const x = p.c - 10 + ((step + n * 20) % 100);
        if (x > p.w) continue;
        const done = x > p.c + 24;
        p.map(EGG, x + 1, p.g - 20, { e: ORANGE, l: '#f0b892', d: WOOD, s: done ? ROYAL : ORANGE });
      }
      // The arm goes down each time an egg is below it, and puts a stamp on it.
      const down = busy ? [0, 1, 3, 6, 8, 8, 6, 3, 1, 0][Math.floor((step % 20) / 2)] : 0;
      const x = p.c + 24;
      p.box(x + 3, 10, 4, 12 + down, AMBER);
      p.box(x + 4, 10, 1, 12 + down, YELLOW);
      p.box(x, 20 + down, 10, 4, INK);
      p.box(x, 24 + down, 2, 3, INK);
      p.box(x + 8, 24 + down, 2, 3, INK);
    },
  },
  research: {
    label: 'Observatory',
    tool: 'quill',
    still(p) {
      p.tiles('#0c3966', '#0e3e6e');
      const next = dice(31);
      for (let n = 0; n < 40; n += 1) p.box(next() * p.w, next() * (p.g - 6), 1, 1, n % 3 ? BLUE : '#ffffff');
      p.disc(p.c - 40, 16, 8, ORANGE);
      p.box(p.c - 47, 13, 13, 2, AMBER);
      p.box(p.c - 45, 19, 12, 2, WOOD);
      p.line(p.c - 53, 20, p.c - 27, 12, YELLOW);
      p.line(p.c - 53, 21, p.c - 27, 13, YELLOW);
      for (let n = 0; n < 7; n += 1) p.box(p.c - 14 - n * 3, p.g - 7 + n, 64 + n * 6, 1, '#2f6aa6');
      p.ground(BLUE, NAVY, INK);
      p.map(TELESCOPE, p.c - 6, p.g - 19, { b: SKY, y: YELLOW, k: ORANGE, w: STEEL });
    },
    live(p, t, busy) {
      const points = [[14, 14], [24, 9], [33, 16], [44, 12], [40, 26], [28, 29], [33, 16]].map(([x, y]) => [p.c + x, y]);
      const lines = built(t, points.length - 1, busy, 6);
      for (let n = 0; n < lines; n += 1) p.line(...points[n], ...points[n + 1], '#8ec1f0');
      points.forEach(([x, y], n) => p.box(x - 1, y - 1, 3, 3, n <= lines ? YELLOW : BLUE));
      const fall = t % 60;
      if (busy && fall < 9) p.line(p.c + 2 + fall * 5, 3 + fall * 2, p.c - 6 + fall * 5, fall * 2, '#ffffff');
    },
  },
  mail: {
    label: 'Post office',
    tool: 'letter',
    still(p) {
      p.tiles('#e38f59', '#e79a68');
      p.cloud(p.c - 48, 10, CREAM);
      p.cloud(p.c + 6, 6, CREAM);
      p.ground(YELLOW, AMBER, '#d08e08');
      const x = p.c + 28;
      p.box(x + 8, p.g - 12, 4, 12, BARK);
      p.box(x, p.g - 30, 21, 19, ROYAL);
      p.box(x + 1, p.g - 32, 19, 2, ROYAL);
      p.box(x + 1, p.g - 32, 19, 2, BLUE);
      p.box(x + 4, p.g - 26, 13, 3, INK);
      p.box(x + 4, p.g - 19, 13, 4, CREAM);
      p.box(x + 21, p.g - 30, 2, 8, CREAM);
      p.box(x + 21, p.g - 30, 6, 3, CREAM);
    },
    live(p, t, busy) {
      for (let n = 0; n < 3; n += 1) {
        const way = busy ? ((t * 0.8 + n * 14) % 42) / 42 : [0.2, 0.5, 0.75][n];
        p.map(LETTER, p.c - 10 + way * 42, p.g - 17 - Math.sin(way * Math.PI) * 24, { w: '#ffffff', r: ROYAL });
      }
    },
  },
  camp: {
    label: 'Camp',
    tool: 'hammer',
    still(p) {
      p.bands([INK, NAVY, ROYAL, WOOD, ORANGE]);
      const next = dice(3);
      for (let n = 0; n < 16; n += 1) p.box(next() * p.w, next() * (p.g * 0.4), 1, 1, CREAM);
      for (const x of [-62, -50, -38, 50, 62]) {
        const high = 22 + (Math.abs(x) % 9);
        for (let n = 0; n < high; n += 1) p.box(p.c + x - Math.floor((n % 8) / 1.6) - Math.floor(n / 8), p.g - high + n, 1 + 2 * (Math.floor((n % 8) / 1.6) + Math.floor(n / 8)), 1, INK);
      }
      p.ground(ROYAL, NAVY, INK);
      for (let n = 0; n < 22; n += 1) {
        p.box(p.c + 26 - n, p.g - 22 + n, n * 2 + 1, 1, n % 6 < 3 ? YELLOW : AMBER);
        if (n > 7) p.box(p.c + 26 - Math.floor((n - 7) / 2), p.g - 22 + n, (n - 7) + 1, 1, INK);
      }
    },
    live(p, t) {
      const x = p.c - 6;
      p.box(x - 4, p.g - 2, 10, 2, BARK);
      [[-3, 8, 5, RED], [-2, 6, 7, AMBER], [-1, 4, 5, YELLOW]].forEach(([dx, w, h, color], n) => {
        const high = h + ((t + n) % 3);
        p.box(x + dx, p.g - 2 - high, w, high, color);
      });
      for (let n = 0; n < 3; n += 1) p.box(x + ((t + n * 3) % 5) - 1, p.g - 12 - ((t + n * 6) % 18), 1, 1, YELLOW);
    },
  },
};

// The words that belong to a world. The domain comes first: a wrong price is work for the shop.
const WORDS = {
  shop: /\b(carts?|shops?|webshop|invoices?|vat|pric(e|es|ing)|payments?|orders?|checkout|customers?|discounts?|btw|factu\w+|winkel\w*|bestelling\w*|betaling\w*|korting\w*)\b/gi,
  data: /\b(sql|databases?|quer(y|ies)|data|csv|excel|spreadsheets?|reports?|charts?|dashboards?|analy\w+|statistics|postgres|migrations?|rapport\w*|grafiek\w*|cijfers)\b/gi,
  security: /\b(auth\w*|log-?ins?|passwords?|tokens?|security|permissions?|oauth|encrypt\w*|secrets?|vulnerab\w+|wachtwoord\w*|beveilig\w+|inlog\w*)\b/gi,
  ops: /\b(deploy\w*|docker\w*|kubernetes|helm|ci|cd|pipelines?|servers?|cloud|azure|aws|terraform|releases?|infra\w*|nginx|monitoring|uitrol\w*)\b/gi,
  machine: /\b(machines?|sensors?|plc|robots?|factory|conveyors?|motors?|firmware|embedded|iot|hardware|eggs?|fabriek\w*|eieren|ei)\b/gi,
  mail: /\b(e-?mails?|letters?|newsletters?|replies|reply|inbox|brief|brieven|nieuwsbrief|bericht\w*)\b/gi,
  web: /\b(css|html|ui|front-?end|web|pages?|website\w*|svelte\w*|react|vue|angular|buttons?|layouts?|components?|navbar|browser|responsive|pagina\w*|knop\w*|scherm\w*|formulier\w*)\b/gi,
  design: /\b(designs?|logos?|icons?|images?|colou?rs?|illustrations?|mock-?ups?|figma|draw\w*|brand\w*|ontwerp\w*|kleur\w*|teken\w*)\b/gi,
  tests: /\b(tests?|testing|coverage|qa|unit|e2e|playwright|jest|vitest|xunit|testen)\b/gi,
  bugs: /\b(bugs?|fix\w*|errors?|crash\w*|broken|wrong|debug\w*|exceptions?|regressions?|fout\w*|kapot|repareer\w*|oploss\w*)\b/gi,
  docs: /\b(docs?|documentation|readme|stor(y|ies)|articles?|blogs?|texts?|manuals?|summar\w+|translat\w+|changelog|verhaal|verhalen|schrijf\w*|vertaal\w*|handleiding\w*)\b/gi,
  research: /\b(research|compar\w+|investigat\w+|find out|stud(y|ies)|explain|why|options|onderzoek\w*|vergelijk\w*|waarom|uitleg\w*)\b/gi,
  code: /\b(code|functions?|class(es)?|apis?|refactor\w*|scripts?|modules?|rust|python|java\w*|typescript|c#|implement\w*|build|endpoints?|functies?|bouw\w*)\b/gi,
};

/** Chooses the world that fits the work of an agent. */
export function worldOf(desk) {
  if (WORLDS[desk.look.world]) return desk.look.world;
  const task = desk.tasks.find((one) => one.state === 'doing');
  const [last = '', ...before] = desk.work ?? [];
  const texts = [[task?.text, 6], [last, 6], ...before.map((text) => [text, 1]), [desk.role, 3], [desk.folder.split(/[\\/]/).slice(-2).join(' ').replace(/[-_.]/g, ' '), 2]];
  let [best, most] = ['', 0];
  for (const [world, words] of Object.entries(WORDS)) {
    const score = texts.reduce((sum, [text, weight]) => sum + (text?.match(words)?.length ?? 0) * weight, 0);
    if (score > most) [best, most] = [world, score];
  }
  return best || (last || task ? 'code' : 'camp');
}

// The scenes on the page

const shown = new Map();
const still = matchMedia('(prefers-reduced-motion: reduce)');
let clock = 0;

/** Puts a pixel drawing in an element. `draw(p, t)` runs for each frame, and `back(p)` once for each size and key. */
function show(holder, scene) {
  const old = shown.get(holder);
  if (old) Object.assign(old, scene);
  else {
    const canvas = document.createElement('canvas');
    holder.replaceChildren(canvas);
    shown.set(holder, { canvas, ctx: canvas.getContext('2d'), size: '', missing: 0, ...scene });
  }
  if (holder.isConnected) paint(holder, shown.get(holder));
}

function paint(holder, scene) {
  const { clientWidth, clientHeight } = holder;
  if (!clientWidth || !clientHeight) return;
  // One pixel of a drawing is a whole number of pixels on the screen. That keeps the squares equal.
  const ratio = window.devicePixelRatio || 1;
  const dot = Math.max(1, Math.round((clientHeight * ratio) / scene.high));
  const [w, h] = [Math.ceil((clientWidth * ratio) / dot), Math.ceil((clientHeight * ratio) / dot)];
  const size = `${w} ${h} ${dot} ${scene.key}`;
  if (scene.size !== size) {
    scene.size = size;
    Object.assign(scene.canvas, { width: w, height: h });
    scene.canvas.style.width = `${(w * dot) / ratio}px`;
    scene.canvas.style.height = `${(h * dot) / ratio}px`;
    scene.back = document.createElement('canvas');
    Object.assign(scene.back, { width: w, height: h });
    scene.still?.(painter(scene.back.getContext('2d'), w, h));
  }
  scene.ctx.clearRect(0, 0, w, h);
  scene.ctx.drawImage(scene.back, 0, 0);
  scene.draw(painter(scene.ctx, w, h), still.matches ? 40 : clock);
}

setInterval(() => {
  if (document.hidden) return;
  clock += 1;
  for (const [holder, scene] of shown) {
    if (!holder.isConnected) {
      // A form is drawn before it is on the page, so an element gets some time to arrive.
      scene.missing += 1;
      if (scene.missing > 40) shown.delete(holder);
    } else if (!still.matches || scene.size === '') paint(holder, scene);
  }
}, 130);
addEventListener('resize', () => shown.forEach((scene, holder) => { if (holder.isConnected) paint(holder, scene); }));

const agent = (p, look, pose, frame, x, y, tool) => p.ctx.drawImage(sprite(look, pose, frame, tool), x - 14, y - 26);

function bubble(p, x, y, sign) {
  p.box(x, y, 13, 11, INK);
  p.box(x + 1, y - 1, 11, 13, INK);
  p.box(x + 1, y, 11, 11, '#ffffff');
  p.box(x + 1, y + 11, 3, 2, INK);
  p.box(x + 1, y + 10, 2, 2, '#ffffff');
  if (sign === '!') { p.box(x + 5, y + 2, 3, 5, RED); p.box(x + 5, y + 8, 3, 2, RED); } else p.map(LETTER, x + 1, y + 2, { w: SKY, r: ROYAL });
}

/** Shows an agent in a world. Without work it is evening, and the agent sits down. */
export function showWorld(holder, { world, look, status, notes = 0 }) {
  const { still: back, live, tool } = WORLDS[world] ?? WORLDS.code;
  const light = document.documentElement.dataset.theme === 'light';
  show(holder, {
    key: world,
    high: 66,
    still: back,
    draw(p, t) {
      const busy = status === 'busy';
      const x = p.c - 24;
      live(p, t, busy);
      if (status === 'idle' && world !== 'camp') {
        // First everything becomes Moba blue, then darker.
        p.ctx.globalCompositeOperation = 'color';
        p.box(0, 0, p.w, p.h, 'rgb(47 106 166 / .78)');
        p.ctx.globalCompositeOperation = 'multiply';
        p.box(0, 0, p.w, p.h, light ? '#c3d3e3' : '#8298ae');
        p.ctx.globalCompositeOperation = 'source-over';
      }
      if (THINGS[look.item]) {
        const [rows, colors] = THINGS[look.item];
        p.map(rows, x - 21, p.g + 1 - rows.length, colors);
      }
      if (busy) agent(p, look, 'work', (t >> 1) % 2, x, p.g, tool);
      else if (status === 'waiting') {
        agent(p, look, 'wait', (t >> 2) % 2, x, p.g);
        bubble(p, x + 9, p.g - 37 - ((t >> 2) % 2), '!');
      } else {
        agent(p, look, t % 34 < 2 ? 'blink' : 'sit', 0, x, p.g);
        if (notes) bubble(p, x + 9, p.g - 34 - ((t >> 3) % 2), 'letter');
      }
    },
  });
}

/** The agents on a stair of blocks, for the top of the overview. */
export function showParade(holder, agents) {
  const heights = [1, 2, 1, 3, 2, 3];
  const side = 20;
  const colors = [ROYAL, '#2f6aa6', ORANGE, AMBER];
  show(holder, {
    key: 'parade',
    high: 92,
    still(p) {
      const left = p.w - heights.length * side;
      heights.forEach((high, n) => {
        for (let level = 0; level < high; level += 1) p.box(left + n * side, p.h - (level + 1) * side, side, side, colors[(level + (n % 2 ? 1 : 0)) % 4]);
      });
    },
    draw(p, t) {
      const left = p.w - heights.length * side;
      // First one agent on each block, then a second one next to it.
      const order = [3, 1, 4, 5, 2, 0];
      agents.slice(0, 12).forEach(({ look, status }, n) => {
        const column = order[n % 6];
        const pair = agents.length > 6 + (n % 6);
        const x = left + column * side + side / 2 + (pair ? (n < 6 ? -5 : 6) - (column === 5 ? 3 : 0) : 0);
        const y = p.h - heights[column] * side;
        if (status === 'busy') agent(p, look, 'work', ((t + n) >> 1) % 2, x, y);
        else if (status === 'waiting') agent(p, look, 'wait', ((t + n) >> 2) % 2, x, y);
        else agent(p, look, (t + n * 7) % 34 < 2 ? 'blink' : 'sit', 0, x, y);
      });
    },
  });
}
