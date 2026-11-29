//! Full VT100 / xterm-256color / 24-bit TrueColor terminal emulator and screen grid.

use std::collections::VecDeque;

use crate::theme::TermColor;

/// Default maximum scrollback line history retained by [`TerminalEmulator`].
pub const DEFAULT_MAX_SCROLLBACK: usize = 3000;

/// Character style attributes for a single terminal cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellStyle {
    pub fg: TermColor,
    pub bg: TermColor,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
}

impl Default for CellStyle {
    fn default() -> Self {
        Self {
            fg: TermColor::DefaultFg,
            bg: TermColor::DefaultBg,
            bold: false,
            dim: false,
            italic: false,
            underline: false,
            inverse: false,
        }
    }
}

/// A single character + style cell in the terminal grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermCell {
    pub ch: char,
    pub style: CellStyle,
}

impl Default for TermCell {
    fn default() -> Self {
        Self {
            ch: ' ',
            style: CellStyle::default(),
        }
    }
}

/// Coalesced styled text run within a rendered terminal row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalSpanRun {
    pub text: String,
    pub style: CellStyle,
    pub is_cursor: bool,
}

/// Snapshot of a terminal's visible viewport ready for fast DOM rendering.
#[derive(Debug, Clone)]
pub struct TerminalSnapshot {
    pub cols: usize,
    pub rows: usize,
    pub lines: Vec<Vec<TerminalSpanRun>>,
    pub cursor_row: usize,
    pub cursor_col: usize,
    pub cursor_visible: bool,
    pub title: Option<String>,
    pub scroll_offset: usize,
    pub max_scroll: usize,
    pub alive: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParserState {
    Ground,
    Escape,
    EscapeIntermediate,
    CsiParam,
    OscString,
    OscEsc,
}

/// Full VT100 / xterm-256color / 24-bit TrueColor terminal state machine + screen grid.
pub struct TerminalEmulator {
    pub(crate) cols: usize,
    pub(crate) rows: usize,
    max_scrollback: usize,
    grid: Vec<Vec<TermCell>>,
    scrollback: VecDeque<Vec<TermCell>>,
    alt_grid: Option<Vec<Vec<TermCell>>>,
    alt_saved_cursor: (usize, usize),
    cursor_row: usize,
    cursor_col: usize,
    pending_wrap: bool,
    saved_cursor: (usize, usize, CellStyle),
    scroll_top: usize,
    scroll_bottom: usize,
    cur_style: CellStyle,
    cursor_visible: bool,
    app_cursor_keys: bool,
    bracketed_paste: bool,
    title: Option<String>,
    scroll_offset: usize,
    state: ParserState,
    csi_buf: String,
    osc_buf: String,
    utf8_buf: Vec<u8>,
}

impl TerminalEmulator {
    /// Creates a new terminal screen grid with default 3,000-line scrollback capacity.
    pub fn new(cols: usize, rows: usize) -> Self {
        Self::with_scrollback(cols, rows, DEFAULT_MAX_SCROLLBACK)
    }

