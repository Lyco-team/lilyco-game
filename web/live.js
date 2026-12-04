export function gameEvents(token, {observation, connection, unavailable}) {
  let controller;
  let retry;
  async function connect() {
    const current = new AbortController();
    controller = current;
    try {
      const response = await fetch("/api/live", {
        headers: {Authorization: `Bearer ${token}`},
        signal: current.signal
      });
      if (response.status === 404) {
        unavailable();
        return;
      }
      if (!response.ok || !response.body) throw Error("Live connection failed");
      const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
      let text = "";
      for (;;) {
        const {value, done} = await reader.read();
        if (done || current.signal.aborted) break;
        text += value;
        let boundary;
        while ((boundary = text.indexOf("\n\n")) >= 0) {
          const message = text.slice(0, boundary);
          text = text.slice(boundary + 2);
          const event = message.split("\n").find(line => line.startsWith("event:"))?.slice(6).trim();
          const data = message.split("\n").filter(line => line.startsWith("data:")).map(line => line.slice(5).trimStart()).join("\n");
          if (event === "observation" && data) observation(JSON.parse(data));
          if (event === "connection" && data) {
            const status = JSON.parse(data);
            connection(status);
            if (!status.streaming) {
              await reader.cancel();
              unavailable();
              return;
            }
          }
        }
      }
    } catch (error) {
      if (current.signal.aborted) return;
      console.debug("Lilyco live connection", error.message);
    }
    if (controller === current && !current.signal.aborted) retry = setTimeout(connect, 1000);
  }
  return {
    open() {
      if (!controller) void connect();
    },
    close() {
      controller?.abort();
      controller = undefined;
      clearTimeout(retry);
    }
  };
}

const previews = new WeakMap();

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

export function liveImage(container, enabled) {
  let preview = previews.get(container);
  if (!enabled) {
    if (preview) {
      preview.request?.abort();
      preview.request = null;
    }
    return null;
  }
  if (!preview) {
    const canvas = document.createElement("canvas");
    canvas.dataset.liveCanvas = "";
    canvas.setAttribute("role", "img");
    canvas.setAttribute("aria-label", "游戏实时画面");
    preview = {canvas, request:null};
    previews.set(container, preview);
  }
  if (preview.request) return preview.canvas;
  const request = new AbortController();
  preview.request = request;
  const signal = request.signal;
  let latest;
  let painting = false;

  async function paint() {
    if (painting) return;
    painting = true;
    try {
      while (latest && !signal.aborted) {
        const frame = latest;
        latest = null;
        const bitmap = await createImageBitmap(frame);
        if (!signal.aborted) {
          const {canvas} = preview;
          if (canvas.width !== bitmap.width) canvas.width = bitmap.width;
          if (canvas.height !== bitmap.height) canvas.height = bitmap.height;
          canvas.getContext("2d", {alpha:false}).drawImage(bitmap, 0, 0);
          if (!canvas.isConnected) {
            container.hidden = false;
            container.replaceChildren(canvas);
            canvas.dispatchEvent(new Event("load"));
          }
        }
        bitmap.close();
      }
    } catch (error) {
      console.debug("Lilyco frame decode", error.message);
    } finally {
      painting = false;
    }
  }

  async function stream() {
    while (!signal.aborted) {
      try {
        const response = await fetch("/live-frame", {signal});
        if (response.status === 404 || response.status === 409) return;
        if (!response.ok || !response.body) throw Error("Live frame connection failed");
        await readJpegs(response, signal, frame => {
          latest = frame;
          void paint();
        });
      } catch (error) {
        if (!signal.aborted) console.debug("Lilyco frame connection", error.message);
      }
      if (!signal.aborted) await new Promise(resolve => setTimeout(resolve, 500));
    }
  }
  void stream();
  return preview.canvas;
}

export function heldMovement(send) {
  let target = null;
  let sending = false;
  let timer;

  async function transmit() {
    if (sending) return;
    sending = true;
    const before = target;
    let retry = false;
    try {
      await send({action:"hold_move", direction:before});
    } catch (error) {
      retry = true;
    } finally {
      sending = false;
    }
    if (before !== target) {
      void transmit();
    } else if (target) {
      timer = setTimeout(transmit, retry ? 120 : 300);
    }
  }

  return direction => {
    if (target === direction) return;
    target = direction;
    clearTimeout(timer);
    void transmit();
  };
}

export function bindHeldButtons(buttons, canHold, hold, fallback) {
  for (const button of buttons) {
    let pointer = null;
    let longPress = false;
    button.addEventListener("pointerdown", event => {
      if (event.button !== 0 || !canHold(button.dataset.key)) return;
      pointer = event.pointerId;
      longPress = true;
      button.setPointerCapture(pointer);
      hold(button.dataset.key);
    });
    const release = event => {
      if (event.pointerId !== pointer) return;
      pointer = null;
      hold(null);
    };
    for (const event of ["pointerup", "pointercancel", "lostpointercapture"]) {
      button.addEventListener(event, release);
    }
    button.addEventListener("click", event => {
      const held = longPress && event.detail !== 0;
      longPress = false;
      if (!held) fallback(button);
    });
  }
}
