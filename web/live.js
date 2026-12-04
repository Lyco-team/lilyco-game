import {streamFrames} from "./frames.js";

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

export function liveImage(container, enabled) {
  let preview = previews.get(container);
  if (!enabled) {
    if (preview) {
      preview.stop?.();
      preview.stop = null;
    }
    return null;
  }
  if (!preview) {
    const canvas = document.createElement("canvas");
    canvas.dataset.liveCanvas = "";
    canvas.setAttribute("role", "img");
    canvas.setAttribute("aria-label", "游戏实时画面");
    const renderer = canvas.getContext("bitmaprenderer");
    preview = {canvas, renderer, context:renderer ? null : canvas.getContext("2d", {alpha:false}), stop:null};
    previews.set(container, preview);
  }
  const {canvas, renderer, context} = preview;
  if (preview.stop) return canvas;

  const request = new AbortController();
  const signal = request.signal;
  let worker;
  let pending;
  let usingFallback = false;

  function draw(bitmap) {
    try {
      if (canvas.width !== bitmap.width) canvas.width = bitmap.width;
      if (canvas.height !== bitmap.height) canvas.height = bitmap.height;
      if (renderer) renderer.transferFromImageBitmap(bitmap);
      else context.drawImage(bitmap, 0, 0);
      if (!canvas.isConnected) {
        container.hidden = false;
        container.replaceChildren(canvas);
        canvas.dispatchEvent(new Event("load"));
      }
    } finally {
      bitmap.close();
    }
  }

  function present(bitmap) {
    return new Promise(resolve => {
      const raf = requestAnimationFrame(() => {
        pending = null;
        try { draw(bitmap); }
        catch (error) { console.debug("Lilyco frame paint", error.message); }
        finally { resolve(); }
      });
      pending = () => {
        cancelAnimationFrame(raf);
        bitmap.close();
        resolve();
      };
    });
  }

  function fallback() {
    if (usingFallback || signal.aborted) return;
    usingFallback = true;
    pending?.();
    pending = null;
    worker?.terminate();
    worker = null;
    void streamFrames(signal, present);
  }

  preview.stop = () => {
    request.abort();
    worker?.terminate();
    worker = null;
    pending?.();
  };
  try {
    worker = new Worker("/frames.js", {type:"module"});
    worker.onerror = fallback;
    worker.onmessage = async ({data:bitmap}) => {
      if (!bitmap) { fallback(); return; }
      if (signal.aborted) { bitmap.close(); return; }
      const current = worker;
      await present(bitmap);
      if (worker && worker === current) worker.postMessage("presented");
    };
  } catch {
    fallback();
  }
  return canvas;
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
