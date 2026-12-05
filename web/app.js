// Lilyco Game dashboard (vanilla ES module, CSP: default-src 'self')
const byId = id => document.getElementById(id);
const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];
const token = document.querySelector("meta[name=game-capability]").content;
const GAME_NAME = document.querySelector(".brand-text small")?.textContent?.trim() || "Game";
const GAME_RUNTIME = byId("game-runtime-inline")?.textContent?.trim() || "";
{
  const badge = byId("game-runtime");
  if (badge && GAME_RUNTIME) badge.textContent = GAME_RUNTIME.replace(/\s*\(.*\)$/, "");
}

/* ---------- helpers ---------- */
function h(tag, attrs, ...kids) {
  const el = document.createElement(tag);
  for (const [key, value] of Object.entries(attrs || {})) {
    if (value == null || value === false) continue;
    if (key === "class") el.className = value;
    else if (key === "text") el.textContent = value;
    else if (key === "dataset") Object.assign(el.dataset, value);
    else if (key.startsWith("on") && typeof value === "function") el.addEventListener(key.slice(2), value);
    else el.setAttribute(key, value === true ? "" : String(value));
  }
  for (const kid of kids.flat(Infinity)) {
    if (kid == null || kid === false) continue;
    el.append(kid instanceof Node ? kid : String(kid));
  }
  return el;
}
function icon(name) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const use = document.createElementNS("http://www.w3.org/2000/svg", "use");
  use.setAttribute("href", `#i-${name}`);
  svg.append(use);
  return svg;
}
const empty = text => h("div", {class: "empty", text});
const fmtBytes = n => n == null ? "—" : n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1048576).toFixed(2)} MB`;
const fmtTime = date => date.toLocaleTimeString("zh-CN", {hour12: false});
const mediaUrl = path => `/media/${path.split("/").map(encodeURIComponent).join("/")}`;
const store = {
  get: (key, fallback) => { try { return localStorage.getItem(`lgame-${key}`) ?? fallback; } catch { return fallback; } },
  set: (key, value) => { try { localStorage.setItem(`lgame-${key}`, value); } catch { /* private mode */ } },
};
const debounce = (fn, ms = 200) => { let t; return (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); }; };

/* ---------- endpoint registry ---------- */
const ENDPOINTS = [
  {m: "GET", p: "/api/status", d: "读取运行中游戏状态", view: "console", probe: ""},
  {m: "GET", p: "/api/game/runtime", d: "本机游戏的 RGSS 版本与文件命名", view: "engine", probe: ""},
  {m: "POST", p: "/api/launch", d: "在 mkxp-z 上启动本机游戏", view: "console"},
  {m: "POST", p: "/api/stop", d: "关闭托管的游戏窗口", view: "console"},
  {m: "POST", p: "/api/capture", d: "抓取游戏当前画面", view: "console"},
  {m: "POST", p: "/api/step", d: "向游戏发送一次按键", view: "console"},
  {m: "POST", p: "/api/name", d: "在命名界面提交名字", view: "console"},
  {m: "GET", p: "/api/game/observe", d: "场景、可用动作、对话、事件、队伍与窗口", view: "console", probe: ""},
  {m: "POST", p: "/api/game/act", d: "按窗口 / 选项 / 控制 ID 执行语义动作", view: "console"},
  {m: "GET", p: "/api/game/window", d: "读取活动窗口的后续选项页", view: "console"},
  {m: "POST", p: "/api/play", d: "自动探索，直到选择、特殊场景或步数上限", view: "autoplay"},
  {m: "GET", p: "/api/history", d: "最近的自动探索记录", view: "autoplay", probe: ""},
  {m: "GET", p: "/api/game/route", d: "按现行地图通行规则规划路径", view: "world"},
  {m: "GET", p: "/api/game/scenes", d: "本机游戏加载的场景类", view: "world", probe: ""},
  {m: "GET", p: "/api/game/event", d: "事件指令与分支条件", view: "world", probe: ""},
  {m: "GET", p: "/api/game/flags", d: "有编辑器名称的开关和变量", view: "world", probe: "?kind=switch"},
  {m: "GET", p: "/api/data", d: "RGSS 数据文件列表", view: "data", probe: ""},
  {m: "GET", p: "/api/records", d: "读取数据文件中的记录", view: "data", probe: "?file=Data%2FActors.rvdata2"},
  {m: "GET", p: "/api/assets", d: "搜索本机图片、音频和视频素材", view: "assets", probe: ""},
  {m: "POST", p: "/api/game/trainer", d: "改动运行中的游戏：开关、变量、金钱、物品、角色、传送、公共事件、回想解锁、Ruby 与存档", view: "trainer"},
  {m: "GET", p: "/api/game/trainer", d: "回想房间、回想开关、队伍状态与最近一次 Ruby 结果", view: "trainer", probe: ""},
  {m: "GET", p: "/api/game/gallery", d: "回想画廊：每个回想条目、门控开关与它播放的 CG 图片", view: "gallery", probe: ""},
  {m: "GET", p: "/api/game/engine-api", d: "搜索已加载的类、方法与脚本位置", view: "engine", probe: "?search=Scene_Map"},
  {m: "GET", p: "/healthz", d: "服务存活检查", view: "api", probe: ""},
  {m: "GET", p: "/readyz", d: "数据库就绪检查", view: "api", probe: ""},
  {m: "GET", p: "/media/{path}", d: "素材文件（静态）", view: "assets"},
  {m: "GET", p: "/frame.png", d: "最近抓取的游戏画面（静态）", view: "console"},
];
const VIEWS = {
  console: ["控制台", "原生游戏 · 实时操作"],
  autoplay: ["自动探索", "批量操作 · 任务历史"],
  world: ["世界", "路线 · 事件 · 开关变量"],
  data: ["数据库", "RGSS Ruby Marshal 数据"],
  assets: ["素材", "图像 · 音频 · 影像"],
  gallery: ["回想", "CG 画廊 · 回想条目 · 图片预览"],
  trainer: ["修改器", "回想解锁 · 数据修改 · Ruby 调试"],
  engine: ["引擎", "RGSS 方法索引"],
  api: ["API", "接口总览 · 调用记录"],
};
const lastCalls = new Map();
const activity = [];

/* ---------- network ---------- */
class ApiError extends Error {
  constructor(message, status, code) { super(message); this.status = status; this.code = code; }
}
const MESSAGES = [
  ["Start the native game first", "请先启动游戏"],
  ["Another task is controlling the game", "另一个任务正在控制游戏，请稍候"],
  ["Native engine timed out", "游戏引擎响应超时"],
  ["Native engine exited", "游戏引擎已退出"],
  ["The game rejected that input", "游戏拒绝了这个输入"],
  ["Local game operation failed", "本地操作失败，请查看 lgame 日志"],
  ["Local task failed", "本地任务失败"],
  ["name is too long", "名字超出当前界面的长度限制"],
  ["enter up to 32 printable characters", "请输入 1–32 个可打印字符"],
  ["Check the resource path", "接口不存在（当前服务版本可能不支持）"],
];
const translate = message => MESSAGES.find(([en]) => message?.includes(en))?.[1] || message;

function endpointKey(url) {
  const path = url.split("?")[0];
  if (path.startsWith("/media/")) return "/media/{path}";
  return path;
}
async function request(url, {method = "GET", body, quiet = false} = {}) {
  const headers = {};
  if (url.startsWith("/api/")) headers.Authorization = `Bearer ${token}`;
  const options = {method, headers};
  if (body !== undefined) {
    headers["Content-Type"] = "application/json";
    options.body = JSON.stringify(body);
  }
  const started = performance.now();
  let response;
  try {
    response = await fetch(url, options);
  } catch (error) {
    record(url, method, 0, performance.now() - started, {error: String(error)}, quiet);
    throw new ApiError("无法连接到 lgame 服务", 0, "offline");
  }
  const text = await response.text();
  let payload = null;
  try { payload = text ? JSON.parse(text) : null; } catch { payload = text; }
  record(url, method, response.status, performance.now() - started, payload, quiet);
  if (!response.ok) {
    const message = payload?.message || (response.status === 401 ? "令牌无效，请刷新页面" : `请求失败（${response.status}）`);
    throw new ApiError(translate(message), response.status, payload?.code);
  }
  return payload;
}
const api = (path, input) => request(`/api/${path}`, input === undefined ? {} : {method: "POST", body: input});

function record(url, method, status, ms, payload, quiet) {
  const key = endpointKey(url);
  const entry = {url, method, status, ms: Math.round(ms), payload, time: new Date(), quiet};
  lastCalls.set(key, entry);
  activity.unshift(entry);
  if (activity.length > 200) activity.pop();
  scheduleApiRender();
}

/* ---------- toasts & busy ---------- */
function toast(message, kind = "", timeout = 4200) {
  if (!message) return null;
  const el = h("div", {class: `toast ${kind}`}, h("span", {text: message}));
  byId("toasts").append(el);
  if (timeout) setTimeout(() => el.remove(), timeout);
  return el;
}
const state = {
  busy: false, obs: null, snap: null, semantic: null, running: false, view: "console",
  windowPages: new Map(), actionSig: "", eventSig: "",
};
async function task(label, job) {
  if (state.busy) { toast("上一个操作仍在执行", "", 1800); return undefined; }
  state.busy = true;
  document.body.classList.add("busy");
  const pending = label ? toast(label, "busy", 0) : null;
  try {
    return await job();
  } catch (error) {
    toast(error.message, "bad", 6000);
    return undefined;
  } finally {
    pending?.remove();
    state.busy = false;
    document.body.classList.remove("busy");
  }
}

/* ---------- labels ---------- */
const DIRS = {up: "↑", down: "↓", left: "←", right: "→"};
const DIR_TEXT = {up: "向上", down: "向下", left: "向左", right: "向右"};
const KEY_TEXT = {...DIRS, confirm: "确定", cancel: "返回"};
const CONTROL_LABELS = {
  previous_actor: "上一角色或页", next_actor: "下一角色或页", switch_recipe_view: "切换配方视图",
  battle_party_commands: "打开队伍指令", alternate_action: "更多操作", secondary_action: "次要操作",
  next_status_page: "下一页状态", previous_status_page: "上一页状态", delete_character: "删除字符",
  switch_battlers: "切换我方与敌方", next_history_page: "下一页记录", previous_history_page: "上一页记录",
  reverse_history: "倒序查看", close_history: "关闭记录", return_to_title: "返回标题",
  switch_shop_inventory: "切换商店库存", next_battle_detail: "切换战斗详情",
  close_battle_detail: "关闭战斗详情", time_attack: "抓住下一次攻击时机",
  next_shop_status_page: "下一页装备对比", switch_shop_comparison: "切换对比视图",
  toggle_skill_seal: "切换技能启用状态",
};
const REASONS = {
  step_limit: ["达到步数上限", "info", "#8db4e2"], choice: ["等待选择", "warn", "#e6c46c"],
  blocked: ["道路受阻", "bad", "#e2766c"], unsupported_scene: ["等待选择操作", "muted", "#b59ad8"],
  input_error: ["输入中止", "bad", "#c0504a"], waiting_for_game: ["等待场景更新", "info", "#7fc4b8"],
};
const TRIGGERS = ["确定键", "玩家接触", "事件接触", "自动执行", "并行处理"];
const ITEM_KINDS = {item: "道具", weapon: "武器", armor: "防具"};
const EVENT_CODES = {
  0: "（空）", 101: "显示文字", 401: "文字", 102: "显示选项", 402: "选项分支", 403: "取消时", 404: "选项结束",
  103: "数值输入", 104: "物品选择", 105: "滚动文字", 405: "滚动文字行", 108: "注释", 408: "注释续",
  111: "条件分支", 411: "否则", 412: "分支结束", 112: "循环", 413: "循环结束", 113: "跳出循环", 115: "中止事件",
  117: "公共事件", 118: "标签", 119: "跳转标签", 121: "开关操作", 122: "变量操作", 123: "独立开关", 124: "计时器",
  125: "增减金钱", 126: "增减物品", 127: "增减武器", 128: "增减护甲", 129: "队伍成员", 132: "战斗 BGM",
  133: "战斗结束 ME", 134: "禁止存档", 135: "禁止菜单", 136: "禁止遇敌", 137: "禁止整队", 138: "窗口色调",
  201: "场所移动", 202: "载具位置", 203: "事件位置", 204: "地图滚动", 205: "设置移动路线", 505: "移动指令",
  206: "载具乘降", 211: "透明状态", 212: "显示动画", 213: "显示气泡", 214: "暂时消除事件", 216: "队列行进",
  217: "集合队员", 221: "淡出画面", 222: "淡入画面", 223: "画面色调", 224: "画面闪烁", 225: "画面震动",
  230: "等待", 231: "显示图片", 232: "移动图片", 233: "旋转图片", 234: "图片色调", 235: "消除图片", 236: "天气",
  241: "播放 BGM", 242: "淡出 BGM", 243: "记忆 BGM", 244: "恢复 BGM", 245: "播放 BGS", 246: "淡出 BGS",
  249: "播放 ME", 250: "播放 SE", 251: "停止 SE", 261: "播放影像", 281: "地图名显示", 282: "更换图块组",
  283: "战斗背景", 284: "远景", 285: "获取位置信息", 301: "战斗处理", 601: "胜利时", 602: "逃跑时",
  603: "失败时", 604: "战斗分支结束", 302: "商店处理", 605: "商品", 303: "名字输入", 311: "增减 HP",
  312: "增减 MP", 313: "更改状态", 314: "完全恢复", 315: "增减经验", 316: "增减等级", 317: "增减能力",
  318: "增减技能", 319: "更换装备", 320: "更改名字", 321: "更改职业", 322: "更改角色图像",
  323: "更改载具图像", 324: "更改称号", 331: "敌人 HP", 332: "敌人 MP", 333: "敌人状态", 334: "敌人完全恢复",
  335: "敌人出现", 336: "敌人变身", 337: "显示战斗动画", 339: "强制行动", 340: "中止战斗", 351: "打开菜单",
  352: "打开存档", 353: "游戏结束", 354: "返回标题", 355: "脚本", 655: "脚本续",
};

/* ---------- connection & snapshot ---------- */
function setConnection(kind, text) {
  const chip = byId("connection");
  chip.dataset.state = kind;
  chip.lastElementChild.textContent = text;
}
function renderSnapshot(snap, world) {
  state.snap = snap;
  state.running = Boolean(snap);
  if (usesExternalEngine()) byId("open-engine-player").hidden = !snap || !engineState.runtime.player_url;
  byId("scene").textContent = snap?.scene || "—";
  byId("map").textContent = snap?.player ? `${world?.map_name ? world.map_name + " · " : ""}#${snap.player.map_id}` : (world?.map_name || "—");
  byId("position").textContent = snap?.player ? `${snap.player.x}, ${snap.player.y}` : "—";
  byId("facing").textContent = world?.facing ? `${DIRS[world.facing]} ${DIR_TEXT[world.facing]}` : "—";
  byId("pid").textContent = snap?.pid ?? "—";
  const flags = byId("ui-flags");
  flags.replaceChildren();
  if (snap?.ui) {
    flags.append(
      h("span", {class: `flag ${snap.ui.busy ? "on" : ""}`, text: snap.ui.busy ? "忙碌" : "空闲"}),
      h("span", {class: `flag ${snap.ui.choice ? "on" : ""}`, text: snap.ui.choice ? "选择中" : "无选择"}),
    );
    if (world?.running_event) flags.append(h("span", {class: "flag on", text: `事件 #${world.event_id ?? "?"}`}));
  } else flags.textContent = "—";
  const allowed = new Set(snap?.player?.allowed || []);
  $$(".key[data-key]").forEach(key => key.classList.toggle("allowed", allowed.has(key.dataset.key)));
  const naming = snap?.scene === "Scene_Name";
  byId("name-card").hidden = !naming;
  if (naming) {
    const limit = snap.ui?.name_limit;
    const input = byId("name-form").elements.namedItem("name");
    input.maxLength = limit || 32;
    byId("name-label").textContent = limit ? `角色名（最多 ${limit} 字）` : "角色名";
  }
  if (snap) setConnection("ok", `运行中 · ${snap.scene}`);
  updateLivePreview();
  const origin = byId("route-origin");
  origin.textContent = snap?.player ? `当前位置：地图 #${snap.player.map_id} (${snap.player.x}, ${snap.player.y})` : "角色不在地图上时无法规划路线";
  const form = byId("route-form");
  if (snap?.player && !form.dataset.touched) {
    form.elements.x.value = snap.player.x;
    form.elements.y.value = snap.player.y;
  }
}

