/**
 * What runs in the worker a workbook is read in, as plain JS in a string: it
 * goes in the worker's `blob:` after the module's own glue, since a script
 * fetched there would need a trusted address of its own. One worker a
 * workbook, ended with it.
 *
 * It is sent `{ wasm, file, room }` once, then `{ read: sheet, header,
 * columns }` (how the visitor reads it: `lib.rs`, `Workbook.read`); it says
 * `{ sheets, first }` or `{ refused }`, then what the module hands over
 * (`apps/tycho/xlsx/src/lib.rs`: a start, pieces, and for a sheet read to
 * its end what it came to, `{ end }`), then `{ done: true }` or `{ failed }`.
 *
 * **It waits for DuckDB:** `room` holds how many bytes it handed over that
 * aren't DuckDB's yet, and past `ROOM_MOST` of them it waits on it, inside the
 * module's one call, until some are, or until the app, with nothing left to
 * go on, asks for a piece more (`room[1]`). Without cross-origin isolation
 * there is no shared memory to wait on, and nothing waits.
 */

/** Two of the load's largest chunks and half as much again. */
export const ROOM_MOST = 20 << 20;

/** How much of the file is copied into the module at a time. */
const SLICE = 8 << 20;

export const WORKER = `
let book, room;
const wait = () => {
  for (;;) {
    const out = Atomics.load(room, 0);
    if (out <= ${ROOM_MOST} || Atomics.exchange(room, 1, 0)) return;
    Atomics.wait(room, 0, out, 1000);
  }
};
const begin = async ({ wasm, file, room: given }) => {
  room = given;
  await wasm_bindgen({ module_or_path: wasm });
  const opening = new wasm_bindgen.Workbook(file.size);
  for (let at = 0; at < file.size; at += ${SLICE}) {
    opening.push(new Uint8Array(await file.slice(at, at + ${SLICE}).arrayBuffer()));
  }
  const said = opening.open();
  book = opening;
  postMessage(said);
};
const read = ({ read: sheet, header, columns }) => {
  const failed = book.read(sheet, header, columns, (said) => {
    if (!said.csv) return postMessage(said);
    const bytes = said.csv.length;
    if (room) Atomics.add(room, 0, bytes);
    postMessage(said, [said.csv.buffer]);
    if (room) wait();
  });
  postMessage(failed ? { failed } : { done: true });
};
onmessage = async ({ data }) => {
  try {
    if (data.read !== undefined) read(data);
    else await begin(data);
  } catch (error) {
    // The module's own end (its memory's most met) leaves it unusable, and
    // a file that can't be read here is one that is gone.
    postMessage({ gone: String((error && error.message) || error) });
  }
};
`;
