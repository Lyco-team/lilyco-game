import {createPlayer, directionalSources} from "/play.js";
import {gameEvents, liveImage, heldMovement, bindHeldButtons} from "/live.js";

const byId = id => document.getElementById(id);
const token = document.querySelector('meta[name=game-capability]').content;
let activeTask = false;
let dataOffset = null;
let assetOffset = null;
let assetQuery = "";
const initialized = new Set();
const windowPages = new Map();
let lastObservation;
let player;
let lastActions = "";

async function api(path, input) {
  const headers = {Authorization: `Bearer ${token}`};
  const options = {headers};
  if (input !== undefined) {
    headers["Content-Type"] = "application/json";
    options.method = "POST";
    options.body = JSON.stringify(input);
  }
  const response = await fetch(`/api/${path}`, options);
  const payload = await response.json();
  if (!response.ok) throw new Error(payload.message || `请求失败（${response.status}）`);
  return payload;
}

function notify(message) {
  byId("notice").hidden = !message;
  byId("notice").textContent = message;
}

function showState(state) {
  byId("connection").textContent = state ? "mkxp-z 已连接" : "游戏未启动";
  byId("scene").textContent = state?.scene || "—";
  byId("name-form").hidden = state?.scene !== "Scene_Name";
  if (state?.ui?.name_limit) {
    byId("name-form").elements.namedItem("name").maxLength = state.ui.name_limit;
    byId("name-label").firstChild.textContent = `角色名（最多 ${state.ui.name_limit} 字） `;
  }
  byId("map").textContent = state?.player?.map_id ?? "—";
  byId("position").textContent = state?.player ? `${state.player.x}, ${state.player.y}` : "—";
}

async function refresh() {
  try { showObservation(await api("game/observe")); }
  catch {
    try { showState(await api("status")); showActions(null); }
    catch { showState(null); showActions(null); }
  }
}

function showObservation(observation) {
  showState(observation?.state);
  lastObservation = observation;
  if (!player?.isOpen()) showActions(observation);
  player?.update(observation);
  updateLiveImage(!!observation);
}

const directions = {up: "向上移动", down: "向下移动", left: "向左移动", right: "向右移动"};
const controlLabels = {
  previous_actor: "上一角色或页", next_actor: "下一角色或页", switch_recipe_view: "切换配方视图",
  battle_party_commands: "打开队伍指令", alternate_action: "更多操作", secondary_action: "次要操作",
  next_status_page: "下一页状态", previous_status_page: "上一页状态", delete_character: "删除字符",
  switch_battlers: "切换我方与敌方", next_history_page: "下一页记录", previous_history_page: "上一页记录",
  reverse_history: "倒序查看", close_history: "关闭记录", return_to_title: "返回标题",
  switch_shop_inventory: "切换商店库存", next_battle_detail: "切换战斗详情",
  close_battle_detail: "关闭战斗详情", time_attack: "抓住下一次攻击时机",
  next_shop_status_page: "下一页装备对比", switch_shop_comparison: "切换对比视图",
  toggle_skill_seal: "切换技能启用状态"
};

