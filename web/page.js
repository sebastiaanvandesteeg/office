// The kit for the pages that agents make. The server puts it in each page, after people.js, worlds.js
// and pictures.js. An agent writes simple HTML (see src/page.md), and this file adds the pixel art.
//
// The page runs in a closed frame. It can't read the office, and it has no internet. It can only send
// its height, and a link or a file that you click, to the window around it.

import { pixels } from './pictures.js';
import { WORLDS, showWorld, worldOf } from './worlds.js';

/** The picture for a part of the page. */
function pictureOf(name) {
  const drawing = pixels(name);
  if (!drawing) return null;
  const node = document.createElement('span');
  node.className = 'pixel';
  node.ariaHidden = 'true';
  node.innerHTML = drawing;
  return node;
}

/** Reads a number in the English or the Dutch way, also with a unit. Gives NaN for other text. */
function numberIn(text) {
  const found = text.replace(/[\s\u00a0]/g, '').match(/[-\u2212]?\d[\d.,]*/)?.[0].replace('\u2212', '-').replace(/[.,]$/, '');
  if (!found) return NaN;
  const last = Math.max(found.lastIndexOf('.'), found.lastIndexOf(','));
  const mark = found[last];
  const both = found.includes('.') && found.includes(',');
  const thousands = !both && /^-?[1-9]\d{0,2}([.,]\d{3})+$/.test(found);
  if (last < 0 || thousands) return Number(found.replace(/[.,]/g, ''));
  return Number(`${found.slice(0, last).replace(/[.,]/g, '')}.${found.slice(last + 1)}`.replace(mark, '.'));
}

/** Bars on one scale need one number in each cell, all with the same unit. Not "6-12 min", "2/3", or "800 K" next to "1.2 M". */
function canCompare(texts) {
  const parts = texts.map((text) => text.replace(/[\s\u00a0]/g, '')).filter((text) => /\d/.test(text)).map((text) => text.match(/^(\D*?)[-\u2212]?\d[\d.,]*(\D*)$/));
  const units = parts.map((part) => part && `${part[1]}${part[2]}`.toLowerCase().replace(/s$/, '')).filter((unit) => unit !== '');
  return parts.every(Boolean) && new Set(units).size < 2;
}

const wrap = (node, name) => {
  const box = document.createElement('div');
  box.className = name;
  node.replaceWith(box);
  box.append(node);
  return box;
};

function drawChart(table) {
  const rows = [...table.rows];
  const names = rows.find((row) => [...row.cells].every((cell) => cell.tagName === 'TH'));
  const lines = rows.filter((row) => row !== names && row.cells.length > 1);
  const count = Math.min(3, Math.max(0, ...lines.map((row) => row.cells.length - 1)));
  const values = lines.map((row) => [...row.cells].slice(1, count + 1).map((cell) => numberIn(cell.textContent)));
  const most = Math.max(...values.flat().filter(Number.isFinite));
  // A bar can't show these numbers, so the table stays a table.
  const texts = lines.flatMap((row) => [...row.cells].slice(1).map((cell) => cell.textContent));
  const fits = canCompare(texts) && lines.length && most > 0 && values.flat().every((value) => !(value < 0)) && lines.every((row) => row.cells.length <= 4);
  if (!fits) {
    wrap(table, 'table');
    return;
  }
  const color = (n) => `var(--chart-${n + 1})`;
  lines.forEach((row, at) => {
    row.style.setProperty('--count', count);
    values[at].forEach((value, n) => {
      const cell = row.cells[n + 1];
      const label = document.createElement('span');
      label.className = 'value';
      label.append(...cell.childNodes);
      const bar = document.createElement('i');
      bar.className = value > 0 ? 'bar' : 'bar none';
      bar.style.cssText = `--part:${value > 0 ? value / most : 0};--color:${color(n)}`;
      cell.replaceChildren(bar, label);
      cell.title = [row.cells[0].textContent.trim(), names?.cells[n + 1]?.textContent.trim(), label.textContent.trim()].filter(Boolean).join(', ');
    });
  });
  names?.classList.add('names');
  const box = wrap(table, `chart ${table.dataset.chart.startsWith('col') ? 'columns' : 'bars'}`);
  box.classList.toggle('many', lines.length * count > 14);
  if (names && names.cells.length > 1) {
    const legend = document.createElement('div');
    legend.className = 'legend';
    legend.append(...[...names.cells].slice(1, count + 1).map((cell, n) => {
      const name = document.createElement('span');
      name.textContent = cell.textContent.trim();
      name.style.setProperty('--color', color(n));
      return name;
    }));
    box.prepend(legend);
  }
}

