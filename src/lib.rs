use serde::{Deserialize, Serialize};

pub const PORT: u16 = 34776;
pub const MAX_RESPONSE: u64 = 256 * 1024;
pub const MINECRAFT: &str = "com.mojang.minecraftpe";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum Action {
    Status,
    Games,
    Launch(String),
    Restart(String),
    Mode(String, Mode),
    Custom(String, Scale, FrameLimit),
    ApplyGraphics(String, Scale, FrameLimit),
    RawPerformance(String),
    EsDriver(String, EsDriver),
    ApplyDriver(String, EsDriver),
    CheckDriver(String),
    QuickSetting(QuickSetting, bool),
    FixedRefresh(Option<u32>),
    Reset(String),
    Compile(String, bool),
    Refresh(bool),
    Animations(bool),
    TrimBackground,
    CloseBackground(String),
    AutoTrim(String),
    AutoTrimMax(String),
    DisplaySize(ScreenSize),
    DisplayDensity(Option<u32>),
    BackgroundApps(String),
    BackgroundApp(String, String, BackgroundChange),
    Temperature,
    Diagnose(String),
    Sample(String),
    SampleUi(String),
    SampleLayers(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub enum EsDriver {
    Angle,
    Native,
    Restore,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub enum QuickSetting {
    Blur,
    FloatingAlerts,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub enum Mode {
    Standard,
    Performance,
    Battery,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub enum Scale {
    Original,
    High,
    Medium,
    Low,
    Lower,
    Lowest,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub enum FrameLimit {
    Default,
    F30,
    F45,
    F60,
    F90,
    F120,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub enum ScreenSize {
    Percent85,
    Percent75,
    Percent60,
    Restore,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub enum BackgroundChange {
    Stop,
    Suspend,
    Resume,
}

#[derive(Deserialize, Serialize)]
pub struct BackgroundApp {
    pub package: String,
    pub suspended: bool,
}

#[derive(Deserialize, Serialize)]
pub struct Request {
    pub token: String,
    pub action: Action,
}

#[derive(Deserialize, Serialize)]
pub struct Reply {
    pub result: Result<String, String>,
}

pub fn valid_package(package: &str) -> bool {
    package.len() <= 255
        && package.contains('.')
        && package.split('.').all(|part| {
            part.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

pub fn valid_token(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
mod overlay;

#[cfg(any(target_os = "android", test))]
mod ui;

pub mod device;

#[cfg(target_os = "android")]
mod shizuku;

#[cfg(target_os = "android")]
mod android_info;

#[cfg(target_os = "android")]
mod memory_watch;
