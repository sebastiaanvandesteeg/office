// Draws the agents, pixel by pixel. worlds.js puts them in a world, and `face` makes the icons.
//
// A drawing is a list of rows. Each letter is a color, and a dot is transparent.

export const SKINS = ['#f6d7c0', '#eabf9f', '#d19a74', '#a9714b', '#7d4f33', '#573524'];
export const HAIRS = ['#22201f', '#4a2f22', '#8a5a33', '#c9973f', '#b4452c', '#8d9297', '#e6e2da'];
export const SHIRTS = ['#2f6aa6', '#e38f59', '#237a33', '#f1a635', '#0c467f', '#8ec1f0', '#bd3017', '#9eb2bd'];
// Agents from before the Moba colors get the shirt at the same place in the list.
const OLD_SHIRTS = ['#5865f2', '#eb459e', '#2fa36b', '#e67e22', '#8e5bd0', '#1f9fb5', '#d9463e', '#d6a11d'];
export const newShirt = (shirt) => SHIRTS[OLD_SHIRTS.indexOf(shirt)] ?? shirt;
export const STYLES = ['short', 'side', 'curly', 'long', 'bun', 'cap', 'bald'];
export const ITEMS = ['plant', 'mug', 'books', 'duck', 'lamp', 'none'];

const pick = (list) => list[Math.floor(Math.random() * list.length)];

export const randomLook = () => ({
  skin: pick(SKINS),
  hair: pick(HAIRS),
  hairStyle: pick(STYLES.slice(0, 5)),
  shirt: pick(SHIRTS),
  glasses: Math.random() < 0.3,
  headset: Math.random() < 0.3,
  item: pick(ITEMS.slice(0, 5)),
  world: '',
});

