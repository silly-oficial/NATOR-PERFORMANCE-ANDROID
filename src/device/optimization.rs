use super::{Device, ResultText};
use crate::{valid_package, BackgroundApp, BackgroundChange, ScreenSize};
use std::fs;
use std::path::PathBuf;

impl<F: Fn(&[&str]) -> ResultText> Device<F> {
    fn display(&self) -> Result<Display, String> {
        let size = self.shell(&["wm", "size"])?;
        let density = self.shell(&["wm", "density"])?;
        Ok(Display {
            physical: display_value(&size, "Physical size:", parse_size)
                .ok_or("Resolução física indisponível.")?,
            size: display_override(&size, "Override size:", parse_size)?,
            native_density: display_value(&density, "Physical density:", parse_density)
                .ok_or("Densidade física indisponível.")?,
            density: display_override(&density, "Override density:", parse_density)?,
        })
    }

    fn apply_display(
        &self,
        before: Display,
        size: Option<(u32, u32)>,
        density: Option<u32>,
    ) -> Result<(), String> {
        let write = |setting, value: String| self.shell(&["wm", setting, &value]);
        let result = (|| {
            if size != before.size {
                write("size", size.map_or_else(|| "reset".into(), dimensions))?;
            }
            let current_density = if size == before.size {
                before.density
            } else {
                display_override(
                    &self.shell(&["wm", "density"])?,
                    "Override density:",
                    parse_density,
                )?
            };
            if density != current_density {
                write(
                    "density",
                    density.map_or_else(|| "reset".into(), |value| value.to_string()),
                )?;
            }
            let after = self.display()?;
            if after.size != size || after.density != density {
                return Err("O Android não confirmou os ajustes da tela.".into());
            }
            Ok(())
        })();
        if result.is_err() {
            if size != before.size {
                let _ = write(
                    "size",
                    before.size.map_or_else(|| "reset".into(), dimensions),
                );
            }
            if size != before.size || density != before.density {
                let _ = write(
                    "density",
                    before
                        .density
                        .map_or_else(|| "reset".into(), |value| value.to_string()),
                );
            }
            if !self.display().is_ok_and(|current| {
                current.size == before.size && current.density == before.density
            }) {
                return Err("Não foi possível confirmar a reversão. Use Restaurar tela para recuperar o ajuste salvo.".into());
            }
        }
        result
    }

    pub(super) fn screen_size(&self, preset: ScreenSize) -> ResultText {
        let before = self.display()?;
        let size_path = self.backup.join("display-size");
        let density_path = self.backup.join("display-density");
        let saved_size = read_override(&size_path, parse_size)?;
        let saved_density = read_override(&density_path, parse_density)?;
        if preset == ScreenSize::Restore {
            if saved_size.is_none() && saved_density.is_none() {
                return Err("Nenhum ajuste da tela foi salvo nesta conexão.".into());
            }
            self.apply_display(
                before,
                saved_size.unwrap_or(before.size),
                saved_density.unwrap_or(before.density),
            )?;
            for (saved, path) in [
                (saved_size.is_some(), size_path),
                (saved_density.is_some(), density_path),
            ] {
                if saved {
                    fs::remove_file(path).map_err(|error| error.to_string())?;
                }
            }
            return Ok("Resolução e tamanho da interface restaurados.".into());
        }
        let percent = match preset {
            ScreenSize::Percent85 => 85,
            ScreenSize::Percent75 => 75,
            _ => 60,
        };
        let size = scaled_size(before.physical, percent);
        let base = saved_size.unwrap_or(before.size).unwrap_or(before.physical);
        let base_density = saved_density
            .unwrap_or(before.density)
            .unwrap_or(before.native_density);
        let density = scaled_density(base, size, base_density)?;
        if saved_size.is_none() {
            fs::write(
                &size_path,
                before.size.map_or_else(|| "reset".into(), dimensions),
            )
            .map_err(|e| e.to_string())?;
        }
        if saved_density.is_none() {
            fs::write(
                &density_path,
                before
                    .density
                    .map_or_else(|| "reset".into(), |value| value.to_string()),
            )
            .map_err(|e| e.to_string())?;
        }
        self.apply_display(before, Some(size), Some(density))?;
        Ok(format!(
            "Tela em {percent}% com tamanho automático ({density} DPI)."
        ))
    }

