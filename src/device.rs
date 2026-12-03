mod graphics_tuning;
mod optimization;

use crate::{valid_package, Action, FrameLimit, Mode, Scale};
use std::path::PathBuf;

type ResultText = Result<String, String>;

pub struct Device<F> {
    backup: PathBuf,
    execute: F,
}

impl<F: Fn(&[&str]) -> ResultText> Device<F> {
    pub fn new(backup: PathBuf, execute: F) -> Self {
        Self { backup, execute }
    }

    fn shell(&self, args: &[&str]) -> ResultText {
        (self.execute)(args)
    }

    fn launch(&self, game: &str) -> ResultText {
        self.shell(&[
            "monkey",
            "-p",
            game,
            "-c",
            "android.intent.category.LAUNCHER",
            "1",
        ])
    }

    fn setting(&self, key: &str, value: &str, enable: bool) -> ResultText {
        let path = self.backup.join(key);
        if enable {
            if !path.exists() {
                let original = self.shell(&["settings", "get", "system", key])?;
                if !valid_setting(&original) {
                    return Err(format!("Valor original inesperado para {key}."));
                }
                std::fs::write(&path, original).map_err(|err| err.to_string())?;
            }
            self.shell(&["settings", "put", "system", key, value])?;
            if self.shell(&["settings", "get", "system", key])? != value {
                return Err(format!("Android não confirmou {key}."));
            }
            Ok(format!("{key} = {value}"))
        } else {
            let original = std::fs::read_to_string(&path)
                .map_err(|_| format!("Sem backup de {key} nesta conexão."))?;
            if !valid_setting(&original) {
                return Err(format!("Backup inválido para {key}."));
            }
            if original == "null" {
                self.shell(&["settings", "delete", "system", key])?;
            } else {
                self.shell(&["settings", "put", "system", key, &original])?;
            }
            if self.shell(&["settings", "get", "system", key])? != original {
                return Err(format!("Android não confirmou a restauração de {key}."));
            }
            std::fs::remove_file(path).map_err(|err| err.to_string())?;
            Ok(format!("{key} restaurado."))
        }
    }

    fn graphics(&self, game: &str, scale: Scale, limit: FrameLimit) -> ResultText {
        let scale = match scale {
            Scale::Original => "disable",
            Scale::High => "0.9",
            Scale::Medium => "0.8",
            Scale::Low => "0.7",
            Scale::Lower => "0.6",
            Scale::Lowest => "0.5",
        };
        let fps = match limit {
            FrameLimit::Default => "disable",
            FrameLimit::F30 => "30",
            FrameLimit::F45 => "45",
            FrameLimit::F60 => "60",
            FrameLimit::F90 => "90",
            FrameLimit::F120 => "120",
        };
        let set = |fps: &str| {
            self.shell(&[
                "cmd",
                "game",
                "set",
                "--downscale",
                scale,
                "--fps",
                fps,
                game,
            ])
        };
        match set(fps) {
            Err(error)
                if limit == FrameLimit::Default
                    && error.to_ascii_lowercase().contains("invalid frame rate") =>
            {
                // Android 15 changed this option to accept integers only.
                set("0")?;
            }
            result => {
                result?;
            }
        }
        self.shell(&["cmd", "game", "mode", "custom", game])?;
        self.shell(&["cmd", "game", "list-configs", game])
    }

    fn raw_performance(&self, game: &str) -> ResultText {
        let configs = self
            .graphics(game, Scale::Lowest, FrameLimit::Default)
            .map_err(|error| format!("Falha no Game Mode: {error}"))?;
        let mode = self.shell(&["cmd", "game", "list-modes", game])?;
        if !raw_profile_confirmed(&mode, &configs) {
            return Err("Android não confirmou o modo personalizado com escala de 50% e sem limite extra de FPS. O jogo não foi reiniciado.".into());
        }
        self.shell(&["am", "force-stop", "--user", "current", game])?;
        let cleaned = self.shell(&["am", "kill-all"]).is_ok();
        self.launch(game)?;
        Ok(if cleaned {
            "Perfil bruto confirmado: 50% e sem limite extra. Processos em cache encerrados e jogo reaberto."
        } else {
            "Perfil bruto confirmado e jogo reaberto. Android recusou a limpeza de processos em cache."
        }.into())
    }

