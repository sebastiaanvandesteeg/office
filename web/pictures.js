// The pixel art pictures of the settings. Each letter is a color.

const DOTS = {
  k: '#041423', w: '#ffffff', c: '#fdeccc', y: '#f7cf86', a: '#f1a635', o: '#e38f59', r: '#d9472b', b: '#3d82c4', s: '#b6d8f8', g: '#6fca80', p: '#237a33',
  t: '#c17d4d', T: '#7a4a26', e: '#9eb2bd', d: '#4d636b', f: '#eabf9f',
};
const PICTURES = {
  sun: ['.....a.....', '.a...a...a.', '..a.....a..', '....yyy....', '...yyyyy...', 'aa.yyyyy.aa', '...yyyyy...', '....yyy....', '..a.....a..', '.a...a...a.', '.....a.....'],
  clock: ['...eeeee...', '..ewwwwwe..', '.ewwwbwwwe.', 'ewwwwbwwwwe', 'ewwwwbwwwwe', 'ewwwwbbbwwe', 'ewwwwwwwwwe', 'ewwwwwwwwwe', '.ewwwwwwwe.', '..ewwwwwe..', '...eeeee...'],
  search: ['..eeee.....', '.ewssse....', 'ewssssse...', 'esssssse...', 'esssssse...', '.esssse....', '..eeeett...', '.......tt..', '........tt.', '.........tt'],
  computer: ['eeeeeeeeeee', 'ekkkkkkkkke', 'ekgkkkkkkke', 'ekkgkkkkkke', 'ekgkkwwwkke', 'ekkkkkkkkke', 'eeeeeeeeeee', '....ddd....', '..eeeeeee..'],
  lock: ['...eeeee...', '..ee...ee..', '..ee...ee..', '..ee...ee..', '.aaaaaaaaa.', '.aaaaaaaaa.', '.aaaakaaaa.', '.aaaakaaaa.', '.aaaaaaaaa.', '.ooooooooo.'],
  person: ['...TTTTT...', '..TTTTTTT..', '..TfffffT..', '..fkfffkf..', '..fffffff..', '...fffff...', '..bbbbbbb..', '.bbbbbbbbb.', '.bbbbbbbbb.', '.ff.bbb.ff.'],
  house: ['.....r.....', '....rrr....', '...rrrrr...', '..rrrrrrr..', '.rrrrrrrrr.', '..ccccccc..', '..cbbcttc..', '..cbbcttc..', '..cccctTc..', '..ccccttc..'.replace(' ', '')],
  folder: ['.aaaa......', 'aaaaaaaaaaa', 'aaaaaaaaaaa', 'yyyyyyyyyyy', 'yyyyyyyyyyy', 'yyyyyyyyyyy', 'yyyyyyyyyyy', 'yyyyyyyyyyy', 'ooooooooooo'],
  chat: ['.sssssssss.', 'sssssssssss', 'ssbbbbbbbss', 'sssssssssss', 'ssbbbbbssss', 'sssssssssss', '.sssssssss.', '..sss......', '..ss.......', '..s........'],
  chip: ['..e..e..e..', '.ppppppppp.', 'epppppppppe', '.ppgggggpp.', '.ppgyyygpp.', 'eppgyyygppe', '.ppgyyygpp.', '.ppgggggpp.', 'epppppppppe', '.ppppppppp.', '..e..e..e..'],
  shirt: ['..bbs.sbb..', '.bbbbsbbbb.', 'bbbbbbbbbbb', 'bbbbbbbbbbb', 'bb.bbbbb.bb', '...bbbbb...', '...bbbbb...', '...bbbbb...', '...bbbbb...', '...sssss...'],
  toolbox: ['...ddddd...', '...d...d...', '.rrrrrrrrr.', 'rrrrrrrrrrr', 'rrrryyyrrrr', 'ooooyyyoooo', 'rrrrrrrrrrr', 'rrrrrrrrrrr', 'rrrrrrrrrrr'],
  bell: ['.....a.....', '...aaaaa...', '..aayaaaa..', '..ayaaaaa..', '..ayaaaaa..', '..aaaaaaa..', '.aaaaaaaaa.', '.aaaaaaaaa.', '....ooo....', '.....o.....'],
  key: ['..aaaa.....', '.aaaaaa....', 'aa...aa....', 'aa...aaaaaa', 'aa...aaaaaa', '.aaaaaa.a.a', '..aaaa..a.a'],
};

/** A picture on a dark square of 15 by 15 dots. */
export function pixels(name) {
  const rows = PICTURES[name];
  const [left, top] = [Math.floor((15 - rows[0].length) / 2), Math.floor((15 - rows.length) / 2)];
  const dots = rows.flatMap((row, y) => [...row.matchAll(/([a-zA-Z])\1*/g)].map(({ 0: run, 1: letter, index }) => (
    `<rect x="${left + index}" y="${top + y}" width="${run.length}" height="1" fill="${DOTS[letter]}"/>`)));
  return `<svg viewBox="0 0 15 15" shape-rendering="crispEdges">${dots.join('')}</svg>`;
}
