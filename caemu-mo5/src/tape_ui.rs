use crate::cassette::{CassetteState, TapeFormat, TransportState};
use crate::gate_array::{SCREEN_HEIGHT, SCREEN_WIDTH};

use sdl2::pixels::Color;
use sdl2::rect::{Point, Rect};
use sdl2::render::{Canvas, Texture, TextureCreator};
use sdl2::rwops::RWops;
use sdl2::surface::Surface;
use sdl2::video::{Window, WindowContext};
use std::cell::RefCell;

pub const TAPE_PANEL_WIDTH: u32 = 400;
pub const TAPE_COLLAPSED_WIDTH: u32 = 24;
const PHOTO_REF_W: f32 = 725.0;
const PHOTO_REF_H: f32 = 405.0;
const TAPE_READER_BMP: &[u8] = include_bytes!("../assets/mo5_tape_reader.bmp");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TapeButton {
    Rec,
    Play,
    Rew,
    Ff,
    StopEject,
    Pause,
}

impl TapeButton {
    pub const ALL: [TapeButton; 6] = [
        TapeButton::Rec,
        TapeButton::Play,
        TapeButton::Rew,
        TapeButton::Ff,
        TapeButton::StopEject,
        TapeButton::Pause,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TapeButton::Rec => "REC",
            TapeButton::Play => "PLAY",
            TapeButton::Rew => "REW",
            TapeButton::Ff => "FF",
            TapeButton::StopEject => "STOP/EJECT",
            TapeButton::Pause => "PAUSE",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            TapeButton::Rec => "Record PA6 output onto tape",
            TapeButton::Play => "Play tape (F5)",
            TapeButton::Rew => "Rewind tape (F7)",
            TapeButton::Ff => "Fast-forward tape (F8)",
            TapeButton::StopEject => "Stop or Eject/Insert Blank (F6)",
            TapeButton::Pause => "Pause/Resume transport (F9)",
        }
    }

    /// Four clockwise corner points in cropped 725x405 reference pixel space.
    fn ref_quad(self) -> [(f32, f32); 4] {
        match self {
            TapeButton::Rec => [(347.0, 224.0), (393.0, 210.0), (424.0, 240.0), (377.0, 256.0)],
            TapeButton::Play => [(395.0, 209.0), (441.0, 194.0), (472.0, 224.0), (426.0, 240.0)],
            TapeButton::Rew => [(443.0, 193.0), (487.0, 179.0), (519.0, 209.0), (474.0, 224.0)],
            TapeButton::Ff => [(489.0, 178.0), (532.0, 165.0), (563.0, 195.0), (521.0, 208.0)],
            TapeButton::StopEject => {
                [(534.0, 164.0), (576.0, 151.0), (608.0, 181.0), (565.0, 194.0)]
            }
            TapeButton::Pause => [(578.0, 150.0), (622.0, 138.0), (652.0, 168.0), (610.0, 180.0)],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TapeChip {
    Turbo,
    Audio,
    RewZero,
    EjectNew,
    SaveK7,
    BoardView,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScopeMode {
    MfmFlux,
    AudioWave,
}

impl ScopeMode {
    pub fn next(self) -> Self {
        match self {
            ScopeMode::MfmFlux => ScopeMode::AudioWave,
            ScopeMode::AudioWave => ScopeMode::MfmFlux,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct UiLayout {
    pub collapsed: bool,
    pub screen_rect: Rect,
    pub panel_rect: Option<Rect>,
    pub toggle_rect: Option<Rect>,
    pub photo_rect: Option<Rect>,
    pub seek_bar_rect: Option<Rect>,
    pub chips: [(TapeChip, Rect); 6],
    pub scope_rect: Option<Rect>,
}

impl UiLayout {
    pub fn compute(win_w: u32, win_h: u32, show_tape_ui: bool, collapsed: bool) -> Self {
        let win_w_i = win_w.max(320) as i32;
        let win_h_i = win_h.max(240) as i32;

        if !show_tape_ui {
            let screen_rect = fit_aspect_rect(0, 0, win_w_i, win_h_i, SCREEN_WIDTH, SCREEN_HEIGHT);
            return Self {
                collapsed: false,
                screen_rect,
                panel_rect: None,
                toggle_rect: None,
                photo_rect: None,
                seek_bar_rect: None,
                chips: empty_chips(),
                scope_rect: None,
            };
        }

        if collapsed {
            let panel_w = TAPE_COLLAPSED_WIDTH as i32;
            let left_w = (win_w_i - panel_w).max(160);
            let screen_rect = fit_aspect_rect(0, 0, left_w, win_h_i, SCREEN_WIDTH, SCREEN_HEIGHT);
            let panel = Rect::new(left_w, 0, panel_w as u32, win_h_i as u32);
            return Self {
                collapsed: true,
                screen_rect,
                panel_rect: Some(panel),
                toggle_rect: Some(panel),
                photo_rect: None,
                seek_bar_rect: None,
                chips: empty_chips(),
                scope_rect: None,
            };
        }

        let panel_w = (TAPE_PANEL_WIDTH as i32).min((win_w_i * 45) / 100).max(280);
        let left_w = (win_w_i - panel_w).max(160);
        let screen_rect = fit_aspect_rect(0, 0, left_w, win_h_i, SCREEN_WIDTH, SCREEN_HEIGHT);

        let panel = Rect::new(left_w, 0, panel_w as u32, win_h_i as u32);
        let toggle_rect = Rect::new(panel.right() - 58, 2, 52, 16);
        let pad = 8i32;
        let inner_w = (panel_w - pad * 2).max(120);
        let photo_h = ((inner_w as f32) * (PHOTO_REF_H / PHOTO_REF_W))
            .round()
            .min((win_h_i as f32) * 0.44) as i32;
        let photo_w = ((photo_h as f32) * (PHOTO_REF_W / PHOTO_REF_H)).round() as i32;
        let photo_x = panel.x() + (panel_w - photo_w) / 2;
        let photo_y = 24;
        let photo_rect = Rect::new(photo_x, photo_y, photo_w.max(10) as u32, photo_h.max(10) as u32);

        let seek_y = photo_rect.bottom() + 90;
        let seek_bar_rect = if seek_y + 20 < win_h_i {
            Some(Rect::new(
                panel.x() + pad + 4,
                seek_y,
                (inner_w - 8).max(40) as u32,
                16,
            ))
        } else {
            None
        };

        let chip_y1 = seek_y + 34;
        let chip_y2 = chip_y1 + 26;
        let chip_w3 = ((inner_w - 16) / 3).max(40);
        let cx = panel.x() + pad + 2;

        let chips = [
            (TapeChip::Turbo, Rect::new(cx, chip_y1, chip_w3 as u32, 22)),
            (
                TapeChip::Audio,
                Rect::new(cx + chip_w3 + 6, chip_y1, chip_w3 as u32, 22),
            ),
            (
                TapeChip::RewZero,
                Rect::new(cx + (chip_w3 + 6) * 2, chip_y1, chip_w3 as u32, 22),
            ),
            (
                TapeChip::EjectNew,
                Rect::new(cx, chip_y2, chip_w3 as u32, 22),
            ),
            (
                TapeChip::SaveK7,
                Rect::new(cx + chip_w3 + 6, chip_y2, chip_w3 as u32, 22),
            ),
            (
                TapeChip::BoardView,
                Rect::new(cx + (chip_w3 + 6) * 2, chip_y2, chip_w3 as u32, 22),
            ),
        ];

        let scope_y = chip_y2 + 22 + 10;
        let scope_h = (win_h_i - scope_y - 46).clamp(0, 168);
        let scope_rect = if scope_h >= 68 {
            Some(Rect::new(
                panel.x() + pad + 2,
                scope_y,
                (inner_w - 4).max(80) as u32,
                scope_h as u32,
            ))
        } else {
            None
        };

        Self {
            collapsed: false,
            screen_rect,
            panel_rect: Some(panel),
            toggle_rect: Some(toggle_rect),
            photo_rect: Some(photo_rect),
            seek_bar_rect,
            chips,
            scope_rect,
        }
    }

    pub fn photo_point(&self, ref_x: f32, ref_y: f32) -> Option<(f32, f32)> {
        let r = self.photo_rect?;
        let x = r.x() as f32 + (ref_x / PHOTO_REF_W) * (r.width() as f32);
        let y = r.y() as f32 + (ref_y / PHOTO_REF_H) * (r.height() as f32);
        Some((x, y))
    }

    pub fn hit_button(&self, px: i32, py: i32) -> Option<TapeButton> {
        let r = self.photo_rect?;
        if px < r.x() || px >= r.right() || py < r.y() || py >= r.bottom() {
            return None;
        }
        let fx = (px - r.x()) as f32;
        let fy = (py - r.y()) as f32;
        let ref_x = fx * PHOTO_REF_W / (r.width() as f32);
        let ref_y = fy * PHOTO_REF_H / (r.height() as f32);
        hit_button_ref(ref_x, ref_y)
    }

    pub fn hit_seek_bar(&self, px: i32, py: i32) -> Option<f32> {
        let r = self.seek_bar_rect?;
        if px >= r.x() && px <= r.right() && py >= r.y() - 4 && py <= r.bottom() + 4 {
            let frac = (px - r.x()) as f32 / (r.width().max(1) as f32);
            return Some(frac.clamp(0.0, 1.0));
        }
        None
    }

    pub fn hit_seek_bar_x_only(&self, px: i32) -> Option<f32> {
        let r = self.seek_bar_rect?;
        let frac = (px - r.x()) as f32 / (r.width().max(1) as f32);
        Some(frac.clamp(0.0, 1.0))
    }

    pub fn hit_chip(&self, px: i32, py: i32) -> Option<TapeChip> {
        for &(chip, rect) in &self.chips {
            if rect.width() > 0 && rect.contains_point(Point::new(px, py)) {
                return Some(chip);
            }
        }
        None
    }

    pub fn hit_toggle(&self, px: i32, py: i32) -> bool {
        self.toggle_rect
            .map(|r| r.contains_point(Point::new(px, py)))
            .unwrap_or(false)
    }

    pub fn hit_scope(&self, px: i32, py: i32) -> bool {
        self.scope_rect
            .map(|r| r.contains_point(Point::new(px, py)))
            .unwrap_or(false)
    }

    pub fn hit_cassette_window(&self, px: i32, py: i32) -> bool {
        let Some(r) = self.photo_rect else {
            return false;
        };
        let ref_x = (px - r.x()) as f32 * PHOTO_REF_W / (r.width() as f32);
        let ref_y = (py - r.y()) as f32 * PHOTO_REF_H / (r.height() as f32);
        let win = [(325.0, 95.0), (432.0, 68.0), (485.0, 102.0), (376.0, 132.0)];
        point_in_convex_quad(ref_x, ref_y, &win)
    }
}

fn empty_chips() -> [(TapeChip, Rect); 6] {
    [
        (TapeChip::Turbo, Rect::new(0, 0, 0, 0)),
        (TapeChip::Audio, Rect::new(0, 0, 0, 0)),
        (TapeChip::RewZero, Rect::new(0, 0, 0, 0)),
        (TapeChip::EjectNew, Rect::new(0, 0, 0, 0)),
        (TapeChip::SaveK7, Rect::new(0, 0, 0, 0)),
        (TapeChip::BoardView, Rect::new(0, 0, 0, 0)),
    ]
}

pub(crate) fn fit_aspect_rect(
    x: i32,
    y: i32,
    avail_w: i32,
    avail_h: i32,
    src_w: usize,
    src_h: usize,
) -> Rect {
    let target_aspect = src_w as f32 / src_h as f32;
    let avail_aspect = avail_w as f32 / avail_h.max(1) as f32;
    let (w, h) = if avail_aspect > target_aspect {
        let h = avail_h;
        let w = ((h as f32) * target_aspect).round() as i32;
        (w, h)
    } else {
        let w = avail_w;
        let h = ((w as f32) / target_aspect).round() as i32;
        (w, h)
    };
    Rect::new(
        x + (avail_w - w) / 2,
        y + (avail_h - h) / 2,
        w.max(1) as u32,
        h.max(1) as u32,
    )
}

pub fn hit_button_ref(ref_x: f32, ref_y: f32) -> Option<TapeButton> {
    TapeButton::ALL
        .iter()
        .copied()
        .find(|b| point_in_convex_quad(ref_x, ref_y, &b.ref_quad()))
}

fn point_in_convex_quad(px: f32, py: f32, quad: &[(f32, f32); 4]) -> bool {
    let mut sign = 0i32;
    for i in 0..4 {
        let (ax, ay) = quad[i];
        let (bx, by) = quad[(i + 1) & 3];
        let cross = (bx - ax) * (py - ay) - (by - ay) * (px - ax);
        if cross.abs() < 1e-4 {
            continue;
        }
        let s = if cross > 0.0 { 1 } else { -1 };
        if sign == 0 {
            sign = s;
        } else if sign != s {
            return false;
        }
    }
    sign != 0
}

pub struct TapeUi<'a> {
    photo_tex: Texture<'a>,
    pub hover_btn: Option<TapeButton>,
    pub hover_chip: Option<TapeChip>,
    pub hover_toggle: bool,
    pub status_banner: Option<(String, u16)>,
    pub scope_mode: ScopeMode,
    flux_scratch: RefCell<Vec<bool>>,
    pulse_scratch: RefCell<Vec<u16>>,
}

impl<'a> TapeUi<'a> {
    pub fn new(texture_creator: &'a TextureCreator<WindowContext>) -> Result<Self, String> {
        let mut rw = RWops::from_bytes(TAPE_READER_BMP)?;
        let surface = Surface::load_bmp_rw(&mut rw)?;
        let photo_tex = texture_creator
            .create_texture_from_surface(&surface)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            photo_tex,
            hover_btn: None,
            hover_chip: None,
            hover_toggle: false,
            status_banner: None,
            scope_mode: ScopeMode::MfmFlux,
            flux_scratch: RefCell::new(Vec::with_capacity(400)),
            pulse_scratch: RefCell::new(Vec::with_capacity(256)),
        })
    }

    pub fn set_banner(&mut self, msg: impl Into<String>) {
        self.status_banner = Some((msg.into(), 180));
    }

    pub fn tick_banner(&mut self) {
        if let Some((_, frames)) = &mut self.status_banner {
            if *frames > 1 {
                *frames -= 1;
            } else {
                self.status_banner = None;
            }
        }
    }

    pub fn render(
        &self,
        canvas: &mut Canvas<Window>,
        layout: &UiLayout,
        cas: &CassetteState,
        audio_samples: &[i16; 512],
        board_view_active: bool,
    ) -> Result<(), String> {
        let Some(panel) = layout.panel_rect else {
            return Ok(());
        };

        if layout.collapsed {
            let bg = if self.hover_toggle {
                Color::RGB(34, 38, 46)
            } else {
                Color::RGB(24, 26, 31)
            };
            canvas.set_draw_color(bg);
            let _ = canvas.fill_rect(panel);
            canvas.set_draw_color(if self.hover_toggle {
                Color::RGB(245, 210, 72)
            } else {
                Color::RGB(56, 60, 70)
            });
            let _ = canvas.draw_line(
                Point::new(panel.x(), 0),
                Point::new(panel.x(), panel.bottom()),
            );

            // Top expand chevron
            draw_text(
                canvas,
                panel.x() + 6,
                10,
                1,
                if self.hover_toggle {
                    Color::RGB(245, 215, 85)
                } else {
                    Color::RGB(205, 212, 224)
                },
                "<<",
            );

            // Live status LED
            let led_color = transport_led_color(cas);
            draw_filled_circle(canvas, panel.x() + (panel.width() as i32) / 2, 32, 4, led_color);

            // Vertical stacked rail labels
            let lx = panel.x() + 9;
            draw_text(canvas, lx, 52, 1, Color::RGB(220, 225, 232), "K");
            draw_text(canvas, lx, 62, 1, Color::RGB(220, 225, 232), "7");
            draw_text(canvas, lx, 82, 1, Color::RGB(145, 152, 166), "F");
            draw_text(canvas, lx, 92, 1, Color::RGB(145, 152, 166), "2");

            // Slim vertical tape progress bar along right edge of rail
            if cas.loaded {
                let bar_x = panel.right() - 4;
                let bar_y = 112i32;
                let bar_h = (panel.bottom() - bar_y - 10).max(0);
                if bar_h > 10 {
                    canvas.set_draw_color(Color::RGB(14, 16, 20));
                    let _ = canvas.fill_rect(Rect::new(bar_x, bar_y, 3, bar_h as u32));
                    let fill_h = ((bar_h as f32) * cas.progress()).round() as i32;
                    if fill_h > 0 {
                        let fill_col = match cas.transport {
                            TransportState::Recording => Color::RGB(205, 65, 65),
                            _ => Color::RGB(60, 175, 95),
                        };
                        canvas.set_draw_color(fill_col);
                        let _ = canvas.fill_rect(Rect::new(
                            bar_x,
                            bar_y + bar_h - fill_h,
                            3,
                            fill_h as u32,
                        ));
                    }
                }
            }

            return Ok(());
        }

        // Dark studio console background
        canvas.set_draw_color(Color::RGB(24, 26, 31));
        let _ = canvas.fill_rect(panel);
        canvas.set_draw_color(Color::RGB(56, 60, 70));
        let _ = canvas.draw_line(
            Point::new(panel.x(), 0),
            Point::new(panel.x(), panel.bottom()),
        );

        // Top collapsible header strip
        let hdr_rect = Rect::new(panel.x() + 1, 0, panel.width().saturating_sub(1), 20);
        canvas.set_draw_color(Color::RGB(18, 20, 25));
        let _ = canvas.fill_rect(hdr_rect);
        canvas.set_draw_color(Color::RGB(46, 50, 60));
        let _ = canvas.draw_line(
            Point::new(panel.x(), 19),
            Point::new(panel.right(), 19),
        );
        draw_text(
            canvas,
            panel.x() + 10,
            6,
            1,
            Color::RGB(175, 184, 198),
            "CASSETTE DECK [F2]",
        );
        if let Some(trect) = layout.toggle_rect {
            canvas.set_draw_color(if self.hover_toggle {
                Color::RGB(68, 74, 88)
            } else {
                Color::RGB(38, 42, 52)
            });
            let _ = canvas.fill_rect(trect);
            canvas.set_draw_color(if self.hover_toggle {
                Color::RGB(245, 210, 72)
            } else {
                Color::RGB(88, 94, 108)
            });
            let _ = canvas.draw_rect(trect);
            draw_text(
                canvas,
                trect.x() + 6,
                trect.y() + 5,
                1,
                Color::RGB(235, 238, 242),
                "HIDE >>",
            );
        }

        // Render MO5 cassette photo with recessed bezel
        if let Some(photo_rect) = layout.photo_rect {
            let frame = Rect::new(
                photo_rect.x() - 3,
                photo_rect.y() - 3,
                photo_rect.width() + 6,
                photo_rect.height() + 6,
            );
            canvas.set_draw_color(Color::RGB(14, 15, 18));
            let _ = canvas.fill_rect(frame);
            canvas.copy(&self.photo_tex, None, Some(photo_rect))?;
            canvas.set_draw_color(Color::RGB(70, 75, 86));
            let _ = canvas.draw_rect(frame);

            // Animated spinning reels inside cassette window
            if cas.loaded {
                self.draw_reel(canvas, layout, 395.0, 114.0, cas.reel_angle);
                self.draw_reel(canvas, layout, 445.0, 99.0, cas.reel_angle + 0.7);
            }

            // Status LED dot on front face
            if let Some((lx, ly)) = layout.photo_point(417.0, 160.0) {
                let led_color = transport_led_color(cas);
                draw_filled_circle(canvas, lx.round() as i32, ly.round() as i32, 5, led_color);
            }

            // Button overlays (active latched + hover highlight)
            for &btn in &TapeButton::ALL {
                let active = is_button_active(btn, cas);
                let hovered = self.hover_btn == Some(btn);
                if !active && !hovered {
                    continue;
                }
                let quad_px = map_quad(layout, &btn.ref_quad());
                if active {
                    let fill = match btn {
                        TapeButton::Rec => Color::RGBA(235, 50, 50, 120),
                        TapeButton::Play => Color::RGBA(55, 225, 95, 115),
                        TapeButton::Rew | TapeButton::Ff => Color::RGBA(65, 200, 245, 115),
                        TapeButton::Pause => Color::RGBA(245, 185, 45, 120),
                        TapeButton::StopEject => Color::RGBA(220, 220, 220, 90),
                    };
                    fill_convex_quad(canvas, &quad_px, fill);
                    let edge = match btn {
                        TapeButton::Rec => Color::RGBA(255, 110, 110, 240),
                        TapeButton::Play => Color::RGBA(120, 255, 150, 240),
                        TapeButton::Rew | TapeButton::Ff => Color::RGBA(120, 235, 255, 240),
                        TapeButton::Pause => Color::RGBA(255, 220, 95, 240),
                        TapeButton::StopEject => Color::RGBA(255, 255, 255, 220),
                    };
                    stroke_convex_quad(canvas, &quad_px, edge);
                } else if hovered {
                    fill_convex_quad(canvas, &quad_px, Color::RGBA(250, 220, 70, 75));
                    stroke_convex_quad(canvas, &quad_px, Color::RGBA(255, 230, 90, 220));
                }
            }
        }

        // Telemetry console below photo
        let mut y = layout
            .photo_rect
            .map(|r| r.bottom() + 12)
            .unwrap_or(panel.y() + 12);
        let x = panel.x() + 12;
        let inner_w = panel.width().saturating_sub(24);

        // Header + format badge
        draw_text(
            canvas,
            x,
            y,
            1,
            Color::RGB(240, 208, 64),
            "THOMSON MO5 CASSETTE DECK",
        );

        let (badge_txt, badge_bg, badge_fg) = match cas.format {
            TapeFormat::Mo5K7 => ("MO5 K7", Color::RGB(35, 110, 58), Color::RGB(205, 255, 215)),
            TapeFormat::Wav => ("MO5 WAV", Color::RGB(35, 95, 130), Color::RGB(205, 240, 255)),
            TapeFormat::To7K7Warning => {
                ("TO7 WARN", Color::RGB(145, 65, 25), Color::RGB(255, 225, 185))
            }
            TapeFormat::Recorded => ("RECORD", Color::RGB(130, 38, 42), Color::RGB(255, 215, 215)),
            TapeFormat::Empty => ("EMPTY", Color::RGB(60, 64, 72), Color::RGB(190, 195, 205)),
        };
        let badge_w = (badge_txt.len() as u32) * 6 + 10;
        let badge_rect = Rect::new(
            panel.right() - 12 - badge_w as i32,
            y - 2,
            badge_w,
            13,
        );
        canvas.set_draw_color(badge_bg);
        let _ = canvas.fill_rect(badge_rect);
        draw_text(canvas, badge_rect.x() + 5, y + 1, 1, badge_fg, badge_txt);
        y += 18;

        // Tape filename & current file entry
        let fname = truncate_ascii(&cas.filename, 42);
        draw_text(canvas, x, y, 1, Color::RGB(232, 236, 242), &fname);
        y += 14;

        let subline = if let Some((msg, _)) = &self.status_banner {
            truncate_ascii(msg, 46)
        } else if let Some(btn) = self.hover_btn {
            format!("{}: {}", btn.label(), truncate_ascii(btn.hint(), 36))
        } else if let Some(entry) = cas.current_file_label() {
            format!(
                "PROG: {} ({})  {} FILES",
                entry.name,
                entry.file_type,
                cas.files.len()
            )
        } else if cas.format == TapeFormat::Wav {
            format!("RAW WAV {:.1} KHZ - READY", cas.sample_rate_hz / 1000.0)
        } else if cas.loaded {
            String::from("DROP .K7/.WAV OR USE PLAY / REC")
        } else {
            String::from("DROP .K7/.WAV OR CLICK STOP/NEW")
        };
        draw_text(canvas, x, y, 1, Color::RGB(165, 182, 205), &subline);
        y += 16;

        // Hardware status pills: MOTOR (CA2), DATA (PA7), TRANSPORT
        let motor_bg = if cas.motor_on {
            Color::RGB(36, 118, 56)
        } else {
            Color::RGB(48, 52, 60)
        };
        let motor_rect = Rect::new(x, y, 108, 16);
        canvas.set_draw_color(motor_bg);
        let _ = canvas.fill_rect(motor_rect);
        draw_text(
            canvas,
            x + 6,
            y + 5,
            1,
            Color::RGB(240, 245, 248),
            if cas.motor_on {
                "MOTOR CA2: ON"
            } else {
                "MOTOR CA2: OFF"
            },
        );

        let pa7_rect = Rect::new(x + 114, y, 96, 16);
        canvas.set_draw_color(if cas.audio_level {
            Color::RGB(48, 110, 145)
        } else {
            Color::RGB(44, 48, 56)
        });
        let _ = canvas.fill_rect(pa7_rect);
        draw_text(
            canvas,
            x + 120,
            y + 5,
            1,
            Color::RGB(235, 242, 248),
            if cas.audio_level {
                "PA7 DATA: HIGH"
            } else {
                "PA7 DATA: LOW"
            },
        );

        let state_txt = if cas.paused {
            "PAUSED"
        } else {
            match cas.transport {
                TransportState::Stopped => "STOPPED",
                TransportState::Playing => "PLAY",
                TransportState::Recording => "REC",
                TransportState::Rewinding => "REW",
                TransportState::FastForwarding => "FF",
            }
        };
        let state_rect = Rect::new(x + 216, y, inner_w.saturating_sub(216), 16);
        canvas.set_draw_color(Color::RGB(42, 46, 54));
        let _ = canvas.fill_rect(state_rect);
        draw_text(canvas, x + 224, y + 5, 1, Color::RGB(245, 215, 85), state_txt);

        // Seek bar + time display
        if let Some(bar) = layout.seek_bar_rect {
            let cur_s = cas.current_time_secs();
            let tot_s = cas.total_time_secs();
            let pct = (cas.progress() * 100.0).round() as u32;
            let time_line = format!(
                "{} / {}  ({:3}%)",
                fmt_mmss(cur_s),
                fmt_mmss(tot_s),
                pct
            );
            draw_text(
                canvas,
                bar.x(),
                bar.y() - 12,
                1,
                Color::RGB(210, 218, 228),
                &time_line,
            );

            canvas.set_draw_color(Color::RGB(16, 18, 22));
            let _ = canvas.fill_rect(bar);
            canvas.set_draw_color(Color::RGB(74, 80, 92));
            let _ = canvas.draw_rect(bar);

            let fill_w = ((bar.width().saturating_sub(2)) as f32 * cas.progress()).round() as u32;
            if fill_w > 0 {
                let fill_color = match cas.transport {
                    TransportState::Recording => Color::RGB(205, 65, 65),
                    _ => Color::RGB(60, 175, 95),
                };
                canvas.set_draw_color(fill_color);
                let _ = canvas.fill_rect(Rect::new(
                    bar.x() + 1,
                    bar.y() + 1,
                    fill_w,
                    bar.height().saturating_sub(2),
                ));
            }

            // Directory file start ticks along the seek bar
            if cas.total_hbits > 0 {
                canvas.set_draw_color(Color::RGB(245, 208, 64));
                for entry in &cas.files {
                    let frac = (entry.start_hbit as f32 / cas.total_hbits as f32).clamp(0.0, 1.0);
                    let mx = bar.x() + 1 + ((bar.width().saturating_sub(2)) as f32 * frac) as i32;
                    let _ = canvas.draw_line(
                        Point::new(mx, bar.y() + 1),
                        Point::new(mx, bar.bottom() - 2),
                    );
                }
            }
        }

        // Control chips
        for &(chip, rect) in &layout.chips {
            if rect.width() == 0 {
                continue;
            }
            let hovered = self.hover_chip == Some(chip);
            let (label, active) = match chip {
                TapeChip::Turbo => (
                    if cas.turbo_mode { "TURBO: ON" } else { "TURBO: OFF" },
                    cas.turbo_mode,
                ),
                TapeChip::Audio => (
                    if cas.tape_audio { "AUDIO: ON" } else { "AUDIO: OFF" },
                    cas.tape_audio,
                ),
                TapeChip::RewZero => ("<< REW 00:00", false),
                TapeChip::EjectNew => (
                    if cas.loaded { "EJECT TAPE" } else { "INSERT BLANK" },
                    false,
                ),
                TapeChip::SaveK7 => (
                    if cas.dirty_recording {
                        "SAVE K7 *"
                    } else {
                        "SAVE K7"
                    },
                    cas.dirty_recording,
                ),
                TapeChip::BoardView => (
                    if board_view_active {
                        "BOARD: ON"
                    } else {
                        "BOARD: F3"
                    },
                    board_view_active,
                ),
            };
            let bg = if active {
                Color::RGB(52, 108, 72)
            } else if hovered {
                Color::RGB(68, 74, 88)
            } else {
                Color::RGB(44, 48, 58)
            };
            canvas.set_draw_color(bg);
            let _ = canvas.fill_rect(rect);
            canvas.set_draw_color(if hovered {
                Color::RGB(245, 210, 72)
            } else {
                Color::RGB(92, 98, 112)
            });
            let _ = canvas.draw_rect(rect);
            draw_text(
                canvas,
                rect.x() + 6,
                rect.y() + 7,
                1,
                Color::RGB(235, 238, 242),
                label,
            );
        }

        // Interactive CRT Signal Visualizer (MFM Flux Scope / Audio Oscilloscope)
        if let Some(scope_rect) = layout.scope_rect {
            self.draw_scope(canvas, scope_rect, cas, audio_samples);
        }

        // Bottom shortcut & BASIC usage hints
        let hint_y = layout
            .scope_rect
            .map(|r| r.bottom() + 8)
            .unwrap_or(layout.chips[3].1.bottom() + 10);
        if hint_y + 26 < panel.bottom() {
            draw_text(
                canvas,
                x,
                hint_y,
                1,
                Color::RGB(145, 152, 166),
                "KEYS: F2=TAPE F4=SCOPE F5=PLAY F6=STOP F7=REW",
            );
            draw_text(
                canvas,
                x,
                hint_y + 11,
                1,
                Color::RGB(145, 152, 166),
                "      F9=PAUSE F10=TURBO F11=AUDIO F12=RESET",
            );
            if hint_y + 32 < panel.bottom() {
                draw_text(
                    canvas,
                    x,
                    hint_y + 23,
                    1,
                    Color::RGB(215, 195, 95),
                    "BASIC: RUN\"\" / LOAD\"\" / LOADM\"\",,R (DROP K7/WAV)",
                );
            }
        }

        Ok(())
    }

    fn draw_scope(
        &self,
        canvas: &mut Canvas<Window>,
        rect: Rect,
        cas: &CassetteState,
        audio_samples: &[i16; 512],
    ) {
        // Recessed CRT frame
        canvas.set_draw_color(Color::RGB(10, 16, 14));
        let _ = canvas.fill_rect(rect);
        canvas.set_draw_color(Color::RGB(56, 78, 68));
        let _ = canvas.draw_rect(rect);

        let hdr_h = 16i32;
        canvas.set_draw_color(Color::RGB(18, 28, 24));
        let _ = canvas.fill_rect(Rect::new(
            rect.x() + 1,
            rect.y() + 1,
            rect.width().saturating_sub(2),
            hdr_h as u32,
        ));
        canvas.set_draw_color(Color::RGB(38, 56, 48));
        let _ = canvas.draw_line(
            Point::new(rect.x() + 1, rect.y() + hdr_h),
            Point::new(rect.right() - 2, rect.y() + hdr_h),
        );

        let body = Rect::new(
            rect.x() + 2,
            rect.y() + hdr_h + 2,
            rect.width().saturating_sub(4).max(16),
            rect.height().saturating_sub(hdr_h as u32 + 4).max(16),
        );

        match self.scope_mode {
            ScopeMode::MfmFlux => {
                draw_text(
                    canvas,
                    rect.x() + 6,
                    rect.y() + 5,
                    1,
                    Color::RGB(90, 240, 145),
                    "MFM FLUX SCOPE",
                );
                let mut pulses = self.pulse_scratch.borrow_mut();
                cas.measure_local_pulses_us(0.050, &mut pulses);
                let baud_txt = estimate_baud_label(cas.loaded, &pulses);
                draw_text(
                    canvas,
                    rect.x() + 102,
                    rect.y() + 5,
                    1,
                    Color::RGB(150, 210, 185),
                    &baud_txt,
                );
                draw_text(
                    canvas,
                    rect.right() - 78,
                    rect.y() + 5,
                    1,
                    Color::RGB(215, 200, 95),
                    "[CLICK:WAVE]",
                );

                self.draw_mfm_flux_body(canvas, body, cas, &pulses);
            }
            ScopeMode::AudioWave => {
                draw_text(
                    canvas,
                    rect.x() + 6,
                    rect.y() + 5,
                    1,
                    Color::RGB(90, 240, 145),
                    "AUDIO OSCILLOSCOPE",
                );
                draw_text(
                    canvas,
                    rect.right() - 78,
                    rect.y() + 5,
                    1,
                    Color::RGB(215, 200, 95),
                    "[CLICK:FLUX]",
                );

                self.draw_audio_wave_body(canvas, body, audio_samples);
            }
        }
    }

    fn draw_mfm_flux_body(
        &self,
        canvas: &mut Canvas<Window>,
        body: Rect,
        cas: &CassetteState,
        pulses: &[u16],
    ) {
        let wave_h = ((body.height() as i32) * 54 / 100).max(26);
        let wave_rect = Rect::new(body.x(), body.y(), body.width(), wave_h as u32);
        let hist_top = wave_rect.bottom() + 2;

        // Vertical 1 ms graticule across 12 ms window
        canvas.set_draw_color(Color::RGB(20, 42, 34));
        for div in 1..12 {
            let gx = wave_rect.x() + ((wave_rect.width() as i32) * div) / 12;
            let _ = canvas.draw_line(
                Point::new(gx, wave_rect.y()),
                Point::new(gx, wave_rect.bottom() - 1),
            );
        }
        let mid_y = wave_rect.y() + wave_h / 2;
        let _ = canvas.draw_line(
            Point::new(wave_rect.x(), mid_y),
            Point::new(wave_rect.right() - 1, mid_y),
        );

        let w = wave_rect.width() as usize;
        let mut levels = self.flux_scratch.borrow_mut();
        levels.resize(w, true);
        let has_data = cas.sample_flux_window(&mut levels, 0.012);

        let y_hi = wave_rect.y() + 4;
        let y_lo = wave_rect.bottom() - 5;
        if !has_data {
            draw_text(
                canvas,
                wave_rect.x() + (w as i32 / 2).saturating_sub(54),
                mid_y - 3,
                1,
                Color::RGB(88, 125, 108),
                "NO CASSETTE DATA",
            );
        } else {
            let rec_mode = cas.transport == TransportState::Recording;
            let mut run_start = 0usize;
            while run_start < w {
                let lvl = levels[run_start];
                let mut run_end = run_start + 1;
                while run_end < w && levels[run_end] == lvl {
                    run_end += 1;
                }
                let run_us = ((run_end - run_start) as f32 / w as f32) * 12_000.0;
                let col = if rec_mode {
                    Color::RGB(255, 95, 95)
                } else if run_us >= 600.0 {
                    Color::RGB(76, 200, 255)
                } else if run_us >= 300.0 {
                    Color::RGB(76, 255, 136)
                } else {
                    Color::RGB(255, 210, 76)
                };
                canvas.set_draw_color(col);
                let y = if lvl { y_hi } else { y_lo };
                let x0 = wave_rect.x() + run_start as i32;
                let x1 = wave_rect.x() + (run_end as i32) - 1;
                let _ = canvas.draw_line(Point::new(x0, y), Point::new(x1, y));
                if run_end < w {
                    let _ = canvas.draw_line(Point::new(x1, y_hi), Point::new(x1, y_lo));
                }
                run_start = run_end;
            }
        }

        // Center read-head marker
        let head_x = wave_rect.x() + (w as i32) / 2;
        canvas.set_draw_color(Color::RGBA(255, 225, 70, 165));
        let _ = canvas.draw_line(
            Point::new(head_x, wave_rect.y()),
            Point::new(head_x, wave_rect.bottom() - 1),
        );

        // Separator above pulse-width histogram
        canvas.set_draw_color(Color::RGB(32, 52, 44));
        let _ = canvas.draw_line(
            Point::new(body.x(), hist_top - 1),
            Point::new(body.right() - 1, hist_top - 1),
        );

        // Lower section: Pulse-width histogram (150..1050 us in 36 bins) + live hex ticker
        let hex_h = 12i32;
        let tick_h = 10i32;
        let hist_h = (body.bottom() - hist_top - hex_h - tick_h).max(12);
        let hist_base_y = hist_top + hist_h;

        const BINS: usize = 36;
        let mut counts = [0u32; BINS];
        for &us in pulses {
            if (150..1050).contains(&us) {
                let bin = ((us - 150) / 25) as usize;
                if bin < BINS {
                    counts[bin] += 1;
                }
            }
        }
        let max_cnt = counts.iter().copied().max().unwrap_or(0).max(1);
        let hist_x = body.x() + 4;
        let hist_w = body.width().saturating_sub(8).max(BINS as u32) as i32;
        for (i, &c) in counts.iter().enumerate() {
            if c == 0 {
                continue;
            }
            let bx0 = hist_x + ((i as i32) * hist_w) / (BINS as i32);
            let bx1 = hist_x + (((i + 1) as i32) * hist_w) / (BINS as i32) - 1;
            let bar_w = (bx1 - bx0).max(1) as u32;
            let bar_h = (((c as f32) / (max_cnt as f32)) * (hist_h as f32 - 2.0))
                .round()
                .max(2.0) as i32;
            let bin_us = 150 + i * 25 + 12;
            let col = if bin_us < 300 {
                Color::RGB(255, 210, 76)
            } else if bin_us < 600 {
                Color::RGB(76, 255, 136)
            } else {
                Color::RGB(76, 200, 255)
            };
            canvas.set_draw_color(col);
            let _ = canvas.fill_rect(Rect::new(bx0, hist_base_y - bar_h, bar_w, bar_h as u32));
        }

        // Histogram scale markers (200, 416, 833 us)
        canvas.set_draw_color(Color::RGB(60, 92, 78));
        let _ = canvas.draw_line(
            Point::new(hist_x, hist_base_y),
            Point::new(hist_x + hist_w, hist_base_y),
        );
        for &(us, label) in &[(200, "200"), (416, "416"), (833, "833US")] {
            let lx = hist_x + (((us - 150) * hist_w) / 900);
            draw_text(canvas, lx - 6, hist_base_y + 2, 1, Color::RGB(120, 165, 145), label);
        }

        // Bottom live MFM decoded hex + ASCII ticker
        let hex_y = body.bottom() - 9;
        let line = if cas.monitor_len > 0 {
            let show = cas.monitor_len.min(8);
            let slice = &cas.monitor_bytes[cas.monitor_len - show..cas.monitor_len];
            let mut hex_part = String::with_capacity(24);
            let mut asc_part = String::with_capacity(8);
            for (idx, &b) in slice.iter().enumerate() {
                if idx > 0 {
                    hex_part.push(' ');
                }
                use std::fmt::Write;
                let _ = write!(hex_part, "{:02X}", b);
                asc_part.push(if (0x20..0x7F).contains(&b) {
                    b as char
                } else {
                    '.'
                });
            }
            format!("HEX: {:<23} {}", hex_part, asc_part)
        } else if !cas.loaded {
            String::from("HEX: INSERT .K7 OR .WAV TO INSPECT")
        } else if pulses.is_empty() {
            String::from("HEX: SILENCE / NO FLUX EDGES AT HEAD")
        } else {
            String::from("HEX: PRESS PLAY TO DECODE LIVE STREAM")
        };
        draw_text(
            canvas,
            body.x() + 4,
            hex_y,
            1,
            Color::RGB(170, 232, 195),
            &truncate_ascii(&line, 58),
        );
    }

    fn draw_audio_wave_body(
        &self,
        canvas: &mut Canvas<Window>,
        body: Rect,
        audio_samples: &[i16; 512],
    ) {
        let wave_h = (body.height() as i32 - 14).max(20);
        let mid_y = body.y() + wave_h / 2;
        let amp_h = (wave_h / 2 - 4).max(6) as f32;

        // Graticule: zero line and +-50% dashed guides
        canvas.set_draw_color(Color::RGB(28, 60, 48));
        let _ = canvas.draw_line(
            Point::new(body.x(), mid_y),
            Point::new(body.right() - 1, mid_y),
        );
        let g_off = (amp_h * 0.5).round() as i32;
        canvas.set_draw_color(Color::RGB(18, 38, 30));
        for sx in (body.x()..body.right()).step_by(6) {
            let _ = canvas.draw_point(Point::new(sx, mid_y - g_off));
            let _ = canvas.draw_point(Point::new(sx, mid_y + g_off));
        }

        // Rising zero-crossing trigger in the first 256 samples for stable periodic lock
        let mut trig = 0usize;
        for i in 1..256 {
            if audio_samples[i - 1] <= 0 && audio_samples[i] > 0 {
                trig = i;
                break;
            }
        }

        let w = body.width().max(2) as usize;
        let span = 256usize;
        let mut prev_pt: Option<Point> = None;
        canvas.set_draw_color(Color::RGB(80, 255, 145));
        for px in 0..w {
            let s_idx = trig + (px * (span - 1)) / (w - 1);
            let sample = audio_samples[s_idx.min(511)] as f32 / 32768.0;
            let py = (mid_y as f32 - sample * amp_h)
                .round()
                .clamp((body.y() + 2) as f32, (body.y() + wave_h - 3) as f32)
                as i32;
            let pt = Point::new(body.x() + px as i32, py);
            if let Some(p0) = prev_pt {
                let _ = canvas.draw_line(p0, pt);
            }
            prev_pt = Some(pt);
        }

        // Live peak meter along bottom
        let peak = audio_samples
            .iter()
            .map(|&s| s.unsigned_abs())
            .max()
            .unwrap_or(0);
        let peak_frac = (peak as f32 / 32767.0).clamp(0.0, 1.0);
        let pct = (peak_frac * 100.0).round() as u32;
        let meter_y = body.bottom() - 11;
        draw_text(
            canvas,
            body.x() + 4,
            meter_y + 1,
            1,
            Color::RGB(150, 210, 185),
            &format!("PEAK {:3}%", pct),
        );
        let bar_x = body.x() + 62;
        let bar_w = (body.width() as i32 - 68).max(20) as u32;
        let bar_rect = Rect::new(bar_x, meter_y + 1, bar_w, 7);
        canvas.set_draw_color(Color::RGB(18, 30, 26));
        let _ = canvas.fill_rect(bar_rect);
        let fill_w = ((bar_w.saturating_sub(2)) as f32 * peak_frac).round() as u32;
        if fill_w > 0 {
            canvas.set_draw_color(if peak_frac > 0.85 {
                Color::RGB(245, 200, 65)
            } else {
                Color::RGB(76, 235, 130)
            });
            let _ = canvas.fill_rect(Rect::new(bar_x + 1, meter_y + 2, fill_w, 5));
        }
    }

    fn draw_reel(
        &self,
        canvas: &mut Canvas<Window>,
        layout: &UiLayout,
        ref_x: f32,
        ref_y: f32,
        angle: f32,
    ) {
        let Some((cx, cy)) = layout.photo_point(ref_x, ref_y) else {
            return;
        };
        let rx = (layout.photo_rect.map(|r| r.width()).unwrap_or(384) as f32) * 0.022;
        let ry = rx * 0.62;
        let cx_i = cx.round() as i32;
        let cy_i = cy.round() as i32;

        canvas.set_draw_color(Color::RGBA(235, 235, 225, 190));
        for k in 0..3 {
            let a = angle + (k as f32) * std::f32::consts::TAU / 3.0;
            let ex = cx + rx * a.cos();
            let ey = cy + ry * a.sin();
            let _ = canvas.draw_line(
                Point::new(cx_i, cy_i),
                Point::new(ex.round() as i32, ey.round() as i32),
            );
        }
        draw_filled_circle(canvas, cx_i, cy_i, 2, Color::RGBA(40, 42, 46, 220));
    }
}

fn is_button_active(btn: TapeButton, cas: &CassetteState) -> bool {
    match btn {
        TapeButton::Rec => cas.transport == TransportState::Recording,
        TapeButton::Play => cas.transport == TransportState::Playing,
        TapeButton::Rew => cas.transport == TransportState::Rewinding,
        TapeButton::Ff => cas.transport == TransportState::FastForwarding,
        TapeButton::StopEject => cas.transport == TransportState::Stopped,
        TapeButton::Pause => cas.paused,
    }
}

fn map_quad(layout: &UiLayout, ref_quad: &[(f32, f32); 4]) -> [(f32, f32); 4] {
    let mut out = [(0.0f32, 0.0f32); 4];
    for i in 0..4 {
        out[i] = layout
            .photo_point(ref_quad[i].0, ref_quad[i].1)
            .unwrap_or((0.0, 0.0));
    }
    out
}

fn fill_convex_quad(canvas: &mut Canvas<Window>, quad: &[(f32, f32); 4], color: Color) {
    let min_y = quad.iter().map(|p| p.1).fold(f32::INFINITY, f32::min).floor() as i32;
    let max_y = quad.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max).ceil() as i32;
    canvas.set_draw_color(color);

    for y in min_y..=max_y {
        let fy = y as f32 + 0.5;
        let mut xs = [0.0f32; 4];
        let mut count = 0usize;
        for i in 0..4 {
            let (x0, y0) = quad[i];
            let (x1, y1) = quad[(i + 1) & 3];
            if (y0 <= fy && y1 > fy) || (y1 <= fy && y0 > fy) {
                let t = (fy - y0) / (y1 - y0);
                if count < 4 {
                    xs[count] = x0 + t * (x1 - x0);
                    count += 1;
                }
            }
        }
        if count >= 2 {
            let slice = &mut xs[..count];
            slice.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let x_start = slice[0].round() as i32;
            let x_end = slice[count - 1].round() as i32;
            let _ = canvas.draw_line(Point::new(x_start, y), Point::new(x_end, y));
        }
    }
}

fn stroke_convex_quad(canvas: &mut Canvas<Window>, quad: &[(f32, f32); 4], color: Color) {
    canvas.set_draw_color(color);
    for i in 0..4 {
        let (x0, y0) = quad[i];
        let (x1, y1) = quad[(i + 1) & 3];
        let _ = canvas.draw_line(
            Point::new(x0.round() as i32, y0.round() as i32),
            Point::new(x1.round() as i32, y1.round() as i32),
        );
    }
}

fn draw_filled_circle(canvas: &mut Canvas<Window>, cx: i32, cy: i32, radius: i32, color: Color) {
    canvas.set_draw_color(color);
    let r2 = radius * radius;
    for dy in -radius..=radius {
        let dx = ((r2 - dy * dy) as f32).sqrt().floor() as i32;
        let _ = canvas.draw_line(Point::new(cx - dx, cy + dy), Point::new(cx + dx, cy + dy));
    }
}

fn fmt_mmss(secs: f32) -> String {
    let total = secs.max(0.0).round() as u32;
    format!("{:02}:{:02}", total / 60, total % 60)
}

pub(crate) fn truncate_ascii(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else if max_chars > 3 {
        let mut out: String = s.chars().take(max_chars - 3).collect();
        out.push_str("...");
        out
    } else {
        s.chars().take(max_chars).collect()
    }
}

pub(crate) fn draw_text(
    canvas: &mut Canvas<Window>,
    mut x: i32,
    y: i32,
    scale: i32,
    color: Color,
    text: &str,
) {
    canvas.set_draw_color(color);
    for ch in text.chars() {
        let glyph = glyph_5x7(ch.to_ascii_uppercase());
        for (row_idx, &bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if (bits & (1 << (4 - col))) != 0 {
                    if scale <= 1 {
                        let _ = canvas.draw_point(Point::new(x + col, y + row_idx as i32));
                    } else {
                        let _ = canvas.fill_rect(Rect::new(
                            x + col * scale,
                            y + (row_idx as i32) * scale,
                            scale as u32,
                            scale as u32,
                        ));
                    }
                }
            }
        }
        x += 6 * scale;
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        '>' => [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        '%' => [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
        '"' => [0x0A, 0x0A, 0x04, 0x00, 0x00, 0x00, 0x00],
        '\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        '*' => [0x00, 0x15, 0x0E, 0x1F, 0x0E, 0x15, 0x00],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        '~' => [0x00, 0x08, 0x15, 0x02, 0x00, 0x00, 0x00],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '?' => [0x0E, 0x11, 0x02, 0x04, 0x04, 0x00, 0x04],
        ' ' => [0x00; 7],
        _ => [0x1F, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1F],
    }
}

fn transport_led_color(cas: &CassetteState) -> Color {
    if !cas.loaded {
        Color::RGB(45, 45, 48)
    } else if cas.paused {
        Color::RGB(240, 180, 40)
    } else {
        match cas.transport {
            TransportState::Playing if cas.motor_on => Color::RGB(60, 255, 100),
            TransportState::Playing => Color::RGB(220, 195, 50),
            TransportState::Recording if cas.motor_on => Color::RGB(255, 55, 55),
            TransportState::Recording => Color::RGB(220, 90, 50),
            TransportState::Rewinding | TransportState::FastForwarding => {
                Color::RGB(70, 215, 255)
            }
            TransportState::Stopped => Color::RGB(45, 45, 48),
        }
    }
}

fn estimate_baud_label(loaded: bool, pulses: &[u16]) -> String {
    if !loaded {
        return String::from("EMPTY");
    }
    if pulses.len() < 4 {
        return String::from("SILENCE");
    }
    let narrow: Vec<u32> = pulses
        .iter()
        .copied()
        .filter(|&us| (100..=580).contains(&us))
        .map(u32::from)
        .collect();
    if narrow.len() >= 2 {
        let avg: u32 = narrow.iter().sum::<u32>() / (narrow.len() as u32);
        let baud = 500_000 / avg.max(1);
        return format!("~{} BD", baud);
    }
    let avg_wide: u32 = pulses.iter().map(|&u| u32::from(u)).sum::<u32>() / (pulses.len() as u32);
    let baud = 1_000_000 / avg_wide.max(1);
    format!("~{} BD", baud)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tape_ui_hitbox_test() {
        for &btn in &TapeButton::ALL {
            let quad = btn.ref_quad();
            let cx = quad.iter().map(|p| p.0).sum::<f32>() * 0.25;
            let cy = quad.iter().map(|p| p.1).sum::<f32>() * 0.25;
            let hit = hit_button_ref(cx, cy);
            assert_eq!(
                hit,
                Some(btn),
                "Center ({cx}, {cy}) of {:?} hit {:?} instead",
                btn,
                hit
            );
        }
        // Outside buttons (top-left of deck) should hit None
        assert_eq!(hit_button_ref(50.0, 50.0), None);
    }

    #[test]
    fn tape_ui_scope_layout_and_mode_test() {
        let layout3 = UiLayout::compute(1456, 696, true, false);
        let sr = layout3.scope_rect.expect("Scope should be visible at scale 3");
        assert!(sr.height() >= 68);
        assert!(layout3.hit_scope(sr.x() + 10, sr.y() + 10));
        assert!(!layout3.hit_scope(10, 10));

        // Verify no vertical overlap between chips, scope, and bottom hints
        assert!(sr.y() > layout3.chips[3].1.bottom());
        assert!(sr.bottom() + 34 < layout3.panel_rect.unwrap().bottom());

        assert_eq!(ScopeMode::MfmFlux.next(), ScopeMode::AudioWave);
        assert_eq!(ScopeMode::AudioWave.next(), ScopeMode::MfmFlux);
    }

    #[test]
    fn tape_ui_collapse_layout_and_hit_test() {
        let exp = UiLayout::compute(1456, 696, true, false);
        assert!(!exp.collapsed);
        let exp_panel = exp.panel_rect.unwrap();
        let trect = exp.toggle_rect.expect("Expanded layout must expose HIDE button");
        assert!(exp_panel.contains_rect(trect));
        assert!(exp.hit_toggle(trect.x() + trect.width() as i32 / 2, trect.y() + trect.height() as i32 / 2));
        let prect = exp.photo_rect.unwrap();
        assert!(!prect.has_intersection(trect));

        let col = UiLayout::compute(1456, 696, true, true);
        assert!(col.collapsed);
        let col_panel = col.panel_rect.unwrap();
        assert_eq!(col_panel.width(), TAPE_COLLAPSED_WIDTH);
        assert!(col_panel.x() > exp_panel.x());
        assert!(col.photo_rect.is_none());
        assert!(col.seek_bar_rect.is_none());
        assert!(col.scope_rect.is_none());
        assert_eq!(col.hit_chip(col_panel.x() + 5, 200), None);
        assert!(col.hit_toggle(col_panel.x() + 10, 200));
        assert!(!col.hit_toggle(10, 200));

        // On a taller window where MO5 display is width-constrained, collapsing expands the display itself
        let tall_exp = UiLayout::compute(1280, 960, true, false);
        let tall_col = UiLayout::compute(1280, 960, true, true);
        assert!(tall_col.screen_rect.width() > tall_exp.screen_rect.width());
    }
}
