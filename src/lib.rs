//! `liblilyco_game` — 供宿主 `dlopen` 的内核。
//!
//! 二进制 `lgame` 自己另有一份 `mod rgss; mod rgss3a;`，这里用 `#[path]`
//! 指向同一批源文件，两个 target 各自独立编译，互不影响。
//!
//! 导出面见 [`kernel`]：`lyco_abi_version` / `lyco_game_probe` /
//! `lyco_game_archive_count` / `lyco_game_archive_extract` / `lyco_game_boot` /
//! `lyco_game_last_error`。

#[path = "rgss.rs"]
pub mod rgss;

#[path = "rgss3a.rs"]
pub mod rgss3a;

pub mod kernel;
