use crate::{
    memory_watch::MemoryWatch, BackgroundApp, BackgroundChange, EsDriver, QuickSetting, ScreenSize,
};
use crate::{
    overlay, shizuku, valid_token, Action, FrameLimit, Mode, Reply, Request, Scale, MAX_RESPONSE,
    MINECRAFT, PORT,
};
use android_activity::AndroidApp;
use eframe::egui::{self, Color32, RichText};
use jni::objects::JObject;
use jni::JavaVM;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use crate::android_info::{self, GameInfo};
use crate::ui::{
    button, card, column, gradient, overlay_indicator, spotlight, BG, CYAN, EDGE, MUTED, PANEL,
    TEXT,
};

fn pc_request(token: &str, action: Action) -> Result<String, String> {
    if !valid_token(token) {
        return Err("Informe o código de 32 caracteres na aba Mais.".into());
    }
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, PORT));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))
        .map_err(|_| "Ponte ADB ausente. Execute nator-adb no computador.".to_owned())?;
    let timeout = if matches!(
        action,
        Action::Sample(_) | Action::SampleUi(_) | Action::SampleLayers(_) | Action::Status
    ) {
        6
    } else {
        60
    };
    stream
        .set_read_timeout(Some(Duration::from_secs(timeout)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| e.to_string())?;
    serde_json::to_writer(
        &mut stream,
        &Request {
            token: token.to_owned(),
            action,
        },
    )
    .map_err(|e| e.to_string())?;
    stream.write_all(b"\n").map_err(|e| e.to_string())?;
    let mut line = Vec::new();
    BufReader::new(stream)
        .take(MAX_RESPONSE)
        .read_until(b'\n', &mut line)
        .map_err(|e| format!("Sem resposta do ADB: {e}"))?;
    serde_json::from_slice::<Reply>(&line)
        .map_err(|e| format!("Resposta ADB inválida: {e}"))?
        .result
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) enum Connection {
    Shizuku,
    Pc(String),
}

impl Connection {
    pub(crate) fn request(&self, app: &AndroidApp, action: Action) -> Result<String, String> {
        match self {
            Self::Shizuku => shizuku::request(app, action),
            Self::Pc(token) => pc_request(token, action),
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Shizuku => "Shizuku",
            Self::Pc(_) => "ADB do computador",
        }
    }
}

enum Reconnect {
    Pending {
        connection: Connection,
        deadline: Instant,
        sent: bool,
    },
    None,
}

fn saved_connection(app: &AndroidApp) -> Reconnect {
    let saved = app
        .internal_data_path()
        .and_then(|path| std::fs::read(path.join("connection.json")).ok());
    let (connection, wait) = match saved {
        Some(value) => match serde_json::from_slice::<Option<Connection>>(&value) {
            Ok(Some(Connection::Pc(token))) if valid_token(&token) => (Connection::Pc(token), 8),
            Ok(Some(Connection::Shizuku)) => (Connection::Shizuku, 8),
            _ => return Reconnect::None,
        },
        // Users who connected before this update may already have granted access.
        None => (Connection::Shizuku, 2),
    };
    Reconnect::Pending {
        connection,
        deadline: Instant::now() + Duration::from_secs(wait),
        sent: false,
    }
}

fn save_connection(app: &AndroidApp, connection: Option<&Connection>) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let path = app
        .internal_data_path()
        .ok_or("Não foi possível salvar a conexão neste aparelho.")?;
    let data = serde_json::to_vec(&connection).map_err(|error| error.to_string())?;
    let temporary = path.join("connection.tmp");
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&temporary)
        .and_then(|mut file| file.write_all(&data))
        .and_then(|_| std::fs::rename(&temporary, path.join("connection.json")))
        .map_err(|_| "Não foi possível salvar a conexão neste aparelho.".into())
}

struct TaskResult {
    connection: Connection,
    action: Action,
    response: Result<String, String>,
    silent: bool,
}

