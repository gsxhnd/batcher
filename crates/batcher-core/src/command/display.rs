/// 把 argv 重新排版成一行可读的命令，用于 TUI 展示。
/// 这只做展示，不会被 shell 执行；需要执行时直接使用 build_command 返回的 argv。
pub fn format_command(args: &[String]) -> String {
    args.iter()
        .map(|arg| quote_arg(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(windows)]
fn quote_arg(arg: &str) -> String {
    if arg.is_empty()
        || arg
            .chars()
            .any(|ch| !ch.is_alphanumeric() && !"-_./:=+".contains(ch))
    {
        format!("'{}'", arg.replace('\'', "''"))
    } else {
        arg.to_owned()
    }
}

#[cfg(not(windows))]
fn quote_arg(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".to_string();
    }
    let needs_quote = arg.chars().any(|c| {
        c.is_whitespace()
            || matches!(
                c,
                '"' | '\\'
                    | '\''
                    | '#'
                    | '$'
                    | '`'
                    | ';'
                    | '&'
                    | '|'
                    | '<'
                    | '>'
                    | '('
                    | ')'
                    | '{'
                    | '}'
                    | '['
                    | ']'
                    | '*'
                    | '?'
                    | '!'
                    | '~'
            )
    });
    if !needs_quote {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    for ch in arg.chars() {
        match ch {
            '"' | '\\' | '$' | '`' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}
