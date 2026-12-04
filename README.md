# Lilyco Game

用 Lilyco 的 CLI、MCP 和浏览器操作本机 RPG Maker 游戏。工作台通过本机 mkxp-z 启动游戏，运行玩家本机的原游戏脚本、地图和素材，支持 RPG Maker XP（RGSS1）、VX（RGSS2）和 VX Ace（RGSS3）。Rapid 提供本地 HTTP、OpenAPI、工具发现和 SQLite 任务历史。

## 本机运行

准备自己的游戏目录、对应版本的 RTP（`RGSS3` 或 `RPGVXAce` 目录），以及对应系统的 [mkxp-z 独立构建](https://github.com/mkxp-z/mkxp-z/actions)。引擎目录包含可执行文件、`stdlib/` 和 `scripts/preload/`。安装目录可以是已解包的，也可以只含一份归档；工作台在私有会话中解包后运行。也可以单独使用 `lgame unpack` 导出归档条目。参见[跨平台运行和导出](docs/runtime.md)。

| 版本 | 脚本表 | 数据文件 | 归档 |
| --- | --- | --- | --- |
| RGSS1 · RPG Maker XP | `Data/Scripts.rxdata` | `.rxdata` | `Game.rgssad` |
| RGSS2 · RPG Maker VX | `Data/Scripts.rvdata` | `.rvdata` | `Game.rgss2a` |
| RGSS3 · RPG Maker VX Ace | `Data/Scripts.rvdata2` | `.rvdata2` | `Game.rgss3a` |

版本由脚本表自动识别，也可以从 `lgame --native game-runtime` 或 `GET /api/game/runtime` 读取。

复制 [应用配置](config/game.example.toml) 和 [Rapid 配置](config/Rapid.toml)，填写真实绝对路径。默认从 `~/.config/lilyco-game/game.toml` 读取（旧版 `blacksouls.toml` 仍作为回退），也可以用 `LGAME_CONFIG` 指向其他文件。会话目录的父目录应已存在，游戏素材会复制到应用私有的会话目录。

```sh
cargo install --path . --locked --features native
lgame --native --dashboard
```

打开 `http://127.0.0.1:8428`，在任务页启动原生游戏、输入方向键和确认键、抓取当前画面或执行有步数上限的自动探索。自动探索调用原生移动、标题菜单和对话操作。在需要决定剧情选项或进入特殊界面时停下，等待 AI 通过工具选择或用户在网页继续。出现命名界面时，任务页会提供名字输入框。数据库浏览器能查看物品、角色、技能、地图、事件等 Ruby Marshal 数据。记录可以分页，深层或大型字段提供受限预览。脚本表显示条目名和压缩大小。素材页可以搜索、预览本机图片、音频和视频。

### 让 AI 直接操作游戏

连接 `lgame --native --mcp` 后，AI 先读取 `game-observe`，再用 `game-act` 执行当前可用操作。工具返回原生场景、对话、附近事件、队伍与敌人、库存、装备、技能和活动窗口内的选项。一个 AI 可以按窗口和选项 ID 操作标题、对话选项、普通菜单、物品、装备、商店、战斗以及存读档界面，也可以提交文本和走一格。战斗指令和目标通过游戏自己的活动窗口选取。向已有存档槽写入需要在选择时明确传入 `overwrite: true`。

| MCP 工具 | HTTP 接口 | 用途 |
| --- | --- | --- |
| `game-observe` | GET `/api/game/observe` | 当前状态和可用动作 |
| `game-act` | POST `/api/game/act` | 按语义执行动作 |
| `game-scenes` | GET `/api/game/scenes` | 获取本机游戏加载的场景类和当前场景 |
| `game-window` | GET `/api/game/window?window=…&offset=256` | 读取当前窗口的后续选项 |
| `game-dump` | POST `/api/game/dump` | 导出本机游戏数据、脚本和接口契约 |
| `game-route` | GET `/api/game/route?x=11&y=9` | 使用现行地图的通行规则规划路径 |
| `game-flags` | GET `/api/game/flags?kind=variable` | 查看有编辑器名称的开关及变量 |
| `game-event` | GET `/api/game/event` | 查看执行中的事件及分支条件，或按 `event_id` 查看地图事件的当前页 |
| `game-engine-api` | GET `/api/game/engine-api?search=Scene_Battle` | 搜索已加载的类和方法、参数、可见性及脚本位置 |
| `game-runtime` | GET `/api/game/runtime` | 本机游戏的引擎后端、RGSS 版本与脚本、数据、归档文件名 |
| `game-trainer` | POST `/api/game/trainer` | 改动运行中的游戏：开关、变量、金钱、物品、角色、传送、公共事件、回想解锁、Ruby 与存档 |
| `game-trainer-report` | GET `/api/game/trainer` | 回想房间、回想开关、队伍状态与最近一次 Ruby 结果 |
| `game-gallery` | GET `/api/game/gallery` | 回想画廊：每个回想条目的门控开关、CG 图片与配乐时间线 |

动作示例

```json
{"action":"move","direction":"right"}
```

`game-runtime` 同时报出是谁在跑这个游戏：`backend` 是引擎名字，`bridged` 说明它是否带 Ruby 桥。mkxp-z 带桥，场景、语义动作、修改器与画廊都靠它；EasyRPG Player 或任何 `lgame-engine.json` 声明的外部引擎不带桥：`launch` 会正常返回进程号并把 `scene` 写成 `EasyRPG Player (no bridge)`，`stop` 照样能结束它，但 `step`、语义动作与修改器会立刻说明缺桥，而不是等到超时。引擎的识别顺序、清单格式和各后端的能力见[引擎后端](docs/runtime.md#引擎后端)。

`game-engine-api` 索引正在运行的 RGSS 引擎和游戏脚本。场景选项、操作 ID、时机提示和数字范围随原游戏状态变化。参见[场景控制契约](docs/scene-controls.md)了解焦点、场景专用操作和战斗弹窗。升级后重新启动托管的游戏进程以加载新版桥接脚本。

WebUI 也能从其他系统的现代浏览器使用，例如通过 SSH 本地端口转发访问运行游戏的桌面主机。Rapid 绑定回环地址，`/api/*` 请求使用运行时令牌。游戏数据、素材、会话存档和令牌保存在本机。

`game-trainer` 是给玩家用的修改器：`unlock_recall` 自动找出回想房间（调用公共事件的页面所在的地图）并打开它的开关，`set_switch`/`set_variable`/`set_gold`/`give_item`/`set_actor`/`heal_party` 改动运行中的存档数据，`teleport`/`common_event`/`save` 复用原游戏的传送与存档，`eval` 在游戏进程里执行 Ruby 并返回输出与结果，`open_debug` 进入游戏自带的调试场景。WebUI 的「修改器」页把这些动作做成表单。

`game-gallery` 把回想房间读成画廊：它扫描有开关条件、且会调用公共事件的页面，再按解释器的方式走一遍那些公共事件——显示图片开一帧、消除图片收一帧、BGM/BGS/音效各记到当前帧上，于是每个条目都带着自己的图片顺序、每张图停留的秒数和它周围的配乐。素材路径按 RGSS 的无扩展名规则探测，读不到的文件留空而不是猜一个路径。WebUI 的「回想」页把这份数据渲染成 CG 网格和可按原节奏自动播放的场景。

托管游戏的会话目录只拷贝 `Data/`，`Graphics/`、`Audio/`、`Movies/` 和字体用硬链接共享，所以同一文件系统上再开一个会话不会把 2 GB 素材复制第二份（实测 BLACK SOULS 的会话目录 42 MB）。跨文件系统时退回普通拷贝。

Android/Waydroid 上可以用原生 WebView app 打开同一个 dashboard，实时画面和屏幕按键都能操作托管游戏。完整流程和可重复的冒烟测试见 [Android / Waydroid 冒烟测试](docs/android-waydroid.md)。

手机不想连电脑时，还有独立的安卓版：[lilyco-game-android](https://github.com/Lyco-team/lilyco-game-android) 把同一组 `engine/*.rb` 打进 mkxp-z 安卓端，游戏目录放到 `/sdcard/mkxp-z/<名字>` 后直接开玩，侧边抽屉里的 Trainer 提供和 WebUI 修改器一样的能力。APK 由 GitHub Actions 构建并用与 WebView 相同的发布密钥签名，见[发布页](https://github.com/Lyco-team/lilyco-game-android/releases)。

## Lilyco 接口

```sh
lgame --native --mcp
lgame --native native-launch --input null
lgame --native native-status
lgame --native native-play --input '{"steps":12}'
lgame --native game-records --input '{"file":"Data/Actors.rvdata2","offset":0}'
lgame --native native-stop --input null
```

同一个 Rapid 路由负责处理 CLI、网页和 MCP 中的已注册操作。服务提供 `/docs`、`/openapi.json`、`/llms.txt` 与 `/.well-known/agent.json`。直接使用 HTTP 时，从会话目录的 `api-token.json` 读取当前令牌，作为 `Authorization: Bearer …` 请求头发送。原有的 `game-list`、`unpack`、`launch`、`status` 和 `stop` 命令仍适用于既有工作流。

## 实现与验证

- Rust 通过私有目录中的原子消息文件向 mkxp-z 发送语义命令。Ruby 扩展调用原游戏的地图移动、事件、对话和窗口处理，并在 mkxp-z 内索引已加载的脚本方法。
- 数据读取使用 [alox-48](https://github.com/Speak2Erase/alox-48) 解析 Ruby Marshal。资产预览读取选定游戏目录中的媒体文件。
- 桌面适配覆盖 Linux、Windows 和 macOS，游戏和 mkxp-z 引擎分开安装。CI 在这三个系统上运行 Rust 回归测试。
- 修改器由 `src/native/trainer.rs`（请求/回执结构）、`engine/trainer.rb`（在原游戏对象上执行）和 `web/app.js` 的「修改器」页组成。Android 版把同一组 `engine/*.rb` 打进 assets，由启动器解出后加入 `preloadScript`，因此在手机上不依赖 dashboard 也能用。
- RGSS1/2/3 的差异集中在 `src/rgss.rs`（脚本表、数据扩展名、归档扩展名）和 `engine/compat.rb`（场景切换与消息窗口）。mkxp-z 只在 RGSS3 执行 `postloadScript`，所以桥接统一从 `engine/bootstrap.rb` 在首个 `Input.update` 时注入，三个版本走同一条路径；游戏未定义的类只让对应的可选钩子保持待定，不影响其余操作。

```sh
cargo fmt --all -- --check
cargo test --locked --features native
ruby -c engine/bootstrap.rb
ruby -c engine/bridge.rb
ruby -c engine/compat.rb
ruby -c engine/trainer.rb
ruby tests/semantic_test.rb
node --check web/app.js
```