#[no_mangle]
fn android_main(app: AndroidApp) {
    let options = eframe::NativeOptions {
        android_app: Some(app.clone()),
        ..Default::default()
    };
    if let Err(error) = eframe::run_native(
        "NATOR PERFORMANCE",
        options,
        Box::new(move |creation| Ok(Box::new(Nator::new(creation, app)))),
    ) {
        eprintln!("NATOR PERFORMANCE: {error}");
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Home,
    Turbo,
    Monitor,
    More,
}

#[derive(Clone, Copy, PartialEq)]
enum TurboSection {
    Game,
    Display,
    Driver,
}
#[derive(Clone, Copy, PartialEq)]
enum ToolsSection {
    Memory,
    Apps,
    System,
}

struct Nator {
    app: AndroidApp,
    tab: Tab,
    game_info: HashMap<String, GameInfo>,
    picking_game: bool,
    vitals: [String; 4],
    next_vitals: Instant,
    last_notice: String,
    notice_until: Instant,
    diagnostic: Option<String>,
    token: String,
    connection: Option<Connection>,
    reconnect: Reconnect,
    use_pc: bool,
    shizuku_pending: bool,
    next_check: Instant,
    model: Option<String>,
    game: String,
    games: Vec<String>,
    scale: Scale,
    fps: FrameLimit,
    report: String,
    task: Option<Receiver<TaskResult>>,
    overlay: Option<overlay::Overlay>,
    confirm_trim: bool,
    confirm_close_background: bool,
    confirm_raw: bool,
    confirm_max_trim: bool,
    memory_watch: Option<MemoryWatch>,
    memory_state: String,
    screen_confirmation: Option<ScreenSize>,
    screen_choice: ScreenSize,
    density: Option<u32>,
    turbo_section: TurboSection,
    tools_section: ToolsSection,
    driver_check: Option<String>,
    background_apps: Vec<BackgroundApp>,
    background_target: Option<String>,
    background_confirmation: Option<BackgroundChange>,
}

impl Nator {
    fn new(creation: &eframe::CreationContext<'_>, app: AndroidApp) -> Self {
        let ctx = &creation.egui_ctx;
        crate::ui::install_fonts(ctx);
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG;
        visuals.window_fill = PANEL;
        visuals.override_text_color = Some(TEXT);
        visuals.extreme_bg_color = Color32::from_rgb(18, 20, 22);
        visuals.window_stroke = egui::Stroke::new(1.0, EDGE);
        visuals.selection.bg_fill = Color32::from_rgb(34, 62, 71);
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
        ] {
            widget.bg_fill = PANEL;
            widget.weak_bg_fill = PANEL;
            widget.bg_stroke = egui::Stroke::new(1.0, EDGE);
            widget.corner_radius = egui::CornerRadius::same(13);
        }
        visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(49, 54, 59);
        visuals.widgets.active.bg_stroke.color = CYAN;
        ctx.set_visuals(visuals);
        ctx.style_mut(|style| {
            style.spacing.item_spacing = egui::vec2(8.0, 9.0);
            style.spacing.button_padding = egui::vec2(13.0, 10.0);
            style.spacing.interact_size.y = 44.0;
            style
                .text_styles
                .insert(egui::TextStyle::Body, egui::FontId::proportional(15.0));
            style
                .text_styles
                .insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
        });
        let game = app
            .internal_data_path()
            .and_then(|path| std::fs::read_to_string(path.join("game")).ok())
            .filter(|game| crate::valid_package(game))
            .unwrap_or_else(|| MINECRAFT.into());
        let reconnect = saved_connection(&app);
        let token = match &reconnect {
            Reconnect::Pending {
                connection: Connection::Pc(token),
                ..
            } => token.clone(),
            _ => String::new(),
        };
        let use_pc = !token.is_empty();
        Self {
            app,
            tab: Tab::Home,
            game_info: HashMap::new(),
            picking_game: false,
            vitals: Default::default(),
            next_vitals: Instant::now(),
            last_notice: String::new(),
            notice_until: Instant::now(),
            diagnostic: None,
            token,
            connection: None,
            reconnect,
            use_pc,
            shizuku_pending: false,
            next_check: Instant::now(),
            model: None,
            game,
            games: Vec::new(),
            scale: Scale::Original,
            fps: FrameLimit::Default,
            report: String::new(),
            task: None,
            overlay: None,
            confirm_trim: false,
            confirm_close_background: false,
            confirm_raw: false,
            confirm_max_trim: false,
            memory_watch: None,
            memory_state: String::new(),
            screen_confirmation: None,
            screen_choice: ScreenSize::Percent75,
            density: None,
            turbo_section: TurboSection::Game,
            tools_section: ToolsSection::Memory,
            driver_check: None,
            background_apps: Vec::new(),
            background_target: None,
            background_confirmation: None,
        }
    }

    fn submit(&mut self, ctx: &egui::Context, action: Action) {
        if let Some(connection) = self.connection.clone() {
            if self.task.is_none() && matches!(action, Action::ApplyDriver(..)) {
                self.driver_check = None;
            }
            self.send(ctx, connection, action, false);
        }
    }

    fn send(&mut self, ctx: &egui::Context, connection: Connection, action: Action, silent: bool) {
        if self.task.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let app = self.app.clone();
        std::thread::spawn(move || {
            let response = connection.request(&app, action.clone());
            let _ = tx.send(TaskResult {
                connection,
                action,
                response,
                silent,
            });
            ctx.request_repaint();
        });
        self.task = Some(rx);
        if !silent {
            self.report = "Aguardando resposta do Android…".into();
        }
    }

    fn disconnect(&mut self) {
        self.connection = None;
        self.model = None;
        self.overlay = None;
        self.tab = Tab::Home;
        self.confirm_trim = false;
        self.confirm_close_background = false;
        self.confirm_raw = false;
        self.confirm_max_trim = false;
        self.picking_game = false;
        self.memory_watch = None;
        self.memory_state.clear();
        self.screen_confirmation = None;
        self.background_apps.clear();
        self.background_target = None;
        self.background_confirmation = None;
    }

    fn receive(&mut self, ctx: &egui::Context) {
        if let Some(TaskResult {
            connection,
            action,
            response,
            silent,
        }) = self.task.as_ref().and_then(|task| task.try_recv().ok())
        {
            self.task = None;
            match response {
                Ok(result) if matches!(action, Action::Status) => {
                    if !silent || self.connection.is_some() {
                        self.model = Some(result);
                        self.reconnect = Reconnect::None;
                        if !silent {
                            self.next_vitals = Instant::now();
                            self.report = save_connection(&self.app, Some(&connection)).err().unwrap_or_default();
                        }
                        self.connection = Some(connection);
                    }
                }
                Ok(result) if matches!(action, Action::BackgroundApps(_)) => {
                    match serde_json::from_str::<Vec<BackgroundApp>>(&result) {
                        Ok(apps) => {
                            self.background_apps = apps;
                            if self.background_target.as_ref().is_some_and(|target| {
                                !self.background_apps.iter().any(|app| &app.package == target)
                            }) { self.background_target = None; }
                            self.report = if self.background_apps.is_empty() {
                                "Nenhum app elegível encontrado.".into()
                            } else { String::new() };
                        }
                        Err(_) => self.report = "A conexão não retornou a lista de apps. Atualize a ponte ADB, se estiver usando o computador.".into(),
                    }
                }
                Ok(result) if matches!(action, Action::CheckDriver(_)) => {
                    self.driver_check = Some(result);
                    self.report.clear();
                }
                Ok(result) if matches!(action, Action::Diagnose(_)) => {
                    self.diagnostic = Some(result);
                    self.report.clear();
                }
                Ok(result) if matches!(action, Action::Games) => {
                    self.game_info.clear();
                    self.games = result
                        .lines()
                        .filter(|name| crate::valid_package(name))
                        .map(str::to_owned)
                        .collect();
                    self.report = format!("{} aplicativos disponíveis.", self.games.len());
                }
                Ok(result) => {
                    if matches!(action, Action::DisplaySize(_) | Action::DisplayDensity(_)) {
                        self.density = None;
                    }
                    if matches!(action, Action::RawPerformance(_)) {
                        self.scale = Scale::Lowest;
                        self.fps = FrameLimit::Default;
                    }
                    if let Action::BackgroundApp(_, package, change) = &action {
                        if let Some(app) = self.background_apps.iter_mut().find(|app| &app.package == package) {
                            match change {
                                BackgroundChange::Suspend => app.suspended = true,
                                BackgroundChange::Resume => app.suspended = false,
                                BackgroundChange::Stop => {}
                            }
                        }
                    }
                    self.report = if result.is_empty() {
                        "Android aceitou o comando.".into()
                    } else {
                        result
                    }
                }
                Err(error) => {
                    if matches!(action, Action::Status) {
                        self.disconnect();
                        if silent {
                            self.reconnect = Reconnect::Pending {
                                connection, deadline: Instant::now() + Duration::from_secs(8), sent: false,
                            };
                        } else {
                            self.reconnect = Reconnect::None;
                        }
                    }
                    if matches!(action, Action::CheckDriver(_)) { self.driver_check = Some(error.clone()); }
                    self.report = error;
                }
            }
        }
        self.try_reconnect(ctx);
        if let Some(result) = self.memory_watch.as_ref().and_then(MemoryWatch::update) {
            match result {
                Ok(status) => self.memory_state = status,
                Err(error) => {
                    self.memory_watch = None;
                    self.memory_state = format!("Monitor parado: {error}");
                }
            }
        }
        if let Some(error) = self.overlay.as_ref().and_then(overlay::Overlay::error) {
            self.overlay = None;
            self.report = error;
        }
        if self.shizuku_pending {
            let state = shizuku::state(&self.app);
            match state {
                3 => {
                    self.shizuku_pending = false;
                    self.send(ctx, Connection::Shizuku, Action::Status, false);
                }
                0 | 4 | 5 => {
                    self.shizuku_pending = false;
                    self.report = match state {
                        4 => "A autorização do Shizuku foi recusada.".into(),
                        5 => shizuku::error(&self.app),
                        _ => "Inicie o serviço no app Shizuku e tente novamente.".into(),
                    };
                }
                _ => {}
            }
        }
        let now = Instant::now();
        if now >= self.next_check {
            self.next_check = now + Duration::from_secs(3);
            match self.connection.clone() {
                Some(Connection::Shizuku) if shizuku::state(&self.app) != 3 => {
                    self.disconnect();
                    self.reconnect = Reconnect::Pending {
                        connection: Connection::Shizuku,
                        deadline: Instant::now() + Duration::from_secs(8),
                        sent: false,
                    };
                    self.report = "A conexão com o Shizuku foi interrompida.".into();
                }
                Some(connection @ Connection::Pc(_)) => {
                    self.send(ctx, connection, Action::Status, true)
                }
                _ => {}
            }
        }
        ctx.request_repaint_after(if self.shizuku_pending {
            Duration::from_millis(250)
        } else {
            self.next_check.saturating_duration_since(now)
        });
    }

    fn try_reconnect(&mut self, ctx: &egui::Context) {
        if self.task.is_some() {
            return;
        }
        let Reconnect::Pending {
            connection,
            deadline,
            sent,
        } = &mut self.reconnect
        else {
            return;
        };
        if Instant::now() >= *deadline || *sent {
            self.reconnect = Reconnect::None;
            return;
        }
        if matches!(connection, Connection::Shizuku) && shizuku::state(&self.app) != 3 {
            shizuku::reconnect(&self.app);
            ctx.request_repaint_after(Duration::from_millis(250));
            return;
        }
        *sent = true;
        let connection = connection.clone();
        self.send(ctx, connection, Action::Status, false);
    }

    fn connect_page(&mut self, ui: &mut egui::Ui) {
        use crate::ui::{heading, icon_button, Icon};
        ui.add_space((ui.available_height() * 0.07).clamp(12.0, 42.0));
        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
            ui.label(RichText::new("NATOR PERFORMANCE").size(11.0).color(CYAN));
            ui.add_space(14.0);
            ui.add(egui::Label::new(heading("Conectar ao Android", 29.0)).wrap());
            ui.add(
                egui::Label::new(
                    RichText::new("A conexão libera os perfis, o monitor e as ferramentas.")
                        .color(MUTED),
                )
                .wrap(),
            );
        });
        ui.add_space(16.0);
        if !self.report.is_empty() {
            ui.add(egui::Label::new(RichText::new(&self.report).color(CYAN)).wrap());
        }
        if self.use_pc {
            card(ui, "ADB pelo computador", |ui| {
                ui.label(
                    RichText::new(
                        "Execute nator-adb no computador e cole o código da sessão aqui.",
                    )
                    .color(MUTED),
                );
                ui.add_sized(
                    [ui.available_width(), 44.0],
                    egui::TextEdit::singleline(&mut self.token)
                        .password(true)
                        .desired_width(ui.available_width())
                        .hint_text("Código da sessão"),
                );
                if button(ui, "Colar código", self.task.is_none(), false).clicked() {
                    match self.clipboard() {
                        Ok(code) if valid_token(code.trim()) => {
                            self.token = code.trim().to_ascii_lowercase()
                        }
                        _ => {
                            self.report =
                                "A área de transferência não contém um código válido.".into()
                        }
                    }
                }
                if button(ui, "Verificar e conectar", self.task.is_none(), true).clicked() {
                    let token = self.token.trim().to_ascii_lowercase();
                    if valid_token(&token) {
                        self.send(ui.ctx(), Connection::Pc(token), Action::Status, false);
                    } else {
                        self.report = "Informe o código de 32 caracteres da ponte ADB.".into();
                    }
                }
            });
            if icon_button(
                ui,
                Icon::Link,
                "Usar Shizuku no celular",
                self.task.is_none(),
                false,
            )
            .clicked()
            {
                self.use_pc = false;
                self.report.clear();
            }
        } else {
            spotlight(ui, "Shizuku", |ui| {
                ui.label(RichText::new("Inicie o serviço no app Shizuku e autorize o NATOR para conectar pelo celular.").color(MUTED));
                let label = if self.shizuku_pending {
                    "Aguardando autorização…"
                } else {
                    "Conectar via Shizuku"
                };
                if icon_button(
                    ui,
                    Icon::Link,
                    label,
                    !self.shizuku_pending && self.task.is_none(),
                    true,
                )
                .clicked()
                {
                    if shizuku::state(&self.app) == 0 {
                        self.report = "Abra o app Shizuku, inicie o serviço e volte aqui.".into();
                    } else {
                        match shizuku::connect(&self.app) {
                            Ok(()) => {
                                self.shizuku_pending = true;
                                self.report.clear();
                            }
                            Err(error) => self.report = error,
                        }
                    }
                }
            });
            if icon_button(
                ui,
                Icon::Computer,
                "Usar ADB pelo computador",
                !self.shizuku_pending && self.task.is_none(),
                false,
            )
            .clicked()
            {
                self.use_pc = true;
                self.report.clear();
            }
        }
    }

    fn clipboard(&self) -> jni::errors::Result<String> {
        // NativeActivity owns both pointers for this application's lifetime.
        let vm = unsafe { JavaVM::from_raw(self.app.vm_as_ptr().cast()) }?;
        let activity = unsafe { JObject::from_raw(self.app.activity_as_ptr().cast()) };
        let mut env = vm.attach_current_thread()?;
        let service = env.new_string("clipboard")?;
        let clipboard = env
            .call_method(
                &activity,
                "getSystemService",
                "(Ljava/lang/String;)Ljava/lang/Object;",
                &[(&service).into()],
            )?
            .l()?;
        let clip = env
            .call_method(
                clipboard,
                "getPrimaryClip",
                "()Landroid/content/ClipData;",
                &[],
            )?
            .l()?;
        if clip.is_null() {
            return Ok(String::new());
        }
        let item = env
            .call_method(
                clip,
                "getItemAt",
                "(I)Landroid/content/ClipData$Item;",
                &[0.into()],
            )?
            .l()?;
        let chars = env
            .call_method(item, "getText", "()Ljava/lang/CharSequence;", &[])?
            .l()?;
        if chars.is_null() {
            return Ok(String::new());
        }
        let text = env
            .call_method(chars, "toString", "()Ljava/lang/String;", &[])?
            .l()?
            .into();
        let value = env.get_string(&text)?.into();
        Ok(value)
    }

    fn toggle_overlay(&mut self, ctx: &egui::Context) {
        if self.overlay.take().is_some() {
            self.report = "Sobreposição desligada.".into();
            return;
        }
        let Some(connection) = self.connection.clone() else {
            return;
        };
        match overlay::Overlay::start(&self.app, connection, &self.game, ctx.clone()) {
            Ok(Some(overlay)) => {
                self.overlay = Some(overlay);
                self.report = "Medindo a camada do jogo selecionado…".into();
            }
            Ok(None) => {
                self.report = "Autorize a sobreposição no Android e toque novamente.".into()
            }
            Err(error) => self.report = format!("Sobreposição indisponível: {error}"),
        }
    }

    fn action(&mut self, ui: &mut egui::Ui, label: &str, action: Action) {
        if button(ui, label, self.task.is_none(), false).clicked() {
            self.submit(ui.ctx(), action);
        }
    }

    fn game_name(&self) -> &str {
        self.game_info
            .get(&self.game)
            .map_or(&self.game, |info| &info.name)
    }

    fn game_picker(&mut self, ui: &mut egui::Ui) {
        let title = format!("Escolher jogo · {}", self.game_name());
        if crate::ui::icon_button(ui, crate::ui::Icon::Grid, &title, true, false).clicked() {
            self.picking_game = true;
            if self.games.is_empty() {
                self.submit(ui.ctx(), Action::Games);
            }
        }
    }

    fn select_game(&mut self, game: String) {
        self.picking_game = false;
        if self.game == game {
            return;
        }
        self.overlay = None;
        self.diagnostic = None;
        self.driver_check = None;
        self.confirm_raw = false;
        self.confirm_max_trim = false;
        self.memory_watch = None;
        self.memory_state.clear();
        self.background_apps.clear();
        self.background_target = None;
        self.background_confirmation = None;
        self.game = game;
        if let Some(path) = self.app.internal_data_path() {
            if let Err(error) = std::fs::write(path.join("game"), &self.game) {
                self.report = format!("Não foi possível salvar a seleção: {error}");
            }
        }
    }

    fn library(&mut self, ui: &mut egui::Ui) {
        if button(ui, "Voltar", true, false).clicked() {
            self.picking_game = false;
        }
        ui.label(crate::ui::heading("Biblioteca", 25.0));
        if button(ui, "Atualizar apps instalados", self.task.is_none(), false).clicked() {
            self.submit(ui.ctx(), Action::Games);
        }
        let mut entries = vec![self.game.clone()];
        entries.extend(
            self.games
                .iter()
                .filter(|name| **name != self.game)
                .cloned(),
        );
        let width = ui.available_width();
        for package in entries {
            let selected = package == self.game;
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(width, 61.0), egui::Sense::click());
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let game = self
                .game_info
                .entry(package.clone())
                .or_insert_with(|| android_info::game(&self.app, ui.ctx(), &package));
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    true,
                    selected,
                    &game.name,
                )
            });
            let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
            painter.add(gradient(
                rect,
                15.0,
                if selected {
                    Color32::from_rgb(43, 66, 75)
                } else {
                    PANEL
                },
                BG,
            ));
            painter.rect_stroke(
                rect,
                15,
                egui::Stroke::new(1.0, if selected { CYAN } else { EDGE }),
                egui::StrokeKind::Inside,
            );
            let icon_rect = egui::Rect::from_center_size(
                egui::pos2(rect.left() + 34.0, rect.center().y),
                egui::Vec2::splat(40.0),
            );
            if let Some(icon) = &game.icon {
                painter.image(
                    icon.id(),
                    icon_rect,
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                crate::ui::draw_icon(&painter, crate::ui::Icon::Layers, icon_rect.center(), MUTED);
            }
            for (label, y, size, color) in [
                (&game.name, 12.0, 15.0, TEXT),
                (&package, 34.0, 11.0, MUTED),
            ] {
                let text = egui::WidgetText::from(RichText::new(label).size(size)).into_galley(
                    ui,
                    Some(egui::TextWrapMode::Truncate),
                    (width - 76.0).max(1.0),
                    egui::TextStyle::Body,
                );
                painter.galley_with_override_text_color(
                    rect.min + egui::vec2(63.0, y),
                    text,
                    color,
                );
            }
            if response.clicked() {
                self.select_game(package);
                break;
            }
        }
    }

    fn diagnostics(&self, ui: &mut egui::Ui) {
        card(ui, "Diagnóstico do aparelho", |ui| {
            let tiles = [
                ("Temperatura", &self.vitals[0]),
                ("Bateria", &self.vitals[1]),
                ("Taxa da tela", &self.vitals[2]),
                ("Android", &self.vitals[3]),
            ];
            let columns = if ui.available_width() < 158.0 { 1 } else { 2 };
            for row in tiles.chunks(columns) {
                let width = (ui.available_width() - 8.0 * (columns - 1) as f32) / columns as f32;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (name, value) in row {
                        ui.allocate_ui_with_layout(
                            egui::vec2(width, 65.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                egui::Frame::new()
                                    .inner_margin(9)
                                    .fill(BG)
                                    .corner_radius(12)
                                    .show(ui, |ui| {
                                        ui.set_width((width - 18.0).max(1.0));
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(*name).size(11.0).color(MUTED),
                                            )
                                            .wrap(),
                                        );
                                        let value = if value.is_empty() { "—" } else { value };
                                        ui.add(
                                            egui::Label::new(
                                                crate::ui::heading(value, 15.0).color(CYAN),
                                            )
                                            .wrap(),
                                        );
                                    });
                            },
                        );
                    }
                });
            }
        });
    }

    fn home(&mut self, ui: &mut egui::Ui) {
        use crate::ui::{heading, icon_button, Icon};
        spotlight(ui, "Jogo selecionado", |ui| {
            ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                let icon = self
                    .game_info
                    .get(&self.game)
                    .and_then(|game| game.icon.as_ref());
                if let Some(icon) = icon {
                    let size = ui.available_width().min(92.0);
                    ui.add(
                        egui::Image::new((icon.id(), egui::Vec2::splat(size))).corner_radius(20),
                    );
                }
                ui.add(egui::Label::new(heading(self.game_name(), 24.0)).wrap());
            });
            if icon_button(ui, Icon::Play, "Abrir jogo", self.task.is_none(), true).clicked() {
                self.submit(ui.ctx(), Action::Launch(self.game.clone()));
            }
            self.game_picker(ui);
        });
        self.diagnostics(ui);
        card(ui, "Acesso rápido", |ui| {
            if icon_button(ui, Icon::Sliders, "Perfis de jogo", true, false).clicked() {
                self.tab = Tab::Turbo;
            }
            if icon_button(ui, Icon::Dial, "FPS na tela", true, false).clicked() {
                self.tab = Tab::Monitor;
            }
        });
    }

    fn turbo(&mut self, ui: &mut egui::Ui) {
        crate::ui::options(
            ui,
            &mut self.turbo_section,
            &[
                ("Jogo", TurboSection::Game),
                ("Tela", TurboSection::Display),
                ("Gráficos", TurboSection::Driver),
            ],
            3,
        );
        match self.turbo_section {
            TurboSection::Game => self.game_tuning(ui),
            TurboSection::Display => self.display_tuning(ui),
            TurboSection::Driver => self.driver_tuning(ui),
        }
    }

    fn game_tuning(&mut self, ui: &mut egui::Ui) {
        card(ui, "Seu jogo", |ui| self.game_picker(ui));
        spotlight(ui, "Mais desempenho", |ui| {
            ui.label(RichText::new("Reduz os detalhes da imagem e deixa o jogo usar seu próprio limite de quadros. O jogo será reaberto.").color(MUTED));
            if self.confirm_raw {
                ui.label("O jogo será fechado. Salve seu progresso antes de continuar.");
                if button(ui, "Aplicar e reabrir jogo", self.task.is_none(), true).clicked() {
                    self.confirm_raw = false;
                    self.submit(ui.ctx(), Action::RawPerformance(self.game.clone()));
                }
                if button(ui, "Cancelar", true, false).clicked() {
                    self.confirm_raw = false;
                }
            } else if button(ui, "Usar mais desempenho", self.task.is_none(), true).clicked() {
                self.confirm_raw = true;
            }
        });
        card(ui, "Modo de jogo", |ui| {
            ui.label(
                RichText::new("Escolha entre mais desempenho ou economia de bateria.").color(MUTED),
            );
            let mut choice = None;
            crate::ui::options(
                ui,
                &mut choice,
                &[
                    ("Normal", Some(Mode::Standard)),
                    ("Potente", Some(Mode::Performance)),
                    ("Economia", Some(Mode::Battery)),
                ],
                3,
            );
            if let Some(mode) = choice {
                self.submit(ui.ctx(), Action::Mode(self.game.clone(), mode));
            }
        });
        card(ui, "Gráficos", |ui| {
            ui.label(RichText::new("Reabra o jogo após aplicar. O limite de FPS precisa ser suportado pelo Android e pelo jogo.").color(MUTED));
            if button(ui, "Preparar perfil fluido", true, false).clicked() {
                self.scale = Scale::Lower;
                self.fps = FrameLimit::F60;
            }
            ui.label(crate::ui::heading("Nitidez do jogo", 14.0));
            crate::ui::options(
                ui,
                &mut self.scale,
                &[
                    ("Original", Scale::Original),
                    ("90%", Scale::High),
                    ("80%", Scale::Medium),
                    ("70%", Scale::Low),
                    ("60%", Scale::Lower),
                    ("50%", Scale::Lowest),
                ],
                3,
            );
            ui.label(crate::ui::heading("Quadros por segundo", 14.0));
            crate::ui::options(
                ui,
                &mut self.fps,
                &[
                    ("Do jogo", FrameLimit::Default),
                    ("30", FrameLimit::F30),
                    ("45", FrameLimit::F45),
                    ("60", FrameLimit::F60),
                    ("90", FrameLimit::F90),
                    ("120", FrameLimit::F120),
                ],
                3,
            );
            ui.label(
                RichText::new("Salve o progresso antes de aplicar. O jogo será reaberto.")
                    .color(MUTED),
            );
            if button(
                ui,
                "Aplicar e reabrir em tela cheia",
                self.task.is_none(),
                true,
            )
            .clicked()
            {
                self.submit(
                    ui.ctx(),
                    Action::ApplyGraphics(self.game.clone(), self.scale, self.fps),
                );
            }
            self.action(
                ui,
                "Reabrir em tela cheia",
                Action::Restart(self.game.clone()),
            );
            self.action(ui, "Restaurar jogo", Action::Reset(self.game.clone()));
        });
    }

    fn driver_tuning(&mut self, ui: &mut egui::Ui) {
        card(ui, "Seu jogo", |ui| self.game_picker(ui));
        spotlight(ui, "Modo gráfico", |ui| {
            ui.label(RichText::new("O modo Vulkan alternativo funciona em alguns celulares. Salve o jogo antes de testar, pois ele será reaberto.").color(MUTED));
            if button(ui, "Testar Vulkan e reabrir", self.task.is_none(), true).clicked() {
                self.submit(
                    ui.ctx(),
                    Action::ApplyDriver(self.game.clone(), EsDriver::Angle),
                );
            }
            self.action(
                ui,
                "Verificar driver",
                Action::CheckDriver(self.game.clone()),
            );
            if let Some(status) = &self.driver_check {
                ui.label(RichText::new(status).color(CYAN));
            }
            self.action(
                ui,
                "Usar normal e reabrir",
                Action::ApplyDriver(self.game.clone(), EsDriver::Native),
            );
            self.action(
                ui,
                "Desfazer e reabrir",
                Action::ApplyDriver(self.game.clone(), EsDriver::Restore),
            );
        });
    }

    fn display_tuning(&mut self, ui: &mut egui::Ui) {
        card(ui, "Tela mais fluida", |ui| {
            ui.label(RichText::new("Usa a maior velocidade de atualização que a tela informa. O jogo ainda tem seu próprio limite.").color(MUTED));
            if button(
                ui,
                "Usar maior velocidade da tela",
                self.task.is_none(),
                true,
            )
            .clicked()
            {
                if let Some(rate) = android_info::maximum_refresh(&self.app) {
                    self.submit(ui.ctx(), Action::FixedRefresh(Some(rate)));
                } else {
                    self.report = "Não foi possível descobrir a velocidade máxima da tela.".into();
                }
            }
            self.action(
                ui,
                "Desfazer ajuste de velocidade",
                Action::FixedRefresh(None),
            );
            egui::CollapsingHeader::new("Ajuste de 120 Hz").show(ui, |ui| {
                self.action(ui, "Pedir 120 Hz", Action::Refresh(true));
                self.action(ui, "Desfazer ajuste de 120 Hz", Action::Refresh(false));
            });
        });
        card(ui, "Resolução e tamanho", |ui| {
            ui.label(
                RichText::new(
                    "Reduza a resolução da tela. O tamanho de textos e botões é ajustado junto.",
                )
                .color(MUTED),
            );
            let previous = self.screen_choice;
            crate::ui::options(
                ui,
                &mut self.screen_choice,
                &[
                    ("85%", ScreenSize::Percent85),
                    ("75%", ScreenSize::Percent75),
                    ("60%", ScreenSize::Percent60),
                ],
                3,
            );
            if self.screen_choice != previous {
                self.screen_confirmation = None;
            }
            if self.screen_confirmation.is_some() {
                ui.label("O ajuste vale também fora do jogo.");
                if button(ui, "Confirmar redução", self.task.is_none(), true).clicked() {
                    let preset = self
                        .screen_confirmation
                        .take()
                        .unwrap_or(self.screen_choice);
                    self.submit(ui.ctx(), Action::DisplaySize(preset));
                }
                if button(ui, "Cancelar", true, false).clicked() {
                    self.screen_confirmation = None;
                }
            } else if button(ui, "Reduzir resolução", self.task.is_none(), true).clicked() {
                self.screen_confirmation = Some(self.screen_choice);
            }
            self.action(
                ui,
                "Restaurar tela",
                Action::DisplaySize(ScreenSize::Restore),
            );
            egui::CollapsingHeader::new("Ajustar tamanho manualmente").show(ui, |ui| {
                if let Some(current) = android_info::screen_density(&self.app) {
                    ui.label(format!("Tamanho atual: {current} DPI"));
                }
                let value = self
                    .density
                    .get_or_insert_with(|| android_info::screen_density(&self.app).unwrap_or(320));
                ui.label(crate::ui::heading(&format!("Escolhido: {value} DPI"), 16.0));
                let mut step = 0;
                crate::ui::options(
                    ui,
                    &mut step,
                    &[
                        ("−50", -50i32),
                        ("−10", -10),
                        ("−1", -1),
                        ("+1", 1),
                        ("+10", 10),
                        ("+50", 50),
                    ],
                    3,
                );
                *value = value.saturating_add_signed(step).clamp(72, 960);
                let value = *value;
                self.action(
                    ui,
                    "Aplicar tamanho manual",
                    Action::DisplayDensity(Some(value)),
                );
                self.action(
                    ui,
                    "Voltar ao tamanho automático",
                    Action::DisplayDensity(None),
                );
            });
        });
    }

    fn monitor(&mut self, ui: &mut egui::Ui) {
        spotlight(ui, "FPS no jogo", |ui| {
            let measurement = self.overlay.as_ref().map(overlay::Overlay::measurement);
            overlay_indicator(ui, measurement);
            ui.label(RichText::new("Mostra quantos quadros o jogo entrega quando o Android disponibiliza essa leitura.").color(MUTED));
            ui.label(RichText::new(self.game_name()).strong().color(CYAN));
            let label = if self.overlay.is_some() {
                "Desligar contador"
            } else {
                "Ligar contador no canto"
            };
            if crate::ui::icon_button(ui, crate::ui::Icon::Dial, label, true, true).clicked() {
                self.toggle_overlay(ui.ctx());
            }
        });
        card(ui, "Diagnóstico", |ui| {
            self.action(
                ui,
                "Configuração do jogo",
                Action::Diagnose(self.game.clone()),
            );
            if let Some(details) = &self.diagnostic {
                egui::CollapsingHeader::new("Detalhes do perfil").show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(details).size(12.0).color(MUTED)).wrap());
                });
            }
        });
    }

    fn start_memory_watch(&mut self, ctx: &egui::Context, maximum: bool) {
        if let Some(connection) = self.connection.clone() {
            self.memory_state = "Verificando jogo e RAM…".into();
            self.memory_watch = Some(MemoryWatch::start(
                self.app.clone(),
                connection,
                self.game.clone(),
                maximum,
                ctx.clone(),
            ));
        }
    }

    fn memory_tools(&mut self, ui: &mut egui::Ui) {
        card(ui, "Memória durante o jogo", |ui| {
            ui.label(
                RichText::new(
                    "Libere memória enquanto joga. A limpeza máxima verifica a cada 30 segundos.",
                )
                .color(MUTED),
            );
            if !self.memory_state.is_empty() {
                ui.label(RichText::new(&self.memory_state).color(CYAN));
            }
            if self.memory_watch.is_some() {
                if button(ui, "Parar limpeza automática", true, false).clicked() {
                    self.memory_watch = None;
                    self.memory_state = "Limpeza automática desligada.".into();
                }
            } else if self.confirm_max_trim {
                ui.label("A cada 30 segundos durante o jogo, o Android poderá fechar apps que estão parados. Eles podem demorar mais para abrir de novo.");
                if button(ui, "Ativar limpeza sem limite de RAM", true, true).clicked() {
                    self.confirm_max_trim = false;
                    self.start_memory_watch(ui.ctx(), true);
                }
                if button(ui, "Cancelar", true, false).clicked() {
                    self.confirm_max_trim = false;
                }
            } else {
                if button(ui, "Limpar quando faltar memória", true, false).clicked() {
                    self.start_memory_watch(ui.ctx(), false);
                }
                if button(ui, "Limpeza máxima", true, true).clicked() {
                    self.confirm_max_trim = true;
                }
            }
            if self.confirm_trim {
                ui.label("Aplicativos em cache podem precisar recarregar ao abrir novamente.");
                if button(ui, "Confirmar limpeza manual", self.task.is_none(), true).clicked() {
                    self.confirm_trim = false;
                    self.submit(ui.ctx(), Action::TrimBackground);
                }
                if button(ui, "Cancelar", true, false).clicked() {
                    self.confirm_trim = false;
                }
            } else if button(ui, "Limpar memória agora", true, false).clicked() {
                self.confirm_trim = true;
            }
        });
    }

    fn background_tools(&mut self, ui: &mut egui::Ui) {
        card(ui, "Apps em segundo plano", |ui| {
            ui.label(RichText::new("Encerre um app de cada vez ou suspenda sua abertura até reativá-lo. A suspensão pode interromper notificações.").color(MUTED));
            if self.confirm_close_background {
                ui.label("O Android encerrará apps abertos em segundo plano, incluindo serviços de apps elegíveis. O jogo, apps visíveis e apps essenciais ficam protegidos.");
                if button(ui, "Confirmar encerramento", self.task.is_none(), true).clicked() {
                    self.confirm_close_background = false;
                    self.submit(ui.ctx(), Action::CloseBackground(self.game.clone()));
                }
                if button(ui, "Cancelar", true, false).clicked() {
                    self.confirm_close_background = false;
                }
            } else if button(
                ui,
                "Fechar apps em segundo plano",
                self.task.is_none(),
                true,
            )
            .clicked()
            {
                self.confirm_close_background = true;
            }
            self.action(
                ui,
                "Atualizar lista de apps",
                Action::BackgroundApps(self.game.clone()),
            );
            if self.background_apps.is_empty() {
                return;
            }
            let mut target = self.background_target.clone();
            let label = target.as_deref().map_or("Selecionar app", |package| {
                &self
                    .game_info
                    .entry(package.to_owned())
                    .or_insert_with(|| android_info::game(&self.app, ui.ctx(), package))
                    .name
            });
            egui::ComboBox::from_id_salt("background-apps")
                .width((ui.available_width() - 24.0).max(24.0))
                .height(300.0)
                .truncate()
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for app in &self.background_apps {
                        let row = egui::Rect::from_min_size(
                            ui.available_rect_before_wrap().min,
                            egui::vec2(ui.available_width(), 44.0),
                        );
                        let name = if ui.is_rect_visible(row) {
                            &self
                                .game_info
                                .entry(app.package.clone())
                                .or_insert_with(|| {
                                    android_info::game(&self.app, ui.ctx(), &app.package)
                                })
                                .name
                        } else {
                            &app.package
                        };
                        let name = if app.suspended {
                            format!("{name} · suspenso")
                        } else {
                            name.to_owned()
                        };
                        if ui
                            .add(
                                egui::Button::new(name)
                                    .truncate()
                                    .selected(target.as_ref() == Some(&app.package)),
                            )
                            .clicked()
                        {
                            target = Some(app.package.clone());
                        }
                    }
                });
            if self.background_target != target {
                self.background_confirmation = None;
            }
            self.background_target = target.clone();
            let Some(package) = target else {
                return;
            };
            let suspended = self
                .background_apps
                .iter()
                .any(|app| app.package == package && app.suspended);
            if let Some(change) = self.background_confirmation {
                let name = &self
                    .game_info
                    .entry(package.clone())
                    .or_insert_with(|| android_info::game(&self.app, ui.ctx(), &package))
                    .name;
                ui.label(format!(
                    "{} {name}?",
                    if change == BackgroundChange::Stop {
                        "Encerrar"
                    } else {
                        "Suspender e encerrar"
                    }
                ));
                if button(ui, "Confirmar", self.task.is_none(), true).clicked() {
                    self.background_confirmation = None;
                    self.submit(
                        ui.ctx(),
                        Action::BackgroundApp(self.game.clone(), package, change),
                    );
                }
                if button(ui, "Cancelar", true, false).clicked() {
                    self.background_confirmation = None;
                }
            } else if suspended {
                self.action(
                    ui,
                    "Reativar app",
                    Action::BackgroundApp(self.game.clone(), package, BackgroundChange::Resume),
                );
            } else {
                if button(ui, "Encerrar app", self.task.is_none(), false).clicked() {
                    self.background_confirmation = Some(BackgroundChange::Stop);
                }
                if button(ui, "Congelar app", self.task.is_none(), false).clicked() {
                    self.background_confirmation = Some(BackgroundChange::Suspend);
                }
            }
        });
    }

    fn more(&mut self, ui: &mut egui::Ui) {
        crate::ui::options(
            ui,
            &mut self.tools_section,
            &[
                ("Memória", ToolsSection::Memory),
                ("Apps", ToolsSection::Apps),
                ("Sistema", ToolsSection::System),
            ],
            3,
        );
        match self.tools_section {
            ToolsSection::Memory => self.memory_tools(ui),
            ToolsSection::Apps => self.background_tools(ui),
            ToolsSection::System => self.system_tools(ui),
        }
    }

    fn system_tools(&mut self, ui: &mut egui::Ui) {
        if let Some(name) = self.connection.as_ref().map(Connection::name) {
            card(ui, "Conexão", |ui| {
                ui.label(RichText::new(name).color(CYAN));
                if let Some(model) = self.model.as_deref() {
                    ui.label(RichText::new(model).color(MUTED));
                }
                if button(ui, "Desconectar", self.task.is_none(), false).clicked() {
                    self.disconnect();
                    self.reconnect = Reconnect::None;
                    self.token.clear();
                    self.report = save_connection(&self.app, None).err().unwrap_or_default();
                }
            });
        }
        card(ui, "Preparação do jogo", |ui| {
            ui.label(
                RichText::new("O Android prepara partes do jogo para tentar abrir mais rápido.")
                    .color(MUTED),
            );
            self.action(
                ui,
                "Otimizar abertura",
                Action::Compile(self.game.clone(), true),
            );
            self.action(
                ui,
                "Desfazer preparo",
                Action::Compile(self.game.clone(), false),
            );
        });
        card(ui, "Ajustes rápidos", |ui| {
            self.action(
                ui,
                "Tirar desfoque das janelas",
                Action::QuickSetting(QuickSetting::Blur, true),
            );
            self.action(
                ui,
                "Pausar avisos na tela",
                Action::QuickSetting(QuickSetting::FloatingAlerts, true),
            );
            self.action(ui, "Animações mais rápidas", Action::Animations(true));
            egui::CollapsingHeader::new("Desfazer ajustes").show(ui, |ui| {
                self.action(
                    ui,
                    "Restaurar desfoque",
                    Action::QuickSetting(QuickSetting::Blur, false),
                );
                self.action(
                    ui,
                    "Restaurar avisos",
                    Action::QuickSetting(QuickSetting::FloatingAlerts, false),
                );
                self.action(ui, "Restaurar animações", Action::Animations(false));
            });
        });
    }
}