function showActions(observation) {
  const root = byId("semantic-actions");
  const dialogue = byId("dialogue");
  dialogue.textContent = observation?.dialogue?.text || observation?.battle?.log?.at(-1) || "";
  dialogue.hidden = !dialogue.textContent;
  lastObservation = observation;
  for (const id of windowPages.keys()) {
    if (!observation?.windows.some(window => window.id === id)) windowPages.delete(id);
  }
  const windows = observation?.windows.map(window => windowPages.get(window.id) || window);
  const signature = JSON.stringify([
    observation?.actions, observation?.state.player?.allowed, observation?.world?.events,
    observation?.controls, windows
  ]);
  if (signature === lastActions) return;
  lastActions = signature;
  root.replaceChildren();
  if (!observation) {
    root.textContent = "启动游戏后显示当前可用操作";
    return;
  }
  const available = new Set(observation.actions);
  const activity = document.createElement("div");
  activity.className = "actions";
  const add = (text, action) => activity.append(listItem(text, () => run("game/act", action)));
  if (available.has("advance_dialogue")) add("继续对话", {action:"advance_dialogue"});
  if (available.has("open_menu")) add("打开菜单", {action:"open_menu"});
  if (available.has("move")) {
    for (const direction of observation.state.player?.allowed || []) add(directions[direction], {action:"move",direction});
  }
  if (available.has("interact")) {
    add("交互", {action:"interact"});
    for (const event of observation.world?.events || []) {
      if (event.distance <= 1 && event.name) add(event.name, {action:"interact",event_id:event.id});
    }
  }
  for (const control of observation.controls || []) {
    add(controlLabels[control.code] || control.label, {action:"invoke", control:control.id});
  }
  if (activity.childElementCount) root.append(activity);
  for (const window of windows) {
    const group = showWindow(window);
    if (group.childElementCount) root.append(group);
  }
  if (!root.childElementCount) root.textContent = "等待游戏提供可执行操作";
}

function showWindow(window) {
  const group = document.createElement("div");
  group.className = "actions";
  group.setAttribute("aria-label", window.kind);
  for (const option of window.options) {
    const control = listItem(option.label, () => {
      if (window.kind === "Scene_Save" && option.code === "saved" && !confirm("覆盖这个存档？")) return;
      void run("game/act", {
        action: window.can_select ? "select" : "focus", window: window.id, option: option.id,
        ...(window.kind === "Scene_Save" && option.code === "saved" ? {overwrite:true} : {})
      });
    });
    control.disabled = !option.enabled;
    if (!window.can_select) control.setAttribute("aria-pressed", String(window.selected === option.index));
    group.append(control);
  }
  if (window.options[0]?.index > 0) group.append(listItem("第一页", () => showWindowPage(window.id, 0)));
  if (window.next != null) group.append(listItem("更多选项", () => showWindowPage(window.id, window.next)));
  if (window.can_cancel) group.append(listItem("返回", () => run("game/act", {action:"cancel",window:window.id})));
  if (window.number) {
    const field = document.createElement("input");
    field.type = "number";
    field.min = String(window.number.minimum);
    field.max = String(window.number.maximum);
    field.value = String(window.number.value);
    const label = window.kind.endsWith("Window_VolConfig") ? "音量" : "数量";
    field.setAttribute("aria-label", label);
    group.append(field, listItem("设置" + label, () => {
      if (field.reportValidity()) void run("game/act", {action:"set_number",window:window.id,value:Number(field.value)});
    }));
  }
  return group;
}

async function showWindowPage(window, offset) {
  try {
    const result = await api("game/window?" + new URLSearchParams({window, offset}));
    if (!result.window) return;
    if (offset) windowPages.set(window, result.window);
    else windowPages.delete(window);
    showActions(lastObservation);
  } catch (error) {
    notify(error.message);
  }
}

const reasons = {
  step_limit: "达到步数上限", choice: "等待选择", blocked: "道路受阻",
  unsupported_scene: "等待选择操作", input_error: "输入中止", waiting_for_game: "等待场景更新",
};

async function history() {
  const runs = await api("history");
  byId("history").replaceChildren();
  if (runs.length === 0) byId("history").textContent = "暂无记录";
  for (const run of runs.slice(0, 10)) {
    const item = document.createElement("li");
    item.textContent = `${run.actions?.length || run.keys.length} 步 · ${reasons[run.reason] ?? run.reason} · ${run.end.scene}`;
    byId("history").append(item);
  }
}

