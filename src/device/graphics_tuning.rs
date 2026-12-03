use super::{valid_setting, Device, ResultText};
use crate::{valid_package, EsDriver};
use std::{fs, path::Path};

const ANGLE: [&str; 2] = [
    "angle_gl_driver_selection_pkgs",
    "angle_gl_driver_selection_values",
];
const REFRESH: [&str; 2] = ["peak_refresh_rate", "min_refresh_rate"];
const ANGLE_TRANSACTION: &str = "angle-pending";
pub(super) const REFRESH_BACKUP: &str = "refresh-range";
const REFRESH_TRANSACTION: &str = "refresh-pending";

type Pair = [String; 2];

impl<F: Fn(&[&str]) -> ResultText> Device<F> {
    fn read_setting(&self, scope: &str, key: &str) -> ResultText {
        self.shell(&["settings", "get", scope, key])
    }

    fn read_pair(&self, scope: &str, keys: [&str; 2]) -> Result<Pair, String> {
        Ok([
            self.read_setting(scope, keys[0])?,
            self.read_setting(scope, keys[1])?,
        ])
    }

    fn put_setting(&self, scope: &str, key: &str, value: &str) -> ResultText {
        if value == "null" {
            self.shell(&["settings", "delete", scope, key])
        } else {
            self.shell(&["settings", "put", scope, key, value])
        }
    }

    fn recover_pair(&self, scope: &str, keys: [&str; 2], journal: &str) -> Result<(), String> {
        let path = self.backup.join(journal);
        let Some([before, expected]) = read_json::<[Pair; 2]>(&path)? else {
            return Ok(());
        };
        let current = self.read_pair(scope, keys)?;
        if current != before && current != expected {
            if current
                .iter()
                .zip(before.iter().zip(&expected))
                .any(|(value, (old, new))| value != old && value != new)
            {
                return Err(
                    "A configuração mudou fora do NATOR durante o ajuste. O backup foi conservado."
                        .into(),
                );
            }
            for (index, key) in keys.iter().enumerate() {
                if current[index] != before[index] {
                    self.put_setting(scope, key, &before[index])?;
                }
            }
            if self.read_pair(scope, keys)? != before {
                return Err("Android não confirmou a recuperação do ajuste anterior.".into());
            }
        }
        fs::remove_file(path).map_err(|error| error.to_string())
    }

    fn apply_pair(
        &self,
        scope: &str,
        keys: [&str; 2],
        journal: &str,
        before: Pair,
        expected: Pair,
    ) -> Result<(), String> {
        if before == expected {
            return Ok(());
        }
        if self.read_pair(scope, keys)? != before {
            return Err("A configuração mudou fora do NATOR. Tente novamente.".into());
        }
        write_json(&self.backup.join(journal), &[&before, &expected])?;
        let result = (|| {
            for (index, key) in keys.iter().enumerate() {
                if before[index] != expected[index] {
                    self.put_setting(scope, key, &expected[index])?;
                }
            }
            if self.read_pair(scope, keys)? != expected {
                return Err("Android não confirmou os dois valores do ajuste.".into());
            }
            Ok(())
        })();
        self.recover_pair(scope, keys, journal)?;
        result
    }

    fn angle_supported(&self) -> Result<(), String> {
        let activities = self.shell(&[
            "cmd",
            "package",
            "query-activities",
            "--components",
            "--query-flags",
            "1048576",
            "-a",
            "android.app.action.ANGLE_FOR_ANDROID",
        ])?;
        if activities
            .lines()
            .filter_map(|line| line.trim().split_once('/'))
            .filter(|(package, _)| valid_package(package))
            .count()
            != 1
        {
            return Err("Esta ROM não informou um driver ANGLE de sistema compatível.".into());
        }
        if !self
            .shell(&["cmd", "package", "list", "features"])?
            .lines()
            .any(|line| {
                line.trim()
                    .starts_with("feature:android.hardware.vulkan.version=")
            })
        {
            return Err("O Android não informou suporte a Vulkan.".into());
        }
        if matches!(
            self.read_setting("global", "angle_gl_driver_all_angle")?
                .as_str(),
            "1"
        ) {
            return Err("Há uma seleção global de driver ativa. Desative-a nas opções do Android antes de ajustar um jogo.".into());
        }
        Ok(())
    }

