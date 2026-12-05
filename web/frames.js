async function readJpegs(response, signal, onFrame) {
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let buffer = new Uint8Array();
  let length = null;
  for (;;) {
    const {value, done} = await reader.read();
    if (done || signal.aborted) return;
    const joined = new Uint8Array(buffer.length + value.length);
    joined.set(buffer);
    joined.set(value, buffer.length);
    buffer = joined;
    for (;;) {
      if (length === null) {
        const prefix = decoder.decode(buffer.subarray(0, 512));
        const end = prefix.indexOf("\r\n\r\n");
        if (end < 0) {
          if (buffer.length >= 512) throw Error("Invalid frame header");
          break;
        }
        const header = prefix.slice(0, end);
        length = Number(header.match(/Content-Length: (\d+)/i)?.[1]);
        if (!(length > 0 && length <= 2_000_000)) throw Error("Invalid frame size");
        buffer = buffer.slice(end + 4);
      }
      if (buffer.length < length) break;
      onFrame(new Blob([buffer.subarray(0, length)], {type:"image/jpeg"}));
      buffer = buffer.slice(length);
      length = null;
    }
  }
}

export async function streamFrames(signal, present) {
  let latest;
  let presenting = false;

  async function decode() {
    if (presenting) return;
    presenting = true;
    try {
      while (latest && !signal.aborted) {
        const frame = latest;
        latest = null;
        try {
          const bitmap = await createImageBitmap(frame);
          if (signal.aborted) bitmap.close();
          else await present(bitmap);
        } catch (error) {
          if (!signal.aborted) console.debug("Lilyco frame decode", error.message);
        }
      }
    } finally {
      presenting = false;
    }
  }

  while (!signal.aborted) {
    try {
      const response = await fetch("/live-frame", {signal});
      if (response.status === 404 || response.status === 409) return;
      if (!response.ok || !response.body) throw Error("Live frame connection failed");
      await readJpegs(response, signal, frame => {
        latest = frame;
        void decode();
      });
    } catch (error) {
      if (!signal.aborted) console.debug("Lilyco frame connection", error.message);
    }
    if (!signal.aborted) await new Promise(resolve => setTimeout(resolve, 500));
  }
}

// Transfer one frame at a time. Keep only the newest JPEG while the page paints.
if (typeof WorkerGlobalScope !== "undefined" && self instanceof WorkerGlobalScope) {
  let presented;
  self.onmessage = () => presented?.();
  if (typeof createImageBitmap !== "function") {
    self.postMessage(null);
  } else {
    void streamFrames(new AbortController().signal, bitmap => new Promise(resolve => {
      try {
        self.postMessage(bitmap, [bitmap]);
        presented = resolve;
      } catch {
        bitmap.close();
        self.postMessage(null);
        resolve();
      }
    }));
  }
}
