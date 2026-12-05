import {bindHeldButtons} from "./live.js";

const arrows = {up: "↑", left: "←", right: "→", down: "↓"};
const dpad = [[12, "up"], [13, "down"], [14, "left"], [15, "right"]];
const face = [[0, "confirm"], [1, "cancel"], [9, "menu"]];
const layouts = {
  standard: ["A", "B", "Start"],
  playstation: ["×", "○", "Options"],
  nintendo: ["B", "A", "+"]
};

export function controllerLayout(id = "") {
  if (/dualsense|dualshock|playstation|wireless controller.*054c|054c-/i.test(id)) return layouts.playstation;
  if (/nintendo|joy-con|pro controller|057e-/i.test(id)) return layouts.nintendo;
  return layouts.standard;
}

export function controllerInput(pad, previous = null) {
  if (!pad || pad.mapping !== "standard") return {direction: null, pressed: []};
  const pressed = face.filter(([index]) => pad.buttons[index]?.pressed).map(([, key]) => key);
  const digital = dpad.find(([index]) => pad.buttons[index]?.pressed)?.[1];
  if (digital) return {direction: digital, pressed};

  const [x = 0, y = 0] = pad.axes;
  const horizontal = Math.abs(x) >= Math.abs(y);
  const axis = horizontal ? x : y;
  const next = horizontal ? (axis < 0 ? "left" : "right") : (axis < 0 ? "up" : "down");
  return {direction: Math.abs(axis) >= (next === previous ? .36 : .56) ? next : null, pressed};
}

export function directionalSources(apply) {
  const held = new Map();
  return {
    set(source, direction) {
      if (held.get(source) === direction || (!direction && !held.has(source))) return;
      held.delete(source);
      if (direction) held.set(source, direction);
      apply(Array.from(held.values()).at(-1) ?? null);
    },
    clear() {
      held.clear();
      apply(null);
    }
  };
}

function button(label, className, action, aria = label) {
  const item = document.createElement("button");
  item.type = "button";
  item.className = className;
  item.textContent = label;
  item.setAttribute("aria-label", aria);
  if (action) item.addEventListener("click", action);
  return item;
}

function stageControls() {
  const controls = document.createElement("div");
  controls.className = "play-controls";
  controls.setAttribute("aria-label", "虚拟手柄");

  const direction = document.createElement("div");
  direction.className = "play-dpad";
  for (const [name, symbol] of Object.entries(arrows)) {
    const key = button(symbol, "play-key", null, {up:"向上", left:"向左", down:"向下", right:"向右"}[name]);
    key.dataset.key = name;
    direction.append(key);
  }

  const commands = document.createElement("div");
  commands.className = "play-buttons";
  for (const [name, label] of [["menu", "菜单"], ["cancel", "返回"], ["confirm", "确定"]]) {
    const key = button(label, "play-key", null);
    key.dataset.key = name;
    commands.append(key);
  }
  controls.append(direction, commands);
  return controls;
}