// The native surface can extend under system bars, unlike a regular Android view.
fn safe_insets(app: &AndroidApp, pixels_per_point: f32) -> egui::Margin {
    let Some(surface) = app.native_window() else {
        return egui::Margin::ZERO;
    };
    let content = app.content_rect();
    let width = surface.width();
    let height = surface.height();
    let [mut left, mut right, mut top, mut bottom] = if content.right > content.left
        && content.bottom > content.top
        && content.right <= width
        && content.bottom <= height
    {
        [
            content.left,
            width - content.right,
            content.top,
            height - content.bottom,
        ]
    } else {
        [0; 4]
    };

    let insets = (|| -> jni::errors::Result<Option<[i32; 4]>> {
        // NativeActivity retains the VM and activity for the application's lifetime.
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
        let mut env = vm.attach_current_thread()?;
        env.with_local_frame(8, |env| {
            let window = env
                .call_method(&activity, "getWindow", "()Landroid/view/Window;", &[])?
                .l()?;
            let decor = env
                .call_method(window, "getDecorView", "()Landroid/view/View;", &[])?
                .l()?;
            let decor_width = env.call_method(&decor, "getWidth", "()I", &[])?.i()?;
            let decor_height = env.call_method(&decor, "getHeight", "()I", &[])?.i()?;
            if decor_width != width || decor_height != height {
                // A smaller surface may already exclude the system bars.
                return Ok(None);
            }
            let insets = env
                .call_method(
                    decor,
                    "getRootWindowInsets",
                    "()Landroid/view/WindowInsets;",
                    &[],
                )?
                .l()?;
            if insets.is_null() {
                return Ok(None);
            }
            let mut edges = [0; 4];
            let cutout = env
                .get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?
                .i()?;
            if cutout >= 30 {
                let bars = env
                    .call_static_method("android/view/WindowInsets$Type", "systemBars", "()I", &[])?
                    .i()?;
                let cutout = env
                    .call_static_method(
                        "android/view/WindowInsets$Type",
                        "displayCutout",
                        "()I",
                        &[],
                    )?
                    .i()?;
                let safe = env
                    .call_method(
                        insets,
                        "getInsets",
                        "(I)Landroid/graphics/Insets;",
                        &[(bars | cutout).into()],
                    )?
                    .l()?;
                for (value, name) in edges.iter_mut().zip(["left", "right", "top", "bottom"]) {
                    *value = env.get_field(&safe, name, "I")?.i()?;
                }
            } else {
                for (value, getter) in edges.iter_mut().zip([
                    "getSystemWindowInsetLeft",
                    "getSystemWindowInsetRight",
                    "getSystemWindowInsetTop",
                    "getSystemWindowInsetBottom",
                ]) {
                    *value = env.call_method(&insets, getter, "()I", &[])?.i()?;
                }
            }
            Ok(Some(edges))
        })
    })();
    if let Ok(Some([l, r, t, b])) = insets {
        left = left.max(l);
        right = right.max(r);
        top = top.max(t);
        bottom = bottom.max(b);
    }
    let points = |value: i32| (value as f32 / pixels_per_point).ceil().clamp(0.0, 100.0) as i8;
    egui::Margin {
        left: points(left),
        right: points(right),
        top: points(top),
        bottom: points(bottom),
    }
}

