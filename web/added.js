// Pictures and files that you add to a message.

import { $, $$, loadModels, make, models, showDialog, toast } from './base.js';
import { icon } from './icons.js';
import { markFiles } from './places.js';
import { escape } from './text.js';

const MB = 2 ** 20;
const MAX_FILES = 10;
const MAX_FILE = 20 * MB;
const MAX_ALL = 40 * MB;
/** The models make a larger picture smaller, or do not accept it. */
const MAX_SIDE = 2000;
const MAX_PICTURE = 3.5 * MB;

/** The files that wait in the text box of each agent. They stay when you look at another agent. */
const waiting = new Map();
const filesOf = (id) => waiting.get(id) ?? [];

const sizeOf = (bytes) => (bytes < 1000 ? `${bytes} bytes` : bytes < MB ? `${Math.round(bytes / 1024)} KB` : `${(bytes / MB).toFixed(1)} MB`);
const toBlob = (canvas, type, quality) => new Promise((done) => { canvas.toBlob(done, type, quality); });

/** A picture as PNG or JPEG, because each model knows these. Nothing for a file that is not a picture. */
async function pictureOf(file) {
  // The text of an SVG is more useful than its picture.
  if (!file.type.startsWith('image/') || file.type === 'image/svg+xml') return null;
  const bitmap = await createImageBitmap(file).catch(() => null);
  if (!bitmap) return null;
  const scale = Math.min(1, MAX_SIDE / Math.max(bitmap.width, bitmap.height));
  if (scale === 1 && file.size <= MAX_PICTURE && ['image/png', 'image/jpeg'].includes(file.type)) return { blob: file, name: file.name };
  const canvas = document.createElement('canvas');
  canvas.width = Math.max(1, Math.round(bitmap.width * scale));
  canvas.height = Math.max(1, Math.round(bitmap.height * scale));
  const pen = canvas.getContext('2d');
  pen.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
  let blob = file.type === 'image/jpeg' ? null : await toBlob(canvas, 'image/png');
  if (!blob || blob.size > MAX_PICTURE) {
    // JPEG has no transparent parts, and black behind them is hard to read.
    pen.globalCompositeOperation = 'destination-over';
    pen.fillStyle = '#fff';
    pen.fillRect(0, 0, canvas.width, canvas.height);
    blob = await toBlob(canvas, 'image/jpeg', 0.88);
  }
  return { blob, name: `${file.name.replace(/\.[^.]*$/, '') || 'picture'}.${blob.type === 'image/png' ? 'png' : 'jpg'}` };
}

const isText = async (blob) => {
  const start = new Uint8Array(await blob.slice(0, 8000).arrayBuffer());
  const wide = (start[0] === 0xff && start[1] === 0xfe) || (start[0] === 0xfe && start[1] === 0xff);
  const pdf = String.fromCharCode(...start.slice(0, 5)) === '%PDF-';
  return wide || (!pdf && !start.includes(0));
};

const base64 = (blob) => new Promise((done, failed) => {
  const reader = new FileReader();
  reader.onload = () => done(reader.result.slice(reader.result.indexOf(',') + 1));
  reader.onerror = () => failed(new Error('The office can\'t read this file.'));
  reader.readAsDataURL(blob);
});

/** Adds files to the text box of an agent. */
async function add(list, id) {
  for (const file of list) {
    if (filesOf(id).length >= MAX_FILES) return toast(`A message can have ${MAX_FILES} files.`);
    try {
      const picture = await pictureOf(file);
      const { blob, name } = picture ?? { blob: file, name: file.name };
      if (blob.size > MAX_FILE) throw new Error(`${name} is larger than ${MAX_FILE / MB} MB.`);
      const all = filesOf(id).reduce((sum, one) => sum + one.blob.size, blob.size);
      if (all > MAX_ALL) throw new Error(`The files of one message can have ${MAX_ALL / MB} MB together.`);
      // A copy now, because the file on the disk can change before you send the message.
      const copy = new Blob([await blob.arrayBuffer()], { type: blob.type });
      const one = { name, blob: copy, url: picture && URL.createObjectURL(copy), text: !picture && await isText(copy) };
      waiting.set(id, [...filesOf(id), one]);
    } catch (problem) {
      // The browser can't read a folder as a file.
      toast(problem.name === 'NotFoundError' || problem.name === 'NotReadableError' ? `The office can't read ${file.name}. Is it a folder?` : problem.message);
    }
    draw(id);
  }
}

function remove(id, one) {
  if (one.url) URL.revokeObjectURL(one.url);
  waiting.set(id, filesOf(id).filter((other) => other !== one));
  draw(id);
}

const chip = ({ name, size }) => `${icon('file')}<span>${escape(name)}</span><small>${sizeOf(size)}</small>`;

