/**
 * What runs in the worker a workbook is written in, as plain JS in a string,
 * after the module's glue as the reader's is (`worker.ts`). One worker a
 * workbook.
 *
 * It is sent `{ wasm, rows, path, names, kinds, large, sizes }` once: `rows`
 * the port its batches come on (`engine/stream.ts`), `path` a file of the
 * browser's storage it writes as the bytes are made, or null to hold them. It
 * says `{ ready: true }` once it can take the first batch, then `{ done }`
 * (`Written`) or `{ failed }`.
 */

/** What a workbook written came to. */
export interface Written {
  size: number;
  rows: number;
  /** What its cells couldn't hold, a column after another
   *  (`apps/tycho/xlsx/src/writer.rs`, `Held.list`). */
  held: Uint32Array;
  /** Its bytes, where no file took them and its size wasn't all that was asked. */
  bytes: Uint8Array | null;
  /** Of one written for its size (`sizes`): a workbook of the same columns
   *  with no rows, the sheet's XML, and its rows as DuckDB handed them
   *  over. */
  empty: number;
  sheet: number;
  handed: number;
}

export const WRITER = `
const begin = async ({ wasm, rows, path, names, kinds, large, sizes }) => {
  await wasm_bindgen({ module_or_path: wasm });
  let to = null;
  if (path) {
    const parts = path.split('/');
    let directory = await navigator.storage.getDirectory();
    for (const part of parts.slice(0, -1)) directory = await directory.getDirectoryHandle(part);
    to = await (await directory.getFileHandle(parts[parts.length - 1])).createSyncAccessHandle();
  }
  const writer = new wasm_bindgen.SheetWriter(names, kinds, large);
  const parts = [];
  let size = 0;
  let handed = 0;
  const take = (bytes) => {
    if (!bytes.length) return;
    if (!to) parts.push(bytes);
    else if (to.write(bytes, { at: size }) !== bytes.length) throw new Error("the browser's storage is full");
    size += bytes.length;
  };
  const whole = () => {
    const bytes = new Uint8Array(size);
    let at = 0;
    for (const part of parts) {
      bytes.set(part, at);
      at += part.length;
    }
    return bytes;
  };
  let schema = null;
  let over = false;
  const fail = (error) => {
    over = true;
    if (to) to.close();
    postMessage({ failed: String((error && error.message) || error) });
  };
  rows.onmessage = ({ data }) => {
    if (over) return;
    try {
      if (data.schema) schema = data.schema;
      else if (data.batch) {
        handed += data.batch.length;
        take(writer.batch(schema, data.batch));
        rows.postMessage(0);
      } else {
        over = true;
        take(writer.finish());
        if (to) {
          to.flush();
          to.close();
        }
        const bytes = to ? null : whole();
        const done = { size, rows: writer.rows(), held: writer.held(), bytes: null, empty: 0, sheet: 0, handed };
        if (sizes) {
          const none = new wasm_bindgen.SheetWriter(names, kinds, false);
          done.empty = none.finish().length;
          done.sheet = wasm_bindgen.sheetBytes(bytes);
        } else done.bytes = bytes;
        postMessage({ done }, done.bytes ? [done.bytes.buffer] : []);
      }
    } catch (error) {
      fail(error);
    }
  };
  postMessage({ ready: true });
};
onmessage = ({ data }) => {
  begin(data).catch((error) => postMessage({ failed: String((error && error.message) || error) }));
};
`;
