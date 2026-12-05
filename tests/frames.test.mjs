import assert from "node:assert/strict";
import test from "node:test";
import {streamFrames} from "../web/frames.js";

const encoder = new TextEncoder();
const part = byte => encoder.encode(
  `--lgame-frame\r\nContent-Type: image/jpeg\r\nContent-Length: 1\r\n\r\n${byte}\r\n`
);

test("live frames keep the latest JPEG when the previous paint is pending", async t => {
  let input;
  const request = new AbortController();
  const body = new ReadableStream({start(controller) { input = controller; }});
  const paint = [];
  const enqueued = [];
  const painted = () => new Promise(resolve => enqueued.push(resolve));
  t.mock.method(globalThis, "fetch", async () => ({ok:true, body}));
  Object.defineProperty(globalThis, "createImageBitmap", {configurable:true, value:async blob => ({label:await blob.text()})});
  t.after(() => delete globalThis.createImageBitmap);

  const done = streamFrames(request.signal, bitmap => new Promise(resolve => {
    paint.push(bitmap.label);
    enqueued.shift()(resolve);
  }));

  const first = painted();
  const bytes = part("a");
  input.enqueue(bytes.subarray(0, 12));
  input.enqueue(bytes.subarray(12));
  const paintedFirst = await first;
  const newest = painted();
  input.enqueue(part("b"));
  input.enqueue(part("c"));
  await new Promise(resolve => setImmediate(resolve));
  paintedFirst();
  (await newest)();
  request.abort();
  input.close();
  await done;
  assert.deepEqual(paint, ["a", "c"]);
});