    fn sample(&self, game: &str) -> ResultText {
        let layers = self.shell(&["dumpsys", "-t", "1", "SurfaceFlinger", "--list"])?;
        let mut best = None::<(u64, f64)>;
        for layer in layers
            .lines()
            .filter(|name| name.contains("SurfaceView"))
            .filter(|name| game_surface(name, game))
            .take(4)
        {
            let raw = self.shell(&["dumpsys", "-t", "1", "SurfaceFlinger", "--latency", layer]);
            if let Some(sample) = raw.ok().as_deref().and_then(frame_sample) {
                if best.is_none_or(|b| sample.0 > b.0) {
                    best = Some(sample);
                }
            }
        }
        best.map(|(time, fps)| format!("{time} {fps:.1}"))
            .ok_or_else(|| "Sem amostra de uma SurfaceView do jogo selecionado.".into())
    }

    pub fn perform(&self, action: Action) -> ResultText {
        let package = match &action {
            Action::Launch(p)
            | Action::Restart(p)
            | Action::Mode(p, _)
            | Action::Custom(p, _, _)
            | Action::RawPerformance(p)
            | Action::EsDriver(p, _)
            | Action::ApplyDriver(p, _)
            | Action::CheckDriver(p)
            | Action::Reset(p)
            | Action::Compile(p, _)
            | Action::Diagnose(p)
            | Action::Sample(p)
            | Action::SampleUi(p)
            | Action::SampleLayers(p)
            | Action::AutoTrim(p)
            | Action::AutoTrimMax(p)
            | Action::BackgroundApps(p)
            | Action::BackgroundApp(p, _, _) => Some(p),
            _ => None,
        };
        if package.is_some_and(|name| !valid_package(name)) {
            return Err("Pacote Android inválido.".into());
        }
        match action {
            Action::AutoTrim(game) => self.trim_under_pressure(&game),
            Action::AutoTrimMax(game) => self.trim_maximum(&game),
            Action::RawPerformance(game) => self.raw_performance(&game),
            Action::EsDriver(game, driver) => self.es_driver(&game, driver),
            Action::ApplyDriver(game, driver) => {
                self.es_driver(&game, driver)?;
                self.shell(&["am", "force-stop", "--user", "current", &game])?;
                self.launch(&game)?;
                Ok(match driver {
                    crate::EsDriver::Angle => {
                        "Jogo reaberto. Use Verificar driver para conferir se o Vulkan carregou."
                    }
                    crate::EsDriver::Native => "Jogo reaberto com o driver normal solicitado.",
                    crate::EsDriver::Restore => "Driver anterior restaurado e jogo reaberto.",
                }
                .into())
            }
            Action::CheckDriver(game) => self.check_driver(&game),
            Action::QuickSetting(setting, enable) => self.quick_setting(setting, enable),
            Action::FixedRefresh(rate) => self.fixed_refresh(rate),
            Action::DisplaySize(preset) => self.screen_size(preset),
            Action::DisplayDensity(value) => self.screen_density(value),
            Action::BackgroundApps(game) => self.background_apps(&game),
            Action::BackgroundApp(game, package, change) => {
                if !valid_package(&package) {
                    return Err("Pacote Android inválido.".into());
                }
                self.change_background(&game, &package, change)
            }
            Action::Status => self.shell(&["getprop", "ro.product.model"]),
            Action::Games => {
                let raw = self.shell(&[
                    "cmd",
                    "package",
                    "query-activities",
                    "--brief",
                    "-a",
                    "android.intent.action.MAIN",
                    "-c",
                    "android.intent.category.LAUNCHER",
                ])?;
                let games: std::collections::BTreeSet<_> = raw
                    .lines()
                    .filter_map(|line| line.trim().split_once('/').map(|(name, _)| name))
                    .filter(|name| valid_package(name))
                    .collect();
                Ok(games.into_iter().collect::<Vec<_>>().join("\n"))
            }
            Action::Launch(game) => self.launch(&game),
            Action::Restart(game) => {
                self.shell(&["am", "force-stop", &game])?;
                self.launch(&game)
            }
            Action::Mode(game, mode) => {
                let name = match mode {
                    Mode::Standard => "standard",
                    Mode::Performance => "performance",
                    Mode::Battery => "battery",
                };
                self.shell(&["cmd", "game", "mode", name, &game])?;
                self.shell(&["cmd", "game", "list-modes", &game])
            }
            Action::Custom(game, scale, fps) => self.graphics(&game, scale, fps),
            Action::Reset(game) => {
                self.shell(&["cmd", "game", "reset", &game])?;
                self.shell(&["cmd", "game", "mode", "standard", &game])?;
                self.shell(&["cmd", "game", "list-configs", &game])
            }
            Action::Compile(game, true) => self.shell(&[
                "cmd",
                "package",
                "compile",
                "-m",
                "speed-profile",
                "-f",
                &game,
            ]),
            Action::Compile(game, false) => {
                self.shell(&["cmd", "package", "compile", "--reset", &game])
            }
            Action::Refresh(active) => {
                if self.backup.join(graphics_tuning::REFRESH_BACKUP).exists() {
                    return Err("Restaure primeiro a faixa de Hz fixada no painel de tela.".into());
                }
                self.setting("peak_refresh_rate", "120.0", active)
            }
            Action::Animations(active) => self.animations(active),
            Action::TrimBackground => self
                .shell(&["am", "kill-all"])
                .map(|_| "Solicitação de limpeza de processos em cache enviada.".into()),
            Action::Temperature => self.shell(&["dumpsys", "battery"]).map(|raw| {
                raw.lines()
                    .find_map(|line| {
                        line.trim()
                            .strip_prefix("temperature:")?
                            .trim()
                            .parse::<f32>()
                            .ok()
                    })
                    .map_or_else(
                        || "Temperatura indisponível.".to_owned(),
                        |t| format!("{:.1} °C • bateria", t / 10.0),
                    )
            }),
            Action::Diagnose(game) => {
                let mode = self.shell(&["cmd", "game", "list-modes", &game]);
                let configs = self.shell(&["cmd", "game", "list-configs", &game]);
                let display = self.shell(&["settings", "get", "system", "peak_refresh_rate"]);
                Ok(format!(
                    "Perfis: {}\nConfiguração: {}\nPreferência de tela: {}",
                    mode.unwrap_or_else(|e| e),
                    configs.unwrap_or_else(|e| e),
                    display.unwrap_or_else(|e| e)
                ))
            }
            Action::Sample(game) => self.sample(&game),
            Action::SampleLayers(game) => {
                let raw = self.shell(&[
                    "dumpsys",
                    "-t",
                    "2",
                    "SurfaceFlinger",
                    "--timestats",
                    "-dump",
                ])?;
                serde_json::to_string(&layer_counts(&raw, &game)).map_err(|error| error.to_string())
            }
            Action::SampleUi(game) => {
                let raw = self.shell(&["dumpsys", "-t", "2", "gfxinfo", &game, "framestats"])?;
                ui_frame_sample(&raw)
                    .map(|(time, fps)| format!("{time} {fps:.1}"))
                    .ok_or_else(|| "Sem quadros recentes da interface Android.".into())
            }
        }
    }