export function createPlayer({frame, expand, indicator, naming}, input) {
  const stage = document.createElement("section");
  stage.className = "play-stage";
  stage.hidden = true;
  stage.tabIndex = -1;
  stage.setAttribute("role", "dialog");
  stage.setAttribute("aria-modal", "true");
  stage.setAttribute("aria-label", "游玩模式");

  const toolbar = document.createElement("header");
  toolbar.className = "play-toolbar";
  const info = document.createElement("span");
  info.className = "play-hint";
  const options = document.createElement("div");
  options.className = "play-toolbar-buttons";
  const controls = stageControls();
  const media = document.createElement("div");
  media.className = "play-media";
  const textEntry = document.createElement("div");
  textEntry.className = "play-name";
  textEntry.hidden = true;

  const controlsToggle = button("屏幕按键", "play-tool", () => setControls(controls.hidden));
  const windowMode = button("窗口放大", "play-tool", windowFit);
  windowMode.hidden = true;
  const exit = button("退出", "play-tool", close, "退出游玩模式");
  options.append(controlsToggle, windowMode, exit);
  toolbar.append(info, options);
  stage.append(toolbar, media, textEntry, controls);
  document.body.append(stage);
  expand.setAttribute("aria-expanded", "false");

  let frameAnchor = null;
  let nameAnchor = null;
  let usingNative = false;
  let stayOpen = false;
  let observation;
  let controller;
  let tick = 0;
  let previousDirection = null;
  let previousButtons = [];
  let lastRepeat = 0;
  let gamepadArmed = false;
  let ariaHint = "";
  let hiddenContent = [];
  const touch = matchMedia("(any-pointer: coarse)");

  bindHeldButtons(controls.querySelectorAll("[data-key]"), key => input.canHold(key), key => input.hold("stage", key),
    key => input.tap(key.dataset.key));
  const menu = controls.querySelector('[data-key="menu"]');

  function setControls(visible) {
    controls.hidden = !visible;
    controlsToggle.setAttribute("aria-pressed", String(visible));
    if (!visible) input.hold("stage", null);
  }

  function syncName() {
    if (!naming) return;
    const show = !stage.hidden && observation?.state?.scene === "Scene_Name";
    if (show && !nameAnchor) {
      nameAnchor = document.createComment("name input");
      naming.before(nameAnchor);
      textEntry.append(naming);
    } else if (!show && nameAnchor) {
      nameAnchor.replaceWith(naming);
      nameAnchor = null;
    }
    textEntry.hidden = !show;
  }

  function showHint() {
    const keys = controllerLayout(controller?.id);
    const text = controller
      ? (controller.mapping === "standard"
          ? `手柄已连接 · 摇杆 / 十字键 · ${keys[0]} 确定 · ${keys[1]} 返回 · ${keys[2]} 菜单`
          : "手柄已连接 · 浏览器未识别标准键位")
      : touch.matches ? "触屏 · 方向键 · 确定 · 返回" : "键盘 · ↑↓←→ 移动 · Enter 确定 · Esc 返回";
    if (text === ariaHint) return;
    ariaHint = text;
    info.textContent = text;
    if (indicator) indicator.textContent = text;
  }

  function update(obs) {
    observation = obs;
    expand.disabled = !obs?.state?.scene && !frame.querySelector("canvas, img");
    if (expand.disabled && !stage.hidden) close();
    menu.disabled = !obs?.actions.includes("open_menu");
    syncName();
  }

  function mutePage() {
    hiddenContent = [...document.body.children].filter(node => node !== stage && !node.inert);
    for (const node of hiddenContent) node.inert = true;
  }

  function restorePage() {
    for (const node of hiddenContent) node.inert = false;
    hiddenContent = [];
  }

  function open() {
    if (!stage.hidden) return;
    frameAnchor = document.createComment("game frame");
    frame.before(frameAnchor);
    media.append(frame);
    stage.hidden = false;
    expand.setAttribute("aria-expanded", "true");
    document.body.classList.add("play-open");
    setControls(touch.matches || innerWidth < 700);
    mutePage();
    syncName();
    input.modeChanged?.();
    stage.focus({preventScroll:true});
    if (document.fullscreenEnabled && stage.requestFullscreen) {
      void stage.requestFullscreen().then(() => {
        if (stage.hidden && document.fullscreenElement === stage) void document.exitFullscreen();
      }).catch(() => {});
    }
  }

  function close() {
    if (stage.hidden) return;
    stage.hidden = true;
    if (document.fullscreenElement === stage) void document.exitFullscreen().catch(() => {});
    if (frameAnchor) frameAnchor.replaceWith(frame);
    frameAnchor = null;
    syncName();
    input.hold("stage", null);
    restorePage();
    document.body.classList.remove("play-open");
    expand.setAttribute("aria-expanded", "false");
    input.modeChanged?.();
    expand.focus({preventScroll:true});
  }

  function windowFit() {
    if (document.fullscreenElement === stage) {
      stayOpen = true;
      void document.exitFullscreen().catch(() => { stayOpen = false; });
    }
  }

  document.addEventListener("fullscreenchange", () => {
    const fullscreen = document.fullscreenElement === stage;
    windowMode.hidden = !fullscreen;
    if (usingNative && !fullscreen) {
      if (stayOpen) {
        stayOpen = false;
        stage.focus({preventScroll:true});
      } else close();
    }
    usingNative = fullscreen;
  });
  stage.addEventListener("click", event => {
    if (!stage.hidden && event.detail > 0 && event.target.closest("button") && !event.target.closest("form")) {
      stage.focus({preventScroll:true});
    }
  });
  stage.addEventListener("keydown", event => {
    if (event.key === "Escape" && (event.shiftKey || !input.enabled()) && !document.fullscreenElement) {
      event.preventDefault();
      event.stopPropagation();
      close();
    } else if (event.key === "Tab") {
      const buttons = [...stage.querySelectorAll("button:not(:disabled), input:not(:disabled)")].filter(node => node.getClientRects().length);
      const first = buttons[0];
      const last = buttons.at(-1);
      const focused = document.activeElement;
      if ((event.shiftKey && (focused === first || focused === stage)) || (!event.shiftKey && focused === last)) {
        event.preventDefault();
        (event.shiftKey ? last : first)?.focus();
      }
    }
  });

  function activeGamepad() {
    if (!navigator.getGamepads) return null;
    try {
      const devices = Array.from(navigator.getGamepads()).filter(Boolean);
      return devices.find(pad => pad.index === controller?.index && pad.mapping === "standard")
        || devices.find(pad => pad.mapping === "standard") || devices[0] || null;
    } catch {
      return null;
    }
  }

  function clearController() {
    previousDirection = null;
    previousButtons = [];
    gamepadArmed = false;
    input.hold("gamepad", null);
  }

  function sample(now) {
    tick = 0;
    const nextController = activeGamepad();
    if (controller?.index !== nextController?.index) clearController();
    controller = nextController;
    showHint();
    if (!input.enabled() || document.hidden || !document.hasFocus()) {
      clearController();
    } else {
      const {direction, pressed} = controllerInput(controller, previousDirection);
      if (!gamepadArmed) {
        gamepadArmed = direction === null && !pressed.length;
      } else {
        if (input.canHold(direction)) {
          input.hold("gamepad", direction);
        } else {
          input.hold("gamepad", null);
          if (direction && (direction !== previousDirection || now >= lastRepeat)) {
            input.tap(direction);
            lastRepeat = now + (direction === previousDirection ? 155 : 310);
          }
        }
        for (const key of pressed) if (!previousButtons.includes(key)) input.tap(key);
      }
      previousDirection = direction;
      previousButtons = pressed;
    }
    if (controller && !document.hidden) wake();
  }

  function wake() {
    if (!tick) tick = requestAnimationFrame(sample);
  }

  expand.addEventListener("click", open);
  addEventListener("gamepadconnected", wake);
  addEventListener("gamepaddisconnected", wake);
  addEventListener("focus", wake);
  addEventListener("blur", clearController);
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      clearController();
      input.hold("stage", null);
    } else wake();
  });
  touch.addEventListener("change", showHint);
  showHint();
  wake();
  return {update, isOpen:() => !stage.hidden};
}