async function refresh({manual = false} = {}) {
  const button = byId("refresh");
  if (manual) button.classList.add("spin");
  try {
    if (state.semantic !== false) {
      try {
        const obs = await request("/api/game/observe", {quiet: true});
        state.semantic = true;
        showObservation(obs);
        return;
      } catch (error) {
        if (error.status === 404) state.semantic = false;
        else throw error;
      }
    }
    const snap = await request("/api/status", {quiet: true});
    renderSnapshot(snap, null);
    showObservation(null, snap);
  } catch (error) {
    if (error.code === "offline") setConnection("bad", "服务不可达");
    else setConnection("warn", error.message === "请先启动游戏" ? "游戏未启动" : error.message);
    renderSnapshot(null, null);
    showObservation(null);
  } finally {
    button.classList.remove("spin");
  }
}

let livePartySignature;
let liveBattleSignature;
let liveDialogueSignature;
function showObservation(obs, snap) {
  state.obs = obs;
  player?.update(obs);
  if (obs) renderSnapshot(obs.state, obs.world);
  if (!player?.isOpen()) renderObservation(obs, snap);
}

function renderObservation(obs, snap) {
  const dialogue = JSON.stringify([obs?.dialogue, obs?.world?.message, obs?.world?.choices]);
  if (dialogue !== liveDialogueSignature) {
    liveDialogueSignature = dialogue;
    renderDialogue(obs);
  }
  renderActions(obs, snap);
  const battle = JSON.stringify([obs?.battle, obs?.party?.enemies]);
  if (battle !== liveBattleSignature) {
    liveBattleSignature = battle;
    renderBattle(obs);
  }
  const party = JSON.stringify(obs?.party);
  if (party !== livePartySignature || !obs) {
    livePartySignature = party;
    renderParty(obs?.party);
  }
  if (state.view === "world") renderEvents(obs);
  if (state.view === "trainer" && state.running) refreshTrainer();
}

/* ---------- dialogue ---------- */
function renderDialogue(obs) {
  const text = obs?.dialogue?.text || obs?.world?.message || "";
  const choices = obs?.dialogue?.choices?.length ? obs.dialogue.choices : (obs?.world?.choices || []);
  byId("dialogue-card").hidden = !text && !choices.length;
  byId("dialogue").textContent = text || "（选项）";
  byId("dialogue-choices").replaceChildren(...choices.map(choice => h("li", {text: choice})));
}

/* ---------- semantic actions ---------- */
function opt(label, onclick, {accent = false, disabled = false, pressed, hint} = {}) {
  return h("button", {
    type: "button", class: `opt${accent ? " accent" : ""}`, disabled,
    "aria-pressed": pressed === undefined ? null : String(pressed), onclick,
  }, h("span", {text: label}), hint != null ? h("small", {text: hint}) : null);
}
const act = action => task("正在执行动作", async () => {
  const result = await api("game/act", action);
  state.windowPages.clear();
  showObservation(result.observation);
  if (!result.accepted) toast(result.reason ? `未执行：${translate(result.reason)}` : "游戏未接受该动作", "bad");
  if (result.settling) setTimeout(() => refresh(), 150);
  return result;
});

function renderActions(obs, snap) {
  const root = byId("semantic-actions");
  for (const id of state.windowPages.keys()) {
    if (!obs?.windows?.some(win => win.id === id)) state.windowPages.delete(id);
  }
  const windows = (obs?.windows || []).map(win => state.windowPages.get(win.id) || win);
  const signature = JSON.stringify([state.semantic, Boolean(snap), obs?.actions, obs?.state?.player?.allowed, obs?.world?.events, obs?.controls, windows]);
  if (signature === state.actionSig) return;
  state.actionSig = signature;
  root.replaceChildren();
  if (!obs) {
    root.append(empty(state.semantic === false
      ? "当前 lgame 服务未提供语义接口 /api/game/*，可使用手柄按键操作。升级 lgame 并重启服务后可用。"
      : snap ? "等待游戏提供可执行操作" : "启动游戏后显示当前可用操作"));
    return;
  }
  const available = new Set(obs.actions);
  const general = [];
  if (available.has("advance_dialogue")) general.push(opt("继续对话", () => act({action: "advance_dialogue"}), {accent: true, hint: "▶"}));
  if (available.has("open_menu")) general.push(opt("打开菜单", () => act({action: "open_menu"}), {hint: "≡"}));
  if (available.has("move")) {
    for (const dir of obs.state.player?.allowed?.filter(key => DIRS[key]) || []) {
      general.push(opt(`${DIR_TEXT[dir]}移动`, () => act({action: "move", direction: dir}), {hint: DIRS[dir]}));
    }
  }
  if (available.has("interact")) {
    general.push(opt("交互（面前）", () => act({action: "interact"}), {accent: true}));
    for (const event of obs.world?.events || []) {
      if (event.distance <= 1 && event.name) general.push(opt(event.name, () => act({action: "interact", event_id: event.id}), {hint: `#${event.id}`}));
    }
  }
  for (const control of obs.controls || []) {
    general.push(opt(CONTROL_LABELS[control.code] || control.label, () => act({action: "invoke", control: control.id}), {hint: control.target}));
  }
  if (general.length) {
    root.append(h("div", {class: "group"},
      h("div", {class: "group-head"}, h("span", {text: "场景动作"}), h("strong", {text: obs.state.scene})),
      h("div", {class: "opts"}, general)));
  }
  if (available.has("enter_text")) {
    const input = h("input", {type: "text", maxlength: obs.state.ui?.name_limit || 32, placeholder: "输入文字", "aria-label": "输入文字"});
    root.append(h("div", {class: "group"},
      h("div", {class: "group-head"}, h("span", {text: "文字输入"}), h("strong", {text: "enter_text"})),
      h("form", {class: "form-row", onsubmit: event => { event.preventDefault(); if (input.value.trim()) act({action: "enter_text", text: input.value.trim()}); }},
        h("label", {class: "field grow"}, input), h("button", {class: "btn primary", text: "提交"}))));
  }
  for (const win of windows) root.append(renderWindow(win));
  if (!root.childElementCount) root.append(empty("等待游戏提供可执行操作"));
}

