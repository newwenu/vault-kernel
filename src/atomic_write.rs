use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;

/// 落盘唯一实现：同目录暂存 → 同步文件 → rename → 同步父目录。
///
/// rename 不是持久操作：断电时目录项可能尚未落盘，所以父目录也要同步（Unix 可开目录句柄；
/// Windows 无法以目录句柄同步，交由 NTFS 元数据日志保证）。暂存文件用 `create_new` 建，
/// 不跟随已存在的符号链接；上次崩溃留下的暂存文件先清一次再重试，而不是直接失败。
pub fn durable_write(path: &Path, data: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| "path has no parent directory".to_string())?;
    fs::create_dir_all(parent)?;

    let temp = path.with_extension("tmp");
    let result = (|| -> std::io::Result<()> {
        let mut file = open_temp(&temp)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)?;
        sync_dir(parent)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|error| error.into())
}

pub fn atomic_write(path: &Path, data: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    durable_write(path, data)
}

fn open_temp(temp: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    match options.open(temp) {
        Ok(file) => Ok(file),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            fs::remove_file(temp)?;
            options.open(temp)
        }
        Err(error) => Err(error),
    }
}

/// 同步目录项，使 rename 本身持久化。
#[cfg(unix)]
pub(crate) fn sync_dir(dir: &Path) -> std::io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
pub(crate) fn sync_dir(_dir: &Path) -> std::io::Result<()> {
    Ok(())
}

pub fn recover_temp(path: &Path) -> Option<Vec<u8>> {
    let temp = path.with_extension("tmp");
    if !temp.exists() {
        return None;
    }
    match fs::read(&temp) {
        Ok(bytes) => {
            let _ = fs::remove_file(&temp);
            Some(bytes)
        }
        Err(e) => {
            log::warn!(
                "recover_temp: cannot read '{}': {}; keeping the file for a later retry",
                temp.display(),
                e
            );
            None
        }
    }
}
