# Lilyco Game 运行时与导出

用同一份 Lilyco CLI、MCP 和 Rapid HTTP 契约加载用户本机的 RPG Maker 游戏：RPG Maker XP（RGSS1）、VX（RGSS2）和 VX Ace（RGSS3）。这个方案复用 mkxp-z 的 RGSS 运行时、Ruby、渲染和音频，以及 Lilyco 已经接通的场景操作。mkxp-z 作为独立安装的进程启动，其二进制和游戏文件留在本机。[mkxp-z](https://github.com/mkxp-z/mkxp-z)

引擎是可替换的，见下面[引擎后端](#引擎后端)。默认的 mkxp-z 覆盖 RGSS1/2/3 且带 Ruby 桥，所以场景、语义动作、修改器与画廊都只在它上面完整可用。Web、CLI 和 MCP 共用同一个游戏进程，手机浏览器可以充当客户端。浏览器内直接执行 RGSS 仍是另一项运行时工作。[mkxp-z 构建](https://github.com/mkxp-z/mkxp-z/actions)

## 本机安装

- `game.source` 指向有 `Game.ini` 的本机游戏目录。支持已解包的游戏以及含一份归档（`Game.rgssad`、`Game.rgss2a` 或 `Game.rgss3a`）的安装。归档解到私有会话目录，散装文件优先。
- 版本由脚本表自动识别：`Data/Scripts.rxdata` 是 RGSS1，`Scripts.rvdata` 是 RGSS2，`Scripts.rvdata2` 是 RGSS3。`game-runtime` 与 `GET /api/game/runtime` 返回识别结果和对应的数据、归档扩展名。
- `game.engine` 指向引擎发行目录、其中的可执行文件，或任何带 `lgame-engine.json` 的目录。mkxp-z 目录要保留 `stdlib/`、`scripts/preload/` 及随附动态库，macOS 上使用 standalone 构建。
- `game.rtp` 指向本机 RTP。Windows 下的 TOML 路径可以写作 `'C:\Games\RPGVXAce'`。
- Linux 与 macOS 的会话目录用 `0700`。Windows 建议将它放在当前用户的 `LOCALAPPDATA` 下。会话目录与游戏目录在同一文件系统时，素材不会被复制第二份，见[素材只存一份](#素材只存一份)。

运行时把可执行文件放到会话目录，使 mkxp-z 能在其默认工作目录找到本次 `mkxp.json`。`mkxp.json` 的 `rgssVersion` 取自识别到的版本，`1`、`2`、`3` 分别对应 XP、VX、VX Ace。

mkxp-z 只在 RGSS3 执行 `postloadScript`，所以桥接不依赖它：`engine/bootstrap.rb` 从 `preloadScript` 载入，在游戏第一次调用 `Input.update`（脚本表已加载完）时再载入 `compat.rb`、`bridge.rb`、`semantic.rb`、`scene_controls.rb` 和 `live.rb`。依赖游戏自定义类的钩子逐帧重试，缺少哪个类只让对应钩子待定。桥接通过会话锁确认运行进程，用同一套 JSON 协议执行动作。已有会话升级后可以继续读取，重新启动后加载新桥接。

## 素材只存一份

会话目录里只有 `Data/` 是拷贝：它是解包写入、也是引擎可能改动的地方。`Graphics/`、`Audio/`、`Movies/` 和字体走硬链接，和游戏目录共用同一份 inode。

同一文件系统上，一个 2.2 GB 的游戏准备出来只占约 40 MB；实测 BLACK SOULS 的会话目录 `du -sh` 报 42 MB，游戏目录仍是 2.5 GB，`stat` 显示两边 inode 相同、链接数为 2。第二个会话、第二次准备、同一份 RTP 被多个游戏借用，都只增加目录项。

跨文件系统（会话在 `/tmp` 这类 tmpfs 上、游戏在另一块盘）时 `fs::hard_link` 失败，`link_tree` 退回真实拷贝，结果与从前一致。删会话目录不会影响游戏目录：游戏自己始终持有那份 inode 的一个链接。

## 引擎后端

`game.engine` 指向已安装的引擎可执行文件或发行目录。也可用目录内的 `lgame-engine.json` 明确声明，例如 `{"name":"My Engine","executable":"player","kind":"external"}`。可用的 `kind` 为 `mkxp-z`、`easy-rpg`、`yuzu` 和 `external`。引擎二进制、RTP 和游戏素材由本机提供。

| 后端 | 游戏输入 | 游玩方式 |
| --- | --- | --- |
| mkxp-z | RPG Maker XP、VX、VX Ace | RGSS 桥提供网页画面、按键和场景操作 |
| EasyRPG Player | 2000/2003 目录，含 `RPG_RT.ldb` 和 `RPG_RT.lmt` | 本机原生窗口，默认把存档写入会话的 `saves/` |
| yuzu-server | 本机 KiriKiri XP3 目录 | Yuzu Web 播放器负责剧本、画面和声音 |
| external | 本机文件或目录 | 原生进程。可用 `game.arguments` 配置参数，用单独的 `{game}` 项传入游戏路径 |

`GET /api/game/runtime` 返回 `format`、`capabilities`、`player_url`，并为 RGSS 保留版本和脚本字段。无 RGSS 桥的后端仍有启动、状态与关闭接口。需要 Ruby 桥的接口返回明确的能力错误。外部进程建议通过常驻工作台管理，尤其在 Windows 和 macOS 上，进程句柄由该工作台持有。

### 与 Lilyco WebView 和 Yuzu 联用

复制 [Yuzu 配置](../config/yuzu.example.toml)，填写本机 XP3 目录、`yuzu-server` 和 Yuzu 网页资源路径。用 `LGAME_CONFIG=/path/to/yuzu.toml lgame --native --dashboard` 启动工作台。点击「启动游戏」，待 Yuzu 健康检查通过后，点击「进入 Yuzu 播放器」。

Lilyco WebView 的应用配置把工作台设为 `entry`，把 Yuzu 的回环地址设为 `companion`。桌面可注册 `apps/lilyco-game.toml`，Android 可在「添加应用」的「本机播放器地址」填写同一地址。工作台与播放器各用自己的回环端口，保持浏览器来源和存储独立。若手机使用远端主机，需要给两条端口都配置受控转发。当前由一个 `LGAME_CONFIG` 配置一个游戏，会话目录和监听端口需各自独立。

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

## 修改器接口

`POST /api/game/trainer` 与 `GET /api/game/trainer` 由 `src/native/trainer.rs` 定义、`engine/trainer.rb` 执行。写动作直接作用在运行中的 `$game_*` 对象上，读动作回报回想房间、回想开关、队伍与最近一次 Ruby 结果。

| 动作 | 作用 |
| --- | --- |
| `unlock_recall` | 打开回想房间的开关；房间靠「有条件开关且调用公共事件」的页面自动识别，`map_id` 可指定 |
| `set_switch` / `set_variable` | 写入开关或变量，ID 越界会被拒绝 |
| `set_gold` / `give_item` / `set_actor` / `heal_party` | 改动金钱、库存与角色状态 |
| `teleport` / `common_event` / `save` | 复用原游戏的传送、公共事件与存档流程 |
| `eval` | 在游戏进程里执行 Ruby，返回 `value`、`output` 与 `error` |
| `open_debug` | 进入游戏自带的调试场景；游戏没有该场景时返回错误 |

`open_debug` 会先估算原生调试场景要画的位图高度（开关数 × 行高）：超过 4096 像素时直接返回说明而不是进场景，因为那种尺寸在手机 GPU 上会抛 `Texture dimensions exceed hardware capabilities`，而引擎会把它变成阻塞式对话框。开关数量大的游戏用 `flags` 接口或修改器的开关表单代替。

`eval` 没有超时看门狗：阻塞表达式会卡住它被调用的那一帧，和原引擎的调试控制台一致。手机端把同一组脚本放进 APK 的 assets，由启动器解出后加入 `preloadScript`，所以 APK 不依赖桌面 dashboard。

## 回想画廊

`GET /api/game/gallery` 由 `src/native/trainer.rs` 的 `gallery()` 定义、`engine/trainer.rb` 的 `Trainer.gallery` 执行。它把回想房间读成可浏览的画廊，而不是文件列表：

| 字段 | 含义 |
| --- | --- |
| `map_id` / `map_name` | 回想房间的地图编号与名称，未指定 `map_id` 时取第一张名字匹配回想关键词的地图 |
| `entries[].switch` / `event_id` | 门控开关与事件编号 |
| `entries[].unlocked` | 该开关当前是否打开 |
| `entries[].pictures` | 场景里出现过的图片，按出现顺序去重 |
| `entries[].timeline` | 逐帧的 `name`/`path`/`hold`/`bgm`/`bgs`/`se` |
| `entries[].audio` | 整段场景用到的 BGM/BGS/音效汇总，`scored` 表示是否有配乐 |

时间线是照着解释器走的：`231` 显示图片开一帧、`235` 消除图片收一帧、`241`/`245`/`250` 把 BGM/BGS/音效记到当前帧上，一帧的 `hold` 按 `60` 指令每秒换算，并夹到最少 `1.2` 秒，免得单帧一闪而过。素材名按 RGSS 的无扩展名规则探测（`Graphics/Pictures`、`Audio/BGM`、`Audio/BGS`、`Audio/SE`），找不到文件时 `path` 为 `null`，由前端决定怎么显示。

`/media/{path}` 把这些素材发给浏览器；带 `rtp/` 前缀的路径来自引擎的运行时包（`Catalog::with_rtp`），游戏目录里没有的素材就从 RTP 取。