function renderWindow(win) {
  const first = win.options[0]?.index ?? 0;
  const range = win.options.length ? `${first + 1}–${first + win.options.length} / ${win.total}` : `0 / ${win.total}`;
  const options = win.options.map(option => {
    const overwrite = win.kind === "Scene_Save" && option.code === "saved";
    return opt(option.label || option.code || option.id, () => {
      if (overwrite && !confirm("覆盖这个存档？")) return;
      act({action: win.can_select ? "select" : "focus", window: win.id, option: option.id, ...(overwrite ? {overwrite: true} : {})});
    }, {
      disabled: !option.enabled,
      pressed: win.can_select ? (win.selected === option.index ? true : undefined) : win.selected === option.index,
      hint: option.object_id != null ? `#${option.object_id}` : null,
    });
  });
  const foot = [];
  if (first > 0) foot.push(h("button", {class: "btn small", type: "button", text: "« 第一页", onclick: () => windowPage(win.id, 0)}));
  if (win.next != null) foot.push(h("button", {class: "btn small", type: "button", text: "更多选项 »", onclick: () => windowPage(win.id, win.next)}));
  if (win.can_cancel) foot.push(h("button", {class: "btn small", type: "button", text: "返回", onclick: () => act({action: "cancel", window: win.id})}));
  if (win.number) {
    const label = win.kind.endsWith("Window_VolConfig") ? "音量" : "数量";
    const field = h("input", {type: "number", min: win.number.minimum, max: win.number.maximum, value: win.number.value, "aria-label": label});
    foot.push(h("span", {class: "meta", text: `${label} ${win.number.minimum}–${win.number.maximum}`}), field,
      h("button", {class: "btn small primary", type: "button", text: `设置${label}`, onclick: () => {
        if (field.reportValidity()) act({action: "set_number", window: win.id, value: Number(field.value)});
      }}));
  }
  return h("div", {class: "group"},
    h("div", {class: "group-head"}, h("strong", {text: win.kind}), h("span", {text: `${win.can_select ? "可选择" : "仅聚焦"} · ${range}`})),
    options.length ? h("div", {class: "opts"}, options) : empty("窗口没有选项"),
    foot.length ? h("div", {class: "group-foot"}, foot) : null);
}

async function windowPage(id, offset) {
  try {
    const result = await api(`game/window?${new URLSearchParams({window: id, offset})}`);
    if (!result.window) { toast("窗口已关闭"); return; }
    if (offset) state.windowPages.set(id, result.window);
    else state.windowPages.delete(id);
    renderActions(state.obs);
  } catch (error) { toast(error.message, "bad"); }
}

/* ---------- battle & party ---------- */
function bar(label, value, max, kind = "") {
  const fill = h("div", {class: "bar-fill"});
  fill.style.width = `${max > 0 ? Math.max(0, Math.min(100, (value / max) * 100)) : 0}%`;
  return h("div", {class: `bar ${kind}`}, h("span", {text: label}), h("div", {class: "bar-track"}, fill), h("span", {text: `${value}/${max}`}));
}
function battlerCard(b, extra = []) {
  return h("div", {class: "battler"},
    h("header", {}, h("strong", {text: b.name || "—"}), b.level != null ? h("span", {class: "tag", text: `Lv ${b.level}`}) : null),
    bar("HP", b.hp, b.max_hp), bar("MP", b.mp, b.max_mp, "mp"),
    b.states?.length ? h("div", {class: "tags"}, b.states.map(s => h("span", {class: "tag bad", text: s}))) : null,
    extra);
}
function renderBattle(obs) {
  const battle = obs?.battle;
  const enemies = obs?.party?.enemies || [];
  byId("battle-card").hidden = !battle && !enemies.length;
  byId("battle-phase").textContent = battle ? `阶段：${battle.phase || "—"}${battle.actor_id ? ` · 行动角色 #${battle.actor_id}` : ""}` : "";
  byId("enemies").replaceChildren(...enemies.map(e => battlerCard(e)));
  byId("battle-log").replaceChildren(...(battle?.log || []).slice(-30).map(line => h("li", {text: line})));
  const log = byId("battle-log");
  log.scrollTop = log.scrollHeight;
}
let inventory = [];
function renderParty(party) {
  byId("party-card").hidden = !party;
  if (!party) return;
  byId("gold").textContent = party.gold.toLocaleString();
  byId("members").replaceChildren(...party.members.map(member => battlerCard(member, [
    member.equipment?.length ? h("dl", {class: "equip"}, member.equipment.flatMap((eq, i) => [
      h("dt", {text: eq ? ITEM_KINDS[eq.kind] || eq.kind : `槽 ${i + 1}`}), h("dd", {text: eq?.name || "—"}),
    ])) : null,
    member.skills?.length ? h("details", {class: "more"}, h("summary", {text: `技能 ${member.skills.length}`}),
      h("div", {class: "tags"}, member.skills.map(s => h("span", {class: "tag muted", text: s.name})))) : null,
  ])));
  inventory = party.inventory || [];
  renderInventory();
}
function renderInventory() {
  const q = byId("inv-filter").value.trim().toLowerCase();
  const rows = inventory.filter(item => !q || item.name.toLowerCase().includes(q) || String(item.id) === q);
  byId("inv-count").textContent = `${inventory.length} 种`;
  byId("inventory").tBodies[0].replaceChildren(...(rows.length ? rows.map(item => h("tr", {},
    h("td", {class: "mono", text: item.id}), h("td", {text: item.name}),
    h("td", {}, h("span", {class: "tag muted", text: ITEM_KINDS[item.kind] || item.kind})),
    h("td", {class: "num", text: item.count}))) : [h("tr", {class: "empty-row"}, h("td", {colspan: 4, text: "没有物品"}))]));
}

/* ---------- operations ---------- */
function showFrame() {
  const img = h("img", {alt: "当前游戏画面", src: `/frame.png?t=${Date.now()}`});
  img.addEventListener("load", () => { byId("frame-meta").textContent = `${img.naturalWidth}×${img.naturalHeight} · 抓取于 ${fmtTime(new Date())}`; });
  byId("live-frame").replaceChildren(img);
}
const OPERATIONS = {
  launch: ["正在启动游戏…", async () => { const snap = await api("launch", null); renderSnapshot(snap, null); toast("游戏已启动", "ok"); await refresh(); }],
  stop: ["正在关闭游戏…", async () => {
    if (!confirm("确定关闭游戏？未保存的进度会丢失。")) return;
    await api("stop", null); toast("游戏已关闭", "ok"); await refresh();
  }],
  capture: ["正在抓取画面…", async () => {
    renderSnapshot(await api("capture", null), state.obs?.world);
    if (!streamAvailable || !byId("auto-capture").checked) showFrame();
  }],
};
function step(key, frameOverride) {
  const frames = frameOverride ?? Number(byId("step-frames").value);
  const body = {key, frames:frames >= 1 && frames <= 120 ? frames : 1};
  const button = document.querySelector(`.key[data-key="${key}"]`);
  button?.classList.add("pressed");
  setTimeout(() => button?.classList.remove("pressed"), 160);
  if (Object.hasOwn(DIRS, key) && state.obs?.actions.includes("move")) {
    return act({action:"move", direction:key});
  }
  return task(null, async () => {
    const snap = await api("step", body);
    renderSnapshot(snap, state.obs?.world);
    if (state.semantic && !streamAvailable) await refresh();
  });
}
/* ---------- autoplay & history ---------- */
function snapBox(title, snap) {
  return h("div", {class: "snap"}, h("span", {class: "meta", text: title}), h("strong", {text: snap?.scene || "—"}),
    snap?.player ? h("span", {text: `地图 #${snap.player.map_id} (${snap.player.x}, ${snap.player.y})`}) : h("span", {text: "不在地图"}));
}
function actionChip(a) {
  if (typeof a === "string") return h("span", {class: "kbd", title: a, text: KEY_TEXT[a] || a});
  const label = {move: DIRS[a.direction], advance_dialogue: "▶", interact: "交互", open_menu: "菜单", select: "选择",
    cancel: "返回", focus: "聚焦", set_number: `=${a.value}`, invoke: "控制", enter_text: "文字"}[a.action] || a.action;
  return h("span", {class: "kbd", title: JSON.stringify(a), text: label});
}
function reasonBadge(reason) {
  const [text, kind] = REASONS[reason] || [reason, "muted"];
  return h("span", {class: `badge ${kind}`, text});
}
function reportBody(run) {
  const steps = run.actions?.length ? run.actions : run.keys || [];
  return [
    h("div", {class: "transition"}, snapBox("开始", run.start), h("span", {class: "arrow", text: "→"}), snapBox("结束", run.end)),
    steps.length ? h("div", {class: "keys"}, steps.map(actionChip)) : h("span", {class: "meta", text: "没有执行操作"}),
  ];
}
async function loadHistory() {
  const runs = await api("history");
  const list = byId("history");
  list.replaceChildren();
  if (!runs.length) list.append(h("li", {}, empty("暂无记录")));
  runs.slice(0, 40).forEach((run, i) => {
    const steps = run.actions?.length || run.keys?.length || 0;
    const when = run.end?.ui?.time_ms ? new Date(run.end.ui.time_ms).toLocaleString("zh-CN", {hour12: false}) : "";
    list.append(h("li", {}, h("details", {},
      h("summary", {}, h("span", {class: "idx", text: `#${runs.length - i}`}),
        h("span", {class: "sum-main"}, h("strong", {text: `${steps} 步`}), reasonBadge(run.reason), h("span", {class: "meta", text: `${run.start?.scene} → ${run.end?.scene}`})),
        h("span", {class: "meta", text: when})),
      h("div", {class: "body"}, reportBody(run)))));
  });
  const total = runs.reduce((n, run) => n + (run.actions?.length || run.keys?.length || 0), 0);
  const counts = {};
  for (const run of runs) counts[run.reason] = (counts[run.reason] || 0) + 1;
  const top = Object.entries(counts).sort((a, b) => b[1] - a[1])[0];
  byId("history-kpis").replaceChildren(
    h("div", {class: "kpi"}, h("b", {text: runs.length}), h("span", {text: "任务数"})),
    h("div", {class: "kpi"}, h("b", {text: total}), h("span", {text: "总步数"})),
    h("div", {class: "kpi"}, h("b", {text: runs.length ? (total / runs.length).toFixed(1) : "—"}), h("span", {text: top ? `常见：${REASONS[top[0]]?.[0] || top[0]}` : "平均步数"})));
  byId("reason-bar").replaceChildren(...Object.entries(counts).map(([reason, n]) => {
    const seg = h("span", {title: `${REASONS[reason]?.[0] || reason}: ${n}`});
    seg.style.width = `${(n / runs.length) * 100}%`;
    seg.style.background = REASONS[reason]?.[2] || "#888";
    return seg;
  }));
  byId("reason-legend").replaceChildren(...Object.entries(counts).map(([reason, n]) => {
    const dot = h("i");
    dot.style.background = REASONS[reason]?.[2] || "#888";
    return h("li", {}, dot, `${REASONS[reason]?.[0] || reason} ${n}`);
  }));
}

