use crate::{
    overlay, valid_token, Action, FrameLimit, Mode, Reply, Request, Scale, MAX_RESPONSE, MINECRAFT,
    PORT,
};
use android_activity::AndroidApp;
use eframe::egui::{self, Color32, RichText};
use jni::objects::JObject;
use jni::JavaVM;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

const BG: Color32 = Color32::from_rgb(15, 18, 22);
const PANEL: Color32 = Color32::from_rgb(34, 39, 46);
const EDGE: Color32 = Color32::from_rgb(65, 77, 86);
const CYAN: Color32 = Color32::from_rgb(114, 223, 244);
const MUTED: Color32 = Color32::from_rgb(170, 183, 194);

pub(crate) fn request(token: &str, action: Action) -> Result<String, String> {
    if !valid_token(token) {
        return Err("Informe o código de 32 caracteres na aba Mais.".into());
    }
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, PORT));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))
        .map_err(|_| "Ponte ADB ausente. Execute nator-adb no computador.".to_owned())?;
    let timeout = if matches!(action, Action::Sample(_)) {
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
    token: String,
    model: Option<String>,
    game: String,
    games: Vec<String>,
    scale: Scale,
    fps: FrameLimit,
    report: String,
    task: Option<Receiver<(Action, Result<String, String>)>>,
    overlay: Option<overlay::Overlay>,
    confirm_trim: bool,
}

impl Nator {
    fn new(creation: &eframe::CreationContext<'_>, app: AndroidApp) -> Self {
        let ctx = &creation.egui_ctx;
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG;
        visuals.window_fill = PANEL;
        visuals.override_text_color = Some(Color32::from_rgb(241, 247, 251));
        visuals.selection.bg_fill = Color32::from_rgb(26, 80, 99);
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
        visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(38, 58, 68);
        visuals.widgets.active.bg_stroke.color = CYAN;
        ctx.set_visuals(visuals);
        ctx.style_mut(|style| {
            style.spacing.item_spacing = egui::vec2(9.0, 9.0);
            style.spacing.button_padding = egui::vec2(13.0, 10.0);
            style.spacing.interact_size.y = 44.0;
        });
        let brand = image::load_from_memory(include_bytes!("../assets/brand.webp"))
            .ok()
            .map(|sheet| {
                let image = sheet.crop_imm(2, 2, 189, 188).into_rgba8();
                let size = [image.width() as usize, image.height() as usize];
                ctx.load_texture(
                    "nator",
                    egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
                    Default::default(),
                )
            });
        let game = app
            .internal_data_path()
            .and_then(|path| std::fs::read_to_string(path.join("game")).ok())
            .filter(|game| crate::valid_package(game))
            .unwrap_or_else(|| MINECRAFT.into());
        Self {
            app,
            tab: Tab::Home,
            brand,
            token: String::new(),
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
        if self.task.is_some() {
            return;
        }
        let token = self.token.trim().to_ascii_lowercase();
        if !valid_token(&token) {
            self.report = "Conecte a ponte ADB na aba Mais.".into();
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = request(&token, action.clone());
            let _ = tx.send((action, result));
            ctx.request_repaint();
        });
        self.task = Some(rx);
        self.report = "Aguardando resposta do Android…".into();
    }

    fn receive(&mut self) {
        if let Some((action, response)) = self.task.as_ref().and_then(|task| task.try_recv().ok()) {
            self.task = None;
            match response {
                Ok(result) => {
                    if matches!(action, Action::Status) {
                        self.model = Some(result.clone());
                    }
                    if matches!(action, Action::Games) {
                        self.games = result
                            .lines()
                            .filter(|name| crate::valid_package(name))
                            .map(str::to_owned)
                            .collect();
                        self.report = format!("{} aplicativos disponíveis.", self.games.len());
                    } else {
                        self.report = if result.is_empty() {
                            "Android aceitou o comando.".into()
                        } else {
                            result
                        };
                    }
                }
                Err(error) => {
                    if matches!(action, Action::Status) {
                        self.model = None;
                    }
                    self.report = error;
                }
            }
        }
        if let Some(error) = self.overlay.as_ref().and_then(overlay::Overlay::error) {
            self.overlay = None;
            self.report = error;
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
        if self.model.is_none() {
            self.report = "Conecte a ponte ADB na aba Mais.".into();
            return;
        }
        match overlay::Overlay::start(&self.app, &self.token, &self.game, ctx.clone()) {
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

    fn card(ui: &mut egui::Ui, title: &str, contents: impl FnOnce(&mut egui::Ui)) {
        egui::Frame::new()
            .fill(PANEL.gamma_multiply(0.94))
            .stroke(egui::Stroke::new(1.0, EDGE.gamma_multiply(0.75)))
            .corner_radius(24)
            .inner_margin(18)
            .shadow(egui::Shadow {
                offset: [0, 7],
                blur: 16,
                spread: 0,
                color: Color32::from_black_alpha(105),
            })
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new(title).strong().size(18.0));
                contents(ui);
            });
    }

