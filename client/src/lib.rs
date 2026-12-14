mod api;
#[cfg(windows)]
mod windows;
use api::{clock, Card};
use egui::*;
use miniquad as mq;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
    sync::mpsc::{channel, Receiver, Sender},
    thread,
    time::Instant,
};

const BLACK: Color32 = Color32::from_rgb(12, 14, 20);
const PANEL: Color32 = Color32::from_rgb(28, 31, 40);
const MUTED: Color32 = Color32::from_rgb(168, 175, 192);
const ACCENT: Color32 = Color32::from_rgb(255, 154, 93);
const WHITE: Color32 = Color32::from_rgb(246, 246, 250);
fn action(text: &str, primary: bool) -> Button<'static> {
    Button::new(
        RichText::new(text.to_owned())
            .color(if primary { BLACK } else { WHITE })
            .size(15.)
            .strong(),
    )
    .fill(if primary { ACCENT } else { PANEL })
    .stroke(Stroke::NONE)
    .corner_radius(10)
    .min_size(vec2(0., 38.))
}
fn text(p: &Painter, at: Pos2, s: &str, size: f32, color: Color32) {
    p.text(
        at,
        Align2::LEFT_CENTER,
        s,
        FontId::proportional(size),
        color,
    );
}
fn shorten(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!(
            "{}…",
            s.chars().take(n.saturating_sub(1)).collect::<String>()
        )
    } else {
        s.into()
    }
}
fn config() -> PathBuf {
    #[cfg(target_os = "ios")]
    {
        PathBuf::from(std::env::var_os("HOME").unwrap()).join("Documents/kadr.txt")
    }
    #[cfg(not(target_os = "ios"))]
    {
        PathBuf::from("server.txt")
    }
}
fn initial() -> String {
    if let Ok(v) = fs::read_to_string(config()) {
        return v.trim().to_owned();
    }
    #[cfg(windows)]
    if let Ok(v) = fs::read_to_string("data/key").or_else(|_| fs::read_to_string("../data/key")) {
        let port = std::env::var("KADR_PORT").unwrap_or_else(|_| "8741".into());
        return format!("http://127.0.0.1:{port}/{}/", v.trim());
    }
    String::new()
}
enum Event {
    Cards(String, Result<Vec<Card>, String>),
    Image(String, String, Option<ColorImage>),
    Error(String),
    Refresh,
}
struct App {
    server: String,
    cards: Vec<Card>,
    textures: HashMap<String, TextureHandle>,
    loading: HashSet<String>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    updates: Sender<(String, String, String, String)>,
    last: Instant,
    busy: bool,
    connected: bool,
    error: String,
    query: String,
    tab: usize,
    focus: usize,
    dialog: i32,
    entry: String,
    #[cfg(windows)]
    player: Option<windows::Player>,
    #[cfg(target_os = "ios")]
    playing: Option<Card>,
}
#[cfg(target_os = "ios")]
extern "C" {
    fn kadr_prompt(kind: i32, initial: *const i8);
    fn kadr_read(kind: *mut i32) -> *const i8;
    fn kadr_play(url: *const i8, start: f64);
    fn kadr_position(value: *mut f64) -> i32;
}
impl App {
    fn new() -> Self {
        let (tx, rx) = channel();
        let (updates, queue) = channel::<(String, String, String, String)>();
        let repost = tx.clone();
        thread::spawn(move || {
            for (server, id, key, value) in queue {
                if let Err(e) = api::update(&server, &id, &key, &value) {
                    let _ = repost.send(Event::Error(e));
                } else {
                    let _ = repost.send(Event::Refresh);
                }
            }
        });
        let mut app = Self {
            server: initial(),
            cards: vec![],
            textures: HashMap::new(),
            loading: HashSet::new(),
            tx,
            rx,
            updates,
            last: Instant::now(),
            busy: false,
            connected: false,
            error: String::new(),
            query: String::new(),
            tab: 0,
            focus: 0,
            dialog: 0,
            entry: String::new(),
            #[cfg(windows)]
            player: None,
            #[cfg(target_os = "ios")]
            playing: None,
        };
        app.refresh();
        app
    }
    fn refresh(&mut self) {
        if self.server.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        self.last = Instant::now();
        let (server, tx) = (self.server.clone(), self.tx.clone());
        thread::spawn(move || {
            let cards = api::fetch(&server);
            let _ = tx.send(Event::Cards(server, cards));
        });
    }
    fn image(&mut self, c: &Card) -> Option<TextureHandle> {
        if c.cover.is_empty() {
            return None;
        }
        if let Some(t) = self.textures.get(&c.cover) {
            return Some(t.clone());
        }
        if self.loading.len() < 4 && self.loading.insert(c.cover.clone()) {
            let (server, path, tx) = (self.server.clone(), c.cover.clone(), self.tx.clone());
            thread::spawn(move || {
                let img = api::picture(&server, &path);
                let _ = tx.send(Event::Image(server, path, img));
            });
        }
        None
    }
    fn pump(&mut self, ctx: &Context) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Cards(s, result) if s == self.server => {
                    self.busy = false;
                    self.connected = result.is_ok();
                    match result {
                        Ok(cards) => {
                            self.cards = cards;
                            self.error.clear();
                            let paths: HashSet<_> = self.cards.iter().map(|c| &c.cover).collect();
                            self.textures.retain(|p, _| paths.contains(p));
                        }
                        Err(e) => self.error = e,
                    }
                }
                Event::Image(s, k, img) if s == self.server => {
                    if let Some(img) = img {
                        self.loading.remove(&k);
                        if self.textures.len() >= 80 {
                            let old = self.textures.keys().next().unwrap().clone();
                            self.textures.remove(&old);
                        }
                        self.textures
                            .insert(k.clone(), ctx.load_texture(k, img, TextureOptions::LINEAR));
                    } else {
                        self.loading.remove(&k);
                        for c in &mut self.cards {
                            if c.cover == k {
                                c.cover.clear()
                            }
                        }
                    }
                }
                Event::Error(e) => self.error = e,
                Event::Refresh => self.refresh(),
                _ => {}
            }
        }
        if self.last.elapsed().as_secs() >= if self.connected { 18 } else { 5 } {
            self.refresh()
        }
        #[cfg(target_os = "ios")]
        unsafe {
            let mut kind = 0;
            let s = kadr_read(&mut kind);
            if !s.is_null() {
                self.accept(
                    kind,
                    std::ffi::CStr::from_ptr(s).to_string_lossy().to_string(),
                )
            }
            let mut pos = 0.;
            let code = kadr_position(&mut pos);
            if code != 0 {
                if let Some(c) = self.playing.take() {
                    if code > 0 {
                        self.position(&c, pos as u64)
                    } else {
                        self.error =
                            "Не удалось открыть видео в AVPlayer. Проверьте ссылку и кодек.".into()
                    }
                }
            }
        }
    }
    #[cfg(target_os = "ios")]
    fn position(&self, c: &Card, pos: u64) {
        if !c.id.is_empty() {
            let _ = self.updates.send((
                self.server.clone(),
                c.id.clone(),
                "position".into(),
                pos.to_string(),
            ));
        }
    }
    fn favorite(&mut self, c: &Card) {
        let value = !c.favorite;
        if let Some(card) = self.cards.iter_mut().find(|v| v.id == c.id) {
            card.favorite = value
        }
        let _ = self.updates.send((
            self.server.clone(),
            c.id.clone(),
            "favorite".into(),
            value.to_string(),
        ));
    }
    fn play(&mut self, c: Card) {
        self.error.clear();
        #[cfg(windows)]
        match windows::Player::open(c, self.server.clone()) {
            Ok(player) => self.player = Some(player),
            Err(e) => self.error = e,
        }
        #[cfg(target_os = "ios")]
        unsafe {
            let s = std::ffi::CString::new(c.url.clone()).unwrap();
            kadr_play(s.as_ptr(), c.resume() as f64);
            self.playing = Some(c);
        }
    }
    fn ask(&mut self, kind: i32) {
        let value = match kind {
            1 => self.server.clone(),
            3 => self.query.clone(),
            _ => String::new(),
        };
        #[cfg(target_os = "ios")]
        unsafe {
            kadr_prompt(kind, std::ffi::CString::new(value).unwrap().as_ptr());
        }
        #[cfg(not(target_os = "ios"))]
        {
            self.dialog = kind;
            self.entry = value;
        }
    }
    fn accept(&mut self, kind: i32, value: String) {
        self.dialog = 0;
        match kind {
            1 => match api::base(&value) {
                Ok(s) => {
                    self.server = s;
                    self.connected = false;
                    self.busy = false;
                    self.cards.clear();
                    self.textures.clear();
                    self.loading.clear();
                    self.focus = 0;
                    self.query.clear();
                    self.tab = 0;
                    if fs::write(config(), &self.server).is_err() {
                        self.error = "Адрес не удалось сохранить".into()
                    }
                    self.refresh();
                }
                Err(e) => self.error = e,
            },
            2 => match api::link(&value) {
                Ok(url) => self.play(Card {
                    title: "Видео по ссылке".into(),
                    url,
                    ..Default::default()
                }),
                Err(e) => self.error = e,
            },
            3 => self.query = value,
            _ => {}
        }
    }
    fn list(&self) -> Vec<usize> {
        let query = self.query.trim().to_lowercase();
        let mut v: Vec<usize> = self
            .cards
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                (self.tab == 0 || self.tab == 1 && c.favorite || self.tab == 2 && c.watched > 0)
                    && (query.is_empty()
                        || format!("{} {} {}", c.title, c.folder, c.description)
                            .to_lowercase()
                            .contains(&query))
            })
            .map(|(i, _)| i)
            .collect();
        if self.tab == 2 {
            v.sort_by_key(|i| std::cmp::Reverse(self.cards[*i].watched))
        }
        v
    }
    fn header(&mut self, ui: &mut Ui, small: bool) {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(94., 40.), Sense::hover());
            let p = ui.painter();
            let a = r.left_center();
            p.add(Shape::convex_polygon(
                vec![a + vec2(0., -13.), a + vec2(22., 0.), a + vec2(0., 13.)],
                ACCENT,
                Stroke::NONE,
            ));
            text(p, a + vec2(29., 0.), "КАДР", 22., WHITE);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(action(
                        if small {
                            "Ссылка"
                        } else {
                            "+   Открыть ссылку"
                        },
                        true,
                    ))
                    .clicked()
                {
                    self.ask(2)
                }
                if ui.add(action("Сервер", false)).clicked() {
                    self.ask(1)
                }
                if !small {
                    let color = if self.connected {
                        Color32::from_rgb(131, 220, 170)
                    } else {
                        MUTED
                    };
                    ui.colored_label(
                        color,
                        if self.connected {
                            "В сети"
                        } else if self.busy {
                            "Подключение…"
                        } else {
                            "Нет связи"
                        },
                    );
                }
            });
        });
        ui.add_space(12.);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = if small { 8. } else { 22. };
            for (i, s) in ["Медиатека", "Избранное", "История"].iter().enumerate()
            {
                let l = ui
                    .add(
                        Label::new(
                            RichText::new(*s)
                                .size(if small { 14. } else { 17. })
                                .color(if self.tab == i { WHITE } else { MUTED }),
                        )
                        .sense(Sense::click()),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                if l.clicked() {
                    self.tab = i;
                    self.focus = 0
                }
                if self.tab == i {
                    let r = l.rect.translate(vec2(0., 7.));
                    ui.painter().line_segment(
                        [r.left_bottom(), r.right_bottom()],
                        Stroke::new(2_f32, ACCENT),
                    );
                }
            }
            if !small {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("↻").on_hover_text("Обновить").clicked() {
                        self.refresh()
                    }
                    if !self.query.is_empty() && ui.button("×").clicked() {
                        self.query.clear()
                    }
                    ui.add(
                        TextEdit::singleline(&mut self.query)
                            .hint_text("Поиск по медиатеке")
                            .margin(Margin::symmetric(10, 8))
                            .desired_width(ui.available_width().min(250.) - 20.),
                    );
                });
            }
        });
        ui.add_space(16.);
        if small {
            ui.horizontal(|ui| {
                #[cfg(target_os = "ios")]
                if ui
                    .add(action(
                        if self.query.is_empty() {
                            "Поиск"
                        } else {
                            &self.query
                        },
                        false,
                    ))
                    .clicked()
                {
                    self.ask(3)
                }
                #[cfg(not(target_os = "ios"))]
                ui.add(
                    TextEdit::singleline(&mut self.query)
                        .hint_text("Поиск")
                        .desired_width((ui.available_width() - 100.).max(40.)),
                );
                if !self.query.is_empty() && ui.button("×").clicked() {
                    self.query.clear()
                }
                if ui.button("↻").clicked() {
                    self.refresh()
                }
            });
            ui.add_space(5.);
        }
        if !self.error.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if ui.button("×").clicked() {
                    self.error.clear()
                }
                ui.colored_label(ACCENT, &self.error);
            });
            ui.add_space(6.);
        }
    }
    fn hero(&mut self, ui: &mut Ui, c: &Card, small: bool, count: usize) {
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(
            vec2(
                w,
                if small {
                    265.
                } else {
                    (w * 0.31).clamp(255., 420.)
                },
            ),
            Sense::hover(),
        );
        let p = ui.painter_at(r);
        let tex = self.image(c);
        cover(&p, r, tex.as_ref(), true);
        let mut controls = ui.new_child(UiBuilder::new().max_rect(r));
        let pad = if small { 16. } else { 35. };
        let x = r.left() + pad;
        let y = r.bottom() - pad - 40.;
        let title_size = if small { 26. } else { 40. };
        let max = if small { w - 32. } else { w * 0.58 };
        let cnt = (max / (title_size * 0.57)) as usize;
        let hint = if c.resume() > 0 {
            format!("ПРОДОЛЖИТЬ   /   {}", clock(c.resume()))
        } else if c.format == "URL" {
            "ПО ССЫЛКЕ".into()
        } else {
            "В МЕДИАТЕКЕ".into()
        };
        let extra = if !small && !c.description.is_empty() {
            34.
        } else {
            0.
        };
        text(&p, pos2(x, y - 104. - extra), &hint, 12., ACCENT);
        text(
            &p,
            pos2(x, y - 69. - extra),
            &shorten(&c.title, cnt),
            title_size,
            WHITE,
        );
        let meta = if c.duration > 0 {
            format!("{}   ·   {}", clock(c.duration), c.details())
        } else {
            c.details()
        };
        text(
            &p,
            pos2(x, y - 29. - extra),
            &shorten(&meta, (max / 8.) as usize),
            14.,
            MUTED,
        );
        if extra > 0. {
            text(
                &p,
                pos2(x, y - 27.),
                &shorten(&c.description, (max / 8.4) as usize),
                15.,
                WHITE,
            );
        }
        if controls
            .put(
                Rect::from_min_size(pos2(x, y), vec2(134., 40.)),
                action(
                    if c.resume() > 0 {
                        "▶  Продолжить"
                    } else {
                        "▶   Смотреть"
                    },
                    true,
                ),
            )
            .clicked()
        {
            self.play(c.clone())
        }
        if controls
            .put(
                Rect::from_min_size(pos2(x + 144., y), vec2(45., 40.)),
                action(if c.favorite { "♥" } else { "♡" }, false),
            )
            .on_hover_text("Избранное")
            .clicked()
        {
            self.favorite(c)
        }
        if count > 1 {
            let end = r.right() - pad;
            let top = if small { r.top() + 12. } else { y };
            for (off, s, step) in [(86., "‹", count - 1), (40., "›", 1)] {
                if controls
                    .put(
                        Rect::from_min_size(pos2(end - off, top), vec2(40., 40.)),
                        action(s, false),
                    )
                    .clicked()
                {
                    self.focus = (self.focus + step) % count
                }
            }
        }
        ui.add_space(14.);
    }
    fn tile(&mut self, ui: &mut Ui, c: &Card, r: Rect) {
        if !ui.is_rect_visible(r) {
            return;
        }
        let tex = self.image(c);
        let poster = Rect::from_min_size(r.min, vec2(r.width(), r.width() * 0.5625));
        let p = ui.painter_at(r);
        let mut controls = ui.new_child(UiBuilder::new().max_rect(r));
        let fav = Rect::from_min_size(poster.right_top() + vec2(-43., 7.), vec2(36., 34.));
        let over = ui.rect_contains_pointer(fav);
        let response = ui
            .interact(
                r,
                Id::new((&c.id, "tile")),
                if over { Sense::hover() } else { Sense::click() },
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        cover(&p, poster, tex.as_ref(), false);
        if response.hovered() {
            p.rect_stroke(poster, 12., Stroke::new(2_f32, ACCENT), StrokeKind::Inside);
        }
        if response.clicked() {
            self.play(c.clone())
        }
        if controls
            .put(fav, action(if c.favorite { "♥" } else { "♡" }, false))
            .on_hover_text("Избранное")
            .clicked()
        {
            self.favorite(c)
        }
        if c.duration > 0 {
            let t = clock(c.duration);
            let tag = Rect::from_min_size(poster.right_bottom() - vec2(72., 32.), vec2(64., 24.));
            p.rect_filled(tag, 6., Color32::from_black_alpha(195));
            p.text(
                tag.center(),
                Align2::CENTER_CENTER,
                t,
                FontId::proportional(13.),
                WHITE,
            );
            if c.resume() > 0 {
                let a = poster.left_bottom() + vec2(5., -3.);
                p.line_segment(
                    [
                        a,
                        a + vec2(
                            (poster.width() - 10.) * c.resume() as f32 / c.duration as f32,
                            0.,
                        ),
                    ],
                    Stroke::new(3_f32, ACCENT),
                );
            }
        }
        text(
            &p,
            poster.left_bottom() + vec2(1., 18.),
            &shorten(&c.title, (r.width() / 9.) as usize),
            16.,
            WHITE,
        );
        text(
            &p,
            poster.left_bottom() + vec2(1., 39.),
            &shorten(&c.details(), (r.width() / 7.3) as usize),
            13.,
            MUTED,
        );
    }
    fn library(&mut self, ui: &mut Ui, small: bool) {
        let list = self.list();
        if list.is_empty() {
            ui.add_space(55.);
            ui.vertical_centered(|ui| {
                let (a, b) = if self.server.is_empty() {
                    (
                        "Подключите сервер",
                        "Введите адрес из окна сервера или откройте прямую ссылку.",
                    )
                } else if !self.connected {
                    (
                        "Ожидание сервера",
                        "Запустите сервер и проверьте адрес подключения.",
                    )
                } else if !self.query.is_empty() {
                    ("Ничего не найдено", "Попробуйте другое название или папку.")
                } else if self.tab == 1 {
                    ("Избранное пусто", "Нажмите на сердце в углу карточки.")
                } else if self.tab == 2 {
                    ("Здесь будет история", "Запустите видео из медиатеки.")
                } else {
                    (
                        "Медиатека пуста",
                        "Положите видео или файл .url в папку media и обновите список.",
                    )
                };
                ui.heading(a);
                ui.colored_label(MUTED, b);
                ui.add_space(14.);
                if ui
                    .add(action(
                        if !self.connected {
                            "Подключить"
                        } else {
                            "Обновить"
                        },
                        true,
                    ))
                    .clicked()
                {
                    if self.connected {
                        self.refresh()
                    } else {
                        self.ask(1)
                    }
                }
            });
            return;
        }
        if self.tab == 0 && self.query.is_empty() {
            let c = self.cards[list[self.focus % list.len()]].clone();
            self.hero(ui, &c, small, list.len());
        }
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if !self.query.is_empty() {
                    "Результаты"
                } else {
                    ["Все видео", "Избранное", "История"][self.tab]
                })
                .size(22.)
                .strong(),
            );
            ui.colored_label(MUTED, list.len().to_string());
        });
        ui.add_space(5.);
        let w = ui.available_width();
        let cols = if small {
            if w > 305. {
                2
            } else {
                1
            }
        } else {
            (w / 250.).floor().max(2.) as usize
        };
        let gap = if small { 10. } else { 20. };
        let width = (w - (cols - 1) as f32 * gap) / cols as f32;
        let height = width * 0.5625 + 62.;
        for row in list.chunks(cols) {
            let (r, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
            if ui.is_rect_visible(r) {
                for (j, &idx) in row.iter().enumerate() {
                    let c = self.cards[idx].clone();
                    self.tile(
                        ui,
                        &c,
                        Rect::from_min_size(
                            r.min + vec2(j as f32 * (width + gap), 0.),
                            vec2(width, height),
                        ),
                    );
                }
            }
        }
        ui.add_space(40.);
    }
    fn ui(&mut self, ctx: &Context) {
        self.pump(ctx);
        #[cfg(windows)]
        if let Some(player) = &mut self.player {
            let close = CentralPanel::default()
                .frame(Frame::new().fill(BLACK).inner_margin(10))
                .show(ctx, |ui| player.ui(ui))
                .inner;
            if !player.error
                && !player.card.id.is_empty()
                && (close || player.last.elapsed().as_secs() >= 6)
            {
                let _ = self.updates.send((
                    player.server.clone(),
                    player.card.id.clone(),
                    "position".into(),
                    player.time.to_string(),
                ));
                player.last = Instant::now();
            }
            if close {
                if player.error {
                    self.error =
                        "Ошибка воспроизведения. Проверьте адрес, формат видео и доступ к сети."
                            .into()
                }
                self.player = None;
            }
            return;
        }
        let small = ctx.screen_rect().width() < 700.;
        let pad = if small { 14 } else { 34 };
        CentralPanel::default()
            .frame(Frame::new().fill(BLACK).inner_margin(Margin {
                left: pad,
                right: pad,
                top: if cfg!(target_os = "ios") { 58 } else { 18 },
                bottom: 0,
            }))
            .show(ctx, |ui| {
                ui.add_enabled_ui(self.dialog == 0, |ui| {
                    self.header(ui, small);
                    ScrollArea::vertical()
                        .id_salt((self.tab, &self.query))
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.library(ui, small));
                });
            });
        if self.dialog != 0 {
            let kind = self.dialog;
            Window::new(if kind == 1 {
                "Подключение к серверу"
            } else {
                "Открыть ссылку"
            })
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 70.).min(490.));
                ui.label(if kind == 1 {
                    "Полный адрес из консоли сервера, включая ключ"
                } else {
                    "Прямая ссылка HTTP или HTTPS на видео или HLS"
                });
                let response = ui.add(
                    TextEdit::singleline(&mut self.entry)
                        .desired_width(f32::INFINITY)
                        .margin(10)
                        .hint_text("http://…"),
                );
                response.request_focus();
                ui.horizontal(|ui| {
                    if ui
                        .add(action(
                            if kind == 1 {
                                "Подключить"
                            } else {
                                "Смотреть"
                            },
                            true,
                        ))
                        .clicked()
                        || ui.input(|i| i.key_pressed(Key::Enter))
                    {
                        self.accept(kind, self.entry.clone())
                    }
                    if ui.add(action("Отмена", false)).clicked()
                        || ui.input(|i| i.key_pressed(Key::Escape))
                    {
                        self.dialog = 0;
                    }
                });
            });
        }
    }
}
fn cover(p: &Painter, r: Rect, tex: Option<&TextureHandle>, hero: bool) {
    let radius = if hero { 18. } else { 12. };
    p.rect_filled(r, radius, PANEL);
    if let Some(t) = tex {
        let s = t.size_vec2();
        let fit = (r.width() / s.x).max(r.height() / s.y);
        let uv = Rect::from_center_size(pos2(0.5, 0.5), r.size() / s / fit);
        p.add(egui::epaint::RectShape::filled(r, radius, WHITE).with_texture(t.id(), uv));
    } else {
        let a = r.center() + vec2(r.width() * 0.22, 0.);
        for n in 1..6 {
            p.circle_stroke(
                a,
                r.height() * 0.1 * n as f32,
                Stroke::new(1.5_f32, Color32::from_rgb(59, 64, 78)),
            );
        }
    }
    if hero {
        let mut mesh = Mesh::default();
        for (pt, a) in [
            (r.left_top(), 216),
            (r.right_top(), 0),
            (r.right_bottom(), 65),
            (r.left_bottom(), 245),
        ] {
            mesh.colored_vertex(pt, Color32::from_black_alpha(a));
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(mesh);
    }
}

struct Stage {
    gui: egui_miniquad::EguiMq,
    renderer: Box<dyn mq::RenderingBackend>,
    app: App,
    touch: Option<(f32, f32, bool)>,
}
impl mq::EventHandler for Stage {
    fn update(&mut self) {}
    fn draw(&mut self) {
        self.renderer
            .begin_default_pass(mq::PassAction::clear_color(0.04, 0.05, 0.08, 1.));
        self.renderer.end_render_pass();
        self.gui.run(&mut *self.renderer, |_, ctx| self.app.ui(ctx));
        self.gui.draw(&mut *self.renderer);
        #[cfg(all(feature = "smoke", windows))]
        self.diagnostic();
        self.renderer.commit_frame();
        #[cfg(windows)]
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    fn mouse_motion_event(&mut self, x: f32, y: f32) {
        self.gui.mouse_motion_event(x, y)
    }
    fn mouse_wheel_event(&mut self, x: f32, y: f32) {
        self.gui.mouse_wheel_event(x, y)
    }
    fn mouse_button_down_event(&mut self, b: mq::MouseButton, x: f32, y: f32) {
        self.gui.mouse_button_down_event(b, x, y)
    }
    fn mouse_button_up_event(&mut self, b: mq::MouseButton, x: f32, y: f32) {
        self.gui.mouse_button_up_event(b, x, y)
    }
    fn char_event(&mut self, ch: char, _: mq::KeyMods, _: bool) {
        self.gui.char_event(ch)
    }
    fn key_down_event(&mut self, k: mq::KeyCode, m: mq::KeyMods, _: bool) {
        self.gui.key_down_event(k, m)
    }
    fn key_up_event(&mut self, k: mq::KeyCode, m: mq::KeyMods) {
        self.gui.key_up_event(k, m)
    }
    fn touch_event(&mut self, phase: mq::TouchPhase, _: u64, x: f32, y: f32) {
        match phase {
            mq::TouchPhase::Started => {
                self.touch = Some((x, y, false));
                self.gui.mouse_motion_event(x, y);
            }
            mq::TouchPhase::Moved => {
                if let Some((sx, sy, drag)) = self.touch {
                    if drag || (sy - y).abs() > 10. {
                        self.gui.mouse_wheel_event(0., (y - sy) / 80.);
                        self.touch = Some((sx, y, true));
                    }
                }
            }
            mq::TouchPhase::Ended => {
                if let Some((sx, sy, false)) = self.touch.take() {
                    self.gui
                        .mouse_button_down_event(mq::MouseButton::Left, sx, sy);
                    self.gui
                        .mouse_button_up_event(mq::MouseButton::Left, sx, sy);
                }
            }
            mq::TouchPhase::Cancelled => self.touch = None,
        }
    }
    #[cfg(windows)]
    fn quit_requested_event(&mut self) {
        if let Some(p) = self.app.player.take() {
            let _ = api::update(&p.server, &p.card.id, "position", p.time);
        }
    }
}
#[cfg(all(feature = "smoke", windows))]
impl Stage {
    fn diagnostic(&mut self) {
        #[link(name = "opengl32")]
        extern "system" {
            fn glReadPixels(x: i32, y: i32, w: i32, h: i32, format: u32, ty: u32, ptr: *mut u8);
        }
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        let elapsed = START.get_or_init(Instant::now).elapsed().as_millis();
        if elapsed > 20000 || !self.app.error.is_empty() {
            eprintln!("Failed: {}", self.app.error);
            std::process::exit(2)
        }
        if let Some(p) = &self.app.player {
            if p.time >= 2 {
                println!("Playback reached {} s", p.time);
                std::process::exit(0)
            }
        } else if elapsed > 1500 && !self.app.textures.is_empty() {
            let (w, h) = mq::window::screen_size();
            let mut raw = vec![0u8; w as usize * h as usize * 4];
            unsafe {
                glReadPixels(0, 0, w as i32, h as i32, 0x1908, 0x1401, raw.as_mut_ptr());
            }
            let img = image::RgbaImage::from_raw(w as u32, h as u32, raw).unwrap();
            image::imageops::flip_vertical(&img)
                .save("preview.png")
                .unwrap();
            let Some(card) = self.app.cards.iter().find(|c| c.title == "Орбита").cloned()
            else {
                std::process::exit(3)
            };
            self.app.play(card);
        }
    }
}
pub fn start() {
    mq::start(
        mq::conf::Conf {
            window_title: "Кадр".into(),
            window_width: 1180,
            window_height: 780,
            high_dpi: true,
            ..Default::default()
        },
        || {
            let mut renderer = mq::window::new_rendering_backend();
            let gui = egui_miniquad::EguiMq::new(&mut *renderer);
            let ctx = gui.egui_ctx();
            ctx.set_zoom_factor(if cfg!(target_os = "ios") {
                2.
            } else {
                mq::window::dpi_scale()
            });
            let mut style = (*ctx.style()).clone();
            style.spacing.button_padding = vec2(12., 7.);
            style.spacing.item_spacing = vec2(9., 8.);
            style.visuals = Visuals::dark();
            style.visuals.override_text_color = Some(WHITE);
            style.visuals.selection.bg_fill = ACCENT;
            style.visuals.widgets.active.bg_fill = ACCENT;
            style.visuals.window_fill = PANEL;
            style.visuals.extreme_bg_color = PANEL;
            style
                .text_styles
                .insert(TextStyle::Body, FontId::proportional(15.));
            ctx.set_style(style);
            Box::new(Stage {
                gui,
                renderer,
                app: App::new(),
                touch: None,
            })
        },
    );
}
#[cfg(target_os = "ios")]
#[no_mangle]
pub extern "C" fn kadr_start() {
    start()
}