/* ---------- world ---------- */
function renderEvents(obs) {
  const events = [...(obs?.world?.events || [])].sort((a, b) => a.distance - b.distance);
  const sig = JSON.stringify([events, obs?.actions?.includes("interact")]);
  if (sig === state.eventSig) return;
  state.eventSig = sig;
  const canInteract = obs?.actions?.includes("interact");
  byId("events").tBodies[0].replaceChildren(...(events.length ? events.map(ev => h("tr", {},
    h("td", {class: "mono", text: ev.id}), h("td", {text: ev.name || "（未命名）"}),
    h("td", {class: "mono", text: `${ev.x}, ${ev.y}`}), h("td", {}, h("span", {class: "tag muted", text: TRIGGERS[ev.trigger] ?? ev.trigger})),
    h("td", {class: "num", text: ev.distance}),
    h("td", {}, h("div", {class: "row-actions"},
      h("button", {class: "btn small", type: "button", text: "指令", onclick: () => { byId("event-form").elements.event_id.value = ev.id; loadEvent(ev.id, 0, true); }}),
      h("button", {class: "btn small", type: "button", text: "路线", onclick: () => planRoute(ev.x, ev.y)}),
      canInteract && ev.distance <= 1 ? h("button", {class: "btn small primary", type: "button", text: "交互", onclick: () => act({action: "interact", event_id: ev.id})}) : null)))) :
    [h("tr", {class: "empty-row"}, h("td", {colspan: 6, text: state.semantic === false ? "当前服务不支持语义接口" : "附近没有事件或角色不在地图上"}))]));
}

let lastRoute = null;
async function planRoute(x, y) {
  const form = byId("route-form");
  form.elements.x.value = x;
  form.elements.y.value = y;
  form.dataset.touched = "1";
  const out = byId("route-result");
  try {
    const route = await api(`game/route?${new URLSearchParams({x, y})}`);
    lastRoute = route;
    const groups = [];
    for (const dir of route.directions) {
      const last = groups.at(-1);
      if (last?.dir === dir) last.n++; else groups.push({dir, n: 1});
    }
    out.replaceChildren(
      h("div", {class: "route-summary"},
        h("span", {class: `badge ${route.reachable ? "ok" : "bad"}`, text: route.reachable ? "可到达" : "无法到达"}),
        h("span", {class: "badge muted", text: `${route.directions.length} 步`}),
        h("span", {class: "badge muted", text: `搜索 ${route.explored} 格`}),
        h("span", {class: "badge muted", text: `地图 #${route.map_id}`})),
      groups.length ? h("div", {class: "route-dirs"}, groups.map(g => h("span", {class: "kbd", title: DIR_TEXT[g.dir], text: g.n > 1 ? `${DIRS[g.dir]}×${g.n}` : DIRS[g.dir]}))) : null,
      route.reachable && route.directions.length ? h("button", {class: "btn primary", type: "button", onclick: walkRoute}, icon("route"), "沿路线行走") : null);
  } catch (error) {
    out.replaceChildren(empty(error.message));
  }
}
function walkRoute() {
  const route = lastRoute;
  if (!route?.directions.length) return;
  return task(`沿路线行走 0/${route.directions.length}`, async () => {
    const pending = byId("toasts").lastElementChild;
    for (const [i, direction] of route.directions.entries()) {
      if (pending) pending.firstElementChild.textContent = `沿路线行走 ${i + 1}/${route.directions.length}`;
      const result = await api("game/act", {action: "move", direction});
      showObservation(result.observation);
      if (!result.accepted) { toast(`第 ${i + 1} 步受阻：${translate(result.reason || "")}`, "bad"); return; }
    }
    toast("已到达目的地", "ok");
    lastRoute = null;
    byId("route-result").replaceChildren();
  });
}

async function loadScenes() {
  const root = byId("scenes");
  try {
    const {scenes} = await api("game/scenes");
    root.dataset.loaded = "1";
    root.scenes = scenes;
    renderScenes();
  } catch (error) { root.replaceChildren(empty(error.message)); }
}
function renderScenes() {
  const root = byId("scenes");
  const q = byId("scene-filter").value.trim().toLowerCase();
  const groups = new Map();
  for (const scene of root.scenes || []) {
    if (q && !scene.name.toLowerCase().includes(q)) continue;
    if (!groups.has(scene.family)) groups.set(scene.family, []);
    groups.get(scene.family).push(scene);
  }
  root.replaceChildren(...(groups.size ? [...groups].map(([family, scenes]) => h("div", {},
    h("h4", {text: `${family} · ${scenes.length}`}),
    h("div", {}, scenes.map(s => h("span", {class: `scene-chip${s.active ? " active" : ""}`, title: s.active ? "当前场景" : s.name}, s.active ? "● " : "", s.name))))) : [empty("没有匹配的场景")]));
}

const eventNav = {id: null, stack: []};
function describeCommand(cmd) {
  const p = cmd.parameters || [];
  const name = EVENT_CODES[cmd.code] ?? `指令 ${cmd.code}`;
  if ([401, 405, 408, 655, 108, 355].includes(cmd.code) && typeof p[0] === "string") return [name, h("span", {class: "text", text: p[0]})];
  if (cmd.code === 102 && Array.isArray(p[0]?.items || p[0])) return [name, h("span", {class: "text", text: (p[0].items || p[0]).join(" / ")})];
  if (cmd.code === 402 && typeof p[1] === "string") return [name, h("span", {class: "text", text: `[${p[1]}]`})];
  if (cmd.code === 0) return [name, null];
  const raw = JSON.stringify(p);
  return [name, h("span", {class: "cp", text: raw.length > 220 ? `${raw.slice(0, 220)}…` : raw})];
}
async function loadEvent(id, offset = 0, reset = false) {
  if (reset) { eventNav.stack = []; eventNav.id = id; }
  const params = new URLSearchParams();
  if (id != null && id !== "") params.set("event_id", id);
  if (offset) params.set("offset", offset);
  const list = byId("event-commands");
  try {
    const {event} = await api(`game/event${params.toString() ? `?${params}` : ""}`);
    if (!event) {
      byId("event-meta").textContent = "";
      list.replaceChildren(h("li", {class: "empty", text: id == null || id === "" ? "当前没有执行中的事件" : "找不到这个事件"}));
      byId("event-pager").replaceChildren();
      return;
    }
    byId("event-meta").replaceChildren(
      h("span", {class: "badge info", text: `地图 #${event.map_id}`}), " ",
      h("span", {class: "badge muted", text: `事件 #${event.event_id}`}), " ",
      h("span", {class: "badge muted", text: `${event.total} 条指令`}), " ",
      event.cursor != null ? h("span", {class: "badge warn", text: `执行到 #${event.cursor}`}) : null);
    list.replaceChildren(...event.items.map(cmd => {
      const [name, body] = describeCommand(cmd);
      const bodyEl = h("span", {class: "cb"}, h("span", {class: "cn", text: name}), body);
      bodyEl.style.paddingLeft = `${cmd.indent * 1.1}rem`;
      return h("li", {class: cmd.index === event.cursor ? "current" : ""}, h("span", {class: "ci", text: cmd.index}), h("span", {class: "cc", text: cmd.code}), bodyEl);
    }));
    const pager = byId("event-pager");
    const first = event.items[0]?.index ?? offset;
    pager.replaceChildren(
      h("button", {class: "btn small", type: "button", text: "« 上一页", disabled: !eventNav.stack.length, onclick: () => loadEvent(id, eventNav.stack.pop() || 0)}),
      h("span", {text: `${first + 1}–${first + event.items.length} / ${event.total}`}),
      h("button", {class: "btn small", type: "button", text: "下一页 »", disabled: event.next == null, onclick: () => { eventNav.stack.push(offset); loadEvent(id, event.next); }}));
  } catch (error) {
    list.replaceChildren(h("li", {class: "empty", text: error.message}));
  }
}

const flagNav = {kind: "switch", offset: 0, stack: [], page: null};
async function loadFlags(offset = 0) {
  const root = byId("flags");
  try {
    const page = await api(`game/flags?${new URLSearchParams({kind: flagNav.kind, offset})}`);
    flagNav.offset = offset;
    flagNav.page = page;
    root.dataset.loaded = "1";
    renderFlags();
    const first = page.items[0]?.id;
    byId("flag-pager").replaceChildren(
      h("button", {class: "btn small", type: "button", text: "« 上一页", disabled: !flagNav.stack.length, onclick: () => loadFlags(flagNav.stack.pop() || 0)}),
      h("span", {text: page.items.length ? `#${first}–#${page.items.at(-1).id} / ${page.total}` : `0 / ${page.total}`}),
      h("button", {class: "btn small", type: "button", text: "下一页 »", disabled: page.next == null, onclick: () => { flagNav.stack.push(offset); loadFlags(page.next); }}));
  } catch (error) {
    root.replaceChildren(empty(error.message));
    byId("flag-pager").replaceChildren();
  }
}
function renderFlags() {
  const page = flagNav.page;
  if (!page) return;
  const q = byId("flag-filter").value.trim().toLowerCase();
  const named = byId("flag-named").checked;
  const items = page.items.filter(f => (!named || f.name) && (!q || String(f.id) === q || (f.name || "").toLowerCase().includes(q)));
  byId("flag-count").textContent = `${flagNav.kind === "switch" ? "开关" : "变量"}共 ${page.total} 个`;
  byId("flags").replaceChildren(...(items.length ? items.map(f => {
    const isBool = typeof f.value === "boolean";
    const text = isBool ? (f.value ? "ON" : "OFF") : f.value === null ? "nil" : typeof f.value === "object" ? JSON.stringify(f.value) : String(f.value);
    return h("div", {class: "flag-item", title: `${f.id} ${f.name || ""} = ${text}`},
      h("span", {class: "fid", text: `#${f.id}`}), h("span", {class: "fname", text: f.name || "—"}),
      h("span", {class: `fval ${isBool ? (f.value ? "on" : "off") : ""}`, text}));
  }) : [empty("本页没有匹配项")]));
}

/* ---------- trainer ---------- */
const trainerState = {report: null, timer: null};
function refreshTrainer() {
  if (trainerState.timer) return;
  trainerState.timer = setTimeout(() => { trainerState.timer = null; loadTrainer(); }, 800);
}

async function trainerApply(action, note) {
  return task(note || "修改中…", async () => {
    const outcome = await api("game/trainer", action);
    if (outcome?.error) throw new ApiError(outcome.error, 200, "trainer");
    if (outcome?.report) {
      trainerState.report = outcome.report;
      renderTrainer();
    }
    if (outcome?.observation) {
      state.obs = outcome.observation;
      observation(outcome.observation);
    }
    if (action.action === "eval" && outcome?.report?.last_result) showEval(outcome.report.last_result);
    toast("已执行", "ok", 1600);
    return outcome;
  });
}