    fn animations(&self, active: bool) -> ResultText {
        let keys = [
            "window_animation_scale",
            "transition_animation_scale",
            "animator_duration_scale",
        ];
        let mut errors = Vec::new();
        for key in keys {
            let path = self.backup.join(key);
            let result = (|| -> ResultText {
                if active && !path.exists() {
                    let original = self.shell(&["settings", "get", "global", key])?;
                    if !valid_setting(&original) {
                        return Err(format!("Valor original inválido: {key}"));
                    }
                    std::fs::write(&path, original).map_err(|e| e.to_string())?;
                }
                let expected = if active {
                    "0.5".into()
                } else {
                    std::fs::read_to_string(&path).map_err(|_| format!("Sem backup: {key}"))?
                };
                if !valid_setting(&expected) {
                    return Err(format!("Backup inválido: {key}"));
                }
                if expected == "null" {
                    self.shell(&["settings", "delete", "global", key])?;
                } else {
                    self.shell(&["settings", "put", "global", key, &expected])?;
                }
                if self.shell(&["settings", "get", "global", key])? != expected {
                    return Err(format!("Android não confirmou {key}."));
                }
                if !active {
                    std::fs::remove_file(&path).map_err(|e| e.to_string())?;
                }
                Ok(String::new())
            })();
            if let Err(error) = result {
                errors.push(error);
            }
        }
        if errors.is_empty() {
            Ok("Animações verificadas.".into())
        } else {
            Err(errors.join("\n"))
        }
    }
}

