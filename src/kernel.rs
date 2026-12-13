//! 稳定 C ABI：把「识别游戏、解开归档、报告脚本表」做成可 `dlopen` 的内核。
//!
//! 与 yuzu-engine 的 `lyco_abi_version` 同一家族，靠版本号区分能力：
//!
//! - ABI1 = 1：KiriKiri Web 服务
//! - ABI2 = 2：RGSS3 解包 + 脚本引导
//! - ABI3 = 3：本模块，覆盖 RGSS1/2/3 的游戏识别、归档解包与脚本表报告
//!
//! 宿主（Android 的 JNI、桌面的 dlopen 或任何 FFI）加载 `liblilyco_game.so`
//! 后先读 [`lyco_abi_version`]，认得的版本才继续取符号。这样换实现不用换宿主，
//! 也不会因为符号缺失而崩在游戏进程里。
//!
//! 约定：
//!
//! - 所有入口 `catch_unwind`，panic 不会穿过 FFI 边界变成未定义行为；
//! - 字符串一律 NUL 结尾 UTF-8，**不执行任何游戏代码**；
//! - 失败返回负数，具体原因用 [`lyco_game_last_error`] 取。

use std::{
    ffi::{CStr, CString},
    os::raw::c_char,
    path::Path,
    sync::Mutex,
};

use crate::{rgss::Version, rgss3a::Archive};

/// ABI 版本：3 = 游戏识别 + 归档解包 + 脚本表报告。
pub const ABI_VERSION: u32 = 3;

/// 最近一次失败的说明。FFI 没有异常，宿主只能靠它拿到原因。
static LAST_ERROR: Mutex<Option<CString>> = Mutex::new(None);

fn remember(message: impl Into<String>) {
    let text = message.into();
    let value = CString::new(text.replace('\0', " ")).unwrap_or_default();
    if let Ok(mut slot) = LAST_ERROR.lock() {
        *slot = Some(value);
    }
}

fn forget() {
    if let Ok(mut slot) = LAST_ERROR.lock() {
        *slot = None;
    }
}

/// 复制最近一次失败说明到 `buffer`，返回写入的字节数（不含结尾 NUL）。
///
/// 没有失败时返回 0。`capacity` 小于需要时只写这么多，仍然返回 0 表示没写完；
/// 调用方可以先传空指针取长度。
///
/// # Safety
/// `buffer` 要么为空，要么指向至少 `capacity` 字节的可写内存。
#[no_mangle]
pub unsafe extern "C" fn lyco_game_last_error(buffer: *mut c_char, capacity: usize) -> i32 {
    let Ok(slot) = LAST_ERROR.lock() else {
        return 0;
    };
    let Some(message) = slot.as_ref() else {
        return 0;
    };
    let bytes = message.as_bytes();
    if buffer.is_null() || capacity == 0 {
        return bytes.len() as i32;
    }
    if capacity <= bytes.len() {
        return 0;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr() as *const c_char, buffer, bytes.len());
    *buffer.add(bytes.len()) = 0;
    bytes.len() as i32
}

/// ABI 版本。宿主据此决定是否继续调用其它符号。
#[no_mangle]
pub extern "C" fn lyco_abi_version() -> u32 {
    ABI_VERSION
}

unsafe fn text<'a>(pointer: *const c_char) -> Option<&'a str> {
    if pointer.is_null() {
        return None;
    }
    CStr::from_ptr(pointer).to_str().ok()
}

/// 识别一个游戏目录（或归档文件）用的是哪一代 RGSS。
///
/// 返回 1/2/3 表示 RGSS1/2/3，0 表示「不是这个内核认得的游戏」，
/// 负数表示出错（-1 路径不是合法 UTF-8，-2 路径不存在，-99 panic）。
///
/// # Safety
/// `path` 必须是有效 NUL 结尾 UTF-8 路径。
#[no_mangle]
pub unsafe extern "C" fn lyco_game_probe(path: *const c_char) -> i32 {
    std::panic::catch_unwind(|| {
        forget();
        let Some(raw) = text(path) else {
            remember("the path is not valid UTF-8");
            return -1;
        };
        let root = Path::new(raw);
        if !root.exists() {
            remember(format!("no such path: {raw}"));
            return -2;
        }
        if root.is_dir() {
            return match Version::detect(root).or_else(|| Version::detect_data(root)) {
                Some(version) => version.number() as i32,
                None => 0,
            };
        }
        match Archive::open(root) {
            Ok(archive) => archive.version() as i32,
            Err(error) => {
                // 不是归档不算错：宿主可能只是给了个普通文件。
                remember(format!("{raw}: {error}"));
                0
            }
        }
    })
    .unwrap_or_else(|_| {
        remember("the kernel panicked while probing");
        -99
    })
}