function showEval(result) {
  const box = byId("trainer-eval-result");
  box.hidden = false;
  const parts = [];
  if (result.output) parts.push(result.output.replace(/\n$/, ""));
  if (result.value != null) parts.push(`=> ${result.value}`);
  if (result.error) parts.push(`!! ${result.error}`);
  box.dataset.state = result.error ? "bad" : "ok";
  box.textContent = parts.join("\n") || "（无输出）";
}

async function loadTrainer() {
  try {
    trainerState.report = await api("game/trainer");
    renderTrainer();
  } catch (error) {
    const root = byId("trainer-stats");
    root.dataset.state = "bad";
    byId("trainer-rooms").textContent = error.message;
    for (const id of ["trainer-switches", "trainer-gold", "trainer-totals", "trainer-debug", "trainer-party-count"]) byId(id).textContent = "—";
  }
}

function renderTrainer() {
  const report = trainerState.report;
  if (!report) return;
  const rooms = report.recall_maps || [];
  byId("trainer-rooms").textContent = rooms.length ? rooms.map(r => `${r.name}（#${r.id}）`).join(" · ") : "未找到";
  byId("trainer-switches").textContent = (report.recall_switches || []).length
    ? `${report.recall_switches.length} 个 · ${report.recall_unlocked ? "已解锁" : "未解锁"}`
    : "未找到";
  byId("trainer-gold").textContent = report.gold == null ? "—" : String(report.gold);
  byId("trainer-totals").textContent = `${report.switch_total} / ${report.variable_total}`;
  byId("trainer-debug").textContent = report.debug_scene ? "可用" : "不可用";
  byId("trainer-party-count").textContent = `${(report.party || []).length} 人`;
  byId("trainer-unlock-meta").textContent = (report.recall_switches || []).length
    ? `将打开 ${report.recall_switches.length} 个开关：${report.recall_switches.join(", ")}`
    : "";
  const body = byId("trainer-party").querySelector("tbody");
  const party = report.party || [];
  body.replaceChildren(...(party.length ? party.map(actor => h("tr", {},
    h("td", {text: String(actor.id)}),
    h("td", {text: actor.name}),
    h("td", {class: "num", text: String(actor.level)}),
    h("td", {class: "num", text: `${actor.hp}/${actor.max_hp}`}),
    h("td", {class: "num", text: `${actor.mp}/${actor.max_mp}`}),
    h("td", {}, h("button", {class: "btn small", type: "button", text: "恢复",
      onclick: () => trainerApply({action: "set_actor", id: actor.id, recover: true}, "恢复中…")})))) : [
    h("tr", {}, h("td", {colspan: "6"}, h("span", {class: "empty", text: "队伍为空"})))]));
}

function bindTrainer() {
  byId("trainer-refresh").addEventListener("click", () => loadTrainer());
  byId("trainer-unlock").addEventListener("click", () => trainerApply({action: "unlock_recall"}, "解锁回想到…"));
  byId("trainer-recall-room").addEventListener("click", async () => {
    const room = trainerState.report?.recall_maps?.[0];
    if (!room) { toast("没有找到回想房间", "bad"); return; }
    await trainerApply({action: "teleport", map_id: room.id, x: 10, y: 10}, "传送中…");
  });
  byId("trainer-heal").addEventListener("click", () => trainerApply({action: "heal_party"}, "恢复中…"));
  byId("trainer-debug-scene").addEventListener("click", () => trainerApply({action: "open_debug"}, "打开调试菜单…"));
  byId("trainer-save").addEventListener("click", () => trainerApply({action: "save", slot: 1}, "保存中…"));
  byId("trainer-gold-form").addEventListener("submit", event => {
    event.preventDefault();
    const value = Number(event.currentTarget.elements.value.value);
    trainerApply({action: "set_gold", value}, "设置金钱…");
  });
  byId("trainer-item-form").addEventListener("submit", event => {
    event.preventDefault();
    const form = event.currentTarget.elements;
    trainerApply({action: "give_item", kind: form.kind.value, id: Number(form.id.value), count: Number(form.count.value || 1)}, "给予物品…");
  });
  byId("trainer-switch-form").addEventListener("submit", event => {
    event.preventDefault();
    const form = event.currentTarget.elements;
    trainerApply({action: "set_switch", id: Number(form.id.value), value: form.value.value === "true"}, "写入开关…");
  });
  byId("trainer-variable-form").addEventListener("submit", event => {
    event.preventDefault();
    const form = event.currentTarget.elements;
    const raw = form.value.value.trim();
    const numeric = Number(raw);
    const value = raw !== "" && !Number.isNaN(numeric) ? numeric : raw;
    trainerApply({action: "set_variable", id: Number(form.id.value), value}, "写入变量…");
  });
  byId("trainer-eval-form").addEventListener("submit", event => {
    event.preventDefault();
    const code = event.currentTarget.elements.code.value;
    if (!code.trim()) { toast("请输入要执行的 Ruby", "bad"); return; }
    trainerApply({action: "eval", code}, "执行 Ruby…");
  });
}

/* ---------- recollection gallery ---------- */
const galleryState = {data: null, entry: null, index: 0, sound: true, playing: false, timer: null, bgm: null, bgs: null, bgmPath: "", bgsPath: ""};

async function loadGallery() {
  const grid = byId("gallery");
  try {
    galleryState.data = await api("game/gallery");
  } catch (error) {
    grid.replaceChildren(empty("游戏运行后才能读取回想画廊"));
    byId("gallery-room").textContent = "—";
    byId("gallery-count").textContent = "—";
    byId("gallery-unlocked").textContent = "—";
    byId("gallery-pictures").textContent = "—";
    byId("gallery-meta").textContent = error.message;
    return;
  }
  renderGallery();
}

function renderGallery() {
  const data = galleryState.data;
  const entries = data?.entries || [];
  const pictures = entries.reduce((sum, entry) => sum + entry.pictures.filter(p => p.path).length, 0);
  byId("gallery-room").textContent = data?.map_name ? `${data.map_name}（#${data.map_id}）` : "未找到";
  byId("gallery-count").textContent = `${entries.length} 条`;
  byId("gallery-unlocked").textContent = `${entries.filter(entry => entry.unlocked).length} / ${entries.length}`;
  byId("gallery-pictures").textContent = `${pictures} 张`;
  byId("gallery-unlock").disabled = entries.length === 0 || entries.every(entry => entry.unlocked);
  const query = byId("gallery-filter").value.trim().toLowerCase();
  const visible = query ? entries.filter(entry => entry.title.toLowerCase().includes(query) || String(entry.switch).includes(query)) : entries;
  byId("gallery-meta").textContent = query ? `筛选出 ${visible.length} / ${entries.length} 条` : (entries.length ? `共 ${entries.length} 条回想` : "");
  const grid = byId("gallery");
  if (!entries.length) { grid.replaceChildren(empty("这个游戏没有找到回想房间")); return; }
  if (!visible.length) { grid.replaceChildren(empty("没有匹配的回想条目")); return; }
  grid.replaceChildren(...visible.map(entry => galleryCard(entry)));
}

function galleryCard(entry) {
  const cover = entry.pictures.find(picture => picture.path && !isPlaceholder(picture)) || entry.pictures.find(picture => picture.path);
  const thumb = cover
    ? h("img", {src: mediaUrl(cover.path), alt: "", loading: "lazy", decoding: "async"})
    : h("span", {class: "glyph", text: "?"});
  return h("button", {class: "gallery-entry", type: "button", dataset: {locked: String(!entry.unlocked)}, title: entry.title,
    onclick: () => openGalleryEntry(entry)},
    h("div", {class: "cover"}, thumb,
      entry.audio && entry.audio.scored ? h("span", {class: "sound", text: "原声"}) : null,
      h("span", {class: "badge", dataset: {state: entry.unlocked ? "on" : "off"}, text: entry.unlocked ? "已解锁" : `开关 ${entry.switch}`})),
    h("span", {class: "cap"},
      h("b", {text: entry.title}),
      h("span", {text: `${entry.pictures.filter(p => p.path).length} 张 · 事件 #${entry.event_id}`})));
}

// A recollection is a scene, not a slideshow: its pictures are timed against a
// BGM, a looping background sound and one-shot effects. The trainer replays the
// common event, so a frame carries both its picture and the audio around it;
// games without a rebuilt timeline fall back to the plain picture list.
function galleryFrames(entry) {
  const timeline = (entry.timeline || []).filter(frame => frame.path);
  if (timeline.length) return leadInAudio(timeline);
  return entry.pictures.filter(picture => picture.path)
    .map(picture => ({name: picture.name, path: picture.path, hold: 4, bgm: null, bgs: null, se: []}));
}

// A gallery is browsed out of order, so a scene opens with its score already
// playing instead of staying silent for the first few pictures: the frames
// before the music comes in inherit it, while a later stop still reads as silence.
function leadInAudio(frames) {
  const music = frames.find(frame => frame.bgm);
  const ambience = frames.find(frame => frame.bgs);
  if (!music && !ambience) return frames;
  const lead = frames.findIndex(frame => frame.bgm || frame.bgs);
  return frames.map((frame, index) => index < lead
    ? {...frame, bgm: music ? music.bgm : null, bgs: ambience ? ambience.bgs : null}
    : frame);
}

function galleryLayer(loop) {
  const audio = new Audio();
  audio.loop = loop;
  audio.preload = "auto";
  audio.volume = loop ? 0.7 : 0.85;
  return audio;
}

// BGM and BGS are continuous layers that only change when the scene changes
// them; a sound effect belongs to the frame it fires on and plays once.
function playLayer(kind, sound) {
  const path = (sound && sound.path) || "";
  if (kind === "se") {
    if (!galleryState.sound || !path) return;
    const effect = galleryLayer(false);
    effect.src = mediaUrl(path);
    effect.play().catch(() => {});
    return;
  }
  const slot = kind === "bgm" ? "bgm" : "bgs";
  const key = slot + "Path";
  const player = galleryState[slot] || (galleryState[slot] = galleryLayer(true));
  if (galleryState[key] === path) return;
  galleryState[key] = path;
  if (!galleryState.sound || !path) { player.pause(); player.removeAttribute("src"); return; }
  player.src = mediaUrl(path);
  player.play().catch(() => {});
}

function stopGallerySound() {
  ["bgm", "bgs"].forEach(slot => {
    const player = galleryState[slot];
    if (player) { player.pause(); player.removeAttribute("src"); }
    galleryState[slot + "Path"] = "";
  });
}

function galleryTrackLabel(frame) {
  const parts = [];
  if (frame && frame.bgm) parts.push("BGM " + frame.bgm.name);
  if (frame && frame.bgs) parts.push("BGS " + frame.bgs.name);
  return parts.length ? parts.join(" · ") : "无声";
}

// "black" is the game's own fade-to-black placeholder, so a gallery should open
// on the first real illustration instead of a black rectangle.
const isPlaceholder = picture => /^black$/i.test(picture.name);