async function run(path, input) {
  if (activeTask) return;
  activeTask = true;
  document.querySelectorAll("[data-panel=tasks] button").forEach(button => { button.dataset.priorDisabled = String(button.disabled); button.disabled = true; });
  notify("任务正在执行");
  try {
    const result = await api(path, input);
    if (path === "play") {
      showState(result.end);
      await history();
      notify(`${result.actions?.length || result.keys.length} 步 · ${reasons[result.reason] ?? result.reason}`);
    } else if (path === "game/act") {
      windowPages.clear();
      showObservation(result.observation);
      notify(result.accepted ? "" : result.reason);
      if (result.settling) setTimeout(refresh, 100);
    } else {
      showState(path === "stop" ? null : result);
      if (path === "stop") showActions(null);
      if (path === "capture" && !byId("auto-capture").checked) {
        const frame = document.createElement("img");
        frame.alt = "当前游戏画面";
        frame.src = "/frame.png?t=" + Date.now();
        byId("live-frame").replaceChildren(frame);
        byId("live-frame").hidden = false;
      }
      notify("");
    }
  } catch (error) {
    notify(error.message);
  } finally {
    activeTask = false;
    document.querySelectorAll("[data-panel=tasks] button").forEach(button => { if (button.dataset.priorDisabled !== undefined) { button.disabled = button.dataset.priorDisabled === "true"; delete button.dataset.priorDisabled; } });
  }
}

