//! UTF-8 XML / `.meta` / JSON / plain-text line diff helper.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffLine {
    pub kind: String, // "same" | "removed" | "added"
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub text: String,
}

/// Simple deterministic line diff suitable for inline metadata previews and mod review.
pub fn compute_line_diff(old_text: &str, new_text: &str) -> Vec<DiffLine> {
    let old_lines: Vec<&str> = old_text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();
    let m = old_lines.len();
    let n = new_lines.len();

    // Guard against O(N*M) blowup on huge XML files.
    if m.saturating_mul(n) > 400_000 {
        let mut out = Vec::new();
        let max_len = m.max(n);
        for i in 0..max_len {
            match (old_lines.get(i), new_lines.get(i)) {
                (Some(a), Some(b)) if a == b => out.push(DiffLine {
                    kind: "same".into(),
                    old_line: Some(i + 1),
                    new_line: Some(i + 1),
                    text: (*a).to_string(),
                }),
                (Some(a), Some(b)) => {
                    out.push(DiffLine {
                        kind: "removed".into(),
                        old_line: Some(i + 1),
                        new_line: None,
                        text: (*a).to_string(),
                    });
                    out.push(DiffLine {
                        kind: "added".into(),
                        old_line: None,
                        new_line: Some(i + 1),
                        text: (*b).to_string(),
                    });
                }
                (Some(a), None) => out.push(DiffLine {
                    kind: "removed".into(),
                    old_line: Some(i + 1),
                    new_line: None,
                    text: (*a).to_string(),
                }),
                (None, Some(b)) => out.push(DiffLine {
                    kind: "added".into(),
                    old_line: None,
                    new_line: Some(i + 1),
                    text: (*b).to_string(),
                }),
                (None, None) => {}
            }
        }
        return out;
    }

    let mut dp = vec![vec![0usize; n + 1]; m + 1];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i][j] = if old_lines[i] == new_lines[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    let mut out = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < m && j < n {
        if old_lines[i] == new_lines[j] {
            out.push(DiffLine {
                kind: "same".into(),
                old_line: Some(i + 1),
                new_line: Some(j + 1),
                text: old_lines[i].to_string(),
            });
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push(DiffLine {
                kind: "removed".into(),
                old_line: Some(i + 1),
                new_line: None,
                text: old_lines[i].to_string(),
            });
            i += 1;
        } else {
            out.push(DiffLine {
                kind: "added".into(),
                old_line: None,
                new_line: Some(j + 1),
                text: new_lines[j].to_string(),
            });
            j += 1;
        }
    }
    while i < m {
        out.push(DiffLine {
            kind: "removed".into(),
            old_line: Some(i + 1),
            new_line: None,
            text: old_lines[i].to_string(),
        });
        i += 1;
    }
    while j < n {
        out.push(DiffLine {
            kind: "added".into(),
            old_line: None,
            new_line: Some(j + 1),
            text: new_lines[j].to_string(),
        });
        j += 1;
    }
    out
}
