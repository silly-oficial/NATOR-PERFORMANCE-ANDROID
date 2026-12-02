use nator_performance::{device::Device, Reply, Request, PORT};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

type ResultText = Result<String, String>;

struct Adb {
    serial: String,
}

impl Adb {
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
        let command = args
            .iter()
            .map(|arg| format!("'{}'", arg.replace('\'', "'\\''")))
            .collect::<Vec<_>>()
            .join(" ");
        self.adb(&["shell", &command])
    }
}

fn handle(
    mut stream: TcpStream,
    device: &Device<impl Fn(&[&str]) -> ResultText>,
    token: &str,
) -> std::io::Result<()> {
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
    let adb = Adb { serial };
    let port = format!("tcp:{PORT}");
    if operation == "disconnect" {
        adb.adb(&["reverse", "--remove", &port])?;
        return Ok(());
    }
    if operation != "serve" {
        return Err("Use serve ou disconnect.".into());
    }
    std::fs::create_dir_all(&backup)?;
    let device = Device::new(backup, |args: &[&str]| adb.shell(args));
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|e| format!("{e}"))?;
    let token: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT))?;
    adb.adb(&["reverse", "--no-rebind", &port, &port])?;
    println!("Cole este código na tela de conexão do aplicativo: {token}");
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
