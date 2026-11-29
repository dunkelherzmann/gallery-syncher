//! The Google Cloud setup guide (`docs/google-cloud-setup.md`), built into the app and shown in the browser as a
//! plain web page: the Google Account sheet's Setup Guide. Only what the guide uses is converted: headings,
//! paragraphs, lists, code, tables, bold, italics and links.

use std::path::{Path, PathBuf};

pub const MARKDOWN: &str = include_str!("../../docs/google-cloud-setup.md");

/// Writes the guide as a web page into `dir` (the data folder's scratch) and returns its path.
pub fn write(dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Can't make {}: {e}", dir.display()))?;
    let file = dir.join("google-cloud-setup.html");
    std::fs::write(&file, to_html(MARKDOWN)).map_err(|e| format!("Can't write {}: {e}", file.display()))?;
    Ok(file)
}

const STYLE: &str = "body{font:16px/1.5 -apple-system,'Segoe UI',Inter,sans-serif;max-width:46em;margin:2em auto;padding:0 1em;color:#1d1d1f;background:#fff}\
a{color:#0a58ca}code,pre{font:14px ui-monospace,Menlo,Consolas,monospace;background:#f2f2f2;border-radius:4px}code{padding:1px 4px}\
pre{padding:10px 12px;overflow-x:auto;white-space:pre-wrap;word-break:break-all}pre code{padding:0;background:none}\
table{border-collapse:collapse;margin:1em 0}th,td{border:1px solid #d0d0d0;padding:6px 10px;text-align:left;vertical-align:top}\
@media(prefers-color-scheme:dark){body{color:#e8e8e8;background:#1e1e1e}a{color:#8ab4f8}code,pre{background:#2c2c2c}th,td{border-color:#444}}";