/// 归档里的条目数，负数表示出错。
///
/// # Safety
/// `archive` 必须是有效 NUL 结尾 UTF-8 路径。
#[no_mangle]
pub unsafe extern "C" fn lyco_game_archive_count(archive: *const c_char) -> i32 {
    std::panic::catch_unwind(|| {
        forget();
        let Some(raw) = text(archive) else {
            remember("the path is not valid UTF-8");
            return -1;
        };
        match Archive::open(raw) {
            Ok(archive) => archive.len() as i32,
            Err(error) => {
                remember(format!("{raw}: {error}"));
                -2
            }
        }
    })
    .unwrap_or_else(|_| {
        remember("the kernel panicked while reading the archive");
        -99
    })
}

/// 把归档完整解到 `target` 目录，返回解出的条目数。
///
/// 已存在的文件跳过（散装安装优先），这是 `rgss3a` 模块定下的规则。
///
/// # Safety
/// 两个指针都必须是有效 NUL 结尾 UTF-8 路径。
#[no_mangle]
pub unsafe extern "C" fn lyco_game_archive_extract(
    archive: *const c_char,
    target: *const c_char,
) -> i32 {
    std::panic::catch_unwind(|| {
        forget();
        let (Some(from), Some(into)) = (text(archive), text(target)) else {
            remember("the paths are not valid UTF-8");
            return -1;
        };
        let mut archive = match Archive::open(from) {
            Ok(archive) => archive,
            Err(error) => {
                remember(format!("{from}: {error}"));
                return -2;
            }
        };
        let names: Vec<String> = archive.entries().iter().map(|e| e.name.clone()).collect();
        let mut written = 0i32;
        for name in names {
            let destination = Path::new(into).join(&name);
            if destination.exists() {
                continue;
            }
            if let Some(parent) = destination.parent() {
                if let Err(error) = std::fs::create_dir_all(parent) {
                    remember(format!("{}: {error}", parent.display()));
                    return -3;
                }
            }
            let mut file = match std::fs::File::create(&destination) {
                Ok(file) => file,
                Err(error) => {
                    remember(format!("{}: {error}", destination.display()));
                    return -3;
                }
            };
            if let Err(error) = archive.copy_to(&name, &mut file) {
                remember(format!("{name}: {error}"));
                return -4;
            }
            written += 1;
        }
        written
    })
    .unwrap_or_else(|_| {
        remember("the kernel panicked while extracting");
        -99
    })
}

/// 读游戏目录，把引擎版本、脚本表、归档名写成 JSON 到 `out_json`。
///
/// 返回 0 表示成功。宿主拿 JSON 去决定用哪个引擎、要不要解包。
///
/// `title` 是 UTF-8 宽松解码的结果，`title_bytes` 是 `Game.ini` 里 `Title=`
/// 的原始字节的十六进制。中文翻译版的 `Game.ini` 通常是 GBK，内核不带编码表
/// 所以 `title` 会是替换字符 —— 宿主用 `title_bytes` 自己按 GB18030 解。
///
/// # Safety
/// 两个指针都必须是有效 NUL 结尾 UTF-8 路径。
#[no_mangle]
pub unsafe extern "C" fn lyco_game_boot(game_dir: *const c_char, out_json: *const c_char) -> i32 {
    std::panic::catch_unwind(|| {
        forget();
        let (Some(raw), Some(output)) = (text(game_dir), text(out_json)) else {
            remember("the paths are not valid UTF-8");
            return -1;
        };
        let root = Path::new(raw);
        if !root.is_dir() {
            remember(format!("not a directory: {raw}"));
            return -2;
        }
        let Some(version) = Version::detect(root).or_else(|| Version::detect_data(root)) else {
            remember(format!("{raw} has no script table"));
            return -3;
        };
        // Hosts want the path relative to the game folder: an absolute path is
        // only valid on the machine that produced it, and mkxp-z resolves
        // `Game.ini`'s `Scripts=` against the game folder anyway.
        let scripts = version
            .scripts_path(root)
            .and_then(|path| {
                path.strip_prefix(root)
                    .ok()
                    .map(|each| each.to_string_lossy().replace('\\', "/"))
            })
            .unwrap_or_default();
        let archive = Version::ALL
            .iter()
            .flat_map(|each| {
                let name = format!("Game.{}", each.archive_extension());
                let path = root.join(&name);
                if path.is_file() {
                    Some(name)
                } else {
                    None
                }
            })
            .next()
            .unwrap_or_default();
        let raw_title = read_title(&root.join("Game.ini"));
        let title = String::from_utf8_lossy(&raw_title).to_string();
        let report = serde_json::json!({
            "version": version.number(),
            "engine": version.label(),
            "title": title,
            "title_bytes": hex(&raw_title),
            "scripts": scripts,
            "archive": archive,
            "data_extension": version.data_extension(),
            "archive_extension": version.archive_extension(),
        });
        let body = match serde_json::to_string(&report) {
            Ok(body) => body,
            Err(error) => {
                remember(format!("could not serialise the report: {error}"));
                return -4;
            }
        };
        if let Err(error) = std::fs::write(output, body) {
            remember(format!("{output}: {error}"));
            return -5;
        }
        0
    })
    .unwrap_or_else(|_| {
        remember("the kernel panicked while booting");
        -99
    })
}

