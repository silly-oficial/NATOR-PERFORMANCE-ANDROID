use crate::{
    overlay, shizuku, valid_token, Action, FrameLimit, Mode, Reply, Request, Scale, MAX_RESPONSE,
    MINECRAFT, PORT,
};
use android_activity::AndroidApp;
use eframe::egui::{self, Color32, RichText};
use jni::objects::JObject;
use jni::JavaVM;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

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
    let timeout = if matches!(action, Action::Sample(_) | Action::Status) {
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

#[derive(Clone)]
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

struct Nator {
    app: AndroidApp,
    tab: Tab,
    brand: Option<egui::TextureHandle>,
    controller: Option<egui::TextureHandle>,
    token: String,
    connection: Option<Connection>,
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
        let texture = |name, pixels| {
            image::load_from_memory(pixels).ok().map(|image| {
                let image = image.into_rgba8();
                let size = [image.width() as usize, image.height() as usize];
                ctx.load_texture(
                    name,
                    egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
                    Default::default(),
                )
            })
        };
        let brand = texture("nator", include_bytes!("../res/drawable/nator_icon.png"));
        let controller = texture("controller", include_bytes!("../assets/controller.jpg"));
        let game = app
            .internal_data_path()
            .and_then(|path| std::fs::read_to_string(path.join("game")).ok())
            .filter(|game| crate::valid_package(game))
            .unwrap_or_else(|| MINECRAFT.into());
        Self {
            app,
            tab: Tab::Home,
            brand,
            controller,
            token: String::new(),
            connection: None,
            use_pc: false,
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
        }
    }

    fn submit(&mut self, ctx: &egui::Context, action: Action) {
        if let Some(connection) = self.connection.clone() {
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
                        self.connection = Some(connection);
                        if !silent {
                            self.report.clear();
                        }
                    }
                }
                Ok(result) if matches!(action, Action::Games) => {
                    self.games = result
                        .lines()
                        .filter(|name| crate::valid_package(name))
                        .map(str::to_owned)
                        .collect();
                    self.report = format!("{} aplicativos disponíveis.", self.games.len());
                }
                Ok(result) => {
                    self.report = if result.is_empty() {
                        "Android aceitou o comando.".into()
                    } else {
                        result
                    }
                }
                Err(error) => {
                    if matches!(action, Action::Status) {
                        self.disconnect();
                    }
                    self.report = error;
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
                    self.report = "A conexão com o Shizuku foi encerrada.".into();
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

    fn connect_page(&mut self, ui: &mut egui::Ui) {
        use crate::ui::{heading, icon_button, power_emblem, Icon};
        ui.add_space((ui.available_height() * 0.07).clamp(12.0, 42.0));
        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
            ui.label(RichText::new("NATOR PERFORMANCE").size(11.0).color(CYAN));
            power_emblem(ui);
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
        if self.game == MINECRAFT {
            "Minecraft"
        } else {
            &self.game
        }
    }

    fn game_picker(&mut self, ui: &mut egui::Ui) {
        card(ui, "Seu jogo", |ui| {
            let mut game = self.game.clone();
            egui::ComboBox::from_id_salt("games")
                .width((ui.available_width() - 26.0).max(24.0))
                .truncate()
                .selected_text(self.game_name())
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut game, MINECRAFT.to_owned(), "Minecraft");
                    for package in &self.games {
                        if package != MINECRAFT {
                            if ui
                                .add(egui::Button::new(package).selected(game == *package).wrap())
                                .clicked()
                            {
                                game = package.clone();
                            }
                        }
                    }
                });
            if game != self.game {
                self.overlay = None;
                self.game = game;
                if let Some(path) = self.app.internal_data_path() {
                    if let Err(error) = std::fs::write(path.join("game"), &self.game) {
                        self.report = format!("Não foi possível salvar a seleção: {error}");
                    }
                }
            }
            self.action(ui, "Listar apps instalados", Action::Games);
        });
    }

    fn home(&mut self, ui: &mut egui::Ui) {
        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
            ui.add_space(7.0);
            ui.add(egui::Label::new(crate::ui::heading(self.game_name(), 29.0)).wrap());
            if let Some(controller) = &self.controller {
                let width = ui.available_width().min(440.0);
                let height = width * controller.size_vec2().y / controller.size_vec2().x;
                ui.add(
                    egui::Image::new((controller.id(), egui::vec2(width, height)))
                        .corner_radius(26),
                );
            }
        });
        if crate::ui::icon_button(
            ui,
            crate::ui::Icon::Play,
            "Abrir jogo",
            self.task.is_none(),
            true,
        )
        .clicked()
        {
            self.submit(ui.ctx(), Action::Launch(self.game.clone()));
        }
        self.game_picker(ui);
        card(ui, "Atalhos", |ui| {
            if crate::ui::icon_button(ui, crate::ui::Icon::Bolt, "Perfis de jogo", true, false)
                .clicked()
            {
                self.tab = Tab::Turbo;
            }
            if crate::ui::icon_button(ui, crate::ui::Icon::Gauge, "FPS na tela", true, false)
                .clicked()
            {
                self.tab = Tab::Monitor;
            }
        });
    }

    fn turbo(&mut self, ui: &mut egui::Ui) {
        ui.label(crate::ui::heading("Turbo", 27.0));
        self.game_picker(ui);
        card(ui, "Perfil do Android", |ui| {
            for (label, mode) in [
                ("Normal", Mode::Standard),
                ("Potente", Mode::Performance),
                ("Economia", Mode::Battery),
            ] {
                self.action(ui, label, Action::Mode(self.game.clone(), mode));
            }
        });
        card(ui, "Gráficos", |ui| {
            ui.label(RichText::new("Reabra o jogo após aplicar os ajustes.").color(MUTED));
            ui.label(RichText::new("Resolução interna").strong());
            ui.horizontal_wrapped(|ui| {
                for (label, scale) in [
                    ("Original", Scale::Original),
                    ("90%", Scale::High),
                    ("80%", Scale::Medium),
                    ("70%", Scale::Low),
                ] {
                    ui.selectable_value(&mut self.scale, scale, label);
                }
            });
            ui.label(RichText::new("Limite de FPS").strong());
            ui.horizontal_wrapped(|ui| {
                for (label, fps) in [
                    ("Padrão", FrameLimit::Default),
                    ("30", FrameLimit::F30),
                    ("45", FrameLimit::F45),
                    ("60", FrameLimit::F60),
                    ("90", FrameLimit::F90),
                    ("120", FrameLimit::F120),
                ] {
                    ui.selectable_value(&mut self.fps, fps, label);
                }
            });
            if button(ui, "Aplicar perfil", self.task.is_none(), true).clicked() {
                self.submit(
                    ui.ctx(),
                    Action::Custom(self.game.clone(), self.scale, self.fps),
                );
            }
            self.action(ui, "Reabrir jogo", Action::Restart(self.game.clone()));
            self.action(ui, "Restaurar jogo", Action::Reset(self.game.clone()));
        });
        card(ui, "Tela", |ui| {
            self.action(ui, "Solicitar 120 Hz", Action::Refresh(true));
            self.action(ui, "Restaurar taxa", Action::Refresh(false));
        });
    }

    fn monitor(&mut self, ui: &mut egui::Ui) {
        ui.label(crate::ui::heading("Monitor", 27.0));
        spotlight(ui, "FPS no jogo", |ui| {
            overlay_indicator(ui, self.overlay.is_some());
            ui.label(RichText::new("Estimativa de quadros apresentados pela camada do jogo. A disponibilidade depende da ROM.").color(MUTED));
            ui.label(RichText::new(self.game_name()).strong().color(CYAN));
            let label = if self.overlay.is_some() {
                "Desligar contador"
            } else {
                "Ligar contador no canto"
            };
            if crate::ui::icon_button(ui, crate::ui::Icon::Gauge, label, true, true).clicked() {
                self.toggle_overlay(ui.ctx());
            }
        });
        card(ui, "Diagnóstico", |ui| {
            self.action(ui, "Temperatura da bateria", Action::Temperature);
            self.action(
                ui,
                "Configuração do jogo",
                Action::Diagnose(self.game.clone()),
            );
        });
    }

    fn more(&mut self, ui: &mut egui::Ui) {
        ui.label(crate::ui::heading("Ferramentas", 27.0));
        if let Some(name) = self.connection.as_ref().map(Connection::name) {
            card(ui, "Conexão", |ui| {
                ui.label(RichText::new(name).color(CYAN));
                if let Some(model) = self.model.as_deref() {
                    ui.label(RichText::new(model).color(MUTED));
                }
                if button(ui, "Desconectar", self.task.is_none(), false).clicked() {
                    self.disconnect();
                    self.report.clear();
                }
            });
        }
        card(ui, "Preparação do jogo", |ui| {
            ui.label(RichText::new("Compila código gerenciado pelo Android. A renderização nativa e os shaders dependem do jogo.").color(MUTED));
            self.action(
                ui,
                "Otimizar abertura",
                Action::Compile(self.game.clone(), true),
            );
            self.action(
                ui,
                "Restaurar compilação",
                Action::Compile(self.game.clone(), false),
            );
        });
        card(ui, "Sistema", |ui| {
            self.action(ui, "Animações em 0,5×", Action::Animations(true));
            self.action(ui, "Restaurar animações", Action::Animations(false));
            if self.confirm_trim {
                ui.label("Aplicativos em cache podem precisar recarregar ao abrir novamente.");
                ui.vertical(|ui| {
                    if button(ui, "Cancelar", true, false).clicked() {
                        self.confirm_trim = false;
                    }
                    if button(ui, "Confirmar limpeza", true, false).clicked() {
                        self.confirm_trim = false;
                        self.submit(ui.ctx(), Action::TrimBackground);
                    }
                });
            } else if button(ui, "Liberar processos em cache", true, false).clicked() {
                self.confirm_trim = true;
            }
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
        ui.horizontal(|ui| {
            if let Some(brand) = self.brand.as_ref().filter(|_| self.tab != Tab::Home) {
                ui.add(egui::Image::new((brand.id(), egui::vec2(44.0, 44.0))).corner_radius(14));
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(crate::ui::heading("NATOR PERFORMANCE", 18.0));
                let status = self
                    .connection
                    .as_ref()
                    .map_or("Desconectado", Connection::name);
                if ui
                    .add(
                        egui::Label::new(RichText::new(status).size(12.0).color(CYAN))
                            .wrap()
                            .sense(egui::Sense::click()),
                    )
                    .clicked()
                {
                    self.tab = Tab::More;
                }
            });
        });
    }

    fn navigation(&mut self, ui: &mut egui::Ui) {
        let painter = ui.painter().clone();
        let shadow = painter.add(egui::Shape::Noop);
        let base = painter.add(egui::Shape::Noop);
        let dock = egui::Frame::new().inner_margin(4).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().button_padding.x = 1.0;
            let width = (ui.available_width() - 6.0).max(4.0) / 4.0;
            ui.horizontal(|ui| {
                for (tab, label) in [
                    (Tab::Home, "Início"),
                    (Tab::Turbo, "Turbo"),
                    (Tab::Monitor, "Monitor"),
                    (Tab::More, "Mais"),
                ] {
                    let selected = self.tab == tab;
                    let color = if selected { CYAN } else { MUTED };
                    let text = RichText::new(format!("\n{label}")).size(11.0).color(color);
                    let control = egui::Button::new(text)
                        .fill(if selected {
                            Color32::from_rgb(42, 56, 62)
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(egui::Stroke::NONE)
                        .corner_radius(19)
                        .wrap();
                    let response = ui.add_sized([width, 48.0], control);
                    draw_tab_icon(
                        ui.painter(),
                        tab,
                        egui::pos2(response.rect.center().x, response.rect.top() + 14.0),
                        color,
                    );
                    if response.clicked() {
                        self.tab = tab;
                    }
                }
            });
        });
        let rect = dock.response.rect;
        painter.set(
            shadow,
            egui::Shadow {
                offset: [0, 3],
                blur: 14,
                spread: 1,
                color: Color32::from_black_alpha(140),
            }
            .as_shape(rect, 24),
        );
        painter.set(
            base,
            gradient(
                rect,
                24.0,
                Color32::from_rgba_unmultiplied(52, 57, 61, 235),
                Color32::from_rgb(22, 24, 27),
            ),
        );
    }
}