let tabCount = 0;
function drawTabs(box) {
  const parts = [...box.children].filter((node) => node.tagName !== 'NAV');
  const bar = document.createElement('nav');
  bar.setAttribute('role', 'tablist');
  const choose = (at) => parts.forEach((part, n) => {
    part.hidden = n !== at;
    bar.children[n].ariaSelected = String(n === at);
    bar.children[n].tabIndex = n === at ? 0 : -1;
  });
  bar.append(...parts.map((part, n) => {
    const button = document.createElement('button');
    const name = part.getAttribute('title') || part.querySelector('h2, h3')?.textContent || `Part ${n + 1}`;
    part.removeAttribute('title');
    part.id ||= `tab-${tabCount += 1}`;
    part.setAttribute('role', 'tabpanel');
    Object.assign(button, { type: 'button', textContent: name, onclick: () => choose(n) });
    button.setAttribute('role', 'tab');
    button.setAttribute('aria-controls', part.id);
    return button;
  }));
  bar.onkeydown = (event) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (!step) return;
    const next = (parts.findIndex((part) => !part.hidden) + step + parts.length) % parts.length;
    choose(next);
    bar.children[next].focus();
  };
  box.prepend(bar);
  if (parts.length) choose(0);
}

const main = document.querySelector('main');
const agentLook = JSON.parse(document.documentElement.dataset.look || '{}');

/** The picture and the title at the top. An agent can forget the header, or put its title in a heading. */
function drawHeader() {
  let header = main.querySelector('header');
  if (!header) {
    header = document.createElement('header');
    const title = main.querySelector('h1') ?? Object.assign(document.createElement('h1'), { textContent: document.title });
    const about = title.nextElementSibling;
    header.append(title);
    if (about?.tagName === 'P') header.append(about);
  }
  main.prepend(header);
  // Without its own title, the header gets the title of the page.
  if (!header.querySelector('h1')) header.prepend(Object.assign(document.createElement('h1'), { textContent: document.title }));
  const scene = document.createElement('div');
  scene.className = 'scene';
  scene.ariaHidden = 'true';
  header.prepend(scene);
  const words = `${document.title} ${header.textContent}`;
  const found = worldOf({ look: {}, tasks: [], work: [words], role: '', folder: '' });
  const world = WORLDS[header.dataset.scene] ? header.dataset.scene : found === 'code' ? 'research' : found;
  showWorld(scene, { world, look: agentLook, status: 'done' });
}

const SIGNS = { tip: 'idea', good: 'check', warning: 'warning', bad: 'cross' };

/** Adds the pixel art to the parts that do not have it yet. A script of the page can add parts later. */
function draw() {
  for (const node of main.querySelectorAll('aside:not([data-pixel])')) node.dataset.pixel = SIGNS[[...node.classList].find((name) => SIGNS[name])] ?? 'idea';
  for (const node of main.querySelectorAll('[data-pixel]:not([data-drawn])')) {
    node.dataset.drawn = '';
    const picture = pictureOf(node.dataset.pixel);
    if (picture) node.prepend(picture);
    else delete node.dataset.pixel;
  }
  for (const box of main.querySelectorAll('.tabs:not([data-drawn])')) {
    box.dataset.drawn = '';
    drawTabs(box);
  }
  for (const table of main.querySelectorAll('table:not([data-drawn])')) {
    table.dataset.drawn = '';
    if (table.dataset.chart !== undefined) drawChart(table);
    else {
      wrap(table, 'table');
      const isNumber = (cell) => /^[-\u2212\u20ac$\u00a3]?\s?\d[\d.,\s]*%?$/.test(cell.textContent.trim());
      const cells = [...table.querySelectorAll('td')].filter(isNumber);
      cells.forEach((cell) => cell.classList.add('number'));
      // The header goes to the right too, when all cells below it are numbers.
      for (const header of table.rows[0]?.querySelectorAll('th') ?? []) {
        const below = [...table.rows].slice(1).map((row) => row.cells[header.cellIndex]).filter(Boolean);
        if (below.length && below.every((cell) => cells.includes(cell))) header.classList.add('number');
      }
    }
  }
}

const tell = (message) => parent.postMessage(message, '*');

drawHeader();
draw();
new MutationObserver(draw).observe(main, { childList: true, subtree: true });
new ResizeObserver(() => tell({ page: 'height', height: Math.ceil(main.getBoundingClientRect().height) })).observe(main);

addEventListener('click', (event) => {
  // The window knows if this text is a file.
  const code = event.target.closest?.('code');
  if (code && (event.ctrlKey || event.metaKey)) tell({ page: 'file', path: code.textContent.trim() });
  const link = event.target.closest?.('a[href]');
  if (!link || event.defaultPrevented) return;
  const to = link.getAttribute('href');
  event.preventDefault();
  if (to.startsWith('#')) document.getElementById(decodeURIComponent(to.slice(1)))?.scrollIntoView({ behavior: 'smooth' });
  else tell({ page: 'link', url: link.href });
});
// Pictures from the internet do not load. Show their words.
const noPicture = (image) => image.replaceWith(Object.assign(document.createElement('small'), { textContent: image.alt }));
addEventListener('error', (event) => { if (event.target.tagName === 'IMG') noPicture(event.target); }, true);
for (const image of main.querySelectorAll('img')) if (image.complete && !image.naturalWidth) noPicture(image);

/** A fault in a script of the page. The first script of the page collects them. */
const showProblem = (text) => main.append(Object.assign(document.createElement('p'), { className: 'problem', textContent: `A part of this page does not work: ${text}` }));
if (window.pageProblems.length) showProblem(window.pageProblems[0]);