    /// Creates a new terminal screen grid with custom scrollback line capacity.
    pub fn with_scrollback(cols: usize, rows: usize, max_scrollback: usize) -> Self {
        let cols = cols.max(20);
        let rows = rows.max(4);
        let grid = vec![vec![TermCell::default(); cols]; rows];
        Self {
            cols,
            rows,
            max_scrollback,
            grid,
            scrollback: VecDeque::with_capacity(max_scrollback.min(256)),
            alt_grid: None,
            alt_saved_cursor: (0, 0),
            cursor_row: 0,
            cursor_col: 0,
            pending_wrap: false,
            saved_cursor: (0, 0, CellStyle::default()),
            scroll_top: 0,
            scroll_bottom: rows - 1,
            cur_style: CellStyle::default(),
            cursor_visible: true,
            app_cursor_keys: false,
            bracketed_paste: false,
            title: None,
            scroll_offset: 0,
            state: ParserState::Ground,
            csi_buf: String::with_capacity(32),
            osc_buf: String::with_capacity(64),
            utf8_buf: Vec::with_capacity(4),
        }
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn app_cursor_keys(&self) -> bool {
        self.app_cursor_keys
    }

    pub fn bracketed_paste(&self) -> bool {
        self.bracketed_paste
    }

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub fn clear_scrollback_and_screen(&mut self) {
        self.scrollback.clear();
        self.scroll_offset = 0;
        let blank = TermCell::default();
        for row in &mut self.grid {
            row.fill(blank);
        }
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.pending_wrap = false;
    }

    pub fn scroll_lines(&mut self, delta: isize) {
        if self.alt_grid.is_some() {
            return;
        }
        let max_s = self.scrollback.len();
        if delta > 0 {
            self.scroll_offset = (self.scroll_offset + delta as usize).min(max_s);
        } else {
            self.scroll_offset = self.scroll_offset.saturating_sub(delta.unsigned_abs());
        }
    }

    pub fn scroll_to_bottom(&mut self) {
        self.scroll_offset = 0;
    }

    pub fn resize(&mut self, new_cols: usize, new_rows: usize) {
        let new_cols = new_cols.max(20);
        let new_rows = new_rows.max(4);
        if new_cols == self.cols && new_rows == self.rows {
            return;
        }
        for row in &mut self.grid {
            row.resize(new_cols, TermCell::default());
        }
        if new_rows > self.rows {
            let extra = new_rows - self.rows;
            // Pull back recent scrollback lines when growing height in main screen.
            if self.alt_grid.is_none() {
                for _ in 0..extra {
                    if let Some(mut line) = self.scrollback.pop_back() {
                        line.resize(new_cols, TermCell::default());
                        self.grid.insert(0, line);
                        self.cursor_row = (self.cursor_row + 1).min(new_rows - 1);
                    } else {
                        self.grid.push(vec![TermCell::default(); new_cols]);
                    }
                }
            } else {
                for _ in 0..extra {
                    self.grid.push(vec![TermCell::default(); new_cols]);
                }
            }
        } else if new_rows < self.rows {
            let excess = self.rows - new_rows;
            if self.alt_grid.is_none() {
                for _ in 0..excess {
                    if self.cursor_row > 0 && self.grid.len() > new_rows {
                        let top = self.grid.remove(0);
                        self.push_scrollback(top);
                        self.cursor_row = self.cursor_row.saturating_sub(1);
                    } else {
                        self.grid.pop();
                    }
                }
            } else {
                self.grid.truncate(new_rows);
            }
        }
        self.grid
            .resize(new_rows, vec![TermCell::default(); new_cols]);
        self.cols = new_cols;
        self.rows = new_rows;
        self.cursor_row = self.cursor_row.min(new_rows - 1);
        self.cursor_col = self.cursor_col.min(new_cols - 1);
        self.scroll_top = 0;
        self.scroll_bottom = new_rows - 1;
        self.pending_wrap = false;
        self.scroll_offset = self.scroll_offset.min(self.scrollback.len());
    }

    /// Feeds raw bytes from the PTY into the emulator; returns optional response bytes (e.g. DSR/DA).
    pub fn process_bytes(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut replies = Vec::new();
        for &b in bytes {
            self.process_byte(b, &mut replies);
        }
        replies
    }

    fn process_byte(&mut self, b: u8, replies: &mut Vec<u8>) {
        // Complete any in-flight multi-byte UTF-8 sequence when in Ground state.
        if self.state == ParserState::Ground && !self.utf8_buf.is_empty() {
            if (b & 0xC0) == 0x80 {
                self.utf8_buf.push(b);
                if let Ok(s) = std::str::from_utf8(&self.utf8_buf) {
                    let chars: Vec<char> = s.chars().collect();
                    self.utf8_buf.clear();
                    for ch in chars {
                        self.put_char(ch);
                    }
                } else if self.utf8_buf.len() >= 4 {
                    self.utf8_buf.clear();
                }
                return;
            } else {
                self.utf8_buf.clear();
            }
        }

        match self.state {
            ParserState::Ground => match b {
                0x1b => {
                    self.state = ParserState::Escape;
                }
                b'\r' => {
                    self.cursor_col = 0;
                    self.pending_wrap = false;
                }
                b'\n' | 0x0b | 0x0c => {
                    self.line_feed();
                }
                0x08 => {
                    self.pending_wrap = false;
                    self.cursor_col = self.cursor_col.saturating_sub(1);
                }
                b'\t' => {
                    self.pending_wrap = false;
                    let next_tab = ((self.cursor_col / 8) + 1) * 8;
                    self.cursor_col = next_tab.min(self.cols - 1);
                }
                0x07 | 0x00 | 0x0e | 0x0f => {}
                0x20..=0x7e => {
                    self.put_char(b as char);
                }
                0xC0..=0xF7 => {
                    self.utf8_buf.clear();
                    self.utf8_buf.push(b);
                }
                _ => {}
            },
            ParserState::Escape => match b {
                b'[' => {
                    self.csi_buf.clear();
                    self.state = ParserState::CsiParam;
                }
                b']' => {
                    self.osc_buf.clear();
                    self.state = ParserState::OscString;
                }
                b'7' => {
                    self.saved_cursor = (self.cursor_row, self.cursor_col, self.cur_style);
                    self.state = ParserState::Ground;
                }
                b'8' => {
                    let (r, c, st) = self.saved_cursor;
                    self.cursor_row = r.min(self.rows - 1);
                    self.cursor_col = c.min(self.cols - 1);
                    self.cur_style = st;
                    self.pending_wrap = false;
                    self.state = ParserState::Ground;
                }
                b'D' => {
                    self.line_feed();
                    self.state = ParserState::Ground;
                }
                b'E' => {
                    self.cursor_col = 0;
                    self.line_feed();
                    self.state = ParserState::Ground;
                }
                b'M' => {
                    self.reverse_index();
                    self.state = ParserState::Ground;
                }
                b'c' => {
                    self.clear_scrollback_and_screen();
                    self.cur_style = CellStyle::default();
                    self.state = ParserState::Ground;
                }
                b'(' | b')' | b'*' | b'+' | b'#' => {
                    self.state = ParserState::EscapeIntermediate;
                }
                b'=' | b'>' | b'\\' => {
                    self.state = ParserState::Ground;
                }
                _ => {
                    self.state = ParserState::Ground;
                }
            },
            ParserState::EscapeIntermediate => {
                self.state = ParserState::Ground;
            }
            ParserState::CsiParam => {
                if (0x40..=0x7e).contains(&b) {
                    let final_ch = b as char;
                    let params = std::mem::take(&mut self.csi_buf);
                    self.state = ParserState::Ground;
                    self.execute_csi(&params, final_ch, replies);
                } else if b == 0x1b {
                    self.csi_buf.clear();
                    self.state = ParserState::Escape;
                } else if b == 0x08 {
                    self.cursor_col = self.cursor_col.saturating_sub(1);
                } else if b == b'\r' {
                    self.cursor_col = 0;
                } else if b == b'\n' {
                    self.line_feed();
                } else if self.csi_buf.len() < 128 {
                    self.csi_buf.push(b as char);
                }
            }
            ParserState::OscString => match b {
                0x07 => {
                    let osc = std::mem::take(&mut self.osc_buf);
                    self.state = ParserState::Ground;
                    self.execute_osc(&osc);
                }
                0x1b => {
                    self.state = ParserState::OscEsc;
                }
                _ => {
                    if self.osc_buf.len() < 512 {
                        self.osc_buf.push(b as char);
                    }
                }
            },
            ParserState::OscEsc => {
                let osc = std::mem::take(&mut self.osc_buf);
                self.state = ParserState::Ground;
                if b == b'\\' {
                    self.execute_osc(&osc);
                }
            }
        }
    }

    fn put_char(&mut self, ch: char) {
        if self.pending_wrap {
            self.cursor_col = 0;
            self.line_feed();
            self.pending_wrap = false;
        }
        if self.cursor_row < self.rows && self.cursor_col < self.cols {
            self.grid[self.cursor_row][self.cursor_col] = TermCell {
                ch,
                style: self.cur_style,
            };
        }
        if self.cursor_col + 1 >= self.cols {
            self.pending_wrap = true;
        } else {
            self.cursor_col += 1;
        }
    }

    fn push_scrollback(&mut self, line: Vec<TermCell>) {
        if self.max_scrollback == 0 {
            return;
        }
        if self.scrollback.len() >= self.max_scrollback {
            self.scrollback.pop_front();
        }
        self.scrollback.push_back(line);
        if self.scroll_offset > 0 {
            self.scroll_offset = (self.scroll_offset + 1).min(self.scrollback.len());
        }
    }

    fn line_feed(&mut self) {
        self.pending_wrap = false;
        if self.cursor_row == self.scroll_bottom {
            self.scroll_region_up(1);
        } else if self.cursor_row + 1 < self.rows {
            self.cursor_row += 1;
        }
    }

    fn reverse_index(&mut self) {
        self.pending_wrap = false;
        if self.cursor_row == self.scroll_top {
            self.scroll_region_down(1);
        } else {
            self.cursor_row = self.cursor_row.saturating_sub(1);
        }
    }

    fn scroll_region_up(&mut self, count: usize) {
        let top = self.scroll_top.min(self.rows - 1);
        let bottom = self.scroll_bottom.min(self.rows - 1);
        if top > bottom {
            return;
        }
        let n = count.min(bottom - top + 1);
        for _ in 0..n {
            let removed = self.grid.remove(top);
            if top == 0 && bottom == self.rows - 1 && self.alt_grid.is_none() {
                self.push_scrollback(removed);
            }
            self.grid.insert(bottom, vec![TermCell::default(); self.cols]);
        }
    }

    fn scroll_region_down(&mut self, count: usize) {
        let top = self.scroll_top.min(self.rows - 1);
        let bottom = self.scroll_bottom.min(self.rows - 1);
        if top > bottom {
            return;
        }
        let n = count.min(bottom - top + 1);
        for _ in 0..n {
            self.grid.remove(bottom);
            self.grid.insert(top, vec![TermCell::default(); self.cols]);
        }
    }

    fn parse_csi_nums(s: &str) -> Vec<usize> {
        if s.is_empty() {
            return Vec::new();
        }
        s.split(';')
            .map(|p| p.parse::<usize>().unwrap_or(0))
            .collect()
    }

    fn execute_csi(&mut self, raw_params: &str, final_ch: char, replies: &mut Vec<u8>) {
        let is_private = raw_params.starts_with('?');
        let cleaned = raw_params.trim_start_matches(['?', '>', '!', '=']);
        let nums = Self::parse_csi_nums(cleaned);
        let p0 = |default: usize| nums.first().copied().filter(|&v| v > 0).unwrap_or(default);
        let p_raw = |idx: usize| nums.get(idx).copied().unwrap_or(0);

        match final_ch {
            'A' => {
                self.pending_wrap = false;
                self.cursor_row = self.cursor_row.saturating_sub(p0(1)).max(self.scroll_top);
            }
            'B' | 'e' => {
                self.pending_wrap = false;
                self.cursor_row = (self.cursor_row + p0(1)).min(self.scroll_bottom);
            }
            'C' | 'a' => {
                self.pending_wrap = false;
                self.cursor_col = (self.cursor_col + p0(1)).min(self.cols - 1);
            }
            'D' => {
                self.pending_wrap = false;
                self.cursor_col = self.cursor_col.saturating_sub(p0(1));
            }
            'E' => {
                self.pending_wrap = false;
                self.cursor_row = (self.cursor_row + p0(1)).min(self.rows - 1);
                self.cursor_col = 0;
            }
            'F' => {
                self.pending_wrap = false;
                self.cursor_row = self.cursor_row.saturating_sub(p0(1));
                self.cursor_col = 0;
            }
            'G' | '`' => {
                self.pending_wrap = false;
                self.cursor_col = p0(1).saturating_sub(1).min(self.cols - 1);
            }
            'd' => {
                self.pending_wrap = false;
                self.cursor_row = p0(1).saturating_sub(1).min(self.rows - 1);
            }
            'H' | 'f' => {
                self.pending_wrap = false;
                let row = nums.first().copied().filter(|&v| v > 0).unwrap_or(1) - 1;
                let col = nums.get(1).copied().filter(|&v| v > 0).unwrap_or(1) - 1;
                self.cursor_row = row.min(self.rows - 1);
                self.cursor_col = col.min(self.cols - 1);
            }
            'J' => {
                let blank = TermCell {
                    ch: ' ',
                    style: CellStyle {
                        bg: self.cur_style.bg,
                        ..CellStyle::default()
                    },
                };
                match p_raw(0) {
                    0 => {
                        for c in self.cursor_col..self.cols {
                            self.grid[self.cursor_row][c] = blank;
                        }
                        for r in (self.cursor_row + 1)..self.rows {
                            self.grid[r].fill(blank);
                        }
                    }
                    1 => {
                        for r in 0..self.cursor_row {
                            self.grid[r].fill(blank);
                        }
                        for c in 0..=self.cursor_col.min(self.cols - 1) {
                            self.grid[self.cursor_row][c] = blank;
                        }
                    }
                    2 => {
                        for r in 0..self.rows {
                            self.grid[r].fill(blank);
                        }
                    }
                    3 => {
                        self.scrollback.clear();
                        self.scroll_offset = 0;
                        for r in 0..self.rows {
                            self.grid[r].fill(blank);
                        }
                    }
                    _ => {}
                }
            }
            'K' => {
                let blank = TermCell {
                    ch: ' ',
                    style: CellStyle {
                        bg: self.cur_style.bg,
                        ..CellStyle::default()
                    },
                };
                let row = &mut self.grid[self.cursor_row];
                match p_raw(0) {
                    0 => {
                        for cell in row.iter_mut().skip(self.cursor_col) {
                            *cell = blank;
                        }
                    }
                    1 => {
                        let end = (self.cursor_col + 1).min(self.cols);
                        for cell in row.iter_mut().take(end) {
                            *cell = blank;
                        }
                    }
                    2 => row.fill(blank),
                    _ => {}
                }
            }
            'L' => {
                let n = p0(1);
                if self.cursor_row >= self.scroll_top && self.cursor_row <= self.scroll_bottom {
                    for _ in 0..n.min(self.scroll_bottom - self.cursor_row + 1) {
                        self.grid.remove(self.scroll_bottom);
                        self.grid
                            .insert(self.cursor_row, vec![TermCell::default(); self.cols]);
                    }
                }
            }
            'M' => {
                let n = p0(1);
                if self.cursor_row >= self.scroll_top && self.cursor_row <= self.scroll_bottom {
                    for _ in 0..n.min(self.scroll_bottom - self.cursor_row + 1) {
                        self.grid.remove(self.cursor_row);
                        self.grid
                            .insert(self.scroll_bottom, vec![TermCell::default(); self.cols]);
                    }
                }
            }
            '@' => {
                let n = p0(1).min(self.cols.saturating_sub(self.cursor_col));
                let row = &mut self.grid[self.cursor_row];
                for _ in 0..n {
                    row.pop();
                    row.insert(self.cursor_col, TermCell::default());
                }
            }
            'P' => {
                let n = p0(1).min(self.cols.saturating_sub(self.cursor_col));
                let row = &mut self.grid[self.cursor_row];
                for _ in 0..n {
                    row.remove(self.cursor_col);
                    row.push(TermCell::default());
                }
            }
            'X' => {
                let n = p0(1);
                let end = (self.cursor_col + n).min(self.cols);
                for c in self.cursor_col..end {
                    self.grid[self.cursor_row][c] = TermCell::default();
                }
            }
            'S' => self.scroll_region_up(p0(1)),
            'T' => self.scroll_region_down(p0(1)),
            'r' => {
                let top = nums.first().copied().filter(|&v| v > 0).unwrap_or(1) - 1;
                let bottom = nums
                    .get(1)
                    .copied()
                    .filter(|&v| v > 0)
                    .unwrap_or(self.rows)
                    - 1;
                if top < bottom && bottom < self.rows {
                    self.scroll_top = top;
                    self.scroll_bottom = bottom;
                } else {
                    self.scroll_top = 0;
                    self.scroll_bottom = self.rows - 1;
                }
                self.cursor_row = 0;
                self.cursor_col = 0;
                self.pending_wrap = false;
            }
            's' if !is_private => {
                self.saved_cursor = (self.cursor_row, self.cursor_col, self.cur_style);
            }
            'u' if !is_private => {
                let (r, c, st) = self.saved_cursor;
                self.cursor_row = r.min(self.rows - 1);
                self.cursor_col = c.min(self.cols - 1);
                self.cur_style = st;
                self.pending_wrap = false;
            }
            'm' => self.apply_sgr(&nums),
            'h' | 'l' if is_private => {
                let enable = final_ch == 'h';
                for &mode in &nums {
                    match mode {
                        1 => self.app_cursor_keys = enable,
                        25 => self.cursor_visible = enable,
                        47 | 1047 | 1049 => {
                            if enable {
                                if self.alt_grid.is_none() {
                                    let prev = std::mem::replace(
                                        &mut self.grid,
                                        vec![vec![TermCell::default(); self.cols]; self.rows],
                                    );
                                    self.alt_grid = Some(prev);
                                    self.alt_saved_cursor = (self.cursor_row, self.cursor_col);
                                    self.cursor_row = 0;
                                    self.cursor_col = 0;
                                    self.scroll_offset = 0;
                                }
                            } else if let Some(prev) = self.alt_grid.take() {
                                self.grid = prev;
                                let (r, c) = self.alt_saved_cursor;
                                self.cursor_row = r.min(self.rows - 1);
                                self.cursor_col = c.min(self.cols - 1);
                            }
                        }
                        2004 => self.bracketed_paste = enable,
                        _ => {}
                    }
                }
            }
            'n' => {
                if p_raw(0) == 6 {
                    // Device Status Report: cursor position (1-based)
                    let resp = format!("\x1b[{};{}R", self.cursor_row + 1, self.cursor_col + 1);
                    replies.extend_from_slice(resp.as_bytes());
                } else if p_raw(0) == 5 {
                    replies.extend_from_slice(b"\x1b[0n");
                }
            }
            'c' if !is_private => {
                // Primary Device Attributes: VT220 with ANSI color
                replies.extend_from_slice(b"\x1b[?62;1;2;6;9;15;22c");
            }
            _ => {}
        }
    }

    fn apply_sgr(&mut self, nums: &[usize]) {
        if nums.is_empty() {
            self.cur_style = CellStyle::default();
            return;
        }
        let mut i = 0;
        while i < nums.len() {
            match nums[i] {
                0 => self.cur_style = CellStyle::default(),
                1 => self.cur_style.bold = true,
                2 => self.cur_style.dim = true,
                3 => self.cur_style.italic = true,
                4 => self.cur_style.underline = true,
                7 => self.cur_style.inverse = true,
                21 | 22 => {
                    self.cur_style.bold = false;
                    self.cur_style.dim = false;
                }
                23 => self.cur_style.italic = false,
                24 => self.cur_style.underline = false,
                27 => self.cur_style.inverse = false,
                30..=37 => self.cur_style.fg = TermColor::Indexed((nums[i] - 30) as u8),
                38 => {
                    if nums.get(i + 1) == Some(&5) {
                        if let Some(&c) = nums.get(i + 2) {
                            self.cur_style.fg = TermColor::Indexed((c & 0xff) as u8);
                        }
                        i += 2;
                    } else if nums.get(i + 1) == Some(&2) && i + 4 < nums.len() {
                        self.cur_style.fg = TermColor::Rgb(
                            (nums[i + 2] & 0xff) as u8,
                            (nums[i + 3] & 0xff) as u8,
                            (nums[i + 4] & 0xff) as u8,
                        );
                        i += 4;
                    }
                }
                39 => self.cur_style.fg = TermColor::DefaultFg,
                40..=47 => self.cur_style.bg = TermColor::Indexed((nums[i] - 40) as u8),
                48 => {
                    if nums.get(i + 1) == Some(&5) {
                        if let Some(&c) = nums.get(i + 2) {
                            self.cur_style.bg = TermColor::Indexed((c & 0xff) as u8);
                        }
                        i += 2;
                    } else if nums.get(i + 1) == Some(&2) && i + 4 < nums.len() {
                        self.cur_style.bg = TermColor::Rgb(
                            (nums[i + 2] & 0xff) as u8,
                            (nums[i + 3] & 0xff) as u8,
                            (nums[i + 4] & 0xff) as u8,
                        );
                        i += 4;
                    }
                }
                49 => self.cur_style.bg = TermColor::DefaultBg,
                90..=97 => self.cur_style.fg = TermColor::Indexed((nums[i] - 90 + 8) as u8),
                100..=107 => self.cur_style.bg = TermColor::Indexed((nums[i] - 100 + 8) as u8),
                _ => {}
            }
            i += 1;
        }
    }

    fn execute_osc(&mut self, osc: &str) {
        if let Some((code, payload)) = osc.split_once(';') {
            match code.trim() {
                "0" | "2" => {
                    let trimmed = payload.trim();
                    if !trimmed.is_empty() {
                        self.title = Some(trimmed.to_string());
                    }
                }
                _ => {}
            }
        }
    }

    /// Produces coalesced styled runs for every visible row plus cursor metadata.
    pub fn snapshot(&self, alive: bool) -> TerminalSnapshot {
        let sb_len = self.scrollback.len();
        let total = sb_len + self.rows;
        let view_end = total.saturating_sub(self.scroll_offset);
        let view_start = view_end.saturating_sub(self.rows);
        let live_cursor_abs = sb_len + self.cursor_row;

        let mut lines = Vec::with_capacity(self.rows);
        for abs_row in view_start..view_end {
            let row_cells: &[TermCell] = if abs_row < sb_len {
                &self.scrollback[abs_row]
            } else {
                &self.grid[abs_row - sb_len]
            };

            let has_cursor = self.scroll_offset == 0
                && self.cursor_visible
                && abs_row == live_cursor_abs
                && alive;
            let cursor_col = self.cursor_col.min(self.cols.saturating_sub(1));

            // Find trimmed trailing width (preserving up to cursor_col and styled backgrounds).
            let mut last_used = 0usize;
            for (c_idx, cell) in row_cells.iter().enumerate() {
                if cell.ch != ' '
                    || cell.style.bg != TermColor::DefaultBg
                    || cell.style.inverse
                    || cell.style.underline
                {
                    last_used = c_idx + 1;
                }
            }
            if has_cursor {
                last_used = last_used.max(cursor_col + 1);
            }
            last_used = last_used.min(row_cells.len());

            let mut runs: Vec<TerminalSpanRun> = Vec::new();
            for (c_idx, cell) in row_cells.iter().take(last_used).enumerate() {
                let is_cur = has_cursor && c_idx == cursor_col;
                if let Some(last) = runs.last_mut() {
                    if !is_cur && !last.is_cursor && last.style == cell.style {
                        last.text.push(cell.ch);
                        continue;
                    }
                }
                let mut s = String::with_capacity(if is_cur { 4 } else { 16 });
                s.push(cell.ch);
                runs.push(TerminalSpanRun {
                    text: s,
                    style: cell.style,
                    is_cursor: is_cur,
                });
            }
            lines.push(runs);
        }

        TerminalSnapshot {
            cols: self.cols,
            rows: self.rows,
            lines,
            cursor_row: self.cursor_row,
            cursor_col: self.cursor_col,
            cursor_visible: self.cursor_visible && self.scroll_offset == 0 && alive,
            title: self.title.clone(),
            scroll_offset: self.scroll_offset,
            max_scroll: sb_len,
            alive,
        }
    }

    /// Plain text dump of visible screen lines (useful for clipboard copy and assertions).
    pub fn visible_plain_text(&self) -> String {
        self.grid
            .iter()
            .map(|r| {
                let s: String = r.iter().map(|c| c.ch).collect();
                s.trim_end().to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}