/// `Game.ini` 里 `Title=` 的原始字节。缺失或读不出来就是空。
fn read_title(ini: &Path) -> Vec<u8> {
    let Ok(bytes) = std::fs::read(ini) else {
        return Vec::new();
    };
    // 按字节切行：文件可能是 GBK，不能先转成 &str 再找。
    bytes
        .split(|byte| *byte == b'\n')
        .find_map(|line| {
            let line = trim_ascii(line);
            let value = line.strip_prefix(b"Title=")?;
            Some(trim_ascii(value).to_vec())
        })
        .unwrap_or_default()
}

/// 去掉首尾的 ASCII 空白与 `\r`。GBK 的尾字节不会是 0x20 或 0x0d，所以安全。
fn trim_ascii(mut bytes: &[u8]) -> &[u8] {
    while let [first, rest @ ..] = bytes {
        if first.is_ascii_whitespace() {
            bytes = rest;
        } else {
            break;
        }
    }
    while let [rest @ .., last] = bytes {
        if last.is_ascii_whitespace() {
            bytes = rest;
        } else {
            break;
        }
    }
    bytes
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    static FFI_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn write_game(root: &Path, title: &str) {
        std::fs::create_dir_all(root.join("Data")).unwrap();
        std::fs::write(
            root.join("Game.ini"),
            format!("[Game]\nTitle={title}\nScripts=Data\\Scripts.rvdata2\n"),
        )
        .unwrap();
        std::fs::write(root.join("Data/Scripts.rvdata2"), b"fake").unwrap();
    }

    #[test]
    fn reports_the_abi_version() {
        assert_eq!(lyco_abi_version(), 3);
    }

    #[test]
    fn probes_a_vx_ace_game() {
        let _guard = FFI_TEST_LOCK.lock().unwrap();
        let area = tempfile::tempdir().unwrap();
        write_game(area.path(), "Test");
        let path = CString::new(area.path().to_str().unwrap()).unwrap();
        assert_eq!(unsafe { lyco_game_probe(path.as_ptr()) }, 3);
    }

    #[test]
    fn refuses_a_folder_that_is_not_a_game() {
        let _guard = FFI_TEST_LOCK.lock().unwrap();
        let area = tempfile::tempdir().unwrap();
        let path = CString::new(area.path().to_str().unwrap()).unwrap();
        assert_eq!(unsafe { lyco_game_probe(path.as_ptr()) }, 0);
    }

    #[test]
    fn explains_a_missing_path_through_the_error_buffer() {
        let _guard = FFI_TEST_LOCK.lock().unwrap();
        let area = tempfile::tempdir().unwrap();
        let missing = area.path().join("missing-game");
        let path = CString::new(missing.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { lyco_game_probe(path.as_ptr()) }, -2);
        let mut buffer = vec![0i8; 256];
        let written = unsafe { lyco_game_last_error(buffer.as_mut_ptr(), buffer.len()) };
        assert!(written > 0);
        let message = unsafe { CStr::from_ptr(buffer.as_ptr()) }.to_str().unwrap();
        assert!(message.contains("no such path"), "{message}");
    }

    #[test]
    fn boots_a_game_into_json() {
        let _guard = FFI_TEST_LOCK.lock().unwrap();
        let area = tempfile::tempdir().unwrap();
        write_game(area.path(), "Kernel Test");
        let output = area.path().join("report.json");
        let game = CString::new(area.path().to_str().unwrap()).unwrap();
        let out = CString::new(output.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { lyco_game_boot(game.as_ptr(), out.as_ptr()) }, 0);
        let report: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&output).unwrap()).unwrap();
        assert_eq!(report["version"], 3);
        assert_eq!(report["title"], "Kernel Test");
        assert_eq!(report["title_bytes"], hex(b"Kernel Test"));
        assert_eq!(report["archive_extension"], "rgss3a");
        assert_eq!(report["scripts"], "Data/Scripts.rvdata2");
    }

    #[test]
    fn boots_a_folder_without_a_script_table_with_an_error() {
        let _guard = FFI_TEST_LOCK.lock().unwrap();
        let area = tempfile::tempdir().unwrap();
        let output = area.path().join("report.json");
        let game = CString::new(area.path().to_str().unwrap()).unwrap();
        let out = CString::new(output.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { lyco_game_boot(game.as_ptr(), out.as_ptr()) }, -3);
    }
}