    pub(super) fn screen_density(&self, manual: Option<u32>) -> ResultText {
        let before = self.display()?;
        let density_path = self.backup.join("display-density");
        let saved = read_override(&density_path, parse_density)?;
        let base = read_override(&self.backup.join("display-size"), parse_size)?
            .unwrap_or(before.size)
            .unwrap_or(before.physical);
        let current = before.size.unwrap_or(before.physical);
        let density = if let Some(value) = manual {
            parse_density(&value.to_string()).ok_or("Escolha um valor entre 72 e 960 DPI.")?
        } else {
            scaled_density(
                base,
                current,
                saved
                    .unwrap_or(before.density)
                    .unwrap_or(before.native_density),
            )?
        };
        if saved.is_none() {
            fs::write(
                &density_path,
                before
                    .density
                    .map_or_else(|| "reset".into(), |value| value.to_string()),
            )
            .map_err(|e| e.to_string())?;
        }
        self.apply_display(before, before.size, Some(density))?;
        Ok(format!("Tamanho da interface atualizado: {density} DPI."))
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

    fn available_memory(&self) -> Option<u64> {
        self.shell(&["cat", "/proc/meminfo"])
            .ok()
            .and_then(|raw| memory_kib(&raw))
            .map(|(_, free)| free / 1024)
    }

    pub(super) fn trim_cache(&self) -> ResultText {
        let before = self.available_memory();
        self.shell(&["am", "kill-all"])?;
        Ok(memory_after_cleanup(before, || self.available_memory()))
    }

    fn running_apps(&self, user: &str) -> Result<std::collections::BTreeSet<String>, String> {
        let raw = self.shell(&["ps", "-A", "-o", "UID,NAME"])?;
        running_packages(&raw, user).ok_or("O Android não informou a lista de processos.".into())
    }

    pub(super) fn close_background(&self, game: &str) -> ResultText {
        let user = self.active_user()?;
        let mut protected = self.protected_apps(&user, game)?;
        protected.extend(self.foreground_apps()?);
        let running = self.running_apps(&user)?;
        let candidates: Vec<_> = self
            .installed_third_party(&user)?
            .into_iter()
            .filter(|package| running.contains(package) && !protected.contains(package))
            .collect();
        if candidates.is_empty() {
            return Ok("Nenhum app elegível estava rodando em segundo plano.".into());
        }
        let before = self.available_memory();
        let mut attempted = Vec::new();
        let mut failed = 0;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(40);
        for package in &candidates {
            if std::time::Instant::now() >= deadline {
                break;
            }
            // A user may bring a different app to the front during the operation.
            let Ok(foreground) = self.foreground_apps() else {
                break;
            };
            if foreground.contains(package) {
                continue;
            }
            match self.shell(&["am", "force-stop", "--user", &user, package]) {
                Ok(_) => attempted.push(package),
                Err(_) => failed += 1,
            }
        }
        let memory = memory_after_cleanup(before, || self.available_memory());
        let remaining = self.running_apps(&user)?;
        let closed = attempted
            .iter()
            .filter(|package| !remaining.contains(**package))
            .count();
        let pending = candidates.len() - closed - failed;
        Ok(format!(
            "{closed}/{} apps fechados · {failed} recusados · {pending} ainda abertos. {memory}",
            candidates.len()
        ))
    }

    fn foreground_apps(&self) -> Result<Vec<String>, String> {
        let activities = self.shell(&["dumpsys", "-t", "3", "activity", "activities"])?;
        let packages = resumed_packages(&activities);
        if packages.is_empty() {
            return Err("Não foi possível identificar os apps em primeiro plano.".into());
        }
        Ok(packages.into_iter().map(str::to_owned).collect())
    }

    pub(super) fn trim_maximum(&self, game: &str) -> ResultText {
        if !resumed_packages(&self.shell(&["dumpsys", "-t", "3", "activity", "activities"])?)
            .contains(&game)
        {
            return Ok("Limpeza máxima · aguardando o jogo em primeiro plano.".into());
        }
        self.trim_cache()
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
            self.trim_cache()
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

#[derive(Clone, Copy)]
struct Display {
    physical: (u32, u32),
    size: Option<(u32, u32)>,
    native_density: u32,
    density: Option<u32>,
}

fn display_value<T>(output: &str, prefix: &str, parse: impl Fn(&str) -> Option<T>) -> Option<T> {
    output
        .lines()
        .find_map(|line| parse(line.trim().strip_prefix(prefix)?))
}

fn display_override<T>(
    output: &str,
    prefix: &str,
    parse: impl Fn(&str) -> Option<T>,
) -> Result<Option<T>, String> {
    let value = display_value(output, prefix, parse);
    if value.is_none() && output.lines().any(|line| line.trim().starts_with(prefix)) {
        return Err("O Android retornou um ajuste de tela desconhecido.".into());
    }
    Ok(value)
}

fn read_override<T>(
    path: &std::path::Path,
    parse: impl Fn(&str) -> Option<T>,
) -> Result<Option<Option<T>>, String> {
    match fs::read_to_string(path) {
        Ok(value) if value.trim() == "reset" => Ok(Some(None)),
        Ok(value) => parse(&value)
            .map(|value| Some(Some(value)))
            .ok_or_else(|| "O ajuste de tela salvo é inválido.".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

fn parse_density(value: &str) -> Option<u32> {
    value
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|value| (72..=960).contains(value))
}

fn scaled_density(base: (u32, u32), target: (u32, u32), density: u32) -> Result<u32, String> {
    let short = base.0.min(base.1);
    let target = target.0.min(target.1);
    let value = (density * target + short / 2) / short;
    if target < 320 || !(72..=960).contains(&value) {
        return Err("Este ajuste deixaria a interface fora da faixa de tamanho compatível.".into());
    }
    Ok(value)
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

fn memory_after_cleanup(before: Option<u64>, read: impl FnOnce() -> Option<u64>) -> String {
    // ActivityManager schedules process deaths. Reading immediately can show
    // the old value before the kernel has reclaimed any pages.
    if before.is_some() {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    match (before, read()) {
        (Some(before), Some(after)) if after > before => {
            format!(
                "RAM disponível: {before} → {after} MiB (+{}).",
                after - before
            )
        }
        (Some(before), Some(after)) => {
            format!("RAM disponível: {before} → {after} MiB, sem ganho medido.")
        }
        _ => "Android aceitou o pedido. Leitura de RAM indisponível.".into(),
    }
}

fn running_packages(raw: &str, user: &str) -> Option<std::collections::BTreeSet<String>> {
    let user_id: u32 = user.parse().ok()?;
    let named_prefix = format!("u{user_id}_a");
    let mut lines = raw.lines();
    let header = lines.next()?.split_whitespace().collect::<Vec<_>>();
    if header.as_slice() != ["UID", "NAME"] && header.as_slice() != ["UID", "CMD"] {
        return None;
    }
    Some(
        lines
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let uid = fields.next()?;
                let name = fields.next()?;
                let is_user_app = uid
                    .strip_prefix(&named_prefix)
                    .is_some_and(|id| id.parse::<u32>().is_ok())
                    || uid.parse::<u32>().is_ok_and(|uid| {
                        uid / 100_000 == user_id && (10_000..20_000).contains(&(uid % 100_000))
                    });
                let package = name.split(':').next()?;
                (is_user_app && valid_package(package)).then(|| package.to_owned())
            })
            .collect(),
    )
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
        let density = RefCell::new("400".to_owned());
        let device = Device::new(path.clone(), |args: &[&str]| match args {
            ["wm", "size"] => Ok(format!(
                "Physical size: 1080x2400\nOverride size: {}",
                current.borrow()
            )),
            ["wm", "size", value] => {
                current.replace((*value).to_owned());
                Ok(String::new())
            }
            ["wm", "density"] => Ok(format!(
                "Physical density: 440\nOverride density: {}",
                density.borrow()
            )),
            ["wm", "density", value] => {
                density.replace((*value).to_owned());
                Ok(String::new())
            }
            _ => Err("Comando inesperado".into()),
        });
        device.screen_size(ScreenSize::Percent85).unwrap();
        assert_eq!(*current.borrow(), "918x2040");
        assert_eq!(*density.borrow(), "367");
        device.screen_size(ScreenSize::Percent75).unwrap();
        assert_eq!(*current.borrow(), "810x1800");
        assert_eq!(*density.borrow(), "324");
        device.screen_density(Some(350)).unwrap();
        assert_eq!(*density.borrow(), "350");
        device.screen_density(None).unwrap();
        assert_eq!(*density.borrow(), "324");
        device.screen_size(ScreenSize::Restore).unwrap();
        assert_eq!(*current.borrow(), "1000x2200");
        assert_eq!(*density.borrow(), "400");
        assert!(!path.join("display-size").exists());
        fs::remove_dir(path).unwrap();
    }

    #[test]
    fn failed_density_change_restores_previous_size() {
        let path = std::env::temp_dir().join(format!("nator-test-rollback-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let size = RefCell::new(None::<String>);
        let device = Device::new(path.clone(), |args: &[&str]| match args {
            ["wm", "size"] => Ok(format!(
                "Physical size: 1080x2400{}",
                size.borrow()
                    .as_ref()
                    .map_or_else(String::new, |value| format!("\nOverride size: {value}"))
            )),
            ["wm", "size", "reset"] => {
                size.replace(None);
                Ok(String::new())
            }
            ["wm", "size", value] => {
                size.replace(Some((*value).to_owned()));
                Ok(String::new())
            }
            ["wm", "density"] => Ok("Physical density: 440".into()),
            ["wm", "density", "reset"] => Ok(String::new()),
            ["wm", "density", _] => Err("permission denied".into()),
            _ => panic!("Unexpected command: {args:?}"),
        });
        assert!(device.screen_size(ScreenSize::Percent60).is_err());
        assert!(size.borrow().is_none());
        device.screen_size(ScreenSize::Restore).unwrap();
        fs::remove_dir(path).unwrap();
    }

    #[test]
    fn process_list_excludes_system_and_other_users_and_includes_secondary_processes() {
        let raw = "UID NAME\n10001 com.game\nu0_a72 com.chat:service\n1010001 com.work\nu10_a72 com.work:remote\nsystem com.system\n2000 com.shell";
        let matches = running_packages(raw, "0").unwrap();
        assert_eq!(
            matches.into_iter().collect::<Vec<_>>(),
            ["com.chat", "com.game"]
        );
        assert!(running_packages("Permission denied", "0").is_none());
    }

    #[test]
    fn bulk_close_reports_apps_that_are_still_running_and_leaves_the_game_alive() {
        let stops = RefCell::new(Vec::new());
        let device = Device::new(PathBuf::new(), |args: &[&str]| match args {
            ["am", "get-current-user"] => Ok("0".into()),
            ["cmd", "package", "list", ..] => {
                Ok("package:com.game\npackage:com.chat\npackage:com.music".into())
            }
            ["cmd", "package", "query-activities", ..] => Ok("com.launcher/.Home".into()),
            ["settings", ..] => Ok("com.keyboard/.Keyboard".into()),
            ["dumpsys", ..] => {
                Ok("topResumedActivity=ActivityRecord{abc u0 com.game/.Main t17}".into())
            }
            ["ps", ..] => Ok(if stops.borrow().is_empty() {
                "UID NAME\n10001 com.game\n10002 com.chat:service\n10003 com.music"
            } else {
                "UID NAME\n10001 com.game\n10003 com.music"
            }
            .into()),
            ["am", "force-stop", "--user", "0", package @ ("com.chat" | "com.music")] => {
                stops.borrow_mut().push((*package).to_owned());
                Ok(String::new())
            }
            ["cat", "/proc/meminfo"] => Err("Leitura indisponível".into()),
            _ => panic!("Unexpected command: {args:?}"),
        });
        let result = device.close_background("com.game").unwrap();
        assert!(result.starts_with("1/2 apps fechados"));
        assert_eq!(stops.into_inner(), ["com.chat", "com.music"]);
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
