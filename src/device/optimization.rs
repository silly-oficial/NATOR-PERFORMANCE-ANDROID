use super::{Device, ResultText};
use crate::{valid_package, BackgroundApp, BackgroundChange, ScreenSize};
use std::fs;
use std::path::PathBuf;

impl<F: Fn(&[&str]) -> ResultText> Device<F> {
    pub(super) fn screen_size(&self, preset: ScreenSize) -> ResultText {
        let current = self.shell(&["wm", "size"])?;
        let physical =
            display_size(&current, "Physical size:").ok_or("Resolução física indisponível.")?;
        let before = display_size(&current, "Override size:");
        if current
            .lines()
            .any(|line| line.trim().starts_with("Override size:"))
            && before.is_none()
        {
            return Err("Não foi possível confirmar o ajuste atual da tela.".into());
        }
        let path = self.backup.join("display-size");
        let (expected, argument) = match preset {
            ScreenSize::Restore => {
                let saved = fs::read_to_string(&path)
                    .map_err(|_| "Nenhuma resolução salva nesta conexão.")?;
                if saved == "reset" {
                    (None, saved)
                } else {
                    let saved = parse_size(&saved).ok_or("Backup da resolução inválido.")?;
                    (Some(saved), dimensions(saved))
                }
            }
            ScreenSize::Percent85 | ScreenSize::Percent75 | ScreenSize::Percent60 => {
                let percent = match preset {
                    ScreenSize::Percent85 => 85,
                    ScreenSize::Percent75 => 75,
                    _ => 60,
                };
                let sizes = scaled_size(physical, percent);
                if sizes.0.min(sizes.1) < 320 {
                    return Err("A resolução resultante seria pequena demais.".into());
                }
                if !path.exists() {
                    let saved = before.map_or_else(|| "reset".into(), dimensions);
                    fs::write(&path, saved).map_err(|error| error.to_string())?;
                }
                (Some(sizes), dimensions(sizes))
            }
        };
        self.shell(&["wm", "size", &argument])?;
        let after = self.shell(&["wm", "size"])?;
        let verified = display_size(&after, "Override size:");
        let reset_ok = expected.is_none()
            && !after.contains("Override size:")
            && display_size(&after, "Physical size:").is_some();
        if !reset_ok && (expected.is_none() || verified != expected) {
            return Err(
                "Android não confirmou a resolução solicitada. O backup foi conservado.".into(),
            );
        }
        if preset == ScreenSize::Restore {
            fs::remove_file(path).map_err(|error| error.to_string())?;
        }
        Ok(format!(
            "Resolução da tela: {}",
            dimensions(verified.unwrap_or(physical))
        ))
    }

    fn active_user(&self) -> ResultText {
        let user = self.shell(&["am", "get-current-user"])?;
        let user = user
            .trim()
            .parse::<u32>()
            .map_err(|_| "Usuário atual do Android indisponível.")?;
        Ok(user.to_string())
    }

    fn installed_third_party(&self, user: &str) -> Result<Vec<String>, String> {
        self.shell(&["cmd", "package", "list", "packages", "-3", "--user", user])
            .map(|raw| {
                raw.lines()
                    .filter_map(|line| line.trim().strip_prefix("package:"))
                    .filter(|package| valid_package(package))
                    .map(str::to_owned)
                    .collect()
            })
    }

    fn protected_apps(&self, user: &str, game: &str) -> Result<Vec<String>, String> {
        let homes = self.shell(&[
            "cmd",
            "package",
            "query-activities",
            "--brief",
            "--user",
            user,
            "-a",
            "android.intent.action.MAIN",
            "-c",
            "android.intent.category.HOME",
        ])?;
        let keyboard = self.shell(&[
            "settings",
            "--user",
            user,
            "get",
            "secure",
            "default_input_method",
        ])?;
        let keyboard_package = keyboard.trim().split_once('/').map(|(package, _)| package);
        if keyboard_package.is_none_or(|package| !valid_package(package)) {
            return Err("Não foi possível identificar o teclado ativo.".into());
        }
        let mut protected = vec![
            game.to_owned(),
            "com.crias.gameturbo".into(),
            "moe.shizuku.privileged.api".into(),
            "rikka.sui".into(),
        ];
        let home_packages: Vec<_> = homes.lines().filter_map(component_package).collect();
        if home_packages.is_empty() {
            return Err("Não foi possível identificar o launcher do Android.".into());
        }
        protected.extend(home_packages.into_iter().map(str::to_owned));
        protected.extend(keyboard_package.map(str::to_owned));
        Ok(protected)
    }

