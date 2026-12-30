// A saved workbook's cells as its XML holds them, read here with no
// spreadsheet library and by neither way tried (`xlsx-write.ts`): the zip
// opened, the first sheet's cells with their type, their text, and their
// format's code. A small file's: it holds the sheet whole.

import { inflateRawSync } from 'node:zlib';

/** Each file of the zip by its name, from its central directory. */
export function unzip(bytes: Buffer): Map<string, Buffer> {
  let at = bytes.length - 22;
  while (at >= 0 && bytes.readUInt32LE(at) !== 0x06054b50) at--;
  if (at < 0) throw new Error('no end of a zip');
  const files = new Map<string, Buffer>();
  let entry = bytes.readUInt32LE(at + 16);
  for (let left = bytes.readUInt16LE(at + 10); left > 0; left--) {
    if (bytes.readUInt32LE(entry) !== 0x02014b50) throw new Error('no entry where the zip says one is');
    const [method, size, name, extra, comment, local] = [bytes.readUInt16LE(entry + 10), bytes.readUInt32LE(entry + 20), bytes.readUInt16LE(entry + 28), bytes.readUInt16LE(entry + 30), bytes.readUInt16LE(entry + 32), bytes.readUInt32LE(entry + 42)];
    const from = local + 30 + bytes.readUInt16LE(local + 26) + bytes.readUInt16LE(local + 28);
    const data = bytes.subarray(from, from + size);
    files.set(bytes.toString('utf8', entry + 46, entry + 46 + name), method ? inflateRawSync(data) : data);
    entry += 46 + name + extra + comment;
  }
  return files;
}

export interface Held {
  /** The cell's `t`: `n` where it says none, a formula's `f:` before it. */
  type: string;
  text: string;
  format: string;
}
const BUILTIN: Record<number, string> = { 0: 'General', 14: 'm/d/yyyy', 21: 'h:mm:ss', 22: 'm/d/yyyy h:mm' };
const entity: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', apos: "'" };
/** XML's own marks, then Excel's `_xHHHH_`. */
const plain = (text: string) =>
  text
    .replaceAll(/\r\n?/g, '\n')
    .replaceAll(/&(?:#x([0-9a-fA-F]+)|#(\d+)|(\w+));/g, (all, hex: string, ten: string, name: string) => (hex ? String.fromCodePoint(parseInt(hex, 16)) : ten ? String.fromCodePoint(Number(ten)) : (entity[name] ?? all)))
    .replaceAll(/_x([0-9a-fA-F]{4})_/g, (_, hex: string) => String.fromCharCode(parseInt(hex, 16)));
/** Spaces at a text's ends are Excel's to drop unless the file asks to keep them. */
const texts = (xml: string) => plain([...xml.matchAll(/<t(\s[^>]*)?>([\s\S]*?)<\/t>/g)].map(([, tag, text]) => (tag?.includes('preserve') ? text! : text!.replace(/^[ \t\n\r]+|[ \t\n\r]+$/g, ''))).join(''));

/** The first sheet's rows from A1, a hole where there is no cell. */
export function cellsIn(bytes: Buffer): (Held | null)[][] {
  const files = unzip(bytes);
  const read = (name: string) => files.get(name)?.toString('utf8') ?? '';
  const sheet = read('xl/worksheets/sheet1.xml');
  // What no XML reader takes: a control character as it is.
  // eslint-disable-next-line no-control-regex
  if (/[\x00-\x08\x0b\x0c\x0e-\x1f\ufffe\uffff]/.test(sheet)) throw new Error('a character XML refuses, unescaped');
  const strings = [...read('xl/sharedStrings.xml').matchAll(/<si>([\s\S]*?)<\/si>/g)].map(([, si]) => texts(si!));
  const styles = read('xl/styles.xml');
  const codes = new Map([...styles.matchAll(/<numFmt [^>]*>/g)].map(([tag]) => [Number(/numFmtId="(\d+)"/.exec(tag)![1]), plain(/formatCode="([^"]*)"/.exec(tag)![1]!)]));
  const formats = [...(/<cellXfs[\s\S]*?<\/cellXfs>/.exec(styles)?.[0] ?? '').matchAll(/<xf [^>]*>/g)].map(([tag]) => {
    const id = Number(/numFmtId="(\d+)"/.exec(tag)?.[1] ?? 0);
    return codes.get(id) ?? BUILTIN[id] ?? `#${id}`;
  });
  const rows: (Held | null)[][] = [];
  for (const [, tag, , inside = ''] of sheet.matchAll(/<c((?:\s+[\w:]+="[^"]*")*)\s*(\/>|>([\s\S]*?)<\/c>)/g)) {
    const [, letters, y] = /r="([A-Z]+)(\d+)"/.exec(tag!)!;
    const x = [...letters!].reduce((sum, letter) => sum * 26 + letter.charCodeAt(0) - 64, 0) - 1;
    const kind = /\st="(\w+)"/.exec(tag!)?.[1] ?? 'n';
    const v = /<v>([\s\S]*?)<\/v>/.exec(inside)?.[1];
    const text = kind === 'inlineStr' ? texts(inside) : kind === 's' ? strings[Number(v)] : v === undefined ? undefined : plain(v);
    if (text === undefined) continue;
    (rows[Number(y) - 1] ??= [])[x] = { type: (inside.includes('<f') ? 'f:' : '') + (kind === 'inlineStr' || kind === 's' ? 'text' : kind), text, format: formats[Number(/\ss="(\d+)"/.exec(tag!)?.[1] ?? 0)] ?? 'General' };
  }
  return rows;
}

/** A cell spelled as `data/xlsx-expected.ts` spells one, a date to the microsecond its number gives. */
export function spelled(cell: Held | null | undefined): string {
  if (!cell) return '';
  if (cell.type === 'text' || cell.type === 'str') return `t:${cell.text}`;
  if (cell.type === 'b') return `b:${cell.text === '1'}`;
  if (cell.type !== 'n') return `${cell.type}:${cell.text}`;
  const code = cell.format.replaceAll(/"[^"]*"|\[[^\]]*\]|\\./g, '');
  const [date, time] = [/[yd]/i.test(code), /[hs]/i.test(code)];
  if (!date && !time) return `n:${cell.text}`;
  const serial = Number(cell.text);
  // Excel's days: 60 never was, so those before it are one later than days from 1899-12-30.
  const micros = Math.round((serial - (date && serial >= 61 ? 0 : date ? -1 : 0)) * 86_400_000_000);
  const at = new Date(Date.UTC(1899, 11, 30) + Math.floor(micros / 1000));
  const part = String(((micros % 1_000_000) + 1_000_000) % 1_000_000).padStart(6, '0');
  const clock = `${at.toISOString().slice(11, 19)}${part === '000000' ? '' : `.${part}`}`;
  return date ? (time ? `s:${at.toISOString().slice(0, 10)} ${clock}` : `d:${at.toISOString().slice(0, 10)}`) : `h:${clock}`;
}
