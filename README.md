# Lilyco Game

用 Lilyco 的 CLI、MCP 和浏览器操作本机 RPG Maker 游戏。BLACK SOULS 通过 Linux 上的 mkxp-z 启动，运行玩家本机的原游戏脚本、地图和素材。Rapid 提供本地 HTTP、OpenAPI、工具发现和 SQLite 任务历史。

## 本机运行

准备自己的 BLACK SOULS 游戏目录、RPG Maker VX Ace RTP，以及 [mkxp-z Linux x86-64 构建](https://github.com/mkxp-z/mkxp-z/actions)。引擎目录包含可执行的 `mkxp-z.x86_64`、`stdlib/` 和 `scripts/preload/`。验证使用了 mkxp-z 的 `a8f9d9e` 构建和已解包的 `Data/Scripts.rvdata2`。如果手上的游戏是 `.rgss3a` 归档，先用现有 `lgame unpack` 解包自己的归档，保留同一安装的其他文件。

复制 [应用配置](config/blacksouls.example.toml) 和 [Rapid 配置](config/Rapid.toml)，填写真实绝对路径。默认从 `~/.config/lilyco-game/blacksouls.toml` 读取，也可以用 `LGAME_CONFIG` 指向其他文件。会话目录的父目录应已存在，游戏素材会复制到应用私有的会话目录。

```sh
cargo install --path . --locked --features native
lgame --native --dashboard
```

打开 `http://127.0.0.1:8428`，在任务页启动原生游戏、输入方向键和确认键、抓取当前画面或执行有步数上限的自动探索。自动探索在需要选择或遇到需要人工操作的场景时停下，可以在网页里继续操作。出现命名界面时，任务页会提供名字输入框。数据库浏览器能查看物品、角色、技能、地图、事件等 Ruby Marshal 数据。记录可以分页，深层或大型字段提供受限预览。脚本表显示条目名和压缩大小。素材页可以搜索、预览本机图片、音频和视频。

原生进程在 Linux 上运行。WebUI 也能从其他系统的现代浏览器使用，例如通过 SSH 本地端口转发访问运行游戏的 Linux 主机。Rapid 绑定回环地址，`/api/*` 请求使用运行时令牌。游戏数据、素材、会话存档和令牌保存在本机。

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

- Rust 通过私有目录中的原子消息文件向 mkxp-z 发送按键。Ruby 扩展使用原游戏的 `Input` 和场景对象读取状态与投递操作。
- 数据读取使用 [alox-48](https://github.com/Speak2Erase/alox-48) 解析 Ruby Marshal。资产预览读取选定游戏目录中的媒体文件。
- 原生支持针对 Linux x86-64 构建。游戏和 mkxp-z 引擎分开安装。

```sh
cargo fmt --all -- --check
cargo test --locked --features native
ruby -c engine/bridge.rb
node --check web/app.js
```
