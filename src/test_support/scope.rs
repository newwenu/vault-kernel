//! 测试临时目录的唯一载体：自有根 `<crate>/target/test-tmp` 内的 `TestScope`。
//!
//! 与宿主测试支撑面同构，但根目录基准不同：内核是独立 workspace，
//! `workspace_root()` 直接取 `CARGO_MANIFEST_DIR`（不再上溯两级）。
//! 不含清理守护（`sweep`）：那部分需要平台库，而内核禁 `[target.*dependencies]`。

#![expect(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    reason = "本模块是内核测试临时目录的唯一载体：TempDir 类型与 Builder::tempdir_in 只允许出现在这里"
)]

use std::io;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const ROOT_DIR: &str = "test-tmp";
const NAME_PREFIX: &str = "atk-";
const RECLAIM_TIMEOUT: Duration = Duration::from_secs(8);
const RECLAIM_BACKOFF: Duration = Duration::from_millis(50);
const MAX_NAME_ATTEMPTS: u64 = 1024;

static NEXT_SEQ: AtomicU64 = AtomicU64::new(1);

/// 位于自有根 `<crate>/target/test-tmp` 内，`Drop` 时显式删除并断言。
pub struct TestScope {
    dir: tempfile::TempDir,
}

impl TestScope {
    /// 目录名按 `atk-<label>-<pid>-<序号>` 生成，`label` 缺省取调用点的 `file:line`。
    #[track_caller]
    pub fn new() -> Self {
        let location = std::panic::Location::caller();
        Self::with_label(format!("{}:{}", location.file(), location.line()))
    }

    pub fn with_label(label: impl AsRef<str>) -> Self {
        let label = sanitize_label(label.as_ref());
        let root = root();
        let pid = std::process::id();
        let mut attempts = 0;
        loop {
            let seq = NEXT_SEQ.fetch_add(1, Ordering::Relaxed);
            let name = format!("{NAME_PREFIX}{label}-{pid}-{seq}");
            match tempfile::Builder::new()
                .prefix(&name)
                .rand_bytes(0)
                .tempdir_in(&root)
            {
                Ok(mut dir) => {
                    dir.disable_cleanup(true);
                    return Self { dir };
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    attempts += 1;
                    assert!(
                        attempts < MAX_NAME_ATTEMPTS,
                        "测试临时目录命名冲突重试超限：{}",
                        root.join(&name).display()
                    );
                }
                Err(error) => panic!(
                    "无法在自有根 {} 下创建测试临时目录 {}：{error}",
                    root.display(),
                    name
                ),
            }
        }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn join<P: AsRef<Path>>(&self, path: P) -> PathBuf {
        self.dir.path().join(path)
    }

    pub fn subdir<P: AsRef<Path>>(&self, path: P) -> PathBuf {
        let path = self.join(path);
        std::fs::create_dir_all(&path)
            .unwrap_or_else(|error| panic!("无法创建 {}：{error}", path.display()));
        path
    }

    /// `path` 含父层级时先补齐目录。
    pub fn write<P: AsRef<Path>, C: AsRef<[u8]>>(&self, path: P, contents: C) -> PathBuf {
        let path = self.join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .unwrap_or_else(|error| panic!("无法创建 {}：{error}", parent.display()));
        }
        std::fs::write(&path, contents)
            .unwrap_or_else(|error| panic!("无法写入 {}：{error}", path.display()));
        path
    }

    pub fn with<T>(self, value: T) -> WithDir<T> {
        WithDir::new(self, value)
    }
}

impl AsRef<Path> for TestScope {
    fn as_ref(&self) -> &Path {
        self.path()
    }
}

impl Deref for TestScope {
    type Target = Path;

    fn deref(&self) -> &Path {
        self.path()
    }
}

impl std::fmt::Debug for TestScope {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TestScope")
            .field("path", &self.path())
            .finish()
    }
}

