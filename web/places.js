// Files that an agent names: you open them in Explorer with Ctrl and a click.
//
// A text only becomes a link after the office found the file. So a word such as "and/or" stays a word.

import { $$, api, attempt, toast } from './base.js';

/** What the office found for each agent: the text, and the path or nothing. */
const known = new Map();
const wanted = new Map();
/** An agent can make a file later, so a "no" does not count for long. */
const AGAIN = 8000;
const HOW = 'Ctrl+Click shows it in Explorer';

const nameOf = (node) => (node.dataset.file ?? node.textContent).trim();
const canBeFile = (name) => name.length < 300 && !name.includes('\n') && /[\\/.]/.test(name) && /\w/.test(name) && !/^https?:/.test(name);

/** Marks the files in a part of the page. */
export function markFiles(id, root) {
  if (!known.has(id)) known.set(id, new Map());
  const found = known.get(id);
  for (const node of $$('.text code, [data-file]', root)) {
    if (node.closest('pre')) continue;
    const name = nameOf(node);
    if (!canBeFile(name)) continue;
    const one = found.get(name);
    if (one?.path) mark(node, one.path);
    else if (!one || Date.now() - one.at > AGAIN) ask(id, name);
  }
}

function mark(node, path) {
  if (node.classList.contains('file')) return;
  node.classList.add('file');
  node.title = `${path}\n${HOW}`;
  node.tabIndex = 0;
  node.setAttribute('role', 'link');
}

let timer;
function ask(id, name) {
  if (!wanted.has(id)) wanted.set(id, new Set());
  wanted.get(id).add(name);
  // The text of an agent arrives in small parts, so wait until it stands still.
  clearTimeout(timer);
  timer = setTimeout(askAll, 200);
}

async function askAll() {
  const all = [...wanted];
  wanted.clear();
  for (const [id, set] of all) {
    const names = [...set].slice(0, 300);
    const list = await api(`/api/desks/${id}/files`, { names }).catch(() => null);
    if (!list) continue;
    const paths = new Map(list.map(({ name, path }) => [name, path]));
    const found = known.get(id);
    names.forEach((name) => found.set(name, { path: paths.get(name), at: Date.now() }));
    if (paths.size) $$(`[data-files="${CSS.escape(id)}"]`).forEach((root) => markFiles(id, root));
  }
}

/** Shows a file of this agent in Explorer. */
export const reveal = (id, path) => attempt(async () => {
  await api(`/api/desks/${id}/reveal`, { path });
});

/** The path under the mouse in the output of a command: the word there, or the full line. */
function pathAt(event) {
  const place = document.caretPositionFromPoint?.(event.clientX, event.clientY);
  const text = place?.offsetNode.nodeType === Node.TEXT_NODE ? place.offsetNode.data : '';
  if (!text) return [];
  const at = place.offset;
  const between = (edge) => {
    const start = text.slice(0, at).search(new RegExp(`${edge}*$`));
    const end = text.slice(at).search(new RegExp(`(?!${edge})`));
    return text.slice(start, end < 0 ? undefined : at + end);
  };
  const word = between('[^\\s"\'`<>|=,;()\\[\\]]').replace(/[.:]+$/, '');
  return [...new Set([word, between('[^"\'`\\n]'), between('[^\\n]')].map((one) => one.trim()))].filter(canBeFile);
}

const agentOf = (node) => node.closest('[data-files]')?.dataset.files;

document.addEventListener('click', (event) => {
  const node = event.target.closest?.('.file, a[data-file]');
  const id = agentOf(event.target);
  if (!id) return;
  const ctrl = event.ctrlKey || event.metaKey;
  if (node) {
    // In the line of a step, a click without Ctrl opens the step.
    if (!ctrl && node.closest('summary')) return;
    event.preventDefault();
    if (ctrl) reveal(id, nameOf(node));
    else if (node.matches('a')) toast(node.classList.contains('file') ? `${HOW}.` : `This file is not there: ${nameOf(node)}`);
    return;
  }
  if (!ctrl || !event.target.closest('pre')) return;
  const names = pathAt(event);
  if (!names.length) return;
  event.preventDefault();
  attempt(async () => {
    const list = await api(`/api/desks/${id}/files`, { names });
    const first = names.find((name) => list.some((one) => one.name === name));
    if (first) await api(`/api/desks/${id}/reveal`, { path: first });
    else toast(`No file here has the name ${names[0]}.`);
  });
});

document.addEventListener('keydown', (event) => {
  const node = event.key === 'Enter' && event.target.closest?.('.file');
  if (!node || !agentOf(node)) return;
  event.preventDefault();
  reveal(agentOf(node), nameOf(node));
});

// With Ctrl down, the files look like links.
const showKey = (event) => document.documentElement.classList.toggle('ctrl', Boolean(event.ctrlKey || event.metaKey));
for (const type of ['keydown', 'keyup', 'mousemove']) addEventListener(type, showKey, { passive: true });
addEventListener('blur', () => document.documentElement.classList.remove('ctrl'));