    fn action(&mut self, ui: &mut egui::Ui, label: &str, action: Action) {
        if ui
            .add_enabled(self.task.is_none(), egui::Button::new(label).wrap())
            .clicked()
        {
            self.submit(ui.ctx(), action);
        }
    }

    fn game_picker(&mut self, ui: &mut egui::Ui) {
        Self::card(ui, "Seu jogo", |ui| {
            let mut game = self.game.clone();
            egui::ComboBox::from_id_salt("games")
                .width(ui.available_width().min(330.0))
                .selected_text(if game == MINECRAFT {
                    "Minecraft"
                } else {
                    &game
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut game, MINECRAFT.to_owned(), "Minecraft");
                    for package in &self.games {
                        if package != MINECRAFT {
                            ui.selectable_value(&mut game, package.clone(), package);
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
        Self::card(ui, "Central de jogos", |ui| {
            if let Some(brand) = &self.brand {
                let side = ui.available_width().min(156.0);
                ui.vertical_centered(|ui| {
                    ui.add(
                        egui::Image::new((brand.id(), egui::vec2(side, side))).corner_radius(22),
                    );
                });
            }
            if ui
                .add(
                    egui::Button::new(RichText::new("▶  Abrir jogo").color(BG).strong())
                        .fill(CYAN)
                        .min_size(egui::vec2(ui.available_width(), 46.0)),
                )
                .clicked()
            {
                self.submit(ui.ctx(), Action::Launch(self.game.clone()));
            }
        });
        self.game_picker(ui);
        Self::card(ui, "Atalhos", |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Perfis de jogo").clicked() {
                    self.tab = Tab::Turbo;
                }
                if ui.button("FPS na tela").clicked() {
                    self.tab = Tab::Monitor;
                }
            });
        });
    }

    fn turbo(&mut self, ui: &mut egui::Ui) {
        self.game_picker(ui);
        Self::card(ui, "Perfil do Android", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (label, mode) in [
                    ("Normal", Mode::Standard),
                    ("Potente", Mode::Performance),
                    ("Economia", Mode::Battery),
                ] {
                    self.action(ui, label, Action::Mode(self.game.clone(), mode));
                }
            });
        });
        Self::card(ui, "Gráficos", |ui| {
            ui.label(RichText::new("Resolução interna e limite solicitado ao Android. Reinicie o jogo após aplicar.").color(MUTED));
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
            ui.horizontal_wrapped(|ui| {
                self.action(
                    ui,
                    "Aplicar perfil",
                    Action::Custom(self.game.clone(), self.scale, self.fps),
                );
                self.action(ui, "Reabrir jogo", Action::Restart(self.game.clone()));
                self.action(ui, "Restaurar jogo", Action::Reset(self.game.clone()));
            });
        });
        Self::card(ui, "Tela", |ui| {
            ui.horizontal_wrapped(|ui| {
                self.action(ui, "Solicitar 120 Hz", Action::Refresh(true));
                self.action(ui, "Restaurar taxa", Action::Refresh(false));
            });
        });
    }

    fn monitor(&mut self, ui: &mut egui::Ui) {
        Self::card(ui, "FPS no jogo", |ui| {
            ui.label(RichText::new("Estimativa de quadros apresentados pela camada do jogo. A disponibilidade depende da ROM.").color(MUTED));
            ui.label(format!("Jogo: {}", self.game));
            let label = if self.overlay.is_some() {
                "Desligar contador"
            } else {
                "Ligar contador no canto"
            };
            if ui.button(label).clicked() {
                self.toggle_overlay(ui.ctx());
            }
        });
        Self::card(ui, "Diagnóstico", |ui| {
            ui.horizontal_wrapped(|ui| {
                self.action(ui, "Temperatura da bateria", Action::Temperature);
                self.action(
                    ui,
                    "Configuração do jogo",
                    Action::Diagnose(self.game.clone()),
                );
            });
        });
    }

    fn more(&mut self, ui: &mut egui::Ui) {
        Self::card(ui, "Conexão ADB", |ui| {
            ui.label(
                RichText::new(
                    "Execute nator-adb no computador conectado e cole o código da sessão.",
                )
                .color(MUTED),
            );
            ui.add_sized(
                [ui.available_width(), 44.0],
                egui::TextEdit::singleline(&mut self.token)
                    .password(true)
                    .hint_text("Código da sessão"),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.button("Colar código").clicked() {
                    match self.clipboard() {
                        Ok(code) if valid_token(code.trim()) => {
                            self.token = code.trim().to_ascii_lowercase();
                            self.model = None;
                        }
                        _ => {
                            self.report =
                                "A área de transferência não contém um código válido.".into()
                        }
                    }
                }
                self.action(ui, "Testar conexão", Action::Status);
            });
        });
        Self::card(ui, "Preparação do jogo", |ui| {
            ui.label(RichText::new("Compila código gerenciado pelo Android. A renderização nativa e os shaders dependem do jogo.").color(MUTED));
            ui.horizontal_wrapped(|ui| {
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
        });
        Self::card(ui, "Sistema", |ui| {
            ui.horizontal_wrapped(|ui| {
                self.action(ui, "Animações em 0,5×", Action::Animations(true));
                self.action(ui, "Restaurar animações", Action::Animations(false));
            });
            if self.confirm_trim {
                ui.label("Aplicativos em cache podem precisar recarregar ao abrir novamente.");
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Cancelar").clicked() {
                        self.confirm_trim = false;
                    }
                    if ui.button("Confirmar limpeza").clicked() {
                        self.confirm_trim = false;
                        self.submit(ui.ctx(), Action::TrimBackground);
                    }
                });
            } else if ui.button("Liberar processos em cache").clicked() {
                self.confirm_trim = true;
            }
        });
    }
}