fn draw_tab_icon(painter: &egui::Painter, tab: Tab, center: egui::Pos2, color: Color32) {
    let line = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(
            points
                .iter()
                .map(|&(x, y)| center + egui::vec2(x, y))
                .collect(),
            egui::Stroke::new(1.5, color),
        ));
    };
    match tab {
        Tab::Home => line(&[
            (-7.0, -1.0),
            (0.0, -7.0),
            (7.0, -1.0),
            (5.0, -1.0),
            (5.0, 6.0),
            (-5.0, 6.0),
            (-5.0, -1.0),
            (-7.0, -1.0),
        ]),
        Tab::Turbo => line(&[
            (2.0, -8.0),
            (-5.0, 1.0),
            (-0.8, 1.0),
            (-2.0, 8.0),
            (5.0, -1.0),
            (0.8, -1.0),
            (2.0, -8.0),
        ]),
        Tab::Monitor => line(&[
            (-8.0, 0.0),
            (-5.0, 0.0),
            (-2.5, -5.0),
            (0.5, 5.0),
            (3.5, -1.0),
            (8.0, -1.0),
        ]),
        Tab::More => {
            for x in [-5.0, 0.0, 5.0] {
                painter.circle_filled(center + egui::vec2(x, 0.0), 1.25, color);
            }
        }
    }
}

impl eframe::App for Nator {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.receive(ctx);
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
                        .add(gradient(rect, 0.0, Color32::from_rgb(43, 47, 52), BG));
                    column(ui, 460.0, |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .id_salt("conectar")
                            .show(ui, |ui| self.connect_page(ui));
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
                    .add(gradient(rect, 0.0, Color32::from_rgb(38, 40, 43), BG));
                column(ui, 600.0, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .id_salt(self.tab as u8)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 14.0;
                            ui.add_space(10.0);
                            if !self.report.is_empty() {
                                egui::CollapsingHeader::new("Retorno do Android")
                                    .default_open(true)
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(&self.report).color(MUTED));
                                    });
                            }
                            match self.tab {
                                Tab::Home => self.home(ui),
                                Tab::Turbo => self.turbo(ui),
                                Tab::Monitor => self.monitor(ui),
                                Tab::More => self.more(ui),
                            }
                            ui.add_space(8.0);
                        });
                });
            });
    }
}