impl Default for TestScope {
    #[track_caller]
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for TestScope {
    fn drop(&mut self) {
        let path = self.dir.path().to_path_buf();
        let deadline = Instant::now() + RECLAIM_TIMEOUT;
        let (failed_path, error) = loop {
            match remove_tree(&path) {
                Ok(()) => return,
                Err((failed_path, error)) => {
                    if Instant::now() >= deadline {
                        break (failed_path, error);
                    }
                    std::thread::sleep(RECLAIM_BACKOFF);
                }
            }
        };
        let message = format!(
            "测试临时目录回收失败：{} -> {error}（线程 {:?}）",
            failed_path.display(),
            std::thread::current().name().unwrap_or("<unnamed>")
        );
        if std::thread::panicking() {
            eprintln!("[test_support] {message}");
        } else {
            panic!("{message}");
        }
    }
}

/// `value` 声明在前，故先于 `scope` 析构。
pub struct WithDir<T> {
    value: T,
    scope: TestScope,
}

impl<T> WithDir<T> {
    pub fn new(scope: TestScope, value: T) -> Self {
        Self { value, scope }
    }

    pub fn scope(&self) -> &TestScope {
        &self.scope
    }

    pub fn path(&self) -> &Path {
        self.scope.path()
    }
}

impl<T> Deref for WithDir<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T> DerefMut for WithDir<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.value
    }
}

impl<T: AsRef<Path>> AsRef<Path> for WithDir<T> {
    fn as_ref(&self) -> &Path {
        self.value.as_ref()
    }
}

impl<T: AsRef<std::ffi::OsStr>> AsRef<std::ffi::OsStr> for WithDir<T> {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.value.as_ref()
    }
}

fn sanitize_label(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut last_was_separator = false;
    for character in label.chars() {
        let separator = matches!(character, ':' | '/' | '\\') || character.is_whitespace();
        if separator {
            if !last_was_separator {
                out.push('_');
            }
            last_was_separator = true;
        } else {
            out.push(character);
            last_was_separator = false;
        }
    }
    out
}

/// 内核目录自持 workspace 根：`CARGO_MANIFEST_DIR` 即仓库根。
fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn target_dir() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1) {
            if ancestor.join(".rustc_info.json").is_file() {
                return Some(ancestor.to_path_buf());
            }
        }
    }
    let fallback = workspace_root().join("target");
    fallback.is_dir().then_some(fallback)
}

/// 夹具根的形态归一：先解析到真身，再剥 Windows verbatim 前缀，得到「身份形态」。
/// 夹具根只能由编译期常量（`CARGO_MANIFEST_DIR`）或启动路径（`current_exe`）派生，二者都是
/// 「名字」；仓库经 junction / 符号链接 / 短名 / 大小写变体访问时，名字与身份字面不等，
/// 下游全部夹具路径都会继承该名字。剥前缀使 `TestScope::path()` 的形态与归一前逐字相同
/// （差别只有别名 -> 真身），否则会把「别名」脆性替换成「`\\?\` 前缀」脆性。
fn canonical_identity(path: &Path) -> PathBuf {
    let resolved = std::fs::canonicalize(path)
        .unwrap_or_else(|error| panic!("无法规范化测试夹具路径 {}：{error}", path.display()));
    let text = resolved
        .to_str()
        .unwrap_or_else(|| panic!("测试夹具路径不是 UTF-8：{}", resolved.display()));
    PathBuf::from(strip_verbatim_prefix(text))
}

/// 与内核 conf 落盘侧 `strip_verbatim_prefix` 同规则，属受控重复：本模块只依赖
/// `tempfile` 与 `std`，不为一个几行函数把配置机制整块拉进来。两侧共用同一组向量，
/// 改一侧必须同步另一侧。
#[cfg(windows)]
fn strip_verbatim_prefix(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{}", rest);
    }
    if let Some(rest) = path.strip_prefix(r"\\?\") {
        return rest.to_string();
    }
    path.to_string()
}

#[cfg(not(windows))]
fn strip_verbatim_prefix(path: &str) -> String {
    path.to_string()
}

