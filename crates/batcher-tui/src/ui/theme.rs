use ratatui::Frame;
use ratatui::style::Color;

pub const ACCENT: Color = Color::Rgb(96, 165, 250);
pub const ACCENT_DIM: Color = Color::Rgb(59, 130, 246);
pub const BORDER: Color = Color::Rgb(62, 66, 78);
pub const BORDER_FOCUS: Color = Color::Rgb(96, 165, 250);
pub const MUTED: Color = Color::Rgb(130, 137, 152);
pub const FAINT: Color = Color::Rgb(88, 94, 108);
pub const TEXT: Color = Color::Rgb(226, 232, 240);
pub const SELECT_BG: Color = Color::Rgb(38, 44, 58);
pub const OK: Color = Color::Rgb(74, 222, 128);
pub const WARN: Color = Color::Rgb(251, 191, 36);
pub const ERR: Color = Color::Rgb(248, 113, 113);
pub const RUN: Color = Color::Rgb(96, 165, 250);
pub const IDLE: Color = Color::Rgb(130, 137, 152);
pub const CMD: Color = Color::Rgb(192, 132, 252);
pub const BAR_BG: Color = Color::Rgb(46, 50, 62);
pub const STATUS_BG: Color = Color::Rgb(24, 26, 32);
pub(super) fn apply_palette(frame: &mut Frame, theme: usize) {
    if theme == 0 {
        return;
    }
    let recolor = |color: Color, background: bool| {
        if theme == 3 {
            return match color {
                ACCENT | ACCENT_DIM => Color::Rgb(27, 82, 168),
                TEXT => Color::Rgb(28, 37, 53),
                MUTED | FAINT | BORDER => Color::Rgb(86, 97, 116),
                SELECT_BG | BAR_BG => Color::Rgb(218, 229, 247),
                STATUS_BG => Color::Rgb(229, 236, 246),
                OK => Color::Rgb(22, 110, 61),
                WARN => Color::Rgb(136, 80, 9),
                ERR => Color::Rgb(179, 37, 59),
                CMD => Color::Rgb(93, 45, 169),
                Color::Black if !background => Color::White,
                Color::Reset if background => Color::Rgb(249, 251, 254),
                _ => color,
            };
        }
        match (theme, color) {
            (1, ACCENT | ACCENT_DIM) => Color::Rgb(79, 211, 162),
            (2, ACCENT | ACCENT_DIM) => Color::Rgb(181, 149, 247),
            (4, ACCENT | ACCENT_DIM) => Color::Rgb(252, 151, 83),
            (5, ACCENT | ACCENT_DIM) => Color::Rgb(192, 201, 215),
            (1 | 2, SELECT_BG) => {
                if theme == 1 {
                    Color::Rgb(35, 65, 58)
                } else {
                    Color::Rgb(57, 45, 81)
                }
            }
            _ => color,
        }
    };
    for cell in &mut frame.buffer_mut().content {
        cell.fg = recolor(cell.fg, false);
        cell.bg = recolor(cell.bg, true);
    }
}