fn raw_profile_confirmed(mode: &str, configs: &str) -> bool {
    let current = mode.to_ascii_lowercase();
    let is_custom = current
        .split_once("current mode:")
        .is_some_and(|(_, value)| {
            let value = value.split(',').next().unwrap_or_default().trim();
            matches!(value, "custom" | "4")
        });
    is_custom
        && configs.to_ascii_lowercase().split(']').any(|entry| {
            let fields = entry.split(',').filter_map(|field| field.split_once(':'));
            let mut custom = false;
            let mut scale = false;
            let mut uncapped = false;
            for (name, value) in fields {
                match name.rsplit('[').next().unwrap_or_default().trim() {
                    "game mode" => custom = matches!(value.trim(), "4" | "custom"),
                    "scaling" => scale = value.trim().parse::<f32>() == Ok(0.5),
                    "fps" => uncapped = matches!(value.trim(), "disable" | "0" | ""),
                    _ => {}
                }
            }
            custom && scale && uncapped
        })
}

fn valid_setting(value: &str) -> bool {
    value == "null"
        || (value.len() <= 16
            && value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            && value.parse::<f32>().is_ok_and(f32::is_finite))
}

fn game_surface(name: &str, package: &str) -> bool {
    name.contains("SurfaceView")
        && name.match_indices(package).any(|(start, _)| {
            let end = start + package.len();
            let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
            !name[..start].ends_with(word) && !name[end..].starts_with(word)
        })
}

fn layer_counts(raw: &str, game: &str) -> std::collections::BTreeMap<String, u64> {
    let mut counts = std::collections::BTreeMap::new();
    let mut layer = None;
    for line in raw.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix("layerName = ") {
            layer = game_surface(name, game).then_some(name);
        } else if let Some(total) = line.strip_prefix("totalFrames = ") {
            if let (Some(name), Ok(total)) = (layer.take(), total.parse::<u64>()) {
                let count = counts.entry(name.to_owned()).or_insert(0);
                *count = (*count).max(total);
            }
        }
    }
    counts
}

fn frame_sample(raw: &str) -> Option<(u64, f64)> {
    let times = raw
        .lines()
        .skip(1)
        .filter_map(|line| line.split_whitespace().nth(1)?.parse().ok());
    rate_for_timestamps(times)
}

fn ui_frame_sample(raw: &str) -> Option<(u64, f64)> {
    // gfxinfo records HWUI, not the game's Vulkan/OpenGL surface.
    raw.split("---PROFILEDATA---")
        .filter_map(|section| {
            let mut lines = section.trim().lines();
            let header = lines.next()?;
            if !header.starts_with("Flags,") {
                return None;
            }
            let (present, complete) = (
                header
                    .split(',')
                    .position(|column| column == "IntendedVsync")?,
                header
                    .split(',')
                    .position(|column| column == "FrameCompleted")?,
            );
            rate_for_timestamps(lines.filter_map(|line| {
                let mut columns = line.split(',');
                if columns.next()? != "0" {
                    return None;
                }
                let timestamp: u64 = columns.clone().nth(present.checked_sub(1)?)?.parse().ok()?;
                let finished: u64 = columns.nth(complete.checked_sub(1)?)?.parse().ok()?;
                (finished >= timestamp && finished < i64::MAX as u64).then_some(timestamp)
            }))
        })
        .max_by_key(|(time, _)| *time)
}