fn root() -> PathBuf {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let target = target_dir().unwrap_or_else(|| {
            panic!(
                "无法定位 cargo 构建目录：`current_exe` 上溯未见 `.rustc_info.json`，{} 也不存在；请先执行一次 `cargo build` / `cargo test`",
                workspace_root().join("target").display()
            )
        });
        let target = canonical_identity(&target);
        let root = target.join(ROOT_DIR);
        if let Err(error) = std::fs::create_dir_all(&root) {
            panic!("无法创建测试临时根 {}：{error}", root.display());
        }
        let root = canonical_identity(&root);
        isolate_from_host_ignore_rules(&root);
        isolate_from_host_git(&target, &root);
        root
    })
    .clone()
}

/// 临时根落在仓库工作树内，`git` 会沿祖先目录找到宿主仓库的 `.git`：未初始化仓库的
/// 命令（加/删远端、丢弃改动、列冲突）会实际作用在真实仓库，曾把本仓库的 `origin` 删掉。
/// `GIT_CEILING_DIRECTORIES` 把查找边界钉在构建目录，夹具内自建仓库仍可被发现。
fn isolate_from_host_git(boundary: &Path, root: &Path) {
    std::env::set_var("GIT_CEILING_DIRECTORIES", boundary);
    assert_git_isolated(root);
}

/// 守卫自证：真跑一次 `git rev-parse --show-toplevel`，确认从夹具路径出发发现不到任何仓库。
/// 边界一旦失效（写错目录、被外部环境覆盖），破坏性命令会落到宿主仓库，必须当场失败。
/// 路径在边界之下逐级上溯只会遇到夹具自身，故根上探一次即可覆盖其全部子路径。
/// `git` 缺席时放行：这类机器上相关用例本来就会报错，不该在夹具入口先炸。
pub fn assert_git_isolated(path: &Path) {
    let output = match std::process::Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "--show-toplevel"])
        .output()
    {
        Ok(output) => output,
        Err(_) => return,
    };
    if !output.status.success() {
        return;
    }
    let found = String::from_utf8_lossy(&output.stdout).trim().to_string();
    panic!(
        "测试夹具 {} 仍能上溯到仓库 {}：git 命令会落到真实仓库，检查 GIT_CEILING_DIRECTORIES",
        path.display(),
        found
    );
}

/// 根落在仓库内部，`ignore` 遍历会读祖先 `.gitignore` 与全局忽略而静默跳过夹具，
/// 失败原因随即指向工具契约而非测试环境；`!*` 在本文件层级整体反选该子树，
/// 夹具目录内更深的自有 `.gitignore` 仍优先，用例照旧可验证忽略行为。
fn isolate_from_host_ignore_rules(root: &Path) {
    let path = root.join(".gitignore");
    if path.is_file() {
        return;
    }
    if let Err(error) = std::fs::write(&path, "!*\n") {
        panic!("无法写入测试临时根忽略文件 {}：{error}", path.display());
    }
}

fn remove_tree(path: &Path) -> Result<(), (PathBuf, io::Error)> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err((path.to_path_buf(), error)),
    };
    if is_link_like(&metadata) {
        return remove_link(path);
    }
    if !metadata.is_dir() {
        return std::fs::remove_file(path).map_err(|error| (path.to_path_buf(), error));
    }
    let entries = std::fs::read_dir(path).map_err(|error| (path.to_path_buf(), error))?;
    for entry in entries {
        let entry = entry.map_err(|error| (path.to_path_buf(), error))?;
        remove_tree(&entry.path())?;
    }
    std::fs::remove_dir(path).map_err(|error| (path.to_path_buf(), error))
}

/// 必须整体删除链接本身，绝不进入目标。
fn is_link_like(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

/// Windows 上目录符号链接与 junction 不接受 `remove_file`（`ERROR_ACCESS_DENIED`），只能 `remove_dir`；文件符号链接则相反。
fn remove_link(path: &Path) -> Result<(), (PathBuf, io::Error)> {
    if std::fs::remove_file(path).is_ok() {
        return Ok(());
    }
    std::fs::remove_dir(path).map_err(|error| (path.to_path_buf(), error))
}