    pub(super) fn background_apps(&self, game: &str) -> ResultText {
        let user = self.active_user()?;
        let protected = self.protected_apps(&user, game)?;
        let mut apps: Vec<_> = self
            .installed_third_party(&user)?
            .into_iter()
            .filter_map(|package| {
                let suspended = self.suspension_record(&user, &package).is_file();
                (suspended || !protected.contains(&package))
                    .then_some(BackgroundApp { package, suspended })
            })
            .collect();
        apps.sort_unstable_by(|left, right| {
            right
                .suspended
                .cmp(&left.suspended)
                .then(left.package.cmp(&right.package))
        });
        serde_json::to_string(&apps).map_err(|error| error.to_string())
    }

    fn suspension_record(&self, user: &str, package: &str) -> PathBuf {
        self.backup.join(format!("suspension-{user}-{package}"))
    }

    fn suspended(&self, user: &str, package: &str) -> Result<bool, String> {
        let dump = self.shell(&["dumpsys", "-t", "3", "package", package])?;
        suspension_state(&dump, user)
            .ok_or("Android não informou o estado de suspensão deste app.".into())
    }

    pub(super) fn change_background(
        &self,
        game: &str,
        package: &str,
        change: BackgroundChange,
    ) -> ResultText {
        let user = self.active_user()?;
        if !self
            .installed_third_party(&user)?
            .iter()
            .any(|installed| installed == package)
        {
            return Err("Selecione um aplicativo instalado pelo usuário.".into());
        }
        let record = self.suspension_record(&user, package);
        if change == BackgroundChange::Resume {
            if !record.is_file() {
                return Err("Este app não foi suspenso pelo NATOR nesta conexão.".into());
            }
            if self.suspended(&user, package)? {
                self.shell(&["cmd", "package", "unsuspend", "--user", &user, package])?;
                if self.suspended(&user, package)? {
                    return Err("O Android ainda informa uma suspensão ativa.".into());
                }
            }
            fs::remove_file(record).map_err(|error| error.to_string())?;
            return Ok("App reativado.".into());
        }

        if self
            .protected_apps(&user, game)?
            .iter()
            .any(|protected| protected == package)
        {
            return Err(
                "O jogo, o teclado, a tela inicial e os apps da conexão estão protegidos.".into(),
            );
        }
        let activities = self.shell(&["dumpsys", "-t", "3", "activity", "activities"])?;
        let resumed = resumed_packages(&activities);
        if resumed.is_empty() || resumed.contains(&package) {
            return Err("O app deve estar em segundo plano antes desta operação.".into());
        }

        if change == BackgroundChange::Suspend {
            if self.suspended(&user, package)? {
                return Err("O Android já informa uma suspensão ativa para este app.".into());
            }
            // Write first so an interrupted request can still be restored.
            fs::write(&record, "suspended-by-nator").map_err(|error| error.to_string())?;
            self.shell(&["cmd", "package", "suspend", "--user", &user, package])?;
            if !self.suspended(&user, package)? {
                fs::remove_file(record).map_err(|error| error.to_string())?;
                return Err("O Android recusou a suspensão deste app.".into());
            }
        }

        self.shell(&["am", "force-stop", "--user", &user, package])?;
        Ok(if change == BackgroundChange::Suspend {
            "App suspenso e encerrado."
        } else {
            "App encerrado."
        }
        .into())
    }

