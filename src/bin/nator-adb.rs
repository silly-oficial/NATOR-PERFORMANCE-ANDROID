#[cfg(not(target_os = "android"))]
mod host;

#[cfg(not(target_os = "android"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    host::run()
}

#[cfg(target_os = "android")]
fn main() {}
