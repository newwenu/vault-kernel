use std::fs;
use std::path::{Path, PathBuf};

fn crate_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn collect_rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rust_files(&path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn relative_to(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// 内核契约面不得在文档注释里指向宿主或仓库布局：注释一旦写死宿主名，
/// 下一位读者会照着它去跨层引用。约束只覆盖文档注释，普通代码行不受影响。
#[test]
fn doc_comments_do_not_name_hosts_or_repo_layout() {
    let src = crate_root().join("src");
    let mut files = Vec::new();
    collect_rust_files(&src, &mut files);
    assert!(
        files.len() > 40,
        "扫描仅命中 {} 个源文件，路径解析可能已失效",
        files.len()
    );

    let mut violations = Vec::new();
    for file in &files {
        let text = fs::read_to_string(file)
            .unwrap_or_else(|e| panic!("读取 {} 失败: {}", file.display(), e));
        let rel = relative_to(file, &src);
        for (offset, line) in text.lines().enumerate() {
            let trimmed = line.trim_start();
            if !trimmed.starts_with("///") && !trimmed.starts_with("//!") {
                continue;
            }
            for token in FORBIDDEN_DOC_TOKENS {
                if trimmed.contains(token) {
                    violations.push(format!("{}:{}: {}", rel, offset + 1, token));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "文档注释出现宿主或仓库布局引用：\n{}",
        violations.join("\n")
    );
}

const FORBIDDEN_DOC_TOKENS: [&str; 4] = [
    "assistant-app",
    "assistant-orb",
    "assistant-headless",
    "src-tauri",
];