impl eframe::App for Nator {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.receive();
        let frame = egui::Frame::new()
            .fill(BG)
            .inner_margin(egui::Margin::symmetric(14, 10));
        egui::TopBottomPanel::bottom("navigation")
            .frame(frame)
            .show(ctx, |ui| {
                let width = (ui.available_width() - 27.0) / 4.0;
                ui.horizontal(|ui| {
                    for (tab, title) in [
                        (Tab::Home, "Início"),
                        (Tab::Turbo, "Turbo"),
                        (Tab::Monitor, "Monitor"),
                        (Tab::More, "Mais"),
                    ] {
                        if ui
                            .add_sized(
                                [width, 48.0],
                                egui::Button::new(title).selected(self.tab == tab),
                            )
                            .clicked()
                        {
                            self.tab = tab;
                        }
                    }
                });
            });
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            let top = ui.max_rect();
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(top.left_top(), Color32::from_rgb(41, 48, 55));
            mesh.colored_vertex(top.right_top(), Color32::from_rgb(20, 47, 58));
            mesh.colored_vertex(top.right_bottom(), BG);
            mesh.colored_vertex(top.left_bottom(), BG);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            ui.painter().add(egui::Shape::mesh(mesh));
            ui.vertical_centered(|ui| {
                ui.set_max_width(620.0);
                ui.label(RichText::new("NATOR PERFORMANCE").size(23.0).strong());
                let status = self.model.as_deref().unwrap_or("ADB desconectado");
                ui.label(RichText::new(status).color(if self.model.is_some() {
                    CYAN
                } else {
                    MUTED
                }));
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .id_salt(self.tab as u8)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 12.0;
                        ui.add_space(4.0);
                        if !self.report.is_empty() {
                            Self::card(ui, "Retorno do Android", |ui| {
                                ui.label(&self.report);
                            });
                        }
                        match self.tab {
                            Tab::Home => self.home(ui),
                            Tab::Turbo => self.turbo(ui),
                            Tab::Monitor => self.monitor(ui),
                            Tab::More => self.more(ui),
                        }
                        ui.add_space(12.0);
                    });
            });
        });
    }
}