/// Converts the guide's Markdown to a web page.
pub fn to_html(md: &str) -> String {
    let mut out = String::new();
    let mut title = String::new();
    let mut para: Vec<String> = Vec::new();
    // The open list: "ul" or "ol", and whether an item is open.
    let mut list: Option<&str> = None;
    let mut item_open = false;
    let mut table: Vec<Vec<String>> = Vec::new();
    let mut code: Option<(usize, String)> = None;

    fn flush_para(out: &mut String, para: &mut Vec<String>) {
        if !para.is_empty() {
            out.push_str(&format!("<p>{}</p>\n", inline(&para.join(" "))));
            para.clear();
        }
    }
    fn close_list(out: &mut String, list: &mut Option<&str>, item_open: &mut bool) {
        if *item_open {
            out.push_str("</li>\n");
            *item_open = false;
        }
        if let Some(tag) = list.take() {
            out.push_str(&format!("</{tag}>\n"));
        }
    }
    fn flush_table(out: &mut String, table: &mut Vec<Vec<String>>) {
        if table.is_empty() {
            return;
        }
        out.push_str("<table>\n");
        for (n, row) in table.iter().enumerate() {
            let cell = if n == 0 { "th" } else { "td" };
            out.push_str("<tr>");
            for c in row {
                out.push_str(&format!("<{cell}>{}</{cell}>", inline(c)));
            }
            out.push_str("</tr>\n");
        }
        out.push_str("</table>\n");
        table.clear();
    }

    for line in md.lines() {
        let indent = line.len() - line.trim_start().len();
        let t = line.trim();
        if let Some((fence_indent, text)) = &mut code {
            if t.starts_with("```") {
                out.push_str(&format!("<pre><code>{}</code></pre>\n", escape(text.trim_end_matches('\n'))));
                code = None;
            } else {
                let cut = line.char_indices().take_while(|(i, c)| *i < *fence_indent && c.is_whitespace()).count();
                text.push_str(&line[cut..]);
                text.push('\n');
            }
            continue;
        }
        if t.starts_with("```") {
            flush_para(&mut out, &mut para);
            flush_table(&mut out, &mut table);
            if indent == 0 {
                close_list(&mut out, &mut list, &mut item_open);
            }
            code = Some((indent, String::new()));
            continue;
        }
        if t.starts_with('|') {
            flush_para(&mut out, &mut para);
            if indent == 0 {
                close_list(&mut out, &mut list, &mut item_open);
            }
            let cells: Vec<String> = t.trim_matches('|').split('|').map(|c| c.trim().to_string()).collect();
            if !cells.iter().all(|c| !c.is_empty() && c.chars().all(|ch| ch == '-' || ch == ':')) {
                table.push(cells);
            }
            continue;
        }
        flush_table(&mut out, &mut table);
        if t.is_empty() {
            flush_para(&mut out, &mut para);
            continue;
        }
        if let Some(h) = t.strip_prefix('#') {
            flush_para(&mut out, &mut para);
            close_list(&mut out, &mut list, &mut item_open);
            let level = 1 + h.chars().take_while(|c| *c == '#').count();
            let text = h.trim_start_matches('#').trim();
            if title.is_empty() {
                title = text.to_string();
            }
            out.push_str(&format!("<h{level}>{}</h{level}>\n", inline(text)));
            continue;
        }
        let numbered = t.split_once(". ").filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        let bullet = t.strip_prefix("- ");
        if indent == 0 && (numbered.is_some() || bullet.is_some()) {
            flush_para(&mut out, &mut para);
            let tag = if numbered.is_some() { "ol" } else { "ul" };
            if list != Some(tag) {
                close_list(&mut out, &mut list, &mut item_open);
                match numbered {
                    Some((n, _)) if n != "1" => out.push_str(&format!("<ol start=\"{n}\">\n")),
                    _ => out.push_str(&format!("<{tag}>\n")),
                }
                list = Some(tag);
            }
            if item_open {
                out.push_str("</li>\n");
            }
            let text = numbered.map(|(_, rest)| rest).or(bullet).unwrap_or_default();
            out.push_str(&format!("<li>{}", inline(text)));
            item_open = true;
            continue;
        }
        if indent > 0 && item_open && para.is_empty() {
            // A list item's next line.
            out.push(' ');
            out.push_str(&inline(t));
            continue;
        }
        close_list(&mut out, &mut list, &mut item_open);
        para.push(t.to_string());
    }
    flush_para(&mut out, &mut para);
    flush_table(&mut out, &mut table);
    close_list(&mut out, &mut list, &mut item_open);
    format!("<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{}</title><style>{STYLE}</style></head>\n<body>\n{out}</body></html>\n", escape(&title))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Code spans, bold, italics and web addresses in one line of text.
fn inline(text: &str) -> String {
    let mut out = String::new();
    // Odd parts are inside backticks.
    for (n, part) in text.split('`').enumerate() {
        if n % 2 == 1 {
            out.push_str(&format!("<code>{}</code>", escape(part)));
        } else {
            out.push_str(&emphasis(&links(&escape(part))));
        }
    }
    out
}

fn links(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("https://") {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let mut end = tail.find(|c: char| c.is_whitespace() || c == '<').unwrap_or(tail.len());
        while end > 0 && tail[..end].ends_with(['.', ',', ')', ':', ';']) {
            end -= 1;
        }
        let url = &tail[..end];
        out.push_str(&format!("<a href=\"{url}\">{url}</a>"));
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

fn emphasis(s: &str) -> String {
    let mut out = String::new();
    for (n, part) in s.split("**").enumerate() {
        if n % 2 == 1 {
            out.push_str(&format!("<strong>{part}</strong>"));
        } else {
            for (m, p) in part.split('*').enumerate() {
                if m % 2 == 1 {
                    out.push_str(&format!("<em>{p}</em>"));
                } else {
                    out.push_str(p);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_becomes_a_plain_web_page() {
        let md = "# Title\n\nSome **bold** and *it* with `a<b>` and https://example.com/x.\n\n1. One\n2. Two, on\n   two lines.\n\n   ```\n   code <here>\n   ```\n\n3. Three\n\n- A\n- B\n\n| H1 | H2 |\n|---|---|\n| `c` | d |\n";
        let h = to_html(md);
        assert!(h.starts_with("<!doctype html>") && h.contains("<title>Title</title>"));
        assert!(h.contains("<h1>Title</h1>"));
        assert!(h.contains("<p>Some <strong>bold</strong> and <em>it</em> with <code>a&lt;b&gt;</code> and <a href=\"https://example.com/x\">https://example.com/x</a>.</p>"), "{h}");
        assert!(h.contains("<ol>\n<li>One</li>\n<li>Two, on two lines.<pre><code>code &lt;here&gt;</code></pre>\n</li>\n<li>Three</li>\n</ol>"), "the code stays in its step: {h}");
        assert!(h.contains("<ul>\n<li>A</li>\n<li>B</li>\n</ul>"), "{h}");
        assert!(h.contains("<tr><th>H1</th><th>H2</th></tr>\n<tr><td><code>c</code></td><td>d</td></tr>"), "{h}");
    }

    #[test]
    fn the_setup_guide_is_built_in() {
        let h = to_html(MARKDOWN);
        assert!(h.contains("<h1>Your own Google sign-in for Gallery Syncher</h1>"));
        assert!(h.contains("<a href=\"https://console.cloud.google.com/auth/clients/create\">"));
        assert!(h.contains("<table>"));
        assert!(!h.contains("```") && !h.contains("**"), "no Markdown left");
        let d = tempfile::tempdir().unwrap();
        let f = write(d.path()).unwrap();
        assert_eq!(std::fs::read_to_string(f).unwrap(), h);
    }
}
