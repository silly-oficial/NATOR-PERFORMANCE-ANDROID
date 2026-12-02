use nator_performance::{valid_package, Action, FrameLimit, Mode, Reply, Request, Scale, PORT};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

type ResultText = Result<String, String>;

struct Device {
    serial: String,
    backup: std::path::PathBuf,
}

impl Device {
    fn adb(&self, args: &[&str]) -> ResultText {
        let out = Command::new("adb")
            .args(["-s", &self.serial])
            .args(args)
            .output()
            .map_err(|e| format!("ADB: {e}"))?;
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&out.stderr);
        if !out.status.success() || stdout.starts_with("Error:") || stdout.starts_with("Failure") {
            return Err(format!("{stdout}\n{}", stderr.trim()));
        }
        Ok(stdout)
    }

    fn shell(&self, args: &[&str]) -> ResultText {
        self.adb(&[&["shell"][..], args].concat())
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
                .map_err(|_| format!("Sem backup de {key} neste computador."))?;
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
        };
        let fps = match limit {
            FrameLimit::Default => "disable",
            FrameLimit::F30 => "30",
            FrameLimit::F45 => "45",
            FrameLimit::F60 => "60",
            FrameLimit::F90 => "90",
            FrameLimit::F120 => "120",
        };
        self.shell(&[
            "cmd",
            "game",
            "set",
            "--downscale",
            scale,
            "--fps",
            fps,
            game,
        ])?;
        self.shell(&["cmd", "game", "mode", "custom", game])?;
        self.shell(&["cmd", "game", "list-configs", game])
    }

    fn sample(&self, game: &str) -> ResultText {
        let layers = self.shell(&["dumpsys", "SurfaceFlinger", "--list"])?;
        let prefix_match = |name: &&str| {
            name.match_indices(game).any(|(start, package)| {
                let end = start + package.len();
                let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
                !name[..start].ends_with(word)
                    && !name[end..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
            })
        };
        let mut best = None::<(u64, f64)>;
        for layer in layers
            .lines()
            .filter(|name| name.starts_with("SurfaceView"))
            .filter(prefix_match)
            .take(8)
        {
            let quoted = format!("'{}'", layer.replace('\'', "'\\''"));
            let raw = self.shell(&["dumpsys", "SurfaceFlinger", "--latency", &quoted])?;
            if let Some(sample) = frame_sample(&raw) {
                if best.is_none_or(|b| sample.0 > b.0) {
                    best = Some(sample);
                }
            }
        }
        best.map(|(time, fps)| format!("{time} {fps:.1}"))
            .ok_or_else(|| "Sem amostra de uma SurfaceView do jogo selecionado.".into())
    }

    fn perform(&self, action: Action) -> ResultText {
        let package = match &action {
            Action::Launch(p)
            | Action::Restart(p)
            | Action::Mode(p, _)
            | Action::Custom(p, _, _)
            | Action::Reset(p)
            | Action::Compile(p, _)
            | Action::Diagnose(p)
            | Action::Sample(p) => Some(p),
            _ => None,
        };
        if package.is_some_and(|name| !valid_package(name)) {
            return Err("Pacote Android inválido.".into());
        }
        match action {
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
            Action::Refresh(active) => self.setting("peak_refresh_rate", "120.0", active),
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

fn valid_setting(value: &str) -> bool {
    value == "null"
        || (value.len() <= 16
            && value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            && value.parse::<f32>().is_ok_and(f32::is_finite))
}

fn frame_sample(raw: &str) -> Option<(u64, f64)> {
    let mut times: Vec<u64> = raw
        .lines()
        .skip(1)
        .filter_map(|line| line.split_whitespace().nth(1)?.parse().ok())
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

fn handle(mut stream: TcpStream, device: &Device, token: &str) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    let mut line = Vec::new();
    BufReader::new(&stream)
        .take(1024)
        .read_until(b'\n', &mut line)?;
    let result = match serde_json::from_slice::<Request>(&line) {
        Ok(request)
            if request.token.len() == token.len()
                && request
                    .token
                    .bytes()
                    .zip(token.bytes())
                    .fold(0, |different, (a, b)| different | (a ^ b))
                    == 0 =>
        {
            device.perform(request.action)
        }
        _ => Err("Conexão ADB não autorizada.".into()),
    };
    serde_json::to_writer(&mut stream, &Reply { result })?;
    stream.write_all(b"\n")
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let operation = args
        .next()
        .ok_or("Uso: nator-adb <serve|disconnect> <serial do adb devices>")?;
    let serial = args.next().ok_or("Informe o serial do adb devices.")?;
    if args.next().is_some()
        || serial.is_empty()
        || serial == "."
        || serial == ".."
        || !serial
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".:_-".contains(&b))
    {
        return Err("Serial ADB inválido.".into());
    }
    let backup = std::env::current_dir()?.join(".nator-backup").join(&serial);
    let device = Device { serial, backup };
    let port = format!("tcp:{PORT}");
    if operation == "disconnect" {
        device.adb(&["reverse", "--remove", &port])?;
        return Ok(());
    }
    if operation != "serve" {
        return Err("Use serve ou disconnect.".into());
    }
    std::fs::create_dir_all(&device.backup)?;
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|e| format!("{e}"))?;
    let token: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT))?;
    device.adb(&["reverse", "--no-rebind", &port, &port])?;
    println!("Cole este código na aba Mais do aplicativo: {token}");
    println!(
        "Sessão: {}. Mantenha este terminal aberto.",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs()
    );
    for stream in server.incoming() {
        if let Err(error) = handle(stream?, &device, &token) {
            eprintln!("Conexão encerrada: {error}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_presentations_and_skips_invalid_rows() {
        let input = "16666666\n1 100000000 1\n2 150000000 2\n3 200000000 3\n4 200000000 4\n5 9223372036854775807 5";
        assert_eq!(frame_sample(input), Some((200000000, 20.0)));
        assert_eq!(frame_sample("16666666\n0 0 0"), None);
    }

    #[test]
    fn validates_values_used_in_the_adb_shell() {
        assert!(valid_package("com.mojang.minecraftpe"));
        assert!(!valid_package("com.game;id"));
        assert!(!valid_setting("0; id"));
        assert!(valid_setting("120.0"));
    }
}