const valid = (value, fallback) => (/^#[0-9a-f]{6}$/i.test(value ?? '') ? value : fallback);

/** Mixes a color with black (amount below 0) or white (amount above 0). */
export function shade(hex, amount) {
  const to = amount < 0 ? 0 : 255;
  const part = (at) => {
    const value = parseInt(hex.slice(at, at + 2), 16);
    return Math.round(value + (to - value) * Math.abs(amount)).toString(16).padStart(2, '0');
  };
  return `#${part(1)}${part(3)}${part(5)}`;
}

// The parts. The head is 12 wide, and the hair is one wider at both sides.

const HEAD = [
  '..ssssssss..',
  '.ssssssssss.',
  '.ssssssssss.',
  '.ssssssssss.',
  '.ssssssssss.',
  '.ssssssssss.',
  '.scssssssca.',
  '.sssssssssa.',
  '..ssssssaa..',
];

// The first number is the row where the hair starts, counted from the top of the head.
const HAIR = {
  short: [-1, [
    '...hhhhhhhh...',
    '..hhhhhhhhhH..',
    '..hhhhhhhhhH..',
    '..hhhh..hhhH..',
    '..h........H..',
    '..h........H..',
  ]],
  side: [-1, [
    '....hhhhhhhh..',
    '..hhhhhhhhhhH.',
    '..hhhhhhhhhhH.',
    '..hhhhhhh..HH.',
    '..hhhh......H.',
    '..hh..........',
    '..h...........',
  ]],
  curly: [-3, [
    '....hh..hh....',
    '..hhhhhhhhhH..',
    '.hhhHhhhHhhhH.',
    '.hhhhhhhhhhhH.',
    'hhHhhHhhhHhhhH',
    'hhhh.hh..hhhhH',
    '.hh.........HH',
    'hhh.........HH',
    '.hh.........H.',
  ]],
  long: [-1, [
    '...hhhhhhhh...',
    '..hhhhhhhhhH..',
    '.hhhhhhhhhhhH.',
    '.hhhhhh..hhhH.',
    '.hhh......hHH.',
    '.hh........HH.',
    '.hh........HH.',
    '.hh........HH.',
    '.hh........HH.',
    '.hh........HH.',
    '.hhh......HHH.',
    '.hh........HH.',
  ]],
  bun: [-4, [
    '.....hhhH.....',
    '.....hhhH.....',
    '......HH......',
    '...hhhhhhhh...',
    '..hhhhhhhhhH..',
    '..hhhhhhhhhH..',
    '..hhh....hhH..',
    '..h........H..',
  ]],
  cap: [-1, [
    '...kkkkkkkk...',
    '..kkkkkkkkkK..',
    '..kkkkkkkkkK..',
    '..KKKKKKKKKKKK',
    '..h........H..',
    '..h........H..',
  ]],
  bald: [0, ['....ll........', '...l..........']],
};

const LEGS = ['...pppppp...', '...pp..pp...', '...bb..bb...'];
const BODY = {
  stand: ['...tttttt...', '..tttttttt..', '.tTttttttTt.', '.tTttttttTt.', '.sTttttttTs.', ...LEGS],
  high: ['...tttttt...', '..ttttttttTs', '..tttttTTTTs', '..tTtttttT..', '..sTtttttT..', ...LEGS],
  low: ['...tttttt...', '..tttttttT..', '..ttttttTTT.', '..tTttttTTTs', '..sTtttttTTs', ...LEGS],
  raised: ['...ttttttTT.', '..ttttttttT.', '.tTttttttT..', '.tTttttttT..', '.sTttttttT..', ...LEGS],
  sit: ['............', '...tttttt...', '..tttttttt..', '.tTttttttTt.', '.tTttttttTt.', '..sspppps s.'.replace(' ', 's'), '..pppppppp..', '..bbb..bbb..'],
};

// What the agent has in the hand. The lower left corner is the grip.
const TOOLS = {
  brush: ['...r', '..rr', '.yy.', 'w...'],
  hammer: ['.gggg', '.gggg', '..ww.', '.ww..', 'ww...'],
  net: ['..www.', '.w.w.w', '.ww.ww', '.w.w.w', '..www.', '.w....', 'w.....'],
  quill: ['...bb', '..bbb', '.bbb.', '.bb..', 'k....'],
  key: ['..yyy', '..y.y', '..yyy', '.yy..', 'yy...'],
  tube: ['..ww', '..nn', '..nn', '.ww.', 'w...'],
  letter: ['wwwwwww', 'wrwwwrw', 'wwrwrww', 'wwwrwww', 'wwwwwww'],
  wrench: ['.g..g', '.gggg', '..gg.', '.gg..', 'gg...'],
  coin: ['.yy.', 'yooy', 'yooy', '.yy.'],
  block: ['ooooo', 'oyyyo', 'oyyyo', 'ooooo'],
};
const TOOL_COLORS = { r: '#bd3017', y: '#f1a635', w: '#ffffff', g: '#8799a2', b: '#b6d8f8', k: '#041423', n: '#6fca80', o: '#e38f59' };

/** The things that an agent takes along, 9 wide. */
export const THINGS = {
  plant: [['...g..g..', '.g.gg.gg.', '.ggggggg.', '..gGgGg..', '...ggg...', '..ooooo..', '..oooOO..', '...oOO...'], { g: '#6fca80', G: '#237a33', o: '#e38f59', O: '#c17d4d' }],
  mug: [['..w...w..', '...w...w.', '.........', '.rrrrrr..', '.rrrrrrrr', '.rrrrrr.r', '.rrrrrrr.', '.rrrrrr..'], { w: '#ffffff', r: '#0c467f' }],
  books: [['.........', '..yyyyyy.', '..yyyyyy.', '.bbbbbbb.', '.bbbbbbb.', '.rrrrrrrr', '.rrrrrrrr', '.........'].slice(0, 7), { y: '#f1a635', b: '#3d82c4', r: '#0c467f' }],
  duck: [['...yyy...', '...yky...', '...yyyoo.', 'y..yyy...', 'yyyyyyyy.', 'yyyYYyyy.', '.yyyyyy..'], { y: '#f7cf86', Y: '#f1a635', k: '#041423', o: '#e38f59' }],
  lamp: [['..rrrr...', '.rrrrrr..', '.yyyyyy..', '....k....', '....k....', '....k....', '..kkkkk..'], { r: '#f1a635', y: '#fdeccc', k: '#4d636b' }],
};

const [WIDTH, HEIGHT, LEFT, TOP] = [30, 30, 8, 9];

/**
 * One agent as a grid of colors.
 * Poses: "face", "work" (frames 0 and 1), "wait" (frames 0 and 1), "sit" and "blink" (sits with closed eyes).
 */
function compose(look, pose, frame, tool) {
  const cells = new Array(WIDTH * HEIGHT).fill('');
  const put = (x, y, color) => {
    if (x >= 0 && y >= 0 && x < WIDTH && y < HEIGHT) cells[y * WIDTH + x] = color;
  };
  const stamp = (rows, x, y, colors) => rows.forEach((row, dy) => [...row].forEach((letter, dx) => {
    if (colors[letter]) put(x + dx, y + dy, colors[letter]);
  }));
  const skin = valid(look.skin, SKINS[1]);
  const hair = valid(look.hair, HAIRS[1]);
  const shirt = valid(look.shirt, SHIRTS[0]);
  const colors = {
    s: skin, a: shade(skin, -0.14), c: shade(skin, -0.06), l: shade(skin, 0.45), h: hair, H: shade(hair, hair === HAIRS[0] ? 0.16 : -0.24),
    t: shirt, T: shade(shirt, -0.24), k: shade(shirt, -0.32), K: shade(shirt, -0.52), p: '#0c3966', b: '#041423',
  };
  const sits = pose === 'sit' || pose === 'blink';
  const works = pose === 'work';
  const y = TOP + (sits ? 1 : works && frame ? 1 : 0);
  const body = works ? (frame ? 'low' : 'high') : pose === 'wait' ? 'raised' : sits ? 'sit' : 'stand';

  stamp(BODY[body], LEFT, TOP + 9, colors);
  stamp(HEAD, LEFT, y, colors);
  // The eyes look at the work, or at you.
  const eyes = works ? [5, 9] : [3, 8];
  for (const x of eyes) {
    if (pose === 'blink') {
      put(LEFT + x, y + 5, colors.K);
      put(LEFT + x - 1, y + 5, colors.a);
    } else {
      put(LEFT + x, y + 4, '#041423');
      put(LEFT + x, y + 5, '#041423');
    }
  }
  if (!works) for (const x of [5, 6]) put(LEFT + x, y + 7, shade(skin, -0.45));
  const [start, rows] = HAIR[look.hairStyle] ?? HAIR.short;
  stamp(rows, LEFT - 1, y + start, colors);
  if (look.glasses) {
    for (const x of eyes) {
      for (const dx of [-1, 0, 1]) put(LEFT + x + dx, y + 3, '#041423');
      for (const [dx, dy] of [[-1, 4], [1, 4], [-1, 5], [1, 5]]) put(LEFT + x + dx, y + dy, '#eaf6ff');
    }
    for (let x = eyes[0] + 2; x < eyes[1] - 1; x += 1) put(LEFT + x, y + 3, '#041423');
  }
  if (look.headset) {
    const top = y - 2;
    for (let x = 2; x < 10; x += 1) put(LEFT + x, top, '#3d4f54');
    for (const x of [1, 10]) put(LEFT + x, top + 1, '#3d4f54');
    for (const x of [0, 11]) for (let dy = 2; dy < 5; dy += 1) put(LEFT + x, top + dy, '#3d4f54');
    for (const x of [0, 11]) for (let dy = 3; dy < 7; dy += 1) { put(LEFT + x, y + dy, '#f1a635'); put(LEFT + x + (x ? 1 : -1), y + dy, '#3d4f54'); }
  }
  if (pose === 'wait') {
    const x = LEFT + 11 + frame;
    for (let dy = 5; dy < 10; dy += 1) { put(LEFT + 11, TOP + dy + 1, colors.T); put(LEFT + 12, TOP + dy, colors.t); }
    for (const [dx, dy] of [[0, 2], [1, 2], [0, 3], [1, 3], [1, 4], [0, 4], [2, 3]]) put(x + dx, TOP + dy, colors.s);
  }
  if (works && TOOLS[tool]) {
    const shape = TOOLS[tool];
    stamp(shape, LEFT + 12, TOP + (frame ? 13 : 11) - shape.length + 1, TOOL_COLORS);
  }
  return cells;
}

const SPRITES = new Map();

/** The agent as a small canvas with a light edge, like a sticker. The feet are at x 14 and y 26. */
export function sprite(look, pose, frame = 0, tool = '') {
  const key = JSON.stringify([look, pose, frame, tool]);
  if (SPRITES.has(key)) return SPRITES.get(key);
  if (SPRITES.size > 600) SPRITES.clear();
  const cells = compose(look, pose, frame, tool);
  const canvas = document.createElement('canvas');
  Object.assign(canvas, { width: WIDTH, height: HEIGHT });
  const ctx = canvas.getContext('2d');
  const at = (x, y) => (x >= 0 && y >= 0 && x < WIDTH && y < HEIGHT ? cells[y * WIDTH + x] : '');
  for (let y = 0; y < HEIGHT; y += 1) {
    for (let x = 0; x < WIDTH; x += 1) {
      const color = at(x, y) || (y < 26 && (at(x - 1, y) || at(x + 1, y) || at(x, y - 1) || at(x, y + 1)) ? '#ffffff' : '');
      if (!color) continue;
      ctx.fillStyle = color;
      ctx.fillRect(x, y, 1, 1);
    }
  }
  SPRITES.set(key, canvas);
  return canvas;
}

const FACES = new Map();

/** The icon of an agent: the head and the shoulders, 16 by 16 pixels. */
export function face(look) {
  const key = JSON.stringify(look);
  if (FACES.has(key)) return FACES.get(key);
  const cells = compose(look, 'face', 0);
  const paths = new Map();
  for (let y = 0; y < 16; y += 1) {
    for (let x = 0; x < 16;) {
      const color = cells[(y + TOP - 4) * WIDTH + x + LEFT - 2];
      let end = x + 1;
      while (end < 16 && cells[(y + TOP - 4) * WIDTH + end + LEFT - 2] === color) end += 1;
      if (color) paths.set(color, `${paths.get(color) ?? ''}M${x} ${y}h${end - x}v1H${x}z`);
      x = end;
    }
  }
  const svg = `<svg viewBox="0 0 16 16" shape-rendering="crispEdges" aria-hidden="true" focusable="false">${[...paths].map(([color, d]) => `<path fill="${color}" d="${d}"/>`).join('')}</svg>`;
  if (FACES.size > 300) FACES.clear();
  FACES.set(key, svg);
  return svg;
}

/** The icon for you. */
export const YOU = '<svg viewBox="0 0 16 16" shape-rendering="crispEdges" aria-hidden="true"><path fill="#ffffff" d="M5 3h6v1h1v5h-1v1H5V9H4V4h1zM3 12h10v1h1v3H2v-3h1z"/></svg>';