    pub(super) fn es_driver(&self, game: &str, preferred: EsDriver) -> ResultText {
        self.recover_pair("global", ANGLE, ANGLE_TRANSACTION)?;
        let before = self.read_pair("global", ANGLE)?;
        let mut selections = driver_list(&before)?;
        let position = selections.iter().position(|(name, _)| name == game);
        let path = self.backup.join(format!("es-driver-{game}"));
        let original = read_json::<Option<String>>(&path)?;
        let selected = match preferred {
            EsDriver::Restore => {
                let saved = original.ok_or("Nenhum driver anterior foi salvo nesta conexão.")?;
                if saved.as_deref().is_some_and(|driver| !known_driver(driver)) {
                    return Err("Backup do driver inválido.".into());
                }
                saved
            }
            EsDriver::Angle | EsDriver::Native => {
                self.angle_supported()?;
                if original.is_none() {
                    let previous = position.map(|index| &selections[index].1);
                    write_json(&path, &previous)?;
                }
                Some(
                    if preferred == EsDriver::Angle {
                        "angle"
                    } else {
                        "native"
                    }
                    .into(),
                )
            }
        };
        match (position, selected) {
            (Some(index), Some(driver)) => selections[index].1 = driver,
            (Some(index), None) => {
                selections.remove(index);
            }
            (None, Some(driver)) => selections.push((game.into(), driver)),
            (None, None) => {}
        }
        self.apply_pair(
            "global",
            ANGLE,
            ANGLE_TRANSACTION,
            before,
            encode_drivers(&selections),
        )?;
        if preferred == EsDriver::Restore {
            fs::remove_file(path).map_err(|error| error.to_string())?;
        }
        Ok(match preferred {
            EsDriver::Angle => {
                "ANGLE solicitado para este jogo. Reabra-o para testar OpenGL ES sobre Vulkan."
            }
            EsDriver::Native => "Driver OpenGL ES nativo solicitado. Reabra o jogo para testar.",
            EsDriver::Restore => "Seleção anterior do driver restaurada. Reabra o jogo.",
        }
        .into())
    }

    pub(super) fn fixed_refresh(&self, centihz: Option<u32>) -> ResultText {
        self.recover_pair("system", REFRESH, REFRESH_TRANSACTION)?;
        let before = self.read_pair("system", REFRESH)?;
        if !before.iter().all(|value| valid_setting(value)) {
            return Err("Android retornou valores inesperados para a taxa da tela.".into());
        }
        let path = self.backup.join(REFRESH_BACKUP);
        let original = read_json::<Pair>(&path)?;
        let expected = if let Some(rate) = centihz {
            if !(3000..=54000).contains(&rate) {
                return Err("Taxa de atualização incompatível.".into());
            }
            if original.is_none() {
                write_json(&path, &before)?;
            }
            let hz = format!("{}.{:02}", rate / 100, rate % 100);
            [hz.clone(), hz]
        } else {
            original.ok_or("Nenhuma faixa de taxa foi salva nesta conexão.")?
        };
        if !expected.iter().all(|value| valid_setting(value)) {
            return Err("Backup da taxa de atualização inválido.".into());
        }
        self.apply_pair(
            "system",
            REFRESH,
            REFRESH_TRANSACTION,
            before,
            expected.clone(),
        )?;
        if centihz.is_none() {
            fs::remove_file(path).map_err(|error| error.to_string())?;
            Ok("Taxa mínima e máxima anteriores restauradas.".into())
        } else {
            Ok(format!(
                "{} Hz solicitados. Confira a taxa ativa no Início.",
                expected[0]
            ))
        }
    }
}

fn known_driver(driver: &str) -> bool {
    matches!(driver, "angle" | "native" | "default")
}

fn driver_list(values: &Pair) -> Result<Vec<(String, String)>, String> {
    let split = |v: &str| {
        if v == "null" || v.is_empty() {
            Vec::new()
        } else {
            v.split(',').map(str::to_owned).collect()
        }
    };
    let packages = split(&values[0]);
    let drivers = split(&values[1]);
    if packages.len() != drivers.len()
        || drivers.iter().any(|driver| !known_driver(driver))
        || packages
            .iter()
            .enumerate()
            .any(|(index, package)| !valid_package(package) || packages[..index].contains(package))
    {
        return Err("As listas de driver existentes não são válidas. Os ajustes de outros apps foram preservados.".into());
    }
    Ok(packages.into_iter().zip(drivers).collect())
}