fn rate_for_timestamps(timestamps: impl IntoIterator<Item = u64>) -> Option<(u64, f64)> {
    let mut times: Vec<_> = timestamps
        .into_iter()
        .filter(|&t| t > 0 && t < i64::MAX as u64)
        .collect();
    times.sort_unstable();
    times.dedup();
    let last = *times.last()?;
    let first_index = times.partition_point(|&t| t < last.saturating_sub(1_000_000_000));
    let count = times.len() - first_index;
    if count < 3 {
        return None;
    }
    let interval = last - times[first_index];
    if interval < 100_000_000 {
        return None;
    }
    Some((last, (count - 1) as f64 * 1e9 / interval as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_profile_checks_the_active_mode_and_its_own_fps_and_scale() {
        let active = "com.game current mode: CUSTOM, available game modes: [STANDARD,CUSTOM]";
        let valid = "com.game interventions: [Name:com.game Modes: {2=[Game Mode:2,Scaling:0.8,Use Angle:false,Fps:60], 4=[Game Mode:4,Scaling:0.5,Use Angle:false,Fps:disable,Loading Boost Duration:-1]}]";
        assert!(raw_profile_confirmed(active, valid));
        assert!(!raw_profile_confirmed(
            &active.replace("mode: CUSTOM", "mode: PERFORMANCE"),
            valid
        ));
        assert!(!raw_profile_confirmed(
            active,
            &valid.replace("Fps:disable", "Fps:60")
        ));
        assert!(!raw_profile_confirmed(
            active,
            &valid.replace("Scaling:0.5", "Scaling:0.7")
        ));
    }

    #[test]
    fn no_extra_limit_supports_the_android_15_integer_syntax() {
        let device = Device::new(PathBuf::new(), |args: &[&str]| match args {
            ["cmd", "game", "set", "--downscale", "0.5", "--fps", "disable", "com.game"] => {
                Err("Invalid frame rate: 'disable'".into())
            }
            ["cmd", "game", "set", "--downscale", "0.5", "--fps", "0", "com.game"]
            | ["cmd", "game", "mode", "custom", "com.game"] => Ok(String::new()),
            ["cmd", "game", "list-configs", "com.game"] => Ok("Android accepted 0".into()),
            _ => panic!("Unexpected command: {args:?}"),
        });
        assert_eq!(
            device
                .graphics("com.game", Scale::Lowest, FrameLimit::Default)
                .as_deref(),
            Ok("Android accepted 0")
        );
    }

    #[test]
    fn raw_profile_only_restarts_after_verification() {
        for verified in [false, true] {
            let commands = std::cell::RefCell::new(Vec::new());
            let device = Device::new(PathBuf::new(), |args: &[&str]| {
                commands.borrow_mut().push(args.join(" "));
                match args {
                    ["cmd", "game", "list-configs", "com.game"] => {
                        Ok("[Game Mode:4,Scaling:0.5,Use Angle:false,Fps:disable]".into())
                    }
                    ["cmd", "game", "list-modes", "com.game"] => Ok(format!(
                        "com.game current mode: {}, available game modes: [STANDARD,CUSTOM]",
                        if verified { "CUSTOM" } else { "STANDARD" },
                    )),
                    _ => Ok(String::new()),
                }
            });
            assert_eq!(
                device
                    .perform(Action::RawPerformance("com.game".into()))
                    .is_ok(),
                verified
            );
            let commands = commands.into_inner();
            assert_eq!(
                commands[0],
                "cmd game set --downscale 0.5 --fps disable com.game"
            );
            if verified {
                assert_eq!(commands[4], "am force-stop --user current com.game");
                assert_eq!(commands[5], "am kill-all");
                assert!(commands[6].starts_with("monkey -p com.game"));
            } else {
                assert_eq!(commands.len(), 4);
            }
        }
    }

    #[test]
    fn measures_presentations_and_skips_invalid_rows() {
        let input = "16666666\n1 100000000 1\n2 150000000 2\n3 200000000 3\n4 200000000 4\n5 9223372036854775807 5";
        assert_eq!(frame_sample(input), Some((200000000, 20.0)));
        assert_eq!(frame_sample("16666666\n0 0 0"), None);
    }

    #[test]
    fn presentation_counts_exclude_other_packages_and_non_game_windows() {
        let input = "totalFrames = 1000\nlayerName = SurfaceView[com.game/.Main]#99\npackageName = com.game\ntotalFrames = 240\nlayerName = SurfaceView[com.game.plus/.Main]#99\ntotalFrames = 440\nlayerName = com.game/.Dialog\ntotalFrames = 5";
        let counts = layer_counts(input, "com.game");
        assert_eq!(
            counts.into_iter().collect::<Vec<_>>(),
            vec![("SurfaceView[com.game/.Main]#99".into(), 240)]
        );
    }

    #[test]
    fn hwui_counts_only_completed_frames_from_one_window() {
        let stats = "other data\n---PROFILEDATA---\nFlags,IntendedVsync,FrameCompleted,\n0,100000000,105000000,\n0,150000000,155000000,\n0,200000000,205000000,\n0,250000000,9223372036854775807,\n1,300000000,305000000,\n---PROFILEDATA---";
        assert_eq!(ui_frame_sample(stats), Some((200000000, 20.0)));
    }

    #[test]
    fn validates_values_used_in_the_adb_shell() {
        assert!(valid_package("com.mojang.minecraftpe"));
        assert!(!valid_package("com.game;id"));
        assert!(!valid_setting("0; id"));
        assert!(valid_setting("120.0"));
    }
}
