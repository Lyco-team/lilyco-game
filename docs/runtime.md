# Lilyco Game 运行时与导出

用同一份 Lilyco CLI、MCP 和 Rapid HTTP 契约加载用户本机的 RPG Maker VX Ace 游戏。这个方案复用 mkxp-z 的 RGSS3、Ruby、渲染和音频，以及 Lilyco 已经接通的场景操作。mkxp-z 作为独立安装的进程启动，其二进制和游戏文件留在本机。[mkxp-z](https://github.com/mkxp-z/mkxp-z)

调研也比较了 EasyRPG。它支持 RPG Maker 2000 和 2003。VX Ace 游戏使用 RGSS3，所以选用 mkxp-z 的桌面构建。Web、CLI 和 MCP 共用同一个游戏进程，手机浏览器可以充当客户端。浏览器内直接执行 VX Ace 仍是另一项运行时工作。[EasyRPG Player](https://github.com/EasyRPG/Player) · [mkxp-z 构建](https://github.com/mkxp-z/mkxp-z/actions)

## 本机安装

- `game.source` 指向有 `Game.ini` 的本机游戏目录。支持已解包的游戏以及含一份 `.rgss3a` 的安装。归档解到私有会话目录，散装文件优先。
- `game.engine` 指向适用于当前系统的 mkxp-z 独立发行目录，或其中的可执行文件。保留 `stdlib/`、`scripts/preload/` 及随附动态库。在 macOS 上使用 standalone 构建。
- `game.rtp` 指向本机 RTP。Windows 下的 TOML 路径可以写作 `'C:\Games\RPGVXAce'`。
- Linux 与 macOS 的会话目录用 `0700`。Windows 建议将它放在当前用户的 `LOCALAPPDATA` 下。

运行时把可执行文件放到会话目录，使 mkxp-z 能在其默认工作目录找到本次 `mkxp.json`。桥接通过会话锁确认运行进程，用同一套 JSON 协议执行动作。已有 Linux 会话升级后可以继续读取，重新启动后加载新桥接。

## 导出游戏数据和接口

```sh
lgame --native game-dump --input '{}'
lgame --native game-dump --input '{"include_runtime":true,"include_assets":true}'
```

HTTP 对应 `POST /api/game/dump`。导出位于会话目录的 `exports/`，响应给出目录和文件数。先在临时目录写全文件，再发布目录。

| 文件 | 内容 |
| --- | --- |
| `Data/`、`data-index.json` | 原始 RGSS 数据和可检索文件索引 |
| `scripts/`、`script-index.json` | 默认解压 Ruby 脚本，使用序号文件名并保留原脚本标题 |
| `openapi.json`、`action.schema.json` | 实际 Rapid 接口描述和语义动作参数 |
| `runtime.json` | 运行时场景列表、当前状态及已加载方法的参数和位置。启动游戏后传入 `include_runtime:true` 生成 |
| `Graphics/`、`Audio/`、`Movies/` 和字体 | 传入 `include_assets:true` 时复制原安装素材 |

导出适合本地调试、读取和测试。游戏脚本按原编码保存，可从原始 Marshal 数据读取完整地图与记录。