impl Nator {
    fn header(&mut self, ui: &mut egui::Ui) {
        let title = match self.tab {
            Tab::Home => "Início",
            Tab::Turbo => "Turbo",
            Tab::Monitor => "Monitor",
            Tab::More => "Ferramentas",
        };
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let status = self
                .connection
                .as_ref()
                .map_or("Desconectado", Connection::name);
            if ui
                .add(
                    egui::Label::new(RichText::new(status).size(11.0).color(CYAN))
                        .wrap()
                        .sense(egui::Sense::click()),
                )
                .clicked()
            {
                self.tab = Tab::More;
                self.tools_section = ToolsSection::System;
            }
            ui.label(crate::ui::heading(title, 25.0));
        });
    }

    fn navigation(&mut self, ui: &mut egui::Ui) {
        use crate::ui::{tab, Icon};
        let painter = ui.painter().clone();
        let shadow = painter.add(egui::Shape::Noop);
        let base = painter.add(egui::Shape::Noop);
        let dock = egui::Frame::new().inner_margin(5).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let width = (ui.available_width() - 6.0).max(4.0) / 4.0;
            ui.horizontal(|ui| {
                for (target, label, icon) in [
                    (Tab::Home, "Início", Icon::Layers),
                    (Tab::Turbo, "Turbo", Icon::Sliders),
                    (Tab::Monitor, "Monitor", Icon::Dial),
                    (Tab::More, "Mais", Icon::Grid),
                ] {
                    if tab(ui, label, icon, width, self.tab == target).clicked() {
                        self.tab = target;
                        self.picking_game = false;
                    }
                }
            });
        });
        let rect = dock.response.rect;
        painter.set(
            shadow,
            egui::Shadow {
                offset: [0, 5],
                blur: 15,
                spread: 1,
                color: Color32::from_black_alpha(150),
            }
            .as_shape(rect, 24),
        );
        painter.set(
            base,
            gradient(
                rect,
                24.0,
                Color32::from_rgba_unmultiplied(48, 55, 61, 225),
                Color32::from_rgb(21, 23, 26),
            ),
        );
    }
}