    pub(super) fn trim_maximum(&self, game: &str) -> ResultText {
        if !resumed_packages(&self.shell(&["dumpsys", "-t", "3", "activity", "activities"])?)
            .contains(&game)
        {
            return Ok("Limpeza máxima · aguardando o jogo em primeiro plano.".into());
        }
        let available = || {
            self.shell(&["cat", "/proc/meminfo"])
                .ok()
                .and_then(|raw| memory_kib(&raw))
                .map(|(_, free)| free / 1024)
        };
        let before = available();
        self.shell(&["am", "kill-all"])?;
        match (before, available()) {
            (Some(before), Some(after)) => Ok(format!(
                "RAM disponível: {before} → {after} MiB. Processos em cache limpos."
            )),
            _ => Ok("Processos em cache limpos pelo Android.".into()),
        }
    }

    pub(super) fn trim_under_pressure(&self, game: &str) -> ResultText {
        let raw = self.shell(&["cat", "/proc/meminfo"])?;
        let (total, available) =
            memory_kib(&raw).ok_or("Android não forneceu a leitura de RAM.")?;
        let mib = available / 1024;
        if available.saturating_mul(100) >= total.saturating_mul(8) {
            return Ok(format!("{mib} MiB disponíveis · memória estável."));
        }
        if resumed_packages(&self.shell(&["dumpsys", "-t", "3", "activity", "activities"])?)
            .contains(&game)
        {
            self.shell(&["am", "kill-all"])?;
            Ok(format!(
                "{mib} MiB disponíveis · limpeza de cache solicitada."
            ))
        } else {
            Ok(format!(
                "{mib} MiB disponíveis · aguardando o jogo em primeiro plano."
            ))
        }
    }
}

fn dimensions((width, height): (u32, u32)) -> String {
    format!("{width}x{height}")
}

fn parse_size(value: &str) -> Option<(u32, u32)> {
    let (width, height) = value.trim().split_once('x')?;
    let (width, height) = (width.parse().ok()?, height.parse().ok()?);
    ((1..=32768).contains(&width) && (1..=32768).contains(&height)).then_some((width, height))
}

fn display_size(output: &str, prefix: &str) -> Option<(u32, u32)> {
    output
        .lines()
        .find_map(|line| parse_size(line.trim().strip_prefix(prefix)?))
}

fn scaled_size((width, height): (u32, u32), percent: u32) -> (u32, u32) {
    let scale = |value: u32| (value * percent / 200) * 2;
    (scale(width), scale(height))
}

fn component_package(line: &str) -> Option<&str> {
    let (package, _) = line.trim().split_once('/')?;
    valid_package(package).then_some(package)
}

fn resumed_packages(output: &str) -> Vec<&str> {
    output
        .lines()
        .filter(|line| {
            let line = line.trim_start();
            line.starts_with("topResumedActivity=")
                || line.starts_with("mResumedActivity:")
                || line.starts_with("ResumedActivity:")
        })
        .filter_map(|line| line.split_whitespace().find_map(component_package))
        .collect()
}

fn suspension_state(raw: &str, user: &str) -> Option<bool> {
    let prefix = format!("User {user}:");
    raw.lines().find_map(|line| {
        line.trim_start()
            .strip_prefix(&prefix)?
            .split_whitespace()
            .find_map(|field| field.strip_prefix("suspended=")?.parse().ok())
    })
}