// The scene opens on its first illustration rather than on the game's black
// placeholder, which is what a reader expects from a gallery entry.
function openingFrame(frames) {
  const picture = frames.findIndex(frame => !isPlaceholder(frame));
  return picture > 0 ? picture : 0;
}

function openGalleryEntry(entry) {
  galleryState.entry = entry;
  stopGallerySound();
  const frames = galleryFrames(entry);
  galleryState.index = openingFrame(frames);
  clearTimeout(galleryState.timer);
  galleryState.timer = null;
  galleryState.playing = false;
  byId("gallery-play").textContent = "自动播放";
  byId("gallery-play").setAttribute("aria-pressed", "false");
  byId("gallery-title").textContent = entry.title;
  showGalleryFrame();
  if (!byId("gallery-dialog").open) byId("gallery-dialog").showModal();
}

function showGalleryFrame() {
  const entry = galleryState.entry;
  const frames = entry ? galleryFrames(entry) : [];
  const stage = byId("gallery-stage");
  if (!frames.length) {
    stage.replaceChildren(empty("这个条目没有可预览的图片"));
    byId("gallery-pager").textContent = "";
    byId("gallery-open").hidden = true;
    return;
  }
  galleryState.index = Math.min(Math.max(galleryState.index, 0), frames.length - 1);
  const frame = frames[galleryState.index];
  const scene = frame;
  const image = h("img", {src: mediaUrl(frame.path), alt: frame.name});
  stage.replaceChildren(image);
  playLayer("bgm", scene.bgm);
  playLayer("bgs", scene.bgs);
  (scene.se || []).forEach(sound => playLayer("se", sound));
  byId("gallery-track").textContent = galleryTrackLabel(scene);
  byId("gallery-pager").textContent = `${galleryState.index + 1} / ${frames.length} · ${frame.name}`;
  byId("gallery-open").href = mediaUrl(frame.path);
  byId("gallery-open").hidden = false;
  const strip = byId("gallery-thumbs");
  strip.replaceChildren(...frames.map((picture, index) => h("button", {type: "button", title: picture.name,
    "aria-pressed": String(index === galleryState.index),
    onclick: () => { galleryState.index = index; showGalleryFrame(); scheduleGallery(); }},
    h("img", {src: mediaUrl(picture.path), alt: "", loading: "lazy", decoding: "async"}))));
}

function stepGallery(delta) {
  const frames = galleryState.entry ? galleryFrames(galleryState.entry) : [];
  if (frames.length < 2) return;
  galleryState.index = (galleryState.index + delta + frames.length) % frames.length;
  showGalleryFrame();
  scheduleGallery();
}

// The scene advances on the timing the game itself uses: the holds rebuilt from
// the common event, clamped so a long dialogue frame does not stall the player.
function scheduleGallery() {
  clearTimeout(galleryState.timer);
  galleryState.timer = null;
  if (!galleryState.playing) return;
  const frames = galleryState.entry ? galleryFrames(galleryState.entry) : [];
  if (frames.length < 2) return;
  const hold = Math.min(Math.max(frames[galleryState.index].hold || 4, 1.2), 12);
  galleryState.timer = setTimeout(() => {
    galleryState.index = (galleryState.index + 1) % frames.length;
    showGalleryFrame();
    scheduleGallery();
  }, hold * 1000);
}

function toggleGalleryPlay() {
  galleryState.playing = !galleryState.playing;
  const button = byId("gallery-play");
  button.textContent = galleryState.playing ? "暂停播放" : "自动播放";
  button.setAttribute("aria-pressed", String(galleryState.playing));
  if (galleryState.playing) scheduleGallery();
  else { clearTimeout(galleryState.timer); galleryState.timer = null; }
}

function bindGallery() {
  byId("gallery-refresh").addEventListener("click", () => loadGallery().catch(error => toast(error.message, "bad")));
  byId("gallery-filter").addEventListener("input", renderGallery);
  byId("gallery-unlock").addEventListener("click", async () => {
    await trainerApply({action: "unlock_recall"}, "解锁回想到…");
    await loadGallery();
  });
  byId("gallery-sound").addEventListener("click", () => {
    galleryState.sound = !galleryState.sound;
    const button = byId("gallery-sound");
    button.textContent = galleryState.sound ? "原声 开" : "原声 关";
    button.setAttribute("aria-pressed", String(galleryState.sound));
    if (galleryState.sound) showGalleryFrame();
    else stopGallerySound();
  });
  byId("gallery-play").addEventListener("click", toggleGalleryPlay);
  byId("gallery-dialog").addEventListener("close", () => {
    clearTimeout(galleryState.timer);
    galleryState.timer = null;
    galleryState.playing = false;
    byId("gallery-play").textContent = "自动播放";
    byId("gallery-play").setAttribute("aria-pressed", "false");
    stopGallerySound();
  });
  byId("gallery-close").addEventListener("click", () => byId("gallery-dialog").close());
  byId("gallery-prev").addEventListener("click", () => stepGallery(-1));
  byId("gallery-next").addEventListener("click", () => stepGallery(1));
  byId("gallery-dialog").addEventListener("keydown", event => {
    if (event.key === "ArrowLeft") { event.preventDefault(); stepGallery(-1); }
    else if (event.key === "ArrowRight") { event.preventDefault(); stepGallery(1); }
  });
}

/* ---------- JSON tree ---------- */
function primitive(value) {
  if (value === null) return h("span", {class: "z", text: "nil"});
  if (typeof value === "string") return h("span", {class: "s", text: JSON.stringify(value)});
  if (typeof value === "number") return h("span", {class: "n", text: String(value)});
  if (typeof value === "boolean") return h("span", {class: "b", text: String(value)});
  return h("span", {text: String(value)});
}
function children(value) {
  if (Array.isArray(value)) return value.map((v, i) => [String(i), v]);
  if (value?.class && value.fields && typeof value.fields === "object") return Object.entries(value.fields).map(([k, v]) => [k.replace(/^@/, ""), v]);
  if (Array.isArray(value?.items) && "total" in value) {
    const list = value.items.map((v, i) => [String(i), v]);
    if (value.total > value.items.length) list.push(["…", `共 ${value.total} 项，仅预览 ${value.items.length} 项`]);
    return list;
  }
  if (Array.isArray(value?.entries) && "total" in value) {
    const list = value.entries.map(([k, v]) => [typeof k === "object" ? JSON.stringify(k) : String(k), v]);
    if (value.total > value.entries.length) list.push(["…", `共 ${value.total} 项，仅预览 ${value.entries.length} 项`]);
    return list;
  }
  return Object.entries(value);
}
function label(value) {
  if (Array.isArray(value)) return `[${value.length}]`;
  if (value?.class) return value.class;
  if ("total" in value && (value.items || value.entries)) return `${value.items ? "Array" : "Hash"}(${value.total})`;
  return `{${Object.keys(value).length}}`;
}
function treeNode(key, value, depth) {
  if (value === null || typeof value !== "object") {
    return h("div", {class: "leaf"}, key != null ? h("span", {class: "k", text: `${key}: `}) : null, primitive(value));
  }
  const details = h("details", {});
  details.append(h("summary", {}, key != null ? h("span", {class: "k", text: `${key}: `}) : null,
    h("span", {class: value.class ? "cls" : "cnt", text: label(value)})));
  details.build = () => {
    if (details.built) return;
    details.built = true;
    for (const [k, v] of children(value)) details.append(treeNode(k, v, depth + 1));
  };
  details.addEventListener("toggle", () => { if (details.open) details.build(); });
  if (depth < 2) { details.build(); details.open = true; }
  return details;
}
function renderTree(root, value) {
  root.replaceChildren(value === undefined ? empty("暂无数据") : treeNode(null, value, 0));
}
function expandTree(root) {
  for (let pass = 0; pass < 6; pass++) {
    const closed = $$("details:not([open])", root);
    if (!closed.length || $$("details", root).length > 4000) break;
    for (const d of closed) { d.build?.(); d.open = true; }
  }
}