impl eframe::App for Nator {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.receive(ctx);
        if self.connection.is_some() {
            self.game_info
                .entry(self.game.clone())
                .or_insert_with(|| android_info::game(&self.app, ctx, &self.game));
            if self.tab == Tab::Home && Instant::now() >= self.next_vitals {
                self.vitals = android_info::vitals(&self.app);
                self.next_vitals = Instant::now() + Duration::from_secs(5);
            }
        }
        let safe = safe_insets(&self.app, ctx.pixels_per_point());
        let margin = if ctx.screen_rect().width() < 350.0 {
            10
        } else {
            16
        };
        let horizontal = egui::Margin {
            left: margin + safe.left,
            right: margin + safe.right,
            top: 0,
            bottom: 0,
        };
        let frame = |top, bottom| {
            egui::Frame::new().fill(BG).inner_margin(egui::Margin {
                top,
                bottom,
                ..horizontal
            })
        };

        if self.connection.is_none() {
            egui::CentralPanel::default()
                .frame(frame(8 + safe.top, 8 + safe.bottom))
                .show(ctx, |ui| {
                    let rect = ui.max_rect().expand(f32::from(margin));
                    ui.painter()
                        .add(gradient(rect, 0.0, Color32::from_rgb(37, 43, 47), BG));
                    column(ui, 460.0, |ui| {
                        crate::ui::touch_scroll(ui, 5, |ui| {
                            if matches!(self.reconnect, Reconnect::Pending { .. }) {
                                ui.add_space(38.0);
                                ui.label(crate::ui::heading("Reconectando…", 24.0));
                                ui.spinner();
                            } else {
                                self.connect_page(ui);
                            }
                        });
                    });
                });
            return;
        }