fn encode_drivers(values: &[(String, String)]) -> Pair {
    if values.is_empty() {
        return ["null".into(), "null".into()];
    }
    [
        values
            .iter()
            .map(|(package, _)| package.as_str())
            .collect::<Vec<_>>()
            .join(","),
        values
            .iter()
            .map(|(_, driver)| driver.as_str())
            .collect::<Vec<_>>()
            .join(","),
    ]
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    match fs::read(path) {
        Ok(contents) => serde_json::from_slice(&contents)
            .map(Some)
            .map_err(|error| error.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<(), String> {
    let contents = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    fs::write(&temporary, contents).map_err(|error| error.to_string())?;
    fs::rename(temporary, path).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::HashMap, path::PathBuf};

    fn temp(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("nator-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn driver_adjustment_is_per_game_and_restores_its_prior_entry() {
        let path = temp("driver");
        let values = RefCell::new(HashMap::from([
            (ANGLE[0].to_owned(), "com.other,com.game".to_owned()),
            (ANGLE[1].to_owned(), "angle,default".to_owned()),
        ]));
        let device = Device::new(path.clone(), |args: &[&str]| match args {
            ["settings", "get", "global", key] => Ok(values
                .borrow()
                .get(*key)
                .cloned()
                .unwrap_or_else(|| "null".into())),
            ["settings", "put", "global", key, value] => {
                values.borrow_mut().insert((*key).into(), (*value).into());
                Ok(String::new())
            }
            ["cmd", "package", "query-activities", ..] => Ok("com.android.angle/.Activity".into()),
            ["cmd", "package", "list", "features"] => {
                Ok("feature:android.hardware.vulkan.version=4198400".into())
            }
            _ => panic!("Unexpected command: {args:?}"),
        });
        device.es_driver("com.game", EsDriver::Angle).unwrap();
        assert_eq!(values.borrow()[ANGLE[1]], "angle,angle");
        assert_eq!(values.borrow()[ANGLE[0]], "com.other,com.game");
        device.es_driver("com.game", EsDriver::Native).unwrap();
        assert_eq!(values.borrow()[ANGLE[1]], "angle,native");
        device.es_driver("com.game", EsDriver::Restore).unwrap();
        assert_eq!(values.borrow()[ANGLE[1]], "angle,default");
        fs::remove_dir(path).unwrap();
    }

    #[test]
    fn fixed_refresh_rolls_back_a_partial_write_and_restores_original_range() {
        let path = temp("display-range");
        let values = RefCell::new(HashMap::from([(REFRESH[0].to_owned(), "90.0".to_owned())]));
        let reject_minimum = std::cell::Cell::new(true);
        let device = Device::new(path.clone(), |args: &[&str]| match args {
            ["settings", "get", "system", key] => Ok(values
                .borrow()
                .get(*key)
                .cloned()
                .unwrap_or_else(|| "null".into())),
            ["settings", "put", "system", "min_refresh_rate", _] if reject_minimum.get() => {
                Err("rejected".into())
            }
            ["settings", "put", "system", key, value] => {
                values.borrow_mut().insert((*key).into(), (*value).into());
                Ok(String::new())
            }
            ["settings", "delete", "system", key] => {
                values.borrow_mut().remove(*key);
                Ok(String::new())
            }
            _ => panic!("Unexpected command: {args:?}"),
        });
        assert!(device.fixed_refresh(Some(11988)).is_err());
        assert_eq!(values.borrow()[REFRESH[0]], "90.0");
        assert!(!values.borrow().contains_key(REFRESH[1]));
        reject_minimum.set(false);
        device.fixed_refresh(Some(11988)).unwrap();
        assert_eq!(values.borrow()[REFRESH[0]], "119.88");
        assert_eq!(values.borrow()[REFRESH[1]], "119.88");
        device.fixed_refresh(None).unwrap();
        assert_eq!(values.borrow()[REFRESH[0]], "90.0");
        assert!(!values.borrow().contains_key(REFRESH[1]));
        fs::remove_dir(path).unwrap();
    }
}
