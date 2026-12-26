use std::error::Error;

fn print_help() {
    println!(
        "otter {}\n\n用法:\n  otter          启动桌面 GUI（默认）\n  otter --gui    启动桌面 GUI\n  otter --tui    启动终端 TUI\n  otter --help   显示帮助\n  otter --version 显示版本\n\n数据文件: {}（SQLite / SeaORM）",
        env!("CARGO_PKG_VERSION"),
        otter_core::store::default_data_dir()
            .join(otter_core::DB_FILE)
            .display()
    );
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("--gui") | Some("gui") => {
            otter_gui::run().map_err(|error| Box::new(error) as Box<dyn Error>)
        }
        Some("--tui") | Some("tui") => otter_tui::run(),
        Some("--help") | Some("-h") => {
            print_help();
            Ok(())
        }
        Some("--version") | Some("-V") => {
            println!("otter {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some(other) => {
            eprintln!("未知参数: {other}\n");
            print_help();
            std::process::exit(2);
        }
    }
}
