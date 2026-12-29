//! Offline demonstration provider. No HTTP client, credentials or storage.
use anyhow::Result;
use reader_app::translation::{Input, TranslationProvider};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

#[derive(Default)]
pub struct MockProvider {
    slow_first: AtomicBool,
}

impl MockProvider {
    /// Let a window test reproduce an out-of-order response.
    pub fn with_slow_first_request() -> Self {
        Self {
            slow_first: AtomicBool::new(true),
        }
    }
}

impl TranslationProvider for MockProvider {
    async fn translate(&self, input: &Input) -> Result<String> {
        let delay = if self.slow_first.swap(false, Ordering::Relaxed) {
            1800
        } else {
            260
        };
        tokio::time::sleep(Duration::from_millis(delay)).await;
        Ok(sample(&input.text, input.target))
    }
}

fn sample(text: &str, target: &str) -> String {
    let lines = text.lines().map(str::trim).filter(|s| !s.is_empty());
    let mut result = Vec::new();
    for line in lines {
        // Keep the simulated response small even for a many-page selection.
        if result.len() == 8 {
            result.push("…".into());
            break;
        }
        let translated = match line
            .trim_end_matches(['.', '。'])
            .to_ascii_lowercase()
            .as_str()
        {
            "reading" => "阅读",
            "screen" => "屏幕",
            "reading on screen" => "屏幕阅读",
            "page" => "页面",
            "line" => "行",
            "column" => "栏",
            "a page is a sequence of small decisions" => "一个页面由许多细小的设计决定构成。",
            "each line gives the eye a place to land" => "每行文字都为视线提供了落点。",
            "the next line needs to be easy to find" => "读者应该能轻松找到下一行。",
            "left column only" => "仅限左栏。",
            "keep these lines together" => "请将这几行保留在一起。",
            "right column only" => "仅限右栏。",
            "separate reading order" => "本栏有独立的阅读顺序。",
            "read from top to bottom" => "从上到下阅读。",
            "start a new paragraph" => "另起一段。",
            "rotate the page, keep the words" => "旋转页面，文字保持不变。",
            "双栏阅读" => "Reading in two columns",
            "沿着左栏阅读第一行" => "Read the first line in the left column.",
            "第二行仍在同一栏" => "The second line stays in the same column.",
            "中文选区可以复制" => "You can copy selected Chinese text.",
            "这是独立的右栏" => "This is a separate right column.",
            "两栏之间留有空白" => "A gap separates the two columns.",
            "缩放后文字位置保持一致" => "The text stays aligned as you zoom.",
            _ => {
                let excerpt: String = line.chars().take(36).collect();
                let ellipsis = if excerpt.len() < line.len() {
                    "…"
                } else {
                    ""
                };
                result.push(if target == "en" {
                    format!("Sample translation of “{excerpt}{ellipsis}”.")
                } else {
                    format!("「{excerpt}{ellipsis}」的模拟译文。")
                });
                continue;
            }
        };
        result.push(translated.to_owned());
    }
    result.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_preserves_lines_and_truncates_by_character() {
        assert_eq!(
            sample("Left column only.\r\nKeep these lines together.", "zh-Hans"),
            "仅限左栏。\n请将这几行保留在一起。"
        );
        assert_eq!(sample("双栏阅读", "en"), "Reading in two columns");
        assert_eq!(
            sample("Page\nUnknown", "zh-Hans"),
            "页面\n「Unknown」的模拟译文。"
        );
        assert!(sample(&"文".repeat(40), "en").contains(&format!("{}…", "文".repeat(36))));
    }
}