fn memory_kib(raw: &str) -> Option<(u64, u64)> {
    let value = |prefix| {
        raw.lines().find_map(|line| {
            line.strip_prefix(prefix)?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
    };
    let total = value("MemTotal:")?;
    let available = value("MemAvailable:")?;
    (total > 0 && available <= total).then_some((total, available))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn identifies_only_resumed_packages_and_valid_pressure() {
        let activities = "topResumedActivity=ActivityRecord{abc u0 com.game/.Main t17}\n    mLastPausedActivity: ActivityRecord{def u0 com.other/.Main t84}";
        assert_eq!(resumed_packages(activities), ["com.game"]);
        assert_eq!(
            memory_kib("MemTotal: 100000 kB\nMemAvailable: 5000 kB"),
            Some((100000, 5000))
        );
        assert_eq!(
            suspension_state(
                "User 0: installed=true suspended=false\nUser 10: installed=true suspended=true",
                "10"
            ),
            Some(true)
        );
        assert_eq!(scaled_size((1080, 2400), 75), (810, 1800));
    }

    #[test]
    fn resolution_preserves_the_original_override_across_multiple_changes() {
        let path = std::env::temp_dir().join(format!("nator-test-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        let current = RefCell::new("1000x2200".to_owned());
        let device = Device::new(path.clone(), |args: &[&str]| match args {
            ["wm", "size"] => Ok(format!(
                "Physical size: 1080x2400\nOverride size: {}",
                current.borrow()
            )),
            ["wm", "size", value] => {
                current.replace((*value).to_owned());
                Ok(String::new())
            }
            _ => Err("Comando inesperado".into()),
        });
        device.screen_size(ScreenSize::Percent85).unwrap();
        assert_eq!(*current.borrow(), "918x2040");
        device.screen_size(ScreenSize::Percent75).unwrap();
        assert_eq!(*current.borrow(), "810x1800");
        device.screen_size(ScreenSize::Restore).unwrap();
        assert_eq!(*current.borrow(), "1000x2200");
        assert!(!path.join("display-size").exists());
        fs::remove_dir(path).unwrap();
    }

    #[test]
    fn protects_the_game_keyboard_launcher_and_visible_apps_from_force_stop() {
        let device = Device::new(PathBuf::new(), |args: &[&str]| {
            match args {
            ["am", "get-current-user"] => Ok("0".into()),
            ["cmd", "package", "list", ..] => Ok("package:com.game\npackage:com.keyboard\npackage:com.launcher\npackage:com.active\npackage:com.other".into()),
            ["cmd", "package", "query-activities", ..] => Ok("com.launcher/.Home".into()),
            ["settings", ..] => Ok("com.keyboard/.Keyboard".into()),
            ["dumpsys", ..] => Ok("topResumedActivity=ActivityRecord{abc u0 com.active/.Main t17}".into()),
            ["am", "force-stop", "--user", "0", "com.other"] => Ok(String::new()),
            _ => panic!("Unexpected command: {args:?}"),
        }
        });
        for package in [
            "com.game",
            "com.keyboard",
            "com.launcher",
            "com.active",
            "com.system",
        ] {
            assert!(device
                .change_background("com.game", package, BackgroundChange::Stop)
                .is_err());
        }
        assert!(device
            .change_background("com.game", "com.other", BackgroundChange::Stop)
            .is_ok());
    }

    #[test]
    fn maximum_trim_ignores_the_threshold_but_protects_the_foreground() {
        for foreground in [false, true] {
            let cleaned = RefCell::new(false);
            let device = Device::new(PathBuf::new(), |args: &[&str]| match args {
                ["cat", "/proc/meminfo"] => {
                    Ok("MemTotal: 200000 kB\nMemAvailable: 180000 kB".into())
                }
                ["dumpsys", ..] => Ok(format!(
                    "topResumedActivity=ActivityRecord{{abc u0 {}/.Main t17}}",
                    if foreground { "com.game" } else { "com.other" }
                )),
                ["am", "kill-all"] => {
                    cleaned.replace(true);
                    Ok(String::new())
                }
                _ => Err("Comando inesperado".into()),
            });
            assert!(device.trim_maximum("com.game").is_ok());
            assert_eq!(*cleaned.borrow(), foreground);
        }
    }

    #[test]
    fn trims_only_under_pressure_when_the_selected_game_is_resumed() {
        for (available, resumed, expect_clean) in [
            (20000, "com.game", false),
            (1000, "com.other", false),
            (1000, "com.game", true),
        ] {
            let cleaned = RefCell::new(false);
            let device = Device::new(PathBuf::new(), |args: &[&str]| match args {
                ["cat", "/proc/meminfo"] => {
                    Ok(format!("MemTotal: 100000 kB\nMemAvailable: {available} kB"))
                }
                ["dumpsys", ..] => Ok(format!(
                    "topResumedActivity=ActivityRecord{{abc u0 {resumed}/.Main t17}}"
                )),
                ["am", "kill-all"] => {
                    *cleaned.borrow_mut() = true;
                    Ok(String::new())
                }
                _ => Err("Comando inesperado".into()),
            });
            assert!(device.trim_under_pressure("com.game").is_ok());
            assert_eq!(*cleaned.borrow(), expect_clean);
        }
    }
}
