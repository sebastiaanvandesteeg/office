// The lines that a task changed, or that are not in a commit yet.

import { $, $$, api, attempt, count, make, showDialog } from './base.js';
import { icon } from './icons.js';
import { markFiles } from './places.js';
import { escape } from './text.js';

/** The changed lines from Git. Each one has its number in the new file, and a deleted line has none. */
export function changedLines(text) {
  // A file that Git does not know yet has no places, only new lines.
  let number = 1;
  return text.replace(/\n$/, '').split('\n').map((line) => {
    const place = line.match(/^@@ -\S+ \+(\d+)\S* @@ ?(.*)/);
    if (place) {
      number = Number(place[1]);
      return number > 1 ? `<i class="place">... ${escape(place[2])}</i>` : '';
    }
    // This tells that the last line has no end.
    if (line[0] === '\\') return '';
    const kind = { '+': 'new', '-': 'old' }[line[0]] ?? '';
    const at = kind === 'old' ? '' : number;
    if (kind !== 'old') number += 1;
    return `<i class="${kind}" data-at="${at}">${escape(line.replace(/\r$/, '')) || ' '}</i>`;
  }).join('');
}

const sizeOf = ({ added, removed }) => `<span class="size">${added ? `<b class="more">+${added}</b>` : ''}${removed ? `<b class="less">-${removed}</b>` : ''}</span>`;
const sum = (files, key) => files.reduce((all, file) => all + file[key], 0);

function fileOf(file, ask) {
  const node = make(`<details class="task-file" open><summary><span class="kind ${file.kind}">${file.kind}</span><span data-file="${escape(file.path)}">${escape(file.path)}</span>${sizeOf(file)}</summary>
    ${file.note ? `<p class="hint">${escape(file.note)}</p>` : ''}</details>`);
  const show = (lines) => {
    const box = make('<pre class="change numbers"></pre>');
    box.innerHTML = changedLines(lines);
    node.append(box);
  };
  if (file.lines) show(file.lines);
  if (file.lines === null) {
    const button = make(`<button class="button small">Show ${count(file.added + file.removed, 'line')}</button>`);
    button.onclick = () => attempt(async () => {
      button.disabled = true;
      try {
        const { files: [one] } = await ask(file.path);
        button.remove();
        show(one.lines);
      } finally {
        button.disabled = false;
      }
    });
    node.append(button);
  }
  return node;
}

/** Shows all lines that a task changed. `back` undoes the task, or does it again. */
export async function lookAt(item, id, back) {
  const ask = (path) => api(`/api/desks/${id}/look`, { item: item.id, path });
  const { files, count: all } = await ask();
  const undone = item.state === 'undone';
  const bar = make(`<div class="sheet-bar">${icon('eye')}<b id="dialog-title">${escape(item.task || 'The changes of this task')}</b>${all > files.length ? '' : sizeOf({ added: sum(files, 'added'), removed: sum(files, 'removed') })}
    <button class="button small" data-do="back">${icon(undone ? 'redo' : 'undo')}${undone ? 'Redo' : 'Undo'}</button>
    <button class="tool-button" data-do="close" aria-label="Close" title="Close">${icon('close')}</button></div>`);
  const page = make(`<div class="task-lines" data-files="${escape(id)}" tabindex="-1">${undone ? `<p class="hint">You put these files back. Here you see what the task changed.</p>` : ''}</div>`);
  page.append(...files.map((file) => fileOf(file, ask)));
  if (all > files.length) page.append(make(`<p class="hint">And ${count(all - files.length, 'other file')}.</p>`));
  $('[data-do=back]', bar).onclick = () => attempt(async () => {
    $('#dialog').close();
    await back();
  });
  showDialog('', bar, page);
  $('#dialog').classList.add('wide', 'fit');
  page.focus();
  markFiles(id, page);
}
