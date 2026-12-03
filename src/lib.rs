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
    Reset(String),
    Compile(String, bool),
    Refresh(bool),
    Animations(bool),
    TrimBackground,
    Temperature,
    Diagnose(String),
    Sample(String),
    SampleUi(String),
    SampleLayers(String),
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