/* ---------- data browser ---------- */
const dataState = {files: [], file: null, offset: null, rows: []};
async function loadDataFiles() {
  dataState.files = await api("data");
  byId("data-total").textContent = `· ${dataState.files.length} 个文件`;
  renderFiles();
}
function renderFiles() {
  const q = byId("file-filter").value.trim().toLowerCase();
  const files = dataState.files.filter(f => !q || f.path.toLowerCase().includes(q));
  const maps = files.filter(f => /\/Map\d+\./.test(f.path));
  const db = files.filter(f => !maps.includes(f));
  const row = f => h("button", {class: "row-btn", type: "button", "aria-current": String(f.path === dataState.file), onclick: () => selectFile(f.path)},
    h("span", {class: "rname", text: f.path.replace(/^Data\//, "").replace(/\.rvdata2$/, "")}), h("span", {class: "rsize", text: fmtBytes(f.bytes)}));
  const list = byId("data-files");
  list.replaceChildren(
    db.length ? h("h4", {text: `数据库 · ${db.length}`}) : null, ...db.map(row),
    maps.length ? h("h4", {text: `地图 · ${maps.length}`}) : null, ...maps.map(row));
  if (!files.length) list.append(empty("没有匹配的文件"));
}
function selectFile(path) {
  dataState.file = path;
  renderFiles();
  byId("records-title").textContent = path.replace(/^Data\//, "");
  loadRecords().catch(error => toast(error.message, "bad"));
}
function recordName(value) {
  if (value == null) return "";
  if (typeof value === "string") return value;
  const f = value.fields;
  const name = f?.["@name"] ?? f?.["@display_name"] ?? value.name ?? f?.["@title"];
  if (typeof name === "string" && name) return name;
  return value.class || (typeof value === "object" ? "" : String(value));
}
async function loadRecords(append = false) {
  if (!dataState.file) return;
  const list = byId("records");
  if (!append) { list.replaceChildren(empty("加载中…")); dataState.rows = []; }
  const page = await api(`records?${new URLSearchParams({file: dataState.file, offset: append ? dataState.offset : 0})}`);
  dataState.rows.push(...page.items);
  dataState.offset = page.next;
  byId("data-count").textContent = `· ${page.total} 条`;
  byId("more-data").hidden = page.next == null;
  renderRecords();
}
let currentRecord = null;
function renderRecords() {
  const q = byId("record-filter").value.trim().toLowerCase();
  const rows = dataState.rows.filter(item => !q || String(item.id) === q || recordName(item.value).toLowerCase().includes(q));
  const list = byId("records");
  list.replaceChildren(...rows.map(item => {
    const nm = recordName(item.value);
    const id = typeof item.id === "object" ? JSON.stringify(item.id) : item.id;
    return h("button", {class: "row-btn", type: "button", "aria-current": String(item === currentRecord), onclick: event => {
      currentRecord = item;
      $$(".row-btn[aria-current=true]", list).forEach(b => b.setAttribute("aria-current", "false"));
      event.currentTarget.setAttribute("aria-current", "true");
      showRecord(item);
    }}, h("span", {class: "rid", text: id}), h("span", {class: "rname", text: nm || (item.value === null ? "nil" : "—")}),
      item.value?.compressed_bytes != null ? h("span", {class: "rsize", text: fmtBytes(item.value.compressed_bytes)}) : null);
  }));
  if (!rows.length) list.append(empty(dataState.rows.length ? "没有匹配的记录" : "文件没有记录"));
}
function showRecord(item) {
  const nm = recordName(item.value);
  byId("record-heading").textContent = `#${typeof item.id === "object" ? JSON.stringify(item.id) : item.id} ${nm && nm !== item.value?.class ? nm : ""}`.trim();
  byId("record-class").textContent = item.value?.class || (item.value === null ? "nil" : typeof item.value);
  renderTree(byId("record-detail"), item.value);
  if (matchMedia("(max-width: 1180px)").matches) byId("record-detail").scrollIntoView({behavior: "smooth", block: "start"});
}

/* ---------- assets ---------- */
const assetState = {query: "", offset: null, total: 0};
const kindOf = path => /\.(png|jpe?g|gif|webp|bmp)$/i.test(path) ? "image" : /\.(mp4|webm|ogv)$/i.test(path) ? "video" : "audio";
async function loadAssets(append = false) {
  const params = new URLSearchParams({offset: append ? assetState.offset : 0});
  if (assetState.query) params.set("search", assetState.query);
  const page = await api(`assets?${params}`);
  const grid = byId("assets");
  if (!append) grid.replaceChildren();
  assetState.offset = page.next;
  assetState.total = page.total;
  byId("asset-total").textContent = `· ${page.total} 个文件`;
  byId("more-assets").hidden = page.next == null;
  if (!page.items.length && !append) grid.append(empty("没有匹配的素材"));
  for (const item of page.items) {
    const kind = kindOf(item.path);
    const parts = item.path.split("/");
    const thumb = h("div", {class: "thumb"}, kind === "image"
      ? h("img", {src: mediaUrl(item.path), alt: "", loading: "lazy", decoding: "async"})
      : h("span", {class: "glyph", text: kind === "video" ? "▶" : "♪"}));
    grid.append(h("button", {class: "asset", type: "button", title: item.path, onclick: () => previewAsset(item)},
      thumb, h("span", {class: "cap"}, h("b", {text: parts.at(-1)}), h("span", {text: `${parts.slice(0, -1).join("/")} · ${fmtBytes(item.bytes)}`}))));
  }
}
function previewAsset(item) {
  const kind = kindOf(item.path);
  const url = mediaUrl(item.path);
  const media = kind === "image" ? h("img", {src: url, alt: item.path}) : h(kind, {src: url, controls: true, autoplay: true, preload: "metadata"});
  byId("asset-name").textContent = item.path;
  byId("asset-meta").textContent = fmtBytes(item.bytes);
  byId("asset-open").href = url;
  media.addEventListener(kind === "image" ? "load" : "loadedmetadata", () => {
    const dims = kind === "image" ? `${media.naturalWidth}×${media.naturalHeight}` : kind === "video" ? `${media.videoWidth}×${media.videoHeight} · ${media.duration.toFixed(1)}s` : `${media.duration.toFixed(1)}s`;
    byId("asset-meta").textContent = `${fmtBytes(item.bytes)} · ${dims}`;
  });
  byId("asset-preview").replaceChildren(media);
  byId("asset-dialog").showModal();
}

/* ---------- engine ---------- */
const engineState = {query: "", offset: null, runtime: null};
const BRIDGE_NOTE = "此引擎在主机的原生窗口运行。请在原生窗口查看画面、听声音和操作手柄。";
const BRIDGE_LIVE = "桥接脚本由引擎在首个 Input.update 时载入，状态、场景与修改器接口都走它。";
const usesExternalEngine = () => engineState.runtime?.bridged === false;
const YUZU_NOTE = "使用 Yuzu 播放器游玩，画面、语音和音乐由播放器输出。";
async function loadRuntime() {
  try {
    engineState.runtime ??= await api("game/runtime");
  } catch (error) {
    byId("engine-backend-note").textContent = error.message;
    return;
  }
  const r = engineState.runtime;
  byId("engine-backend").textContent = r.backend || "—";
  byId("engine-rgss").textContent = r.version ? r.engine : "—";
  byId("engine-bridged").textContent = r.bridged ? "有 · 语义 / 修改器可用" : "无";
  byId("engine-files").textContent = `${r.scripts || "—"} · ${r.archive_extension || "—"}`;
  byId("engine-stats").dataset.state = "ok";
  const description = r.player_url ? YUZU_NOTE : BRIDGE_NOTE;
  byId("engine-backend-note").textContent = r.bridged ? BRIDGE_LIVE : description;
  if (usesExternalEngine()) {
    state.semantic = false;
    $$("[data-bridge-only]").forEach(node => { node.hidden = true; });
    const note = byId("native-window-note");
    note.hidden = false;
    byId("native-window-status").textContent = r.player_url ? description : `${r.backend} · ${description}`;
    if (r.player_url) byId("open-engine-player").href = r.player_url;
  }
}

function paramText([kind, name]) {
  const n = name ?? "";
  return {req: n, opt: `${n}=…`, rest: `*${n}`, keyreq: `${n}:`, key: `${n}: …`, keyrest: `**${n}`, block: `&${n}`, nokey: "**nil"}[kind] ?? `${kind} ${n}`;
}
async function loadMethods(append = false) {
  const params = new URLSearchParams({offset: append ? engineState.offset : 0});
  if (engineState.query) params.set("search", engineState.query);
  const root = byId("methods");
  try {
    const page = await api(`game/engine-api?${params}`);
    if (!append) root.replaceChildren();
    engineState.offset = page.next;
    byId("engine-total").textContent = `共 ${page.total} 个方法${engineState.query ? `匹配 “${engineState.query}”` : ""}`;
    byId("more-methods").hidden = page.next == null;
    if (!page.items.length && !append) root.append(empty("没有匹配的方法"));
    for (const m of page.items) {
      const args = m.parameters.map((p, i) => [i ? h("span", {class: "sep", text: ", "}) : null, h("span", {class: "param", text: paramText(p)})]);
      root.append(h("div", {class: "method"},
        h("div", {class: "sig"}, h("span", {class: "owner", text: m.owner}), h("span", {class: "sep", text: m.singleton ? "." : "#"}),
          h("span", {class: "mname", text: m.name}), h("span", {class: "sep", text: "("}), args, h("span", {class: "sep", text: ")"})),
        h("div", {class: "badges"},
          m.singleton ? h("span", {class: "badge info", text: "类方法"}) : null,
          h("span", {class: `badge ${m.visibility === "public" ? "ok" : m.visibility === "private" ? "bad" : "warn"}`, text: m.visibility})),
        m.script ? h("div", {class: "loc", text: `📄 ${m.script}${m.line ? `:${m.line}` : ""}`}) : null));
    }
  } catch (error) {
    if (!append) root.replaceChildren(empty(error.message));
    else toast(error.message, "bad");
  }
}

/* ---------- API overview ---------- */
let selectedEndpoint = null;
let apiRenderQueued = false;
function scheduleApiRender() {
  if (apiRenderQueued) return;
  apiRenderQueued = true;
  requestAnimationFrame(() => { apiRenderQueued = false; if (state.view === "api") renderApi(); });
}
const statusClass = s => s >= 200 && s < 300 ? "ok" : s >= 400 && s < 500 ? "warn" : "bad";
function renderApi() {
  byId("api-table").tBodies[0].replaceChildren(...ENDPOINTS.map(ep => {
    const last = lastCalls.get(ep.p);
    const row = h("tr", {class: selectedEndpoint === ep.p ? "selected" : "", onclick: () => { selectedEndpoint = ep.p; renderApi(); }},
      h("td", {}, h("span", {class: `method-badge ${ep.m.toLowerCase()}`, text: ep.m})),
      h("td", {text: ep.p}), h("td", {text: ep.d}),
      h("td", {}, h("button", {class: "go-link", type: "button", text: VIEWS[ep.view][0], onclick: event => { event.stopPropagation(); location.hash = ep.view; }})),
      h("td", {}, last ? h("span", {class: `c ${statusClass(last.status)}`, title: fmtTime(last.time), text: `${last.status || "ERR"} · ${last.ms}ms`}) : h("span", {class: "meta", text: "—"})),
      h("td", {}, ep.probe != null ? h("button", {class: "btn small", type: "button", text: "调用", onclick: event => { event.stopPropagation(); selectedEndpoint = ep.p; probe(ep); }}) : null));
    return row;
  }));
  byId("activity").replaceChildren(...activity.slice(0, 120).map(entry => h("li", {},
    h("span", {class: "t", text: fmtTime(entry.time)}), h("span", {}, h("span", {class: `method-badge ${entry.method.toLowerCase()}`, text: entry.method})),
    h("span", {class: "p", title: entry.url, text: entry.url}), h("span", {class: `c ${statusClass(entry.status)}`, text: entry.status || "ERR"}),
    h("span", {class: "ms", text: `${entry.ms}ms`}))));
  if (!activity.length) byId("activity").append(h("li", {}, empty("暂无请求")));
  const last = selectedEndpoint && lastCalls.get(selectedEndpoint);
  byId("response-title").textContent = selectedEndpoint ? `响应 · ${selectedEndpoint}` : "响应";
  byId("response-sub").textContent = last ? `HTTP ${last.status || "ERR"} · ${last.ms}ms · ${fmtTime(last.time)}` : selectedEndpoint ? "尚未调用" : "点击接口行查看最近响应";
  const view = byId("response-view");
  if (view.shown !== last) {
    view.shown = last;
    if (!last) view.replaceChildren(empty("暂无数据"));
    else if (last.payload == null) view.replaceChildren(empty(last.status === 204 ? "204 No Content（成功，无响应体）" : "无响应体"));
    else renderTree(view, last.payload);
  }
}
async function probe(ep) {
  try { await request(ep.p + ep.probe); } catch { /* recorded */ }
}
async function checkHealth() {
  for (const [path, id] of [["/healthz", "health-api"], ["/readyz", "health-db"]]) {
    try {
      await request(path, {quiet: true});
      byId(id).dataset.state = "ok";
    } catch (error) {
      byId(id).dataset.state = error.status === 503 ? "warn" : "bad";
    }
  }
}

/* ---------- navigation ---------- */
const initialized = new Set();
function showView(view) {
  if (!Object.hasOwn(VIEWS, view) || (usesExternalEngine() && document.querySelector(`[data-view="${view}"][data-bridge-only]`))) view = "console";
  state.view = view;
  heldKeys = [];
  holdInputs.clear();
  $$(".nav-item").forEach(item => item.setAttribute("aria-selected", String(item.dataset.view === view)));
  $$("[data-panel]").forEach(panel => { panel.hidden = panel.dataset.panel !== view; });
  byId("view-title").textContent = VIEWS[view][0];
  byId("view-eyebrow").textContent = VIEWS[view][1];
  document.title = `${VIEWS[view][0]} · ${GAME_NAME}`;
  const safe = fn => fn().catch(error => toast(error.message, "bad"));
  if (view === "api") renderApi();
  if (view === "world") renderEvents(state.obs);
  if (view === "world" && state.running && state.semantic !== false) {
    if (!byId("scenes").dataset.loaded) loadScenes();
    if (!byId("flags").dataset.loaded) loadFlags(0);
  }
  if (view === "trainer") loadTrainer();
  if (view === "engine") loadRuntime().catch(error => toast(error.message, "bad"));
  if (view === "gallery") loadGallery().catch(error => toast(error.message, "bad"));
  updateLivePreview();
  if (initialized.has(view)) return;
  initialized.add(view);
  if (view === "autoplay") safe(loadHistory);
  if (view === "data") safe(loadDataFiles);
  if (view === "assets") safe(loadAssets);
}

/* ---------- wiring ---------- */
function bind() {
  $$(".nav-item").forEach(item => item.addEventListener("click", () => { location.hash = item.dataset.view; }));
  addEventListener("hashchange", () => showView(location.hash.slice(1)));

  const theme = store.get("theme", "dark");
  document.documentElement.dataset.theme = theme;
  byId("theme").addEventListener("click", () => {
    const next = document.documentElement.dataset.theme === "dark" ? "light" : "dark";
    document.documentElement.dataset.theme = next;
    store.set("theme", next);
  });
  byId("refresh").addEventListener("click", () => refresh({manual: true}));

  $$("[data-operation]").forEach(button => button.addEventListener("click", () => {
    const [label, job] = OPERATIONS[button.dataset.operation];
    task(label, job);
  }));
  if (liveModule) liveModule.bindHeldButtons($$(".key[data-key]"), canHold, key => holdInputs.set("touch", key), button => step(button.dataset.key));
  else $$(".key[data-key]").forEach(button => button.addEventListener("click", () => step(button.dataset.key)));
  const keymap = {ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right", Enter: "confirm", " ": "confirm", Escape: "cancel", Backspace: "cancel"};
  addEventListener("keydown", event => {
    if (usesExternalEngine() || state.view !== "console" || !byId("kbd-enabled").checked || event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.target.closest("input, textarea, select, dialog[open]") || document.querySelector("dialog[open]")) return;
    if (event.target.closest("button") && (event.key === "Enter" || event.key === " ")) return;
    const key = keymap[event.key];
    if (!key) return;
    event.preventDefault();
    if (event.repeat) return;
    if (canHold(key)) {
      heldKeys = [...heldKeys.filter(old => old !== key), key];
      holdInputs.set("keyboard", key);
    } else step(key);
  });
  addEventListener("keyup", event => {
    const key = keymap[event.key];
    if (!heldKeys.includes(key)) return;
    heldKeys = heldKeys.filter(old => old !== key);
    holdInputs.set("keyboard", heldKeys.at(-1) || null);
  });
  addEventListener("blur", () => { heldKeys = []; holdInputs.clear(); });
  byId("name-form").addEventListener("submit", event => {
    event.preventDefault();
    const name = new FormData(event.currentTarget).get("name").trim();
    if (!name) return;
    task("正在提交名字…", async () => { renderSnapshot(await api("name", {name}), null); toast(`名字已设为「${name}」`, "ok"); await refresh(); });
  });
  byId("inv-filter").addEventListener("input", renderInventory);

  // autoplay
  const steps = byId("steps");
  const syncSteps = () => { byId("steps-out").textContent = steps.value; };
  steps.addEventListener("input", syncSteps);
  $$("#steps-quick button").forEach(b => b.addEventListener("click", () => { steps.value = b.dataset.steps; syncSteps(); }));
  byId("play").addEventListener("submit", event => {
    event.preventDefault();
    task(`自动探索 ${steps.value} 步…`, async () => {
      const report = await api("play", {steps: Number(steps.value)});
      const box = byId("play-result");
      box.hidden = false;
      box.replaceChildren(h("div", {class: "route-summary"}, h("strong", {text: `执行 ${report.actions?.length || report.keys?.length || 0} 步`}), reasonBadge(report.reason)), reportBody(report));
      renderSnapshot(report.end, null);
      await loadHistory();
      await refresh();
    });
  });
  byId("history-refresh").addEventListener("click", () => loadHistory().catch(error => toast(error.message, "bad")));

  // world
  byId("route-form").addEventListener("submit", event => {
    event.preventDefault();
    const form = event.currentTarget;
    planRoute(Number(form.elements.x.value), Number(form.elements.y.value));
  });
  byId("route-form").addEventListener("input", event => { event.currentTarget.dataset.touched = "1"; });
  byId("scenes-refresh").addEventListener("click", loadScenes);
  byId("scene-filter").addEventListener("input", renderScenes);
  byId("event-form").addEventListener("submit", event => {
    event.preventDefault();
    loadEvent(event.currentTarget.elements.event_id.value, 0, true);
  });
  $$("#flag-kind button").forEach(b => b.addEventListener("click", () => {
    $$("#flag-kind button").forEach(x => x.setAttribute("aria-pressed", String(x === b)));
    flagNav.kind = b.dataset.kind;
    flagNav.stack = [];
    loadFlags(0);
  }));
  byId("flag-filter").addEventListener("input", renderFlags);
  byId("flag-named").addEventListener("change", renderFlags);

  // gallery
  bindGallery();

  // trainer
  bindTrainer();

  // data
  byId("file-filter").addEventListener("input", renderFiles);
  byId("record-filter").addEventListener("input", debounce(renderRecords, 120));
  byId("more-data").addEventListener("click", () => loadRecords(true).catch(error => toast(error.message, "bad")));
  byId("tree-expand").addEventListener("click", () => expandTree(byId("record-detail")));
  byId("tree-collapse").addEventListener("click", () => $$("#record-detail details details").forEach(d => { d.open = false; }));
  byId("record-copy").addEventListener("click", async () => {
    if (!currentRecord) return;
    try { await navigator.clipboard.writeText(JSON.stringify(currentRecord.value, null, 2)); toast("已复制 JSON", "ok", 1800); }
    catch { toast("无法访问剪贴板", "bad"); }
  });

  // assets
  const layout = store.get("asset-layout", "grid");
  byId("assets").dataset.layout = layout;
  $$("#asset-layout button").forEach(b => {
    b.setAttribute("aria-pressed", String(b.dataset.layout === layout));
    b.addEventListener("click", () => {
      $$("#asset-layout button").forEach(x => x.setAttribute("aria-pressed", String(x === b)));
      byId("assets").dataset.layout = b.dataset.layout;
      store.set("asset-layout", b.dataset.layout);
    });
  });
  const searchAssets = () => loadAssets().catch(error => toast(error.message, "bad"));
  byId("asset-search").addEventListener("submit", event => {
    event.preventDefault();
    assetState.query = byId("asset-query").value.trim();
    $$("#asset-chips button").forEach(x => x.setAttribute("aria-pressed", String(x.dataset.q === assetState.query)));
    searchAssets();
  });
  $$("#asset-chips button").forEach(b => b.addEventListener("click", () => {
    $$("#asset-chips button").forEach(x => x.setAttribute("aria-pressed", String(x === b)));
    assetState.query = b.dataset.q;
    byId("asset-query").value = b.dataset.q;
    searchAssets();
  }));
  byId("more-assets").addEventListener("click", () => loadAssets(true).catch(error => toast(error.message, "bad")));
  const dialog = byId("asset-dialog");
  byId("asset-close").addEventListener("click", () => dialog.close());
  dialog.addEventListener("click", event => { if (event.target === dialog) dialog.close(); });
  dialog.addEventListener("close", () => byId("asset-preview").replaceChildren());

  // engine
  byId("engine-search").addEventListener("submit", event => {
    event.preventDefault();
    engineState.query = byId("engine-query").value.trim();
    loadMethods();
  });
  $$("#engine-chips button").forEach(b => b.addEventListener("click", () => {
    byId("engine-query").value = b.dataset.q;
    engineState.query = b.dataset.q;
    loadMethods();
  }));
  byId("more-methods").addEventListener("click", () => loadMethods(true));

  // api
  byId("probe-all").addEventListener("click", async () => {
    for (const ep of ENDPOINTS.filter(e => e.probe != null)) await probe(ep);
    toast("只读接口探测完成", "ok", 2000);
  });
  byId("log-clear").addEventListener("click", () => { activity.length = 0; renderApi(); });
}

let streamAvailable = false;
const liveModule = await import("/live.js").catch(() => null);
let heldKeys = [];
const playModule = await import("/play.js").catch(() => null);
const hold = liveModule?.heldMovement(action => api("game/act", action)) || (() => {});
const holdInputs = playModule?.directionalSources(hold) || {set:(_, key) => hold(key), clear:() => hold(null)};
const canHold = key => Boolean(liveModule && Object.hasOwn(DIRS,key) && state.obs?.actions.includes("hold_move"));
const player = playModule?.createPlayer(
  {frame:byId("live-frame"), expand:byId("expand-play"), indicator:byId("play-device"), naming:byId("name-form")},
  {
    hold:holdInputs.set, canHold,
    modeChanged() {
      updateLivePreview();
      if (!player.isOpen()) setTimeout(() => {
        if (!player.isOpen()) renderObservation(state.obs, state.snap);
      }, 0);
    },
    enabled:() => !usesExternalEngine() && state.view === "console" && state.running && !document.querySelector("dialog[open]"),
    tap(key) {
      if (key === "menu") {
        if (state.obs?.actions.includes("open_menu")) void act({action:"open_menu"});
      } else void step(key, 1);
    }
  }
);
const realtime = liveModule?.gameEvents(token, {
  observation(obs) {
    streamAvailable = true;
    state.semantic = true;
    showObservation(obs);
  },
  connection(status) {
    streamAvailable = status.streaming;
    if (!status.running) {
      renderSnapshot(null, null);
      showObservation(null);
      setConnection("warn", "游戏未启动");
    }
    updateLivePreview();
  },
  unavailable() {
    streamAvailable = false;
    updateLivePreview();
    void refresh();
  }
});
function updateLivePreview() {
  const requested = streamAvailable && state.running && state.view === "console" &&
    (byId("auto-capture").checked || player?.isOpen()) && !document.hidden;
  const image = liveModule?.liveImage(byId("live-frame"), requested);
  if (image && !image.dataset.reportReady) {
    image.dataset.reportReady = "true";
    image.addEventListener("load", () => {
      byId("frame-meta").textContent = `${image.naturalWidth || image.width}×${image.naturalHeight || image.height} · 实时推送`;
    }, {once:true});
  }
}
function syncLive() {
  if (document.hidden) { heldKeys = []; holdInputs.clear(); }
  if (document.hidden || !byId("auto-refresh").checked || usesExternalEngine()) realtime?.close();
  else realtime?.open();
  updateLivePreview();
}
bind();
await loadRuntime();
showView(location.hash.slice(1) || "console");
byId("auto-refresh").addEventListener("change", syncLive);
byId("auto-capture").addEventListener("change", updateLivePreview);
document.addEventListener("visibilitychange", syncLive);
syncLive();
if (usesExternalEngine()) {
  await refresh();
  setInterval(() => {
    if (!document.hidden && byId("auto-refresh").checked && !state.busy) void refresh();
  }, 1500);
} else if (!liveModule) await refresh();
checkHealth();
setInterval(checkHealth, 15000);
