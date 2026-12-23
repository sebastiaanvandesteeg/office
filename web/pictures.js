// The pixel art pictures, for the pages of the agents and for the settings. Each letter is a color.

const DOTS = {
  k: '#041423', w: '#ffffff', c: '#fdeccc', y: '#f7cf86', a: '#f1a635', o: '#e38f59', r: '#d9472b', b: '#3d82c4', s: '#b6d8f8', g: '#6fca80', p: '#237a33',
  t: '#c17d4d', T: '#7a4a26', e: '#9eb2bd', d: '#4d636b', f: '#eabf9f',
};
const PICTURES = {
  sun: ['.....a.....', '.a...a...a.', '..a.....a..', '....yyy....', '...yyyyy...', 'aa.yyyyy.aa', '...yyyyy...', '....yyy....', '..a.....a..', '.a...a...a.', '.....a.....'],
  cloud: ['....www....', '...wwwww...', '..wwwwwwww.', '.wwwwwwwwww', '.wwwwwwwwww', '..ssssssss.'],
  rain: ['....www....', '..wwwwwww..', '.wwwwwwwww.', '.sssssssss.', '...........', '..b..b..b..', '..b..b..b..', '...........', '...b..b....', '...b..b....'],
  snow: ['....www....', '..wwwwwww..', '.wwwwwwwww.', '.sssssssss.', '...........', '..w..w..w..', '...........', '....w..w...', '...........', '..w..w..w..'],
  storm: ['....eee....', '..eeeeeee..', '.eeeeeeeee.', '.ddddddddd.', '.....yy....', '....yy.....', '...yyyy....', '.....yy....', '....yy.....', '....y......'],
  star: ['.....y.....', '.....y.....', '....yyy....', '....yyy....', 'yyyyyyyyyyy', '.yyyyyyyyy.', '..yyyyyyy..', '..aaaaaaa..', '.aaaa.aaaa.', '.aa.....aa.'],
  heart: ['..rr...rr..', '.rrrr.rrrr.', 'rrwrrrrrrrr', 'rwrrrrrrrrr', 'rrrrrrrrrrr', '.rrrrrrrrr.', '..rrrrrrr..', '...rrrrr...', '....rrr....', '.....r.....'],
  clock: ['...eeeee...', '..ewwwwwe..', '.ewwwbwwwe.', 'ewwwwbwwwwe', 'ewwwwbwwwwe', 'ewwwwbbbwwe', 'ewwwwwwwwwe', 'ewwwwwwwwwe', '.ewwwwwwwe.', '..ewwwwwe..', '...eeeee...'],
  calendar: ['..e.....e..', '.rrrrrrrrr.', '.rrrrrrrrr.', '.wwwwwwwww.', '.wewewewew.', '.wwwwwwwww.', '.wewewrwew.', '.wwwwwwwww.', '.wewewewew.', '.wwwwwwwww.'],
  warning: ['.....a.....', '....aaa....', '....aaa....', '...aakaa...', '...aakaa...', '..aaakaaa..', '..aaaaaaa..', '.aaaakaaaa.', '.aaaaaaaaa.'],
  check: ['..........g', '.........gg', '........gg.', 'g......gg..', 'gg....gg...', '.gg..gg....', '..gggg.....', '...gg......'],
  cross: ['rr.....rr', 'rrr...rrr', '.rrr.rrr.', '..rrrrr..', '...rrr...', '..rrrrr..', '.rrr.rrr.', 'rrr...rrr', 'rr.....rr'],
  idea: ['...yyyyy...', '..yyyyyyy..', '.yywyyyyyy.', '.ywyyyyyyy.', '.yyyyyyyyy.', '..yyyyyyy..', '...yyyyy...', '...eeeee...', '...ddddd...', '....eee....'],
  globe: ['...bbbbb...', '..bggbbbb..', '.bgggbbgbb.', 'bbgggbggggb', 'bbbggbbgggb', 'bbbbgbbbggb', 'bbbggbbbbbb', 'bbbgggbbbbb', '.bbbggbbbb.', '..bbbbbbb..', '...bbbbb...'],
  chart: ['.........gg', '......aa.gg', '......aa.gg', '...oo.aa.gg', '...oo.aa.gg', 'bb.oo.aa.gg', 'bb.oo.aa.gg', 'bb.oo.aa.gg', 'eeeeeeeeeee'],
  search: ['..eeee.....', '.ewssse....', 'ewssssse...', 'esssssse...', 'esssssse...', '.esssse....', '..eeeett...', '.......tt..', '........tt.', '.........tt'],
  computer: ['eeeeeeeeeee', 'ekkkkkkkkke', 'ekgkkkkkkke', 'ekkgkkkkkke', 'ekgkkwwwkke', 'ekkkkkkkkke', 'eeeeeeeeeee', '....ddd....', '..eeeeeee..'],
  gear: ['....eee....', '.ee.eee.ee.', '.eeeeeeeee.', '..eee.eee..', 'eeee...eeee', 'eee.....eee', 'eeee...eeee', '..eee.eee..', '.eeeeeeeee.', '.ee.eee.ee.', '....eee....'],
  bolt: ['......yy...', '.....yy....', '....yyy....', '...yyy.....', '..yyyyyyy..', '.....yyy...', '....yyy....', '....yy.....', '...yy......', '...y.......'],
  lock: ['...eeeee...', '..ee...ee..', '..ee...ee..', '..ee...ee..', '.aaaaaaaaa.', '.aaaaaaaaa.', '.aaaakaaaa.', '.aaaakaaaa.', '.aaaaaaaaa.', '.ooooooooo.'],
  person: ['...TTTTT...', '..TTTTTTT..', '..TfffffT..', '..fkfffkf..', '..fffffff..', '...fffff...', '..bbbbbbb..', '.bbbbbbbbb.', '.bbbbbbbbb.', '.ff.bbb.ff.'],
  house: ['.....r.....', '....rrr....', '...rrrrr...', '..rrrrrrr..', '.rrrrrrrrr.', '..ccccccc..', '..cbbcttc..', '..cbbcttc..', '..cccctTc..', '..ccccttc..'.replace(' ', '')],
  pin: ['...rrrrr...', '..rrrrrrr..', '..rrwwwrr..', '..rrwwwrr..', '..rrrrrrr..', '...rrrrr...', '...rrrrr...', '....rrr....', '.....r.....', '.....r.....'],
  coin: ['...aaaaa...', '..ayyyyya..', '.ayyyayyya.', '.ayyaayyya.', '.ayyyayyya.', '.ayyyayyya.', '.ayyaaayya.', '..ayyyyya..', '...aaaaa...'],
  letter: ['wwwwwwwwwww', 'wbwwwwwwwbw', 'wwbwwwwwbww', 'wwwbwwwbwww', 'wwwwbbbwwww', 'wwwwwwwwwww', 'wwwwwwwwwww'],
  book: ['.oooo.oooo.', 'owwwwowwwwo', 'oweewoweewo', 'owwwwowwwwo', 'oweewoweewo', 'owwwwowwwwo', 'oweewoweewo', 'owwwwowwwwo', '.ooooooooo.'],
  box: ['.oooyyyooo.', '.oooyyyooo.', '.ttttttttt.', '.ooooooooo.', '.ooooooooo.', '.oowwwwooo.', '.ooooooooo.', '.ttttttttt.'],
  truck: ['bbbbbbb....', 'bbbbbbb.ww.', 'bbbbbbb.wsw', 'bbbbbbb.wsw', 'bbbbbbbwwww', 'bbbbbbbwwww', '.ee....ee..', '.ee....ee..'],
  trophy: ['..aaaaaaa..', 'aaayyyyyaaa', 'a.ayyyyya.a', 'a.ayyyyya.a', '.aayyyyyaa.', '...ayyya...', '....aya....', '.....a.....', '....aaa....', '..ttttttt..'],
  rocket: ['.....w.....', '....www....', '....www....', '...wwbww...', '...wwbww...', '...wwwww...', '..rwwwwwr..', '.rrwwwwwrr.', '.r..aaa..r.', '....yay....', '.....y.....'],
  folder: ['.aaaa......', 'aaaaaaaaaaa', 'aaaaaaaaaaa', 'yyyyyyyyyyy', 'yyyyyyyyyyy', 'yyyyyyyyyyy', 'yyyyyyyyyyy', 'yyyyyyyyyyy', 'ooooooooooo'],
  chat: ['.sssssssss.', 'sssssssssss', 'ssbbbbbbbss', 'sssssssssss', 'ssbbbbbssss', 'sssssssssss', '.sssssssss.', '..sss......', '..ss.......', '..s........'],
  branch: ['.oo.....gg.', 'oooo...gggg', 'oooo...gggg', '.oo.....gg.', '.ee.....ee.', '.ee....eee.', '.eeeeeeee..', '.eeeeee....', '.oo........', 'oooo.......', 'oooo.......', '.oo........'],
  chip: ['..e..e..e..', '.ppppppppp.', 'epppppppppe', '.ppgggggpp.', '.ppgyyygpp.', 'eppgyyygppe', '.ppgyyygpp.', '.ppgggggpp.', 'epppppppppe', '.ppppppppp.', '..e..e..e..'],
  shirt: ['..bbs.sbb..', '.bbbbsbbbb.', 'bbbbbbbbbbb', 'bbbbbbbbbbb', 'bb.bbbbb.bb', '...bbbbb...', '...bbbbb...', '...bbbbb...', '...bbbbb...', '...sssss...'],
  toolbox: ['...ddddd...', '...d...d...', '.rrrrrrrrr.', 'rrrrrrrrrrr', 'rrrryyyrrrr', 'ooooyyyoooo', 'rrrrrrrrrrr', 'rrrrrrrrrrr', 'rrrrrrrrrrr'],
  bell: ['.....a.....', '...aaaaa...', '..aayaaaa..', '..ayaaaaa..', '..ayaaaaa..', '..aaaaaaa..', '.aaaaaaaaa.', '.aaaaaaaaa.', '....ooo....', '.....o.....'],
  key: ['..aaaa.....', '.aaaaaa....', 'aa...aa....', 'aa...aaaaaa', 'aa...aaaaaa', '.aaaaaa.a.a', '..aaaa..a.a'],
  egg: ['....cc....', '...cccc...', '..cwcccc..', '..cwcccc..', '.cwcccccc.', '.cccccccc.', '.ccccccyy.', '..ccccyy..', '...yyyy...'],
  plant: ['...g..g..', '.g.gg.gg.', '.ggggggg.', '..gpgpg..', '...ggg...', '..ooooo..', '..ooott..', '...ott...'],
  mug: ['..w...w..', '...w...w.', '.........', '.rrrrrr..', '.rrrrrrrr', '.rrrrrr.r', '.rrrrrrr.', '.rrrrrr..'],
  duck: ['...yyy...', '...yky...', '...yyyoo.', 'y..yyy...', 'yyyyyyyy.', 'yyyaayyy.', '.yyyyyy..'],
  bug: ['...e...e...', '....eee....', '..rrrkrrr..', '.rrkrkrkrr.', '.rrrrkrrrr.', '.rkrrkrrkr.', '.rrrrkrrrr.', '..rrrkrrr..', '...rrkrr...'],
};
/** Other names that agents use for a picture. */
const ALSO = {
  money: 'coin', price: 'coin', euro: 'coin', mail: 'letter', email: 'letter', user: 'person', people: 'person', team: 'person', home: 'house', building: 'house', time: 'clock', date: 'calendar',
  info: 'idea', bulb: 'idea', lightbulb: 'idea', tip: 'idea', error: 'cross', no: 'cross', bad: 'cross', success: 'check', yes: 'check', ok: 'check', good: 'check', alert: 'warning', danger: 'warning',
  settings: 'gear', tools: 'gear', tool: 'gear', code: 'computer', laptop: 'computer', world: 'globe', web: 'globe', internet: 'globe', data: 'chart', graph: 'chart', security: 'lock', shield: 'lock',
  location: 'pin', map: 'pin', docs: 'book', document: 'book', books: 'book', package: 'box', delivery: 'truck', win: 'trophy', award: 'trophy', launch: 'rocket', fast: 'bolt', energy: 'bolt', flash: 'bolt',
  leaf: 'plant', tree: 'plant', nature: 'plant', coffee: 'mug', eggs: 'egg', wind: 'cloud', thunder: 'storm', temperature: 'sun', love: 'heart', health: 'heart', favorite: 'star',
};

/** A picture on a dark square of 15 by 15 dots. */
export function pixels(name) {
  const key = String(name).trim().toLowerCase();
  const rows = PICTURES[key] ?? PICTURES[ALSO[key]];
  if (!rows) return '';
  const [left, top] = [Math.floor((15 - rows[0].length) / 2), Math.floor((15 - rows.length) / 2)];
  const dots = rows.flatMap((row, y) => [...row.matchAll(/([a-zA-Z])\1*/g)].map(({ 0: run, 1: letter, index }) => (
    `<rect x="${left + index}" y="${top + y}" width="${run.length}" height="1" fill="${DOTS[letter]}"/>`)));
  return `<svg viewBox="0 0 15 15" shape-rendering="crispEdges">${dots.join('')}</svg>`;
}