/** Shows the files above the text box of this agent, if it is on the screen. */
function draw(id) {
  const form = $(`.composer[data-adds="${CSS.escape(id)}"]`);
  if (!form) return;
  const list = filesOf(id);
  $('.adds', form)?.remove();
  if (!list.length) return;
  const row = make('<div class="adds"></div>');
  for (const one of list) {
    const node = make(`<div class="add ${one.url ? 'picture' : ''}" title="${escape(one.name)}">${one.url ? `<img src="${one.url}" alt="${escape(one.name)}">` : chip({ name: one.name, size: one.blob.size })}
      <button type="button" class="tool-button" aria-label="Remove ${escape(one.name)}" title="Remove">${icon('close')}</button></div>`);
    $('button', node).onclick = () => remove(id, one);
    row.append(node);
  }
  const problem = limitOf(form.dataset.model, list);
  if (problem) row.append(make(`<p class="warning">${icon('warning')}<span>${escape(problem)}</span></p>`));
  form.prepend(row);
}

/** What a local model can't do with these files. */
function limitOf(name, list) {
  const model = models.ollama.find((one) => one.name === name);
  if (!model) return '';
  if (!model.vision && list.some((one) => one.url)) return `${name} can't see pictures. It only gets the name and the place of the file.`;
  if (list.some((one) => !one.url && !one.text)) return `${name} can only read text. It gets the name and the place of the other files.`;
  return '';
}

/** Lets you add files in the text box of an agent: with the button, with paste and with drag and drop. */
export function acceptFiles(form, desk) {
  form.dataset.adds = desk.id;
  if (desk.engine === 'ollama') {
    form.dataset.model = desk.model;
    if (!models.ollama.length) loadModels().then(() => draw(desk.id), () => {});
  }
  const button = make(`<button type="button" class="tool-button" data-do="add" aria-label="Add pictures or files" title="Add pictures or files. You can also paste them, or drop them here.">${icon('plus')}</button>`);
  const input = make('<input type="file" multiple hidden>');
  button.onclick = () => input.click();
  input.onchange = () => {
    add([...input.files], desk.id);
    input.value = '';
  };
  const box = $('textarea', form);
  box.before(button, input);
  box.addEventListener('paste', (event) => {
    const { files, types } = event.clipboardData;
    // Some programs put a picture of the text next to the text itself.
    if (!files.length || types.includes('text/plain')) return;
    event.preventDefault();
    add([...files], desk.id);
  });
  requestAnimationFrame(() => draw(desk.id));
}

/** The files of the message that you send now. */
export const packed = (id) => Promise.all(filesOf(id).map(async ({ name, blob }) => ({ name, data: await base64(blob) })));
export const hasFiles = (id) => filesOf(id).length > 0;

/** You sent the message, so its files are not in the text box any more. */
export function sent(id) {
  filesOf(id).forEach(({ url }) => url && URL.revokeObjectURL(url));
  waiting.delete(id);
  draw(id);
}

// A file that you drop next to the text box must not take the place of the office.
const hasFile = (event) => event.dataTransfer?.types.includes('Files');
const target = () => (document.querySelector('dialog[open]') ? null : $$('.composer[data-adds]').find((form) => form.offsetParent));
const mark = (on) => target()?.classList.toggle('drop', on);
addEventListener('dragover', (event) => {
  if (!hasFile(event)) return;
  event.preventDefault();
  event.dataTransfer.dropEffect = target() ? 'copy' : 'none';
  mark(true);
});
addEventListener('dragleave', (event) => { if (!event.relatedTarget) mark(false); });
addEventListener('drop', (event) => {
  if (!hasFile(event)) return;
  event.preventDefault();
  mark(false);
  const form = target();
  if (form) add([...event.dataTransfer.files], form.dataset.adds);
});

/** The files of a message in the conversation. */
export function addedFiles(files, id) {
  const node = make('<div class="added"></div>');
  for (const file of files) {
    if (!file.picture) {
      node.append(make(`<div class="add"><span class="name" data-file="${escape(file.path)}">${escape(file.name)}</span><small>${sizeOf(file.size)}</small></div>`));
      node.lastElementChild.insertAdjacentHTML('afterbegin', icon('file'));
      continue;
    }
    const url = `/api/desks/${encodeURIComponent(id)}/added/${encodeURIComponent(file.id)}`;
    const picture = make(`<button class="add picture" title="${escape(file.name)}"><img src="${url}" alt="${escape(file.name)}" loading="lazy"></button>`);
    $('img', picture).onerror = () => { picture.replaceChildren(document.createTextNode(`${file.name} is not there any more`)); };
    picture.onclick = () => showPicture(file, url, id);
    node.append(picture);
  }
  return node;
}

function showPicture(file, url, id) {
  const bar = make(`<div class="sheet-bar" data-files="${escape(id)}"><b id="dialog-title"><span data-file="${escape(file.path)}">${escape(file.name)}</span></b><small>${sizeOf(file.size)}</small>
    <button class="tool-button" data-do="close" aria-label="Close" title="Close">${icon('close')}</button></div>`);
  showDialog('', bar, make(`<div class="picture-view"><img src="${url}" alt="${escape(file.name)}"></div>`));
  $('#dialog').classList.add('wide', 'fit');
  markFiles(id, bar);
}