async function dataFiles() {
  const rows = await api("data");
  for (const {path} of rows) {
    const option = document.createElement("option");
    option.value = path;
    option.textContent = path.replace(/^Data\//, "");
    byId("data-file").append(option);
  }
  await dataRecords();
}

function listItem(text, action) {
  const button = document.createElement("button");
  button.type = "button";
  button.textContent = text;
  button.addEventListener("click", action);
  return button;
}

async function dataRecords(append = false) {
  if (!byId("data-file").value) return;
  const query = new URLSearchParams({file: byId("data-file").value, offset: String(append ? dataOffset : 0)});
  const page = await api(`records?${query}`);
  if (!append) {
    byId("records").replaceChildren();
    byId("record-detail").textContent = "选择一条记录";
  }
  byId("data-count").textContent = `${page.total} 条记录`;
  for (const item of page.items) {
    const fields = item.value?.fields;
    const name = fields?.["@name"] ?? fields?.name ?? item.value?.name ?? "";
    byId("records").append(listItem(`${item.id}  ${typeof name === "string" ? name : ""}`, () => {
      byId("record-detail").textContent = JSON.stringify(item.value, null, 2);
    }));
  }
  dataOffset = page.next;
  byId("more-data").hidden = dataOffset === null;
}

async function assetList(append = false) {
  const query = new URLSearchParams({search: assetQuery, offset: String(append ? assetOffset : 0)});
  const page = await api(`assets?${query}`);
  if (!append) byId("assets").replaceChildren();
  if (!page.items.length) byId("assets").textContent = "没有匹配的素材";
  for (const item of page.items) {
    byId("assets").append(listItem(item.path, () => preview(item.path)));
  }
  assetOffset = page.next;
  byId("more-assets").hidden = assetOffset === null;
}

function preview(path) {
  const isImage = /\.(png|jpe?g|gif|webp|bmp)$/i.test(path);
  const media = document.createElement(isImage ? "img" : /\.(mp4|webm)$/i.test(path) ? "video" : "audio");
  if (isImage) media.alt = path;
  else media.controls = true;
  media.src = `/media/${path.split("/").map(encodeURIComponent).join("/")}`;
  byId("asset-name").textContent = path;
  byId("asset-preview").replaceChildren(media);
}

const tryRead = async read => { try { await read(); } catch (error) { notify(error.message); } };
document.querySelectorAll("[data-tab]").forEach(button => button.addEventListener("click", () => {
  const tab = button.dataset.tab;
  holdInputs.clear();
  notify("");
  document.querySelectorAll("[data-tab]").forEach(item => item.setAttribute("aria-selected", String(item === button)));
  document.querySelectorAll("[data-panel]").forEach(panel => { panel.hidden = panel.dataset.panel !== tab; });
  if (initialized.has(tab)) return;
  initialized.add(tab);
  if (tab === "data") void tryRead(dataFiles);
  if (tab === "assets") void tryRead(assetList);
}));
document.querySelectorAll("[data-operation]").forEach(button => button.addEventListener("click", () => run(button.dataset.operation, null)));

byId("refresh").addEventListener("click", refresh);
byId("name-form").addEventListener("submit", event => {
  event.preventDefault();
  void run("game/act", {action:"enter_text",text:new FormData(event.currentTarget).get("name")});
});
byId("play").addEventListener("submit", event => {
  event.preventDefault();
  void run("play", {steps: Number(new FormData(event.currentTarget).get("steps"))});
});
byId("data-file").addEventListener("change", () => tryRead(dataRecords));
byId("more-data").addEventListener("click", () => tryRead(() => dataRecords(true)));
byId("more-assets").addEventListener("click", () => tryRead(() => assetList(true)));
byId("asset-search").addEventListener("submit", event => {
  event.preventDefault();
  assetQuery = byId("asset-query").value.trim();
  void tryRead(assetList);
});
let bridgeSupportsLive = true;
const holdInputs = directionalSources(heldMovement(action => api("game/act", action)));
const canHold = key => Object.hasOwn(directions, key) && lastObservation?.actions.includes("hold_move");
const enabled = () => !byId("scene").closest("[data-panel]").hidden && Boolean(lastObservation);
function tap(key) {
  if (key === "menu") {
    if (lastObservation?.actions.includes("open_menu")) void run("game/act", {action:"open_menu"});
  } else if (key) {
    void run("step", {key, frames:1});
  }
}
bindHeldButtons(document.querySelectorAll("[data-key]"), canHold, key => holdInputs.set("touch", key), button => tap(button.dataset.key));
player = createPlayer({frame:byId("live-frame"), expand:byId("expand-play"), indicator:byId("play-device"), naming:byId("name-form")}, {
  hold:holdInputs.set, canHold, tap, enabled,
  modeChanged() {
    updateLiveImage();
    if (!player.isOpen()) setTimeout(() => {
      if (!player.isOpen()) showActions(lastObservation);
    }, 0);
  }
});
const arrowKeys = {ArrowUp:"up", ArrowDown:"down", ArrowLeft:"left", ArrowRight:"right", Enter:"confirm", Escape:"cancel"};
let heldKeys = [];
addEventListener("keydown", event => {
  const key = arrowKeys[event.key];
  if (!key || !enabled() || event.target.closest("input, textarea, select, dialog") || (key==="confirm" && event.target.closest("button"))) return;
  event.preventDefault();
  if (event.repeat) return;
  if (!canHold(key)) { tap(key); return; }
  heldKeys = [...heldKeys.filter(old => old !== key), key];
  holdInputs.set("keyboard", key);
});
addEventListener("keyup", event => {
  const key = arrowKeys[event.key];
  if (!heldKeys.includes(key)) return;
  heldKeys = heldKeys.filter(old => old !== key);
  holdInputs.set("keyboard", heldKeys.at(-1) || null);
});
addEventListener("blur", () => { heldKeys = []; holdInputs.clear(); });
const realtime = gameEvents(token, {
  observation: showObservation,
  connection(status) {
    bridgeSupportsLive = status.streaming;
    if (!status.running) showObservation(null);
    updateLiveImage(status.running);
  },
  unavailable() {
    bridgeSupportsLive = false;
    updateLiveImage(false);
    void refresh();
  }
});
function updateLiveImage(running = byId("scene").textContent !== "—") {
  liveImage(byId("live-frame"), bridgeSupportsLive && running && (byId("auto-capture").checked || player?.isOpen()) && !document.hidden);
}
function updateLiveSubscription() {
  if (document.hidden) { realtime.close(); heldKeys = []; holdInputs.clear(); }
  else realtime.open();
  updateLiveImage();
}
byId("auto-capture").addEventListener("change", () => updateLiveImage());
document.addEventListener("visibilitychange", updateLiveSubscription);
updateLiveSubscription();
void tryRead(history);
