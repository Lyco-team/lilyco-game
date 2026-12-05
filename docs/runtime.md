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

## 输入和游戏画面

`game-act` 的 `hold_move` 接受方向以及用于结束移动的 `null`。浏览器在按下期间续约，松开或失焦时清除输入。会话失去连接后，按键会在 750 毫秒内自动释放。方向交给 RGSS 的移动循环，碰撞和事件仍由原游戏决定。

工作台通过 `GET /api/live` 接收 SSE 场景与数据变化，通过 `GET /live-frame` 接收持续的 MJPEG 画面。桥接在有画面订阅时读取渲染帧，视内容变化最高采样 20 帧每秒。Rust 在后台编码 JPEG。浏览器在后台线程解码，只保留最新待显示帧，在下一次绘制时更新画布，静止、网络重连和等待下一帧期间显示上一帧。隐藏工作台或关闭实时画面后释放抓帧订阅。手动抓取仍可获取原始 PNG。

实时推送和持续移动需要重新启动托管游戏，以加载版本 4 的桥接脚本。

## 桌面、触屏和手柄

在实时画面旁选择「全屏游玩」。游玩模式保持原游戏画面比例，并复用工作台当前的直播帧。浏览器允许时进入系统全屏，其他情况下使用窗口内放大。全屏工具栏可切换到窗口放大，以兼容系统全屏下键位受限的浏览器。

手机和平板在游玩模式中显示可长按的屏幕方向键和确定、返回、菜单按钮。竖屏把按键放在画面下方，横屏把按键放在两侧。设备已连接手柄时，先按一下手柄按键，使浏览器识别设备。标准键位使用左摇杆或十字键移动、底部按键确定、右侧按键返回、Start 打开可用的游戏菜单。提示会按 Xbox 式、PlayStation 或 Nintendo 的常见键帽显示。切换窗口和断开手柄都会释放输入。

移动浏览器与桌面浏览器使用同一个工作台。网页客户端的输入交给运行 mkxp-z 的主机。跨设备访问沿用工作台的回环地址与受控端口转发。
