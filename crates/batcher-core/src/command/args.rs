const FORBIDDEN_ADVANCE_OPTIONS: &[&str] = &[
    "-i",
    "-y",
    "-stdin",
    "-progress",
    "-L",
    "-h",
    "-?",
    "-help",
    "--help",
    "-version",
    "-buildconf",
    "-formats",
    "-muxers",
    "-demuxers",
    "-devices",
    "-codecs",
    "-decoders",
    "-encoders",
    "-bsfs",
    "-protocols",
    "-filters",
    "-pix_fmts",
    "-layouts",
    "-sample_fmts",
    "-dispositions",
    "-colors",
    "-sources",
    "-sinks",
    "-hwaccels",
    "-report",
    "-print_graphs_file",
    "-vstats",
    "-vstats_file",
    "-sdp_file",
];

const FLAG_ONLY_ADVANCE_OPTIONS: &[&str] = &[
    "-an",
    "-vn",
    "-sn",
    "-dn",
    "-shortest",
    "-bitexact",
    "-copyinkf",
    "-autorotate",
    "-autoscale",
    "-stats",
    "-nostats",
    "-qphist",
    "-psnr",
    "-re",
];

/// 解析高级参数文本：支持单/双引号和反斜杠转义，不展开变量，不经 shell。
pub fn parse_advance(raw: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut has_token = false;
    for ch in raw.chars() {
        if escaped {
            current.push(ch);
            has_token = true;
            escaped = false;
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                current.push(ch);
            }
            has_token = true;
            continue;
        }
        if in_double {
            match ch {
                '"' => in_double = false,
                '\\' => escaped = true,
                _ => current.push(ch),
            }
            has_token = true;
            continue;
        }
        match ch {
            '\\' => {
                escaped = true;
                has_token = true;
            }
            '\'' => {
                in_single = true;
                has_token = true;
            }
            '"' => {
                in_double = true;
                has_token = true;
            }
            c if c.is_whitespace() => {
                if has_token {
                    args.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if escaped {
        return Err("高级参数末尾有未完成的转义".into());
    }
    if in_single || in_double {
        return Err("高级参数引号未闭合".into());
    }
    if has_token {
        args.push(current);
    }
    validate_advance_args(&args)?;
    Ok(args)
}

fn validate_advance_args(args: &[String]) -> Result<(), String> {
    for (index, arg) in args.iter().enumerate() {
        if FORBIDDEN_ADVANCE_OPTIONS.contains(&arg.as_str())
            || arg == "-dump_attachment"
            || arg.starts_with("-dump_attachment:")
        {
            return Err(format!("高级参数不允许使用 {arg}"));
        }
        if arg.starts_with('-') {
            continue;
        }
        let previous_is_option = index > 0 && args[index - 1].starts_with('-');
        let previous_is_flag =
            index > 0 && FLAG_ONLY_ADVANCE_OPTIONS.contains(&args[index - 1].as_str());
        if index == 0 || !previous_is_option || previous_is_flag {
            return Err(format!("高级参数不能包含额外输出文件: {arg}"));
        }
    }
    Ok(())
}