        egui::TopBottomPanel::top("header")
            .frame(frame(10 + safe.top, 10))
            .show(ctx, |ui| {
                column(ui, 600.0, |ui| self.header(ui));
            });
        egui::TopBottomPanel::bottom("navigation")
            .frame(frame(7, 7 + safe.bottom))
            .show(ctx, |ui| {
                column(ui, 600.0, |ui| self.navigation(ui));
            });
        egui::CentralPanel::default()
            .frame(frame(0, 0))
            .show(ctx, |ui| {
                let rect = ui.max_rect().expand(f32::from(margin));
                ui.painter()
                    .add(gradient(rect, 0.0, Color32::from_rgb(37, 43, 47), BG));
                column(ui, 600.0, |ui| {
                    let id = if self.picking_game {
                        4
                    } else {
                        match (self.tab, self.turbo_section, self.tools_section) {
                            (Tab::Turbo, TurboSection::Display, _) => 6,
                            (Tab::Turbo, TurboSection::Driver, _) => 7,
                            (Tab::More, _, ToolsSection::Apps) => 8,
                            (Tab::More, _, ToolsSection::System) => 9,
                            _ => self.tab as u8,
                        }
                    };
                    crate::ui::touch_scroll(ui, id, |ui| {
                        ui.spacing_mut().item_spacing.y = 12.0;
                        ui.add_space(10.0);
                        if self.picking_game {
                            self.library(ui);
                        } else {
                            match self.tab {
                                Tab::Home => self.home(ui),
                                Tab::Turbo => self.turbo(ui),
                                Tab::Monitor => self.monitor(ui),
                                Tab::More => self.more(ui),
                            }
                        }
                        ui.add_space(12.0);
                    });
                });
            });
        if self.last_notice != self.report {
            self.last_notice.clone_from(&self.report);
            self.notice_until = Instant::now() + Duration::from_secs(4);
        }
        if !self.report.is_empty() && Instant::now() < self.notice_until {
            egui::Area::new("status-notice".into())
                .anchor(
                    egui::Align2::CENTER_BOTTOM,
                    [0.0, -f32::from(safe.bottom) - 82.0],
                )
                .interactable(false)
                .show(ctx, |ui| {
                    let width = (ctx.screen_rect().width() - 32.0).clamp(120.0, 400.0);
                    ui.set_max_width(width);
                    egui::Frame::new()
                        .fill(PANEL)
                        .corner_radius(12)
                        .inner_margin(10)
                        .show(ui, |ui| {
                            let first_line: String = self
                                .report
                                .lines()
                                .next()
                                .unwrap_or_default()
                                .chars()
                                .take(115)
                                .collect();
                            ui.add(egui::Label::new(RichText::new(first_line).size(12.0)).wrap());
                        });
                });
            ctx.request_repaint_after(self.notice_until.saturating_duration_since(Instant::now()));
        }
    }
}
